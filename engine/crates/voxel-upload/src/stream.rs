//! Streams a window of bricks around the player for maps larger than the
//! GPU atlas.
//!
//! The window is every brick in the brick columns whose centre lies within a
//! radius of the focus, with the radius chosen so the window holds at most
//! `max_bricks`. A dense per-column table (brick Y range and count) makes the
//! choice cheap: picking the radius and diffing two windows touch brick
//! columns, not every brick of the map, so a restream costs a few
//! milliseconds on the simulation thread. Removals and adds are both drained
//! under a per-tick budget (removals first, a few times the add budget, so the
//! resident set never overshoots the cap) and adds go nearest-first, so the
//! render thread never receives a whole restream in one frame: driving fast
//! used to send ~100 k removals in one batch every window step. Brick records
//! for a batch are built on several threads.

use std::collections::{HashMap, VecDeque};

use voxel_bricks::{BRICK_SIZE, BrickMap, BrickPos};

use crate::batch::{BrickGpuUpdate, BrickUploadBatch, GpuBrickRecord};

/// Cubes the focus must move before the window is recomputed (~10 m).
pub const STREAM_STEP_CUBES: f32 = 400.0;

/// Removals per batch, as a multiple of the add budget (they carry no
/// payload, but each still costs the render thread a page-table delete and a
/// column refresh).
const REMOVE_BUDGET_FACTOR: usize = 2;

/// Below this many bricks a batch is built on the calling thread.
const PARALLEL_MIN_BRICKS: usize = 512;

/// Ring width (cubes) used when choosing the window radius.
const RING: i64 = BRICK_SIZE as i64;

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
}

/// Window of resident bricks around a moving focus. See the module docs.
#[derive(Debug, Clone)]
pub struct BrickStreamer {
    /// Brick-column grid origin and size.
    bx0: i32,
    bz0: i32,
    w: i32,
    d: i32,
    columns: Vec<Column>,
    /// Running brick counts along each row (`w + 1` per row), so the bricks
    /// inside a radius are a few subtractions per row instead of a walk over
    /// every column of the map.
    row_sums: Vec<u32>,
    /// Rows whose running counts are out of date (new bricks from edits).
    stale_rows: Vec<i32>,
    max_bricks: usize,
    /// Focus (cubes, XZ) the current window was chosen for.
    focus: [f32; 2],
    /// Columns whose ring index is below this are in the window.
    rings: i64,
    pending_add: VecDeque<(i32, i32)>,
    /// Columns that left the window and are not yet listed as removals.
    leaving: VecDeque<(i32, i32)>,
    pending_remove: Vec<BrickPos>,
    /// Every brick column with bricks, sparse (open world: the dense grid
    /// covers only a window round the focus and is re-laid from this).
    all: HashMap<(i32, i32), Column>,
    /// Dense grid half size in brick columns when it follows the focus
    /// (`None`: the grid covers the bricks it was built with, as before).
    follow: Option<i32>,
    /// Bricks dropped from the map (open-world chunks) that must leave the
    /// GPU even inside the window.
    pending_drop: Vec<BrickPos>,
}

impl BrickStreamer {
    /// Indexes `map` and picks the window around `focus` (cubes).
    pub fn new(map: &BrickMap, focus: [f32; 3], max_bricks: usize) -> Self {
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
        let mut columns = vec![Column::EMPTY; (w as usize) * (d as usize)];
        for (pos, _) in map.iter_bricks() {
            let c = &mut columns[((pos.z - z0) * w + (pos.x - x0)) as usize];
            c.lo = c.lo.min(clamp_y(pos.y));
            c.hi = c.hi.max(clamp_y(pos.y));
            c.count += 1;
        }
        let mut all = HashMap::with_capacity((w as usize) * (d as usize) / 2);
        for lz in 0..d {
            for lx in 0..w {
                let c = columns[(lz * w + lx) as usize];
                if c.count > 0 {
                    all.insert((x0 + lx, z0 + lz), c);
                }
            }
        }
        let mut streamer = Self {
            all,
            follow: None,
            pending_drop: Vec::new(),
            bx0: x0,
            bz0: z0,
            w,
            d,
            columns,
            row_sums: vec![0; (w as usize + 1) * d as usize],
            stale_rows: Vec::new(),
            max_bricks,
            focus: [focus[0], focus[2]],
            rings: 0,
            pending_add: VecDeque::new(),
            leaving: VecDeque::new(),
            pending_remove: Vec::new(),
        };
        for lz in 0..d {
            streamer.sum_row(lz);
        }
        streamer.rings = streamer.choose_rings(streamer.focus);
        streamer
    }

    /// Open world: keep the dense column grid as a square of `half`
    /// brick columns round the focus, re-laid from the sparse column table
    /// as the focus moves (so the grid stays small however far the player
    /// drives). Re-lays now.
    pub fn follow_focus(&mut self, half: i32) {
        self.follow = Some(half.max(64));
        self.relayout(self.focus);
    }

    /// Bricks just inserted into the map outside the edit path (open-world
    /// chunks): noted, and their columns queued if inside the window. The
    /// caller drops their dirty marks so they are not also sent as edits.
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
        for lz in std::mem::take(&mut self.stale_rows) {
            self.sum_row(lz);
        }
        self.pending_add.extend(columns);
    }

    /// Bricks just removed from the map outside the edit path: they leave
    /// the GPU (removals carry no payload) even inside the window.
    pub fn drop_bricks(&mut self, positions: &[BrickPos]) {
        self.pending_drop.extend_from_slice(positions);
    }

    /// Forgets brick column `(bx, bz)` (its bricks were dropped from the map).
    pub fn forget_column(&mut self, bx: i32, bz: i32) {
        self.all.remove(&(bx, bz));
        if let Some(i) = self.index(bx, bz) {
            self.columns[i] = Column::EMPTY;
            let lz = bz - self.bz0;
            if self.stale_rows.last() != Some(&lz) {
                self.stale_rows.push(lz);
            }
        }
    }

    /// Re-lays the dense grid round `focus` (cubes) when following.
    fn relayout(&mut self, focus: [f32; 2]) {
        let Some(half) = self.follow else {
            return;
        };
        let cx = (focus[0] / BRICK_SIZE as f32).floor() as i32;
        let cz = (focus[1] / BRICK_SIZE as f32).floor() as i32;
        let (nx0, nz0) = (cx - half, cz - half);
        let n = 2 * half + 1;
        let mut columns = vec![Column::EMPTY; (n as usize) * (n as usize)];
        for lz in 0..n {
            for lx in 0..n {
                let (bx, bz) = (nx0 + lx, nz0 + lz);
                let c = match self.index(bx, bz) {
                    Some(i) => self.columns[i],
                    None => self.all.get(&(bx, bz)).copied().unwrap_or(Column::EMPTY),
                };
                columns[(lz * n + lx) as usize] = c;
            }
        }
        self.bx0 = nx0;
        self.bz0 = nz0;
        self.w = n;
        self.d = n;
        self.columns = columns;
        self.row_sums = vec![0; (n as usize + 1) * n as usize];
        self.stale_rows.clear();
        for lz in 0..n {
            self.sum_row(lz);
        }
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
        let old_focus = self.focus;
        let old_rings = self.rings;
        let focus = [feet[0], feet[2]];
        if let Some(half) = self.follow {
            let cx = (self.bx0 + self.w / 2) as f32 * BRICK_SIZE as f32;
            let cz = (self.bz0 + self.d / 2) as f32 * BRICK_SIZE as f32;
            let drift = (focus[0] - cx).abs().max((focus[1] - cz).abs()) / BRICK_SIZE as f32;
            if drift > half as f32 * 0.3 {
                // Columns that were in the old window keep their place in the
                // queues (absolute coordinates); only the index moves.
                self.relayout(focus);
            }
        }
        for lz in std::mem::take(&mut self.stale_rows) {
            self.sum_row(lz);
        }
        let rings = self.choose_rings(focus);
        // Each disk covers one run of columns per row, so only the two ends
        // that differ need visiting, not the area of both disks.
        let mut adds: Vec<(i64, i32, i32)> = Vec::new();
        for bz in self.bz0..self.bz0 + self.d {
            let was = self.row_span(bz, old_focus, old_rings);
            let now = self.row_span(bz, focus, rings);
            for_each_outside(was, now, |bx| {
                if self.has_bricks(bx, bz) {
                    self.leaving.push_back((bx, bz));
                }
            });
            for_each_outside(now, was, |bx| {
                if self.has_bricks(bx, bz) {
                    adds.push((column_d2(bx, bz, focus), bx, bz));
                }
            });
        }
        adds.sort_unstable();
        self.focus = focus;
        self.rings = rings;
        // Columns queued earlier and now outside are skipped when drained.
        self.pending_add
            .extend(adds.into_iter().map(|(_, bx, bz)| (bx, bz)));
        true
    }

    fn has_bricks(&self, bx: i32, bz: i32) -> bool {
        self.column(bx, bz).is_some_and(|c| c.lo <= c.hi)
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
            let Some(c) = self.column(bx, bz) else {
                continue;
            };
            for by in i32::from(c.lo)..=i32::from(c.hi) {
                self.pending_remove.push(BrickPos::new(bx, by, bz));
            }
        }
    }

    /// Next batch to send: up to `budget_bricks × 2` pending removals, then
    /// (once no removal is left) pending adds up to `budget_bricks`. `None`
    /// when nothing is pending.
    pub fn take_batch(&mut self, map: &BrickMap, budget_bricks: usize) -> Option<BrickUploadBatch> {
        if self.pending_remove.is_empty()
            && self.leaving.is_empty()
            && self.pending_add.is_empty()
            && self.pending_drop.is_empty()
        {
            return None;
        }
        let budget_bricks = budget_bricks.max(1);
        if !self.pending_drop.is_empty() {
            let n = self
                .pending_drop
                .len()
                .min(budget_bricks * REMOVE_BUDGET_FACTOR * 4);
            let start = self.pending_drop.len() - n;
            let updates = self
                .pending_drop
                .drain(start..)
                .map(|pos| BrickGpuUpdate {
                    pos,
                    removed: true,
                    record: None,
                })
                .collect();
            return Some(BrickUploadBatch {
                updates,
                upload_bytes: 0,
            });
        }
        self.list_removals(budget_bricks * REMOVE_BUDGET_FACTOR);
        let n_remove = self
            .pending_remove
            .len()
            .min(budget_bricks * REMOVE_BUDGET_FACTOR);
        let start = self.pending_remove.len() - n_remove;
        let focus = self.focus;
        let rings = self.rings;
        let mut updates: Vec<BrickGpuUpdate> = self
            .pending_remove
            .drain(start..)
            // Back inside the window (the focus came back): keep it.
            .filter(|pos| ring(column_d2(pos.x, pos.z, focus)) >= rings)
            .map(|pos| BrickGpuUpdate {
                pos,
                removed: true,
                record: None,
            })
            .collect();
        let mut adds: Vec<BrickPos> = Vec::new();
        // Adds wait for the removals so the resident set stays under the cap.
        if self.pending_remove.is_empty() && self.leaving.is_empty() {
            let mut column = Vec::new();
            while adds.len() < budget_bricks {
                let Some((bx, bz)) = self.pending_add.pop_front() else {
                    break;
                };
                if ring(column_d2(bx, bz, focus)) >= rings {
                    continue;
                }
                column.clear();
                self.column_bricks(map, bx, bz, &mut column);
                adds.extend_from_slice(&column);
            }
        }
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
        })
    }

    /// Drops edits outside the window (those bricks are not on the GPU and
    /// will be uploaded fresh if the window reaches them) and notes new
    /// bricks so later windows include them.
    pub fn filter(&mut self, batch: BrickUploadBatch) -> BrickUploadBatch {
        let mut upload_bytes = 0u64;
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
        }
    }

    fn note_brick(&mut self, pos: BrickPos) {
        let y = clamp_y(pos.y);
        let sparse = self.all.entry((pos.x, pos.z)).or_insert(Column::EMPTY);
        if y < sparse.lo || y > sparse.hi {
            sparse.lo = sparse.lo.min(y);
            sparse.hi = sparse.hi.max(y);
            sparse.count += 1;
        }
        let Some(i) = self.index(pos.x, pos.z) else {
            return;
        };
        let c = &mut self.columns[i];
        if y < c.lo || y > c.hi {
            c.lo = c.lo.min(y);
            c.hi = c.hi.max(y);
            c.count += 1;
            let lz = pos.z - self.bz0;
            if self.stale_rows.last() != Some(&lz) {
                self.stale_rows.push(lz);
            }
        }
    }

    fn sum_row(&mut self, lz: i32) {
        let w = self.w as usize;
        let from = lz as usize * w;
        let base = lz as usize * (w + 1);
        let mut total = 0u32;
        self.row_sums[base] = 0;
        for lx in 0..w {
            total = total.saturating_add(self.columns[from + lx].count);
            self.row_sums[base + lx + 1] = total;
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
        let w = self.w as usize;
        (0..self.d)
            .filter_map(|lz| {
                let (lo, hi) = self.row_span(self.bz0 + lz, focus, rings)?;
                let base = lz as usize * (w + 1);
                let lo = (lo - self.bx0) as usize;
                let hi = (hi - self.bx0) as usize;
                Some(u64::from(
                    self.row_sums[base + hi + 1] - self.row_sums[base + lo],
                ))
            })
            .sum()
    }

    fn index(&self, bx: i32, bz: i32) -> Option<usize> {
        let (lx, lz) = (bx - self.bx0, bz - self.bz0);
        ((0..self.w).contains(&lx) && (0..self.d).contains(&lz))
            .then(|| (lz * self.w + lx) as usize)
    }

    fn column(&self, bx: i32, bz: i32) -> Option<Column> {
        self.index(bx, bz).map(|i| self.columns[i])
    }

    fn column_bricks(&self, map: &BrickMap, bx: i32, bz: i32, out: &mut Vec<BrickPos>) {
        let Some(c) = self.column(bx, bz) else {
            return;
        };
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
            // The window must stay inside the grid after a re-lay (which
            // happens once the focus drifts 30% of `half` from its centre).
            all = all.min(i64::from(half) * 6 / 10);
        }
        let max = self.max_bricks as u64;
        if self.bricks_within(focus, all) <= max {
            return all;
        }
        let (mut lo, mut hi) = (0i64, all);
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

/// Calls `f` for each `x` in the inclusive range `a` that is not in `b`.
fn for_each_outside(a: Option<(i32, i32)>, b: Option<(i32, i32)>, mut f: impl FnMut(i32)) {
    let Some((lo, hi)) = a else {
        return;
    };
    match b {
        Some((from, to)) => {
            (lo..=hi.min(from - 1)).for_each(&mut f);
            (lo.max(to + 1)..=hi).for_each(&mut f);
        }
        None => (lo..=hi).for_each(&mut f),
    }
}

/// GPU records for `positions` (missing bricks skipped), in order. Large
/// batches are split across the available cores: building a record copies
/// and summarises 512 cells, which made each streaming tick cost several
/// milliseconds on one thread while driving.
fn build_records(map: &BrickMap, positions: &[BrickPos]) -> Vec<GpuBrickRecord> {
    let build = |chunk: &[BrickPos]| -> Vec<GpuBrickRecord> {
        chunk
            .iter()
            .filter_map(|&pos| map.brick(pos).map(|b| GpuBrickRecord::from_brick(pos, b)))
            .collect()
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 8);
    if positions.len() < PARALLEL_MIN_BRICKS || threads == 1 {
        return build(positions);
    }
    let chunk = positions.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let handles: Vec<_> = positions
            .chunks(chunk)
            .map(|part| scope.spawn(move || build(part)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    })
}

fn clamp_y(by: i32) -> i16 {
    by.clamp(i16::MIN as i32 + 1, i16::MAX as i32 - 1) as i16
}

/// Squared XZ distance (cubes) from a brick column's centre to `focus`.
fn column_d2(bx: i32, bz: i32, focus: [f32; 2]) -> i64 {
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
}
