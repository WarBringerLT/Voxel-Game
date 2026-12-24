//! Streams a window of bricks around the player for maps larger than the
//! GPU atlas.
//!
//! The window is every brick in the brick columns whose centre lies within a
//! radius of the focus, with the radius chosen so the window holds at most
//! `max_bricks`. A per-column table (brick Y range and count) makes the
//! choice cheap: picking the radius and diffing two windows touch brick
//! columns, not every brick of the map, so a restream costs a few
//! milliseconds on the simulation thread. Removals and adds are both drained
//! under a per-tick budget (removals first, a few times the add budget, so the
//! resident set never overshoots the cap) and adds go nearest-first, so the
//! render thread never receives a whole restream in one frame: driving fast
//! used to send ~100 k removals in one batch every window step. Brick records
//! for a batch are built on a small persistent thread pool.
//!
//! The column table is paged: 64 × 64-column pages keyed by page
//! coordinates, each with running brick counts per page row. Pages exist
//! only where bricks were noted and are freed once every column in them is
//! forgotten, so the table follows an open world without ever being re-laid
//! (re-laying a dense 2601² grid every ~80 m of driving cost a 100+ ms
//! hitch). Queries are limited to a logical grid rectangle: the bricks the
//! streamer was built with, or a square round the focus when following.

use std::collections::VecDeque;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};

use voxel_bricks::{BRICK_SIZE, Brick, BrickMap, BrickPos};

use crate::batch::{BrickGpuUpdate, BrickUploadBatch, EvictHint, GpuBrickRecord, OwnedBatch};
use crate::hash::FastMap;
use crate::resident::{MAX_RESIDENT_BRICKS, high_water_bricks};

/// Cubes the focus must move before the window is recomputed (~10 m).
pub const STREAM_STEP_CUBES: f32 = 400.0;

/// Removals per batch, as a multiple of the add budget (they carry no
/// payload, but each still costs the render thread a page-table delete and a
/// column refresh).
const REMOVE_BUDGET_FACTOR: usize = 2;

/// Below this many bricks a batch is built on the calling thread.
const PARALLEL_MIN_BRICKS: usize = 512;
/// Smallest add-queue length that triggers a compaction.
const COMPACT_MIN: usize = 65_536;

/// Ring width (cubes) used when choosing the window radius.
const RING: i64 = BRICK_SIZE as i64;

/// Column table page side (brick columns) as a shift: 64 columns = 512
/// cubes, one open-world chunk.
const PAGE_SHIFT: i32 = 6;
const PAGE: i32 = 1 << PAGE_SHIFT;
const PAGE_COLS: usize = (PAGE * PAGE) as usize;
/// Running-count entries per page row.
const ROW_SUMS: usize = PAGE as usize + 1;

#[derive(Debug, Clone, Copy)]
struct Column {
    lo: i16,
    hi: i16,
    count: u32,
}

impl Column {
    const EMPTY: Self = Self {
        lo: i16::MAX,
        hi: i16::MIN,
        count: 0,
    };

    fn is_empty(&self) -> bool {
        self.lo > self.hi
    }
}

/// 64 × 64 brick columns with running counts per row.
#[derive(Debug, Clone)]
struct Page {
    cols: Box<[Column]>,
    /// `ROW_SUMS` running counts per page row (first is 0).
    sums: Box<[u32]>,
    /// Page rows whose running counts are out of date.
    stale: u64,
    /// Columns holding bricks (the page is freed at 0).
    used: u32,
}

impl Page {
    fn new() -> Self {
        Self {
            cols: vec![Column::EMPTY; PAGE_COLS].into_boxed_slice(),
            sums: vec![0; ROW_SUMS * PAGE as usize].into_boxed_slice(),
            stale: 0,
            used: 0,
        }
    }

    fn sum_row(&mut self, ly: usize) {
        let from = ly * PAGE as usize;
        let base = ly * ROW_SUMS;
        let mut total = 0u32;
        self.sums[base] = 0;
        for lx in 0..PAGE as usize {
            total = total.saturating_add(self.cols[from + lx].count);
            self.sums[base + lx + 1] = total;
        }
    }
}

type PageMap = FastMap<(i32, i32), Page>;

fn page_of(bx: i32, bz: i32) -> ((i32, i32), usize) {
    let key = (bx >> PAGE_SHIFT, bz >> PAGE_SHIFT);
    let i = ((bz & (PAGE - 1)) * PAGE + (bx & (PAGE - 1))) as usize;
    (key, i)
}

/// Page lookups for one page row, cached while a query walks the rows of a
/// band (one hash lookup per page per band instead of per column).
struct Band<'a> {
    pz: i32,
    px0: i32,
    slots: Vec<Option<Option<&'a Page>>>,
}

impl<'a> Band<'a> {
    fn new(s: &BrickStreamer) -> Self {
        let px0 = s.bx0 >> PAGE_SHIFT;
        let px1 = (s.bx0 + s.w - 1) >> PAGE_SHIFT;
        Self {
            pz: i32::MIN,
            px0,
            slots: vec![None; (px1 - px0 + 1).max(0) as usize],
        }
    }

    fn get(&mut self, pages: &'a PageMap, px: i32, pz: i32) -> Option<&'a Page> {
        if pz != self.pz {
            self.pz = pz;
            self.slots.iter_mut().for_each(|s| *s = None);
        }
        let Some(slot) = usize::try_from(px - self.px0)
            .ok()
            .and_then(|i| self.slots.get_mut(i))
        else {
            return pages.get(&(px, pz));
        };
        *slot.get_or_insert_with(|| pages.get(&(px, pz)))
    }

    /// Calls `f(bx)` for the columns of row `bz` in `lo..=hi` holding
    /// bricks (a page lookup per page, not per column).
    fn for_each_filled(
        &mut self,
        pages: &'a PageMap,
        bz: i32,
        lo: i32,
        hi: i32,
        mut f: impl FnMut(i32),
    ) {
        let pz = bz >> PAGE_SHIFT;
        let row = ((bz & (PAGE - 1)) * PAGE) as usize;
        for px in (lo >> PAGE_SHIFT)..=(hi >> PAGE_SHIFT) {
            let Some(page) = self.get(pages, px, pz) else {
                continue;
            };
            let x0 = px << PAGE_SHIFT;
            let mut bx = lo.max(x0);
            let end = hi.min(x0 + PAGE - 1);
            while bx <= end {
                if !page.cols[row + (bx - x0) as usize].is_empty() {
                    f(bx);
                }
                bx += 1;
            }
        }
    }
}

/// Window of resident bricks around a moving focus. See the module docs.
#[derive(Debug, Clone)]
pub struct BrickStreamer {
    /// Logical grid rectangle (brick columns) queries are clamped to.
    bx0: i32,
    bz0: i32,
    w: i32,
    d: i32,
    /// Every brick column with bricks, paged.
    pages: PageMap,
    /// Pages with stale running counts.
    stale_pages: Vec<(i32, i32)>,
    max_bricks: usize,
    /// Focus (cubes, XZ) the current window was chosen for.
    focus: [f32; 2],
    /// Columns whose ring index is below this are in the window.
    rings: i64,
    /// Columns to upload, drained from the front. New work goes to the
    /// front (newest first): when uploads fall behind while driving, the
    /// strip that just came into view loads before strips queued seconds
    /// ago that are now beside or behind the player (FIFO made the land
    /// ahead wait at the back of a growing queue).
    pending_add: VecDeque<(i32, i32)>,
    /// Queue length that triggers [`Self::compact_adds`].
    compact_at: usize,
    /// Columns that left the window and are not yet listed as removals.
    leaving: VecDeque<(i32, i32)>,
    pending_remove: Vec<BrickPos>,
    /// Grid half size in brick columns when it follows the focus (`None`:
    /// the grid covers the bricks it was built with, as before).
    follow: Option<i32>,
    /// Bricks dropped from the map (open-world chunks) that must leave the
    /// GPU even inside the window.
    pending_drop: Vec<BrickPos>,
    /// Camera velocity (cubes/s, XZ): rides batches as eviction steering so
    /// the render thread evicts bricks behind the movement first (T1.2).
    velocity: [f32; 2],
}

impl BrickStreamer {
    /// Indexes `map` and picks the window around `focus` (cubes).
    ///
    /// `max_bricks` is capped at the eviction high water (see
    /// [`high_water_bricks`]): a budget above the mark floods the atlas and
    /// the T1.2 drain then fights the upload, so the loader's "whole window
    /// resident" gate can never be met (loading deadlock, Phase 3 probing).
    /// Production capacity is [`MAX_RESIDENT_BRICKS`] (`set_capacity` is
    /// small-scale tests only), so the cap is a constant here.
    pub fn new(map: &BrickMap, focus: [f32; 3], max_bricks: usize) -> Self {
        let max_bricks = max_bricks.min(high_water_bricks(MAX_RESIDENT_BRICKS));
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (pos, _) in map.iter_bricks() {
            x0 = x0.min(pos.x);
            z0 = z0.min(pos.z);
            x1 = x1.max(pos.x);
            z1 = z1.max(pos.z);
        }
        if x0 > x1 {
            (x0, z0, x1, z1) = (0, 0, 0, 0);
        }
        let (w, d) = (x1 - x0 + 1, z1 - z0 + 1);
        // Dense counts first (one index per brick), then paged.
        let mut columns = vec![Column::EMPTY; (w as usize) * (d as usize)];
        for (pos, _) in map.iter_bricks() {
            let c = &mut columns[((pos.z - z0) * w + (pos.x - x0)) as usize];
            c.lo = c.lo.min(clamp_y(pos.y));
            c.hi = c.hi.max(clamp_y(pos.y));
            c.count += 1;
        }
        let mut pages = PageMap::default();
        for lz in 0..d {
            for lx in 0..w {
                let c = columns[(lz * w + lx) as usize];
                if c.count == 0 {
                    continue;
                }
                let (key, i) = page_of(x0 + lx, z0 + lz);
                let page = pages.entry(key).or_insert_with(Page::new);
                page.cols[i] = c;
                page.used += 1;
            }
        }
        drop(columns);
        for page in pages.values_mut() {
            for ly in 0..PAGE as usize {
                page.sum_row(ly);
            }
        }
        let mut streamer = Self {
            pages,
            stale_pages: Vec::new(),
            follow: None,
            pending_drop: Vec::new(),
            bx0: x0,
            bz0: z0,
            w,
            d,
            max_bricks,
            focus: [focus[0], focus[2]],
            rings: 0,
            pending_add: VecDeque::new(),
            compact_at: COMPACT_MIN,
            leaving: VecDeque::new(),
            pending_remove: Vec::new(),
            velocity: [0.0; 2],
        };
        streamer.rings = streamer.choose_rings(streamer.focus);
        streamer
    }

    /// Open world: the grid becomes a square of `half` brick columns round
    /// the focus, re-centred as the focus moves (an O(1) step: the paged
    /// table holds every column wherever the player drives).
    pub fn follow_focus(&mut self, half: i32) {
        self.follow = Some(half.max(64));
        self.recentre(self.focus);
    }

    /// Bricks just inserted into the map outside the edit path: noted, and
    /// their columns queued if inside the window. The caller drops their
    /// dirty marks so they are not also sent as edits. Prefer
    /// [`add_columns`](Self::add_columns) for whole columns.
    pub fn add_bricks(&mut self, positions: &[BrickPos]) {
        let mut columns: Vec<(i32, i32)> = Vec::new();
        for &pos in positions {
            self.note_brick(pos);
            if self.wants(pos) {
                columns.push((pos.x, pos.z));
            }
        }
        columns.sort_unstable();
        columns.dedup();
        self.flush_sums();
        self.queue_adds(columns);
    }

    /// Puts `columns` at the front of the add queue, nearest the focus
    /// first, and compacts the queue when stale entries pile up.
    fn queue_adds(&mut self, mut columns: Vec<(i32, i32)>) {
        let focus = self.focus;
        columns.sort_by_cached_key(|&(bx, bz)| column_d2(bx, bz, focus));
        for &c in columns.iter().rev() {
            self.pending_add.push_front(c);
        }
        if self.pending_add.len() > self.compact_at {
            self.compact_adds();
        }
    }

    /// Drops queued columns that left the window and duplicates (a column
    /// can be queued by a window step and again by its chunk's insert).
    fn compact_adds(&mut self) {
        let (focus, rings) = (self.focus, self.rings);
        let mut seen = crate::hash::FastMap::<(i32, i32), ()>::default();
        self.pending_add.retain(|&(bx, bz)| {
            ring(column_d2(bx, bz, focus)) < rings && seen.insert((bx, bz), ()).is_none()
        });
        self.compact_at = (self.pending_add.len() * 2).max(COMPACT_MIN);
    }

    /// Whole brick columns just inserted into the map outside the edit path
    /// (open-world chunks), as `(bx, bz, lo, hi, count)`: each column's
    /// brick Y range grows to cover `lo..=hi` and its count grows by
    /// `count` (bricks new to the column), and the columns inside the window
    /// are queued for upload. One table update per column, not per brick.
    pub fn add_columns(&mut self, columns: impl IntoIterator<Item = (i32, i32, i32, i32, u32)>) {
        let mut queued: Vec<(i32, i32)> = Vec::new();
        for (bx, bz, lo, hi, count) in columns {
            if lo > hi {
                continue;
            }
            let (key, i) = page_of(bx, bz);
            let page = self.pages.entry(key).or_insert_with(Page::new);
            let col = &mut page.cols[i];
            if col.is_empty() {
                page.used += 1;
            }
            col.lo = col.lo.min(clamp_y(lo));
            col.hi = col.hi.max(clamp_y(hi));
            col.count = col.count.saturating_add(count);
            Self::mark_stale(&mut self.stale_pages, page, key, bz);
            if ring(column_d2(bx, bz, self.focus)) < self.rings {
                queued.push((bx, bz));
            }
        }
        queued.sort_unstable();
        queued.dedup();
        self.flush_sums();
        self.queue_adds(queued);
    }

    /// Bricks just removed from the map outside the edit path: they leave
    /// the GPU (removals carry no payload) even inside the window.
    pub fn drop_bricks(&mut self, positions: &[BrickPos]) {
        self.pending_drop.extend_from_slice(positions);
    }

    /// Forgets brick column `(bx, bz)` (its bricks were dropped from the map).
    pub fn forget_column(&mut self, bx: i32, bz: i32) {
        let (key, i) = page_of(bx, bz);
        let Some(page) = self.pages.get_mut(&key) else {
            return;
        };
        if page.cols[i].is_empty() {
            return;
        }
        page.cols[i] = Column::EMPTY;
        page.used -= 1;
        if page.used == 0 {
            self.pages.remove(&key);
        } else {
            Self::mark_stale(&mut self.stale_pages, page, key, bz);
        }
    }

    /// Brick Y range noted for column `(bx, bz)` (generated bricks and every
    /// edit seen by [`filter`](Self::filter)), wherever it lies.
    pub fn column_span(&self, bx: i32, bz: i32) -> Option<(i32, i32)> {
        let c = self.stored(bx, bz);
        (!c.is_empty()).then(|| (i32::from(c.lo), i32::from(c.hi)))
    }

    /// Pages in the column table (memory: ~50 KB each).
    pub fn table_pages(&self) -> usize {
        self.pages.len()
    }

    /// Follow mode: centres the grid rectangle on `focus` (cubes).
    fn recentre(&mut self, focus: [f32; 2]) {
        let Some(half) = self.follow else {
            return;
        };
        let cx = (focus[0] / BRICK_SIZE as f32).floor() as i32;
        let cz = (focus[1] / BRICK_SIZE as f32).floor() as i32;
        self.bx0 = cx - half;
        self.bz0 = cz - half;
        self.w = 2 * half + 1;
        self.d = 2 * half + 1;
    }

    /// Every brick in the window, nearest columns first (initial upload).
    pub fn window_positions(&self, map: &BrickMap) -> Vec<BrickPos> {
        let mut cols: Vec<(i64, i32, i32)> = Vec::new();
        self.for_each_column_near(self.focus, self.rings, |bx, bz, d2| {
            cols.push((d2, bx, bz));
        });
        cols.sort_unstable();
        let mut out = Vec::new();
        for (_, bx, bz) in cols {
            self.column_bricks(map, bx, bz, &mut out);
        }
        out
    }

    /// Bricks the window holds (sum of its column counts).
    pub fn window_bricks(&self) -> usize {
        let mut n = 0usize;
        self.for_each_column_near(self.focus, self.rings, |bx, bz, _| {
            n += self.column(bx, bz).map_or(0, |c| c.count as usize);
        });
        n
    }

    /// Window radius in cubes (column centres closer than this are in).
    pub fn radius_cubes(&self) -> f32 {
        (self.rings * RING) as f32
    }

    /// True when `pos` lies in the current window.
    pub fn wants(&self, pos: BrickPos) -> bool {
        ring(column_d2(pos.x, pos.z, self.focus)) < self.rings
    }

    /// Work still queued: `(columns to add, removals)`. Removals count bricks
    /// already listed plus columns not yet listed.
    pub fn pending(&self) -> (usize, usize) {
        (
            self.pending_add.len(),
            self.pending_remove.len() + self.leaving.len() + self.pending_drop.len(),
        )
    }

    /// Recomputes the window once `feet` is [`STREAM_STEP_CUBES`] from the
    /// last focus and queues the difference. Returns true when it did.
    pub fn update(&mut self, feet: [f32; 3]) -> bool {
        let (dx, dz) = (feet[0] - self.focus[0], feet[2] - self.focus[1]);
        if dx * dx + dz * dz < STREAM_STEP_CUBES * STREAM_STEP_CUBES {
            return false;
        }
        let focus = [feet[0], feet[2]];
        if let Some(half) = self.follow {
            let cx = (self.bx0 + self.w / 2) as f32 * BRICK_SIZE as f32;
            let cz = (self.bz0 + self.d / 2) as f32 * BRICK_SIZE as f32;
            let drift = (focus[0] - cx).abs().max((focus[1] - cz).abs()) / BRICK_SIZE as f32;
            if drift > half as f32 * 0.3 {
                // Columns that were in the old window keep their place in the
                // queues (absolute coordinates); only the rectangle moves.
                self.recentre(focus);
            }
        }
        self.flush_sums();
        let rings = self.choose_rings(focus);
        self.restream(focus, rings);
        true
    }

    /// Changes the brick cap and (in follow mode) the grid half size at
    /// runtime (view distance), queueing the window difference at once.
    /// Cheap when nothing changed. The cap is clamped like [`Self::new`]'s.
    pub fn set_limits(&mut self, max_bricks: usize, half: i32) {
        let half = half.max(64);
        let max_bricks = max_bricks.min(high_water_bricks(MAX_RESIDENT_BRICKS));
        let follow = self.follow.map(|_| half);
        if max_bricks == self.max_bricks && follow == self.follow {
            return;
        }
        let focus = self.focus;
        if let (Some(old), Some(new)) = (self.follow, follow) {
            // Diff on a grid holding both windows, then settle on the new
            // one (the new window fits it: radius ≤ 0.6 × half).
            self.follow = Some(old.max(new));
            self.recentre(focus);
            self.follow = Some(new);
        }
        self.max_bricks = max_bricks;
        self.flush_sums();
        let rings = self.choose_rings(focus);
        self.restream(focus, rings);
        self.recentre(focus);
    }

    /// Queues the difference between the current window and the one of
    /// `rings` round `focus` (adds nearest first, leaving columns as
    /// removals), and makes it current.
    fn restream(&mut self, focus: [f32; 2], rings: i64) {
        let old_focus = self.focus;
        let old_rings = self.rings;
        // Each disk covers one run of columns per row, so only the two ends
        // that differ need visiting, not the area of both disks.
        let mut adds: Vec<(i64, i32, i32)> = Vec::new();
        let mut leaving: Vec<(i32, i32)> = Vec::new();
        let mut band = Band::new(self);
        let (a, b) = (
            self.rows_near(old_focus, old_rings),
            self.rows_near(focus, rings),
        );
        for bz in a.start.min(b.start)..a.end.max(b.end) {
            let was = self.row_span(bz, old_focus, old_rings);
            let now = self.row_span(bz, focus, rings);
            for (lo, hi) in outside(was, now).into_iter().flatten() {
                band.for_each_filled(&self.pages, bz, lo, hi, |bx| leaving.push((bx, bz)));
            }
            for (lo, hi) in outside(now, was).into_iter().flatten() {
                band.for_each_filled(&self.pages, bz, lo, hi, |bx| {
                    adds.push((column_d2(bx, bz, focus), bx, bz));
                });
            }
        }
        self.leaving.extend(leaving);
        self.focus = focus;
        self.rings = rings;
        // Newest first; columns queued earlier and now outside are skipped
        // when drained (or compacted away).
        self.queue_adds(adds.into_iter().map(|(_, bx, bz)| (bx, bz)).collect());
    }

    /// Lists queued leaving columns as removals until `want` are ready.
    /// Every Y in the column's range is listed: removing a brick the GPU
    /// does not hold does nothing, and this avoids a map lookup per brick
    /// (and cannot miss one the map has dropped since it was uploaded).
    fn list_removals(&mut self, want: usize) {
        while self.pending_remove.len() < want {
            let Some((bx, bz)) = self.leaving.pop_front() else {
                break;
            };
            let c = self.stored(bx, bz);
            for by in i32::from(c.lo)..=i32::from(c.hi) {
                self.pending_remove.push(BrickPos::new(bx, by, bz));
            }
        }
    }

    /// Camera velocity (cubes/s, XZ) for eviction steering: the render
    /// thread prefers evicting bricks behind the movement so driving
    /// forward does not evict-then-immediately-refetch (T1.2). The session
    /// sets this each tick before draining batches; zero is the safe
    /// default (pure distance ranking).
    pub fn set_velocity(&mut self, velocity: [f32; 2]) {
        self.velocity = velocity;
    }

    /// Eviction steering stamped on outgoing batches: the window focus,
    /// velocity, and the squared window radius in cubes². The radius
    /// matches [`ring`] semantics exactly: `ring(d2) < rings` ⟺
    /// `d2 < (rings × RING)²`. The render thread pins in-window bricks so
    /// eviction never punches holes the streamer would not refill.
    fn evict_hint(&self) -> EvictHint {
        let r = (self.rings.max(0) as f64) * RING as f64;
        EvictHint {
            focus: self.focus,
            velocity: self.velocity,
            window_r2: r * r,
        }
    }

    /// Next batch to send: up to `budget_bricks × 2` pending removals and
    /// pending adds up to `budget_bricks`. Adds flow alongside removals —
    /// the resident set's eviction water marks (T1.2) enforce the hard cap,
    /// so a busy removal stream can no longer starve the adds (the old
    /// steady state converged on a stalled loader). `None` when nothing is
    /// pending.
    pub fn take_batch(&mut self, map: &BrickMap, budget_bricks: usize) -> Option<BrickUploadBatch> {
        let (mut updates, adds) = self.collect_batch(map, budget_bricks)?;
        let records = build_records(map, &adds);
        let mut upload_bytes = 0u64;
        for record in records {
            upload_bytes += record.payload_bytes();
            updates.push(BrickGpuUpdate {
                pos: record.pos,
                removed: false,
                record: Some(record),
            });
        }
        Some(BrickUploadBatch {
            updates,
            upload_bytes,
            hint: self.evict_hint(),
        })
    }

    /// [`Self::take_batch`] without building the GPU records: the added
    /// bricks are copied out for an [`crate::UploadBuilder`] to build off
    /// this thread (a copy costs a fraction of a record).
    pub fn take_batch_owned(&mut self, map: &BrickMap, budget_bricks: usize) -> Option<OwnedBatch> {
        let (updates, adds) = self.collect_batch(map, budget_bricks)?;
        let bricks = adds
            .into_iter()
            .filter_map(|pos| map.brick(pos).map(|b| (pos, b.clone())))
            .collect();
        Some(OwnedBatch {
            updates,
            bricks,
            hint: self.evict_hint(),
        })
    }

    /// The next batch's removals (as updates) and the bricks it adds.
    fn collect_batch(
        &mut self,
        map: &BrickMap,
        budget_bricks: usize,
    ) -> Option<(Vec<BrickGpuUpdate>, Vec<BrickPos>)> {
        if self.pending_remove.is_empty()
            && self.leaving.is_empty()
            && self.pending_add.is_empty()
            && self.pending_drop.is_empty()
        {
            return None;
        }
        let budget_bricks = budget_bricks.max(1);
        // Dropped bricks first. Open-world drops now trickle in every tick,
        // so once they all fit the batch goes on to the window's removals
        // and adds (a drop-only batch every tick starved the adds).
        let n = self
            .pending_drop
            .len()
            .min(budget_bricks * REMOVE_BUDGET_FACTOR * 4);
        let start = self.pending_drop.len() - n;
        let dropped: Vec<BrickGpuUpdate> = self
            .pending_drop
            .drain(start..)
            .map(|pos| BrickGpuUpdate {
                pos,
                removed: true,
                record: None,
            })
            .collect();
        self.list_removals(budget_bricks * REMOVE_BUDGET_FACTOR);
        let n_remove = self
            .pending_remove
            .len()
            .min(budget_bricks * REMOVE_BUDGET_FACTOR);
        let start = self.pending_remove.len() - n_remove;
        let focus = self.focus;
        let rings = self.rings;
        let mut updates = dropped;
        updates.extend(
            self.pending_remove
                .drain(start..)
                // Back inside the window (the focus came back): keep it.
                .filter(|pos| ring(column_d2(pos.x, pos.z, focus)) >= rings)
                .map(|pos| BrickGpuUpdate {
                    pos,
                    removed: true,
                    record: None,
                }),
        );
        // Adds flow alongside removals (T1.3): the old gate (adds only once
        // removals had fully drained) stalled the loader in the full-atlas
        // steady state — removals trickle every tick while the window moves,
        // so adds never went out. The eviction water marks enforce the cap.
        let mut adds: Vec<BrickPos> = Vec::new();
        while adds.len() < budget_bricks {
            let Some((bx, bz)) = self.pending_add.pop_front() else {
                break;
            };
            if ring(column_d2(bx, bz, focus)) >= rings {
                continue;
            }
            self.column_bricks(map, bx, bz, &mut adds);
        }
        Some((updates, adds))
    }

    /// Drops edits outside the window (those bricks are not on the GPU and
    /// will be uploaded fresh if the window reaches them) and notes new
    /// bricks so later windows include them.
    pub fn filter(&mut self, batch: BrickUploadBatch) -> BrickUploadBatch {
        let mut upload_bytes = 0u64;
        // The batch's eviction steering (stamped by `take_batch`) rides
        // through: edits do not change the window.
        let hint = batch.hint;
        let mut updates = Vec::with_capacity(batch.updates.len());
        for update in batch.updates {
            if !update.removed {
                self.note_brick(update.pos);
            }
            if !self.wants(update.pos) {
                continue;
            }
            if let Some(record) = &update.record {
                upload_bytes += record.payload_bytes();
            }
            updates.push(update);
        }
        BrickUploadBatch {
            updates,
            upload_bytes,
            hint,
        }
    }

    fn note_brick(&mut self, pos: BrickPos) {
        let y = clamp_y(pos.y);
        let (key, i) = page_of(pos.x, pos.z);
        let page = self.pages.entry(key).or_insert_with(Page::new);
        let c = &mut page.cols[i];
        if y < c.lo || y > c.hi {
            if c.is_empty() {
                page.used += 1;
            }
            c.lo = c.lo.min(y);
            c.hi = c.hi.max(y);
            c.count += 1;
            Self::mark_stale(&mut self.stale_pages, page, key, pos.z);
        }
    }

    fn mark_stale(stale_pages: &mut Vec<(i32, i32)>, page: &mut Page, key: (i32, i32), bz: i32) {
        if page.stale == 0 {
            stale_pages.push(key);
        }
        page.stale |= 1u64 << (bz & (PAGE - 1));
    }

    /// Recomputes the running counts of stale page rows.
    fn flush_sums(&mut self) {
        for key in std::mem::take(&mut self.stale_pages) {
            let Some(page) = self.pages.get_mut(&key) else {
                continue;
            };
            let mut stale = std::mem::take(&mut page.stale);
            while stale != 0 {
                let ly = stale.trailing_zeros() as usize;
                stale &= stale - 1;
                page.sum_row(ly);
            }
        }
    }

    /// Inclusive `bx` range of row `bz` whose columns are within `rings` of
    /// `focus`, clamped to the grid. `None` when the row is outside.
    fn row_span(&self, bz: i32, focus: [f32; 2], rings: i64) -> Option<(i32, i32)> {
        let limit = (rings * RING) * (rings * RING);
        // The column of this row nearest the focus.
        let nearest = ((focus[0] - BRICK_SIZE as f32 * 0.5) / BRICK_SIZE as f32).round() as i32;
        if rings <= 0 || column_d2(nearest, bz, focus) >= limit {
            return None;
        }
        // Estimate each end from the circle, then settle it with the exact
        // test so the span matches `wants` brick for brick.
        let dz = f64::from((bz * BRICK_SIZE) as f32 + BRICK_SIZE as f32 * 0.5 - focus[1]);
        let half = (limit as f64 - dz * dz).max(0.0).sqrt();
        let to_column = |x: f64| ((x / f64::from(BRICK_SIZE)) - 0.5).round() as i32;
        let mut lo = to_column(f64::from(focus[0]) - half).min(nearest);
        let mut hi = to_column(f64::from(focus[0]) + half).max(nearest);
        while column_d2(lo, bz, focus) >= limit {
            lo += 1;
        }
        while column_d2(lo - 1, bz, focus) < limit {
            lo -= 1;
        }
        while column_d2(hi, bz, focus) >= limit {
            hi -= 1;
        }
        while column_d2(hi + 1, bz, focus) < limit {
            hi += 1;
        }
        let lo = lo.max(self.bx0);
        let hi = hi.min(self.bx0 + self.w - 1);
        (lo <= hi).then_some((lo, hi))
    }

    /// Bricks in columns within `rings` of `focus`.
    fn bricks_within(&self, focus: [f32; 2], rings: i64) -> u64 {
        let mut band = Band::new(self);
        let mut total = 0u64;
        for bz in self.rows_near(focus, rings) {
            let Some((lo, hi)) = self.row_span(bz, focus, rings) else {
                continue;
            };
            let pz = bz >> PAGE_SHIFT;
            let base = (bz & (PAGE - 1)) as usize * ROW_SUMS;
            for px in (lo >> PAGE_SHIFT)..=(hi >> PAGE_SHIFT) {
                let Some(page) = band.get(&self.pages, px, pz) else {
                    continue;
                };
                let x0 = px << PAGE_SHIFT;
                let a = (lo.max(x0) - x0) as usize;
                let b = (hi.min(x0 + PAGE - 1) - x0) as usize;
                total += u64::from(page.sums[base + b + 1] - page.sums[base + a]);
            }
        }
        total
    }

    /// Grid rows that can hold columns within `rings` of `focus` (the rest
    /// have no span).
    fn rows_near(&self, focus: [f32; 2], rings: i64) -> std::ops::Range<i32> {
        let reach = (rings.max(0) * RING) as f32;
        let lo = ((focus[1] - reach) / BRICK_SIZE as f32).floor() as i32 - 1;
        let hi = ((focus[1] + reach) / BRICK_SIZE as f32).ceil() as i32 + 1;
        lo.max(self.bz0)..(hi + 1).min(self.bz0 + self.d).max(lo.max(self.bz0))
    }

    fn in_grid(&self, bx: i32, bz: i32) -> bool {
        (0..self.w).contains(&(bx - self.bx0)) && (0..self.d).contains(&(bz - self.bz0))
    }

    /// Column `(bx, bz)` if it lies in the grid rectangle.
    fn column(&self, bx: i32, bz: i32) -> Option<Column> {
        self.in_grid(bx, bz).then(|| self.stored(bx, bz))
    }

    /// Column `(bx, bz)` wherever it lies.
    fn stored(&self, bx: i32, bz: i32) -> Column {
        let (key, i) = page_of(bx, bz);
        self.pages.get(&key).map_or(Column::EMPTY, |p| p.cols[i])
    }

    fn column_bricks(&self, map: &BrickMap, bx: i32, bz: i32, out: &mut Vec<BrickPos>) {
        let c = self.stored(bx, bz);
        for by in i32::from(c.lo)..=i32::from(c.hi) {
            let pos = BrickPos::new(bx, by, bz);
            if map.brick(pos).is_some() {
                out.push(pos);
            }
        }
    }

    /// Calls `f(bx, bz, d2)` for grid columns with ring index below `rings`.
    fn for_each_column_near(&self, focus: [f32; 2], rings: i64, mut f: impl FnMut(i32, i32, i64)) {
        let reach = (rings * RING) as f32;
        let bx_lo = (((focus[0] - reach) / BRICK_SIZE as f32).floor() as i32 - 1).max(self.bx0);
        let bx_hi =
            (((focus[0] + reach) / BRICK_SIZE as f32).ceil() as i32 + 1).min(self.bx0 + self.w - 1);
        let bz_lo = (((focus[1] - reach) / BRICK_SIZE as f32).floor() as i32 - 1).max(self.bz0);
        let bz_hi =
            (((focus[1] + reach) / BRICK_SIZE as f32).ceil() as i32 + 1).min(self.bz0 + self.d - 1);
        for bz in bz_lo..=bz_hi {
            for bx in bx_lo..=bx_hi {
                let d2 = column_d2(bx, bz, focus);
                if ring(d2) < rings {
                    f(bx, bz, d2);
                }
            }
        }
    }

    /// Largest ring count whose columns hold at most `max_bricks`.
    fn choose_rings(&self, focus: [f32; 2]) -> i64 {
        // A ring count that reaches past every column of the grid.
        let far = |lo: i32, len: i32, at: f32| {
            let a = ((lo * BRICK_SIZE) as f32 - at).abs();
            let b = (((lo + len) * BRICK_SIZE) as f32 - at).abs();
            f64::from(a.max(b))
        };
        let dx = far(self.bx0, self.w, focus[0]);
        let dz = far(self.bz0, self.d, focus[1]);
        let mut all = ((dx * dx + dz * dz).sqrt() as i64) / RING + 2;
        if let Some(half) = self.follow {
            // The window must stay inside the grid after a re-centre (which
            // happens once the focus drifts 30% of `half` from its centre).
            all = all.min(i64::from(half) * 6 / 10);
        }
        let max = self.max_bricks as u64;
        let fits = |rings: i64| self.bricks_within(focus, rings) <= max;
        // Gallop from the current radius (it changes little between
        // updates), then bisect: a few counts instead of ~12. Counts grow
        // with the radius, so this finds the same largest fitting radius.
        let start = self.rings.clamp(0, all);
        let (mut lo, mut hi);
        if fits(start) {
            lo = start;
            let mut step = 1;
            loop {
                if lo == all {
                    return all;
                }
                let r = (lo + step).min(all);
                if fits(r) {
                    lo = r;
                    step *= 2;
                } else {
                    hi = r;
                    break;
                }
            }
        } else {
            hi = start;
            let mut step = 1;
            loop {
                // Zero rings hold nothing, so this ends.
                let r = (hi - step).max(0);
                if fits(r) {
                    lo = r;
                    break;
                }
                hi = r;
                step *= 2;
            }
        }
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if self.bricks_within(focus, mid) <= max {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    }
}

/// The parts (at most two inclusive ranges) of range `a` that are not in `b`.
fn outside(a: Option<(i32, i32)>, b: Option<(i32, i32)>) -> [Option<(i32, i32)>; 2] {
    let Some((lo, hi)) = a else {
        return [None, None];
    };
    let part = |lo: i32, hi: i32| (lo <= hi).then_some((lo, hi));
    match b {
        Some((from, to)) => [part(lo, hi.min(from - 1)), part(lo.max(to + 1), hi)],
        None => [part(lo, hi), None],
    }
}

type RecordJob = Box<dyn FnOnce() + Send>;

/// Persistent record builders (spawning scoped threads every tick at 60 Hz
/// cost more than some of the batches they built).
struct RecordPool {
    jobs: Mutex<Sender<RecordJob>>,
    threads: usize,
}

fn record_pool() -> &'static RecordPool {
    static POOL: OnceLock<RecordPool> = OnceLock::new();
    POOL.get_or_init(|| {
        // The calling thread builds one share itself.
        let want = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .clamp(1, 4)
            - 1;
        let (tx, rx) = channel::<RecordJob>();
        let rx = Arc::new(Mutex::new(rx));
        let mut threads = 0;
        for i in 0..want {
            let rx = Arc::clone(&rx);
            let spawned = std::thread::Builder::new()
                .name(format!("vx-records-{i}"))
                .spawn(move || {
                    loop {
                        let job = match rx.lock() {
                            Ok(rx) => rx.recv(),
                            Err(_) => break,
                        };
                        let Ok(job) = job else {
                            break;
                        };
                        job();
                    }
                });
            if spawned.is_ok() {
                threads += 1;
            }
        }
        RecordPool {
            jobs: Mutex::new(tx),
            threads,
        }
    })
}

/// Records for owned bricks, split across the record pool and the calling
/// thread (order kept).
pub(crate) fn build_owned_parallel(bricks: Vec<(BrickPos, Brick)>) -> Vec<GpuBrickRecord> {
    let pool = record_pool();
    if bricks.len() < PARALLEL_MIN_BRICKS || pool.threads == 0 {
        return build_owned(&bricks);
    }
    let chunk = bricks.len().div_ceil(pool.threads + 1);
    let mut parts = Vec::new();
    let mut rest = bricks;
    while rest.len() > chunk {
        let tail = rest.split_off(chunk);
        parts.push(rest);
        rest = tail;
    }
    parts.push(rest);
    let mut parts = parts.into_iter();
    let first = parts.next().unwrap_or_default();
    let (tx, rx) = channel::<(usize, Vec<GpuBrickRecord>)>();
    let mut results: Vec<Vec<GpuBrickRecord>> = vec![Vec::new()];
    for (i, owned) in parts.enumerate() {
        results.push(Vec::new());
        let tx = tx.clone();
        let job: RecordJob = Box::new(move || {
            let _ = tx.send((i + 1, build_owned(&owned)));
        });
        let sent = pool.jobs.lock().map(|jobs| jobs.send(job).is_ok());
        assert!(sent.unwrap_or(false), "record pool gone");
    }
    drop(tx);
    let others = results.len() - 1;
    results[0] = build_owned(&first);
    for (i, part) in rx.iter().take(others) {
        results[i] = part;
    }
    results.into_iter().flatten().collect()
}

fn build_owned(bricks: &[(BrickPos, Brick)]) -> Vec<GpuBrickRecord> {
    bricks
        .iter()
        .map(|(pos, b)| GpuBrickRecord::from_brick(*pos, b))
        .collect()
}

/// GPU records for `positions` (missing bricks skipped), in order. Large
/// batches are split across a small persistent pool (the bricks are copied
/// out first; a copy is far cheaper than building a record) and the calling
/// thread: building a record copies and summarises 512 cells, which made
/// each streaming tick cost several milliseconds on one thread while
/// driving.
fn build_records(map: &BrickMap, positions: &[BrickPos]) -> Vec<GpuBrickRecord> {
    let pool = record_pool();
    if positions.len() < PARALLEL_MIN_BRICKS || pool.threads == 0 {
        return positions
            .iter()
            .filter_map(|&pos| map.brick(pos).map(|b| GpuBrickRecord::from_brick(pos, b)))
            .collect();
    }
    let parts = pool.threads + 1;
    let chunk = positions.len().div_ceil(parts);
    let (tx, rx) = channel::<(usize, Vec<GpuBrickRecord>)>();
    let mut sent = 0;
    for (i, part) in positions.chunks(chunk).enumerate().skip(1) {
        let owned: Vec<(BrickPos, Brick)> = part
            .iter()
            .filter_map(|&pos| map.brick(pos).map(|b| (pos, b.clone())))
            .collect();
        let tx = tx.clone();
        let job: RecordJob = Box::new(move || {
            let _ = tx.send((i, build_owned(&owned)));
        });
        let ok = pool
            .jobs
            .lock()
            .map(|jobs| jobs.send(job).is_ok())
            .unwrap_or(false);
        if !ok {
            // Pool gone: build every part here.
            return positions
                .iter()
                .filter_map(|&pos| map.brick(pos).map(|b| GpuBrickRecord::from_brick(pos, b)))
                .collect();
        }
        sent += 1;
    }
    drop(tx);
    let mut results: Vec<Vec<GpuBrickRecord>> = vec![Vec::new(); sent + 1];
    results[0] = positions[..chunk.min(positions.len())]
        .iter()
        .filter_map(|&pos| map.brick(pos).map(|b| GpuBrickRecord::from_brick(pos, b)))
        .collect();
    for (i, part) in rx.iter().take(sent) {
        results[i] = part;
    }
    results.into_iter().flatten().collect()
}

fn clamp_y(by: i32) -> i16 {
    by.clamp(i16::MIN as i32 + 1, i16::MAX as i32 - 1) as i16
}

/// Squared XZ distance (cubes) from a brick column's centre to `focus`.
/// `pub(crate)`: the resident set reuses it for eviction ranking (T1.2).
pub(crate) fn column_d2(bx: i32, bz: i32, focus: [f32; 2]) -> i64 {
    let half = BRICK_SIZE as f32 * 0.5;
    let dx = (bx * BRICK_SIZE) as f32 + half - focus[0];
    let dz = (bz * BRICK_SIZE) as f32 + half - focus[1];
    (dx as f64 * dx as f64 + dz as f64 * dz as f64) as i64
}

fn ring(d2: i64) -> i64 {
    ((d2 as f64).sqrt() as i64) / RING
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use voxel_bricks::{VoxelBox, VoxelPos};

    /// Flat ground 2 bricks deep over `half` cubes each way, plus a tower.
    fn ground(half: i32) -> BrickMap {
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::new(
                VoxelPos::new(-half, 0, -half),
                VoxelPos::new(half, 16, half),
            ),
            1,
        )
        .unwrap();
        map.fill(
            VoxelBox::new(VoxelPos::new(40, 16, 40), VoxelPos::new(48, 64, 48)),
            1,
        )
        .unwrap();
        let _ = map.drain_dirty();
        map
    }

    /// Driving faster than uploads drain: the land ahead (newest window
    /// step) must come first, and stale queue entries must not pile up.
    #[test]
    fn backlogged_adds_load_the_land_ahead_first() {
        let map = ground(6000);
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 30_000);
        let mut feet = [0.0f32, 20.0, 0.0];
        for _ in 0..12 {
            feet[0] += STREAM_STEP_CUBES + 1.0;
            assert!(s.update(feet));
        }
        let window_cols = s.window_positions(&map).len();
        assert!(s.pending().0 <= window_cols.max(COMPACT_MIN) * 2 + window_cols);
        let mut first = None;
        let mut last = 0.0;
        while let Some(batch) = s.take_batch(&map, 2_000) {
            let adds: Vec<f64> = batch
                .updates
                .iter()
                .filter(|u| !u.removed)
                .map(|u| f64::from(u.pos.x * 8 + 4) - f64::from(feet[0]))
                .collect();
            if adds.is_empty() {
                continue;
            }
            let mean_ahead = adds.iter().sum::<f64>() / adds.len() as f64;
            first.get_or_insert(mean_ahead);
            last = mean_ahead;
        }
        // First adds sit on the far (leading) side of the old window.
        let first = first.expect("adds");
        assert!(
            first > last,
            "first batch {first:.0} ahead vs last {last:.0}"
        );
        assert!(
            first > 0.0,
            "first batch should be ahead of the player: {first:.0}"
        );
    }

    fn apply(resident: &mut HashSet<BrickPos>, batch: &BrickUploadBatch) {
        for u in &batch.updates {
            if u.removed {
                resident.remove(&u.pos);
            } else {
                resident.insert(u.pos);
            }
        }
    }

    #[test]
    fn window_respects_the_cap_and_is_nearest_first() {
        let map = ground(400);
        let s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 3_000);
        let win = s.window_positions(&map);
        assert!(win.len() <= 3_000, "window {}", win.len());
        assert!(win.len() > 2_000, "window too small: {}", win.len());
        assert_eq!(win.len(), s.window_bricks());
        let d = |p: &BrickPos| (p.x * 8 + 4).pow(2) + (p.z * 8 + 4).pow(2);
        assert!(d(&win[0]) <= d(win.last().unwrap()));
        assert!(win.iter().all(|&p| s.wants(p)));
    }

    /// Sizing pin (loading deadlock fix, Phase 1 scope, found during Phase
    /// 3 probing): the window must stay at or below the eviction high water
    /// for every budget the game can request — Near, Normal/Auto, the
    /// FINE_BUDGET_CAP far presets (Extreme @ scale 2.0 uses the same
    /// budget; scale widens land radii, not the brick budget), the full
    /// atlas (the ultra-dense-world path) and a pathological value — at
    /// both assignment sites. Mirrors `macro_grid_side_covers_every_preset`.
    #[test]
    fn window_budget_is_capped_at_eviction_high_water() {
        let map = ground(6000); // ~4.5 M bricks: above the high water, so the cap binds
        let hi = high_water_bricks(MAX_RESIDENT_BRICKS);
        // new() clamps: an uncapped whole-map window would exceed the mark.
        let s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], usize::MAX);
        assert!(s.window_bricks() <= hi, "new(): {}", s.window_bricks());
        // The live view-distance path (set_limits) clamps too.
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 1_000);
        for &budget in &[
            1_500_000usize,
            2_600_000,
            4_128_768,
            MAX_RESIDENT_BRICKS as usize,
            usize::MAX,
        ] {
            s.set_limits(budget, 256);
            assert!(s.window_bricks() <= hi, "budget {budget}");
        }
    }

    #[test]
    fn row_spans_match_the_per_column_test() {
        let map = ground(400);
        let s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 3_000);
        for focus in [[0.0, 0.0], [3.9, -4.1], [397.0, 250.5], [-900.0, 12.0]] {
            for rings in [0, 1, 2, 7, 33, 80] {
                let mut want = HashSet::new();
                s.for_each_column_near(focus, rings, |bx, bz, _| {
                    want.insert((bx, bz));
                });
                let mut got = HashSet::new();
                for bz in s.bz0..s.bz0 + s.d {
                    if let Some((lo, hi)) = s.row_span(bz, focus, rings) {
                        got.extend((lo..=hi).map(|bx| (bx, bz)));
                    }
                }
                assert_eq!(got, want, "focus {focus:?} rings {rings}");
            }
        }
    }

    #[test]
    fn walking_keeps_the_window_in_sync_with_the_map() {
        let map = ground(800);
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 4_000);
        let mut resident: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
        let mut peak = resident.len();
        for step in 1..=12 {
            let feet = [step as f32 * 90.0, 20.0, step as f32 * 30.0];
            s.update(feet);
            while let Some(batch) = s.take_batch(&map, 500) {
                apply(&mut resident, &batch);
                peak = peak.max(resident.len());
            }
        }
        let want: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
        assert_eq!(resident, want);
        assert!(peak <= 4_000, "resident set peaked at {peak}");
    }

    #[test]
    fn small_moves_do_nothing_and_budget_spreads_adds() {
        let map = ground(800);
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 4_000);
        assert!(!s.update([100.0, 20.0, 0.0]));
        assert!(s.take_batch(&map, 100).is_none());
        assert!(s.update([600.0, 20.0, 0.0]));
        let first = s.take_batch(&map, 100).unwrap();
        let removals = first.updates.iter().filter(|u| u.removed).count();
        assert!(removals > 0);
        assert!(
            removals <= 100 * REMOVE_BUDGET_FACTOR,
            "removals {removals}"
        );
        // Removals drain first; then adds come under the budget.
        let mut batch = first;
        while s.pending().1 > 0 || batch.updates.iter().all(|u| u.removed) {
            batch = s.take_batch(&map, 100).unwrap();
        }
        let adds = batch.updates.iter().filter(|u| !u.removed).count();
        // Whole columns go together, so a batch may overshoot by one column.
        assert!((100..100 + 16).contains(&adds), "adds {adds}");
        assert!(s.pending().0 > 0, "more adds should wait for later ticks");
    }

    #[test]
    fn edits_outside_the_window_are_dropped_and_new_bricks_noted() {
        let mut map = ground(800);
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 2_000);
        let far = VoxelPos::new(700, 40, 700);
        let near = VoxelPos::new(8, 40, 8);
        map.set(far, 1);
        map.set(near, 1);
        let batch = s.filter(crate::batch::drain_upload_batch(&mut map));
        let kept: Vec<_> = batch.updates.iter().map(|u| u.pos).collect();
        assert_eq!(kept, vec![near.brick()]);
        // The new far brick is streamed in once the window reaches it.
        s.update([700.0, 20.0, 700.0]);
        let mut added = HashSet::new();
        while let Some(b) = s.take_batch(&map, 10_000) {
            added.extend(b.updates.iter().filter(|u| !u.removed).map(|u| u.pos));
        }
        assert!(added.contains(&far.brick()));
    }

    /// Bricks within `rings` summed column by column (the dense reference).
    fn brute_within(s: &BrickStreamer, focus: [f32; 2], rings: i64) -> u64 {
        let mut n = 0u64;
        s.for_each_column_near(focus, rings, |bx, bz, _| {
            n += u64::from(s.column(bx, bz).map_or(0, |c| c.count));
        });
        n
    }

    /// Writes a tower of `h` bricks at brick column `(bx, bz)` into the map
    /// and reports it to the streamer as a bulk column.
    fn add_tower(map: &mut BrickMap, s: &mut BrickStreamer, bx: i32, bz: i32, h: i32) {
        let (x, z) = (bx * 8, bz * 8);
        map.fill(
            VoxelBox::new(
                VoxelPos::new(x, 16, z),
                VoxelPos::new(x + 8, 16 + 8 * h, z + 8),
            ),
            2,
        )
        .unwrap();
        let _ = map.drain_dirty();
        s.add_columns([(bx, bz, 2, 1 + h, h as u32)]);
    }

    /// View distance changes at runtime: the resident set follows the new
    /// cap and grid exactly, growing and shrinking, with nothing left over.
    #[test]
    fn set_limits_restreams_to_the_new_window() {
        let map = ground(3000);
        let mut s = BrickStreamer::new(&map, [500.0, 20.0, -300.0], 4_000);
        s.follow_focus(120);
        let mut resident: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
        let check = |s: &mut BrickStreamer, resident: &mut HashSet<BrickPos>, cap: usize| {
            while let Some(batch) = s.take_batch(&map, 500) {
                apply(resident, &batch);
            }
            let want: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
            assert_eq!(*resident, want);
            assert!(want.len() <= cap && s.window_bricks() == want.len());
            assert!(s.radius_cubes() <= s.follow.unwrap() as f32 * 0.6 * 8.0 + 8.0);
        };
        let r0 = s.radius_cubes();
        // Larger budget and grid: farther window.
        s.set_limits(40_000, 400);
        check(&mut s, &mut resident, 40_000);
        let r1 = s.radius_cubes();
        assert!(r1 > r0 * 2.0, "{r0} → {r1}");
        // Same values: nothing queued.
        s.set_limits(40_000, 400);
        assert_eq!(s.pending(), (0, 0));
        // Much smaller: the grid shrinks under the old window.
        s.set_limits(2_000, 80);
        check(&mut s, &mut resident, 2_000);
        assert!(s.radius_cubes() < r0);
        // And it still drives normally afterwards.
        s.update([900.0, 20.0, -300.0]);
        check(&mut s, &mut resident, 2_000);
    }

    #[test]
    fn paged_grid_matches_the_dense_reference_on_a_long_drive() {
        let mut map = ground(1600);
        let mut s = BrickStreamer::new(&map, [1000.0, 20.0, 0.0], 6_000);
        // The game's ratios: re-centre drift + step + window < half.
        s.follow_focus(200);
        let mut resident: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
        let mut peak = resident.len();
        let mut updates = 0;
        // Two laps of a 1000-cube circle (the grid re-centres several times).
        for step in 0..=80 {
            let a = step as f32 * std::f32::consts::TAU / 40.0;
            let feet = [1000.0 * a.cos(), 20.0, 1000.0 * a.sin()];
            if step % 3 == 0 {
                // New land near the focus (bulk) and forgotten land.
                let bx = (feet[0] / 8.0) as i32 + 10 - step % 6;
                let bz = (feet[2] / 8.0) as i32 - 3 + step % 6;
                add_tower(&mut map, &mut s, bx, bz, 3 + step % 4);
                let (ox, oz) = (bx - 15, bz + 7);
                let mut dropped = Vec::new();
                for by in 0..2 {
                    let pos = BrickPos::new(ox, by, oz);
                    if map.brick(pos).is_some() {
                        map.insert_brick_cells(pos, &[0; voxel_bricks::BRICK_VOXELS]);
                        dropped.push(pos);
                    }
                }
                let _ = map.drain_dirty();
                s.forget_column(ox, oz);
                s.drop_bricks(&dropped);
            }
            if s.update(feet) {
                updates += 1;
            }
            // Counts are settled before use (`update`, `add_columns`).
            s.flush_sums();
            for rings in [0, 1, 5, 17, s.rings, s.rings + 1, 80] {
                assert_eq!(
                    s.bricks_within(s.focus, rings),
                    brute_within(&s, s.focus, rings),
                    "step {step} rings {rings}"
                );
            }
            // The chosen radius is the largest that fits.
            assert!(brute_within(&s, s.focus, s.rings) <= 6_000);
            assert!(brute_within(&s, s.focus, s.rings + 1) > 6_000);
            while let Some(batch) = s.take_batch(&map, 700) {
                apply(&mut resident, &batch);
                peak = peak.max(resident.len());
            }
        }
        assert!(updates > 20, "updates {updates}");
        let want: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
        let extra = resident.difference(&want).count();
        let missing = want.difference(&resident).count();
        assert_eq!((extra, missing), (0, 0), "resident {}", resident.len());
        assert!(peak <= 6_000 + 16, "resident set peaked at {peak}");
        let mut got = HashSet::new();
        let mut near = HashSet::new();
        s.for_each_column_near(s.focus, s.rings, |bx, bz, _| {
            near.insert((bx, bz));
        });
        for bz in s.bz0..s.bz0 + s.d {
            if let Some((lo, hi)) = s.row_span(bz, s.focus, s.rings) {
                got.extend((lo..=hi).map(|bx| (bx, bz)));
            }
        }
        assert!(got == near, "row spans differ from the per-column test");
    }

    #[test]
    fn forgotten_pages_are_freed() {
        let map = ground(600);
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 100_000);
        s.follow_focus(64);
        let pages = s.table_pages();
        assert!(pages > 1);
        assert_eq!(s.column_span(0, 0), Some((0, 1)));
        for bz in -80..80 {
            for bx in -80..80 {
                s.forget_column(bx, bz);
            }
        }
        assert_eq!(s.table_pages(), 0);
        assert_eq!(s.column_span(0, 0), None);
        s.add_columns([(5, 5, 0, 3, 4)]);
        assert_eq!(s.table_pages(), 1);
        assert_eq!(s.column_span(5, 5), Some((0, 3)));
    }
}
