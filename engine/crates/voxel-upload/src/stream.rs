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

use std::collections::VecDeque;

use voxel_bricks::{BRICK_SIZE, BrickMap, BrickPos};

use crate::batch::{BrickGpuUpdate, BrickUploadBatch, GpuBrickRecord};

/// Cubes the focus must move before the window is recomputed (~10 m).
pub const STREAM_STEP_CUBES: f32 = 400.0;

/// Removals per batch, as a multiple of the add budget (they carry no
/// payload, but each still costs the render thread a page-table delete and a
/// column refresh).
const REMOVE_BUDGET_FACTOR: usize = 4;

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
    max_bricks: usize,
    /// Focus (cubes, XZ) the current window was chosen for.
    focus: [f32; 2],
    /// Columns whose ring index is below this are in the window.
    rings: i64,
    pending_add: VecDeque<(i32, i32)>,
    pending_remove: Vec<BrickPos>,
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
        let mut streamer = Self {
            bx0: x0,
            bz0: z0,
            w,
            d,
            columns,
            max_bricks,
            focus: [focus[0], focus[2]],
            rings: 0,
            pending_add: VecDeque::new(),
            pending_remove: Vec::new(),
        };
        streamer.rings = streamer.choose_rings(streamer.focus);
        streamer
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

    /// Bricks waiting to be added or removed.
    pub fn pending(&self) -> (usize, usize) {
        (self.pending_add.len(), self.pending_remove.len())
    }

    /// Recomputes the window once `feet` is [`STREAM_STEP_CUBES`] from the
    /// last focus and queues the difference. Returns true when it did.
    pub fn update(&mut self, map: &BrickMap, feet: [f32; 3]) -> bool {
        let (dx, dz) = (feet[0] - self.focus[0], feet[2] - self.focus[1]);
        if dx * dx + dz * dz < STREAM_STEP_CUBES * STREAM_STEP_CUBES {
            return false;
        }
        let old_focus = self.focus;
        let old_rings = self.rings;
        let focus = [feet[0], feet[2]];
        let rings = self.choose_rings(focus);
        // Visit the union of both disks' bounding boxes once.
        let reach = (old_rings.max(rings) * RING) as f32;
        let bx_lo = ((old_focus[0].min(focus[0]) - reach) / BRICK_SIZE as f32).floor() as i32 - 1;
        let bx_hi = ((old_focus[0].max(focus[0]) + reach) / BRICK_SIZE as f32).ceil() as i32 + 1;
        let bz_lo = ((old_focus[1].min(focus[1]) - reach) / BRICK_SIZE as f32).floor() as i32 - 1;
        let bz_hi = ((old_focus[1].max(focus[1]) + reach) / BRICK_SIZE as f32).ceil() as i32 + 1;
        let mut adds: Vec<(i64, i32, i32)> = Vec::new();
        for bz in bz_lo.max(self.bz0)..=bz_hi.min(self.bz0 + self.d - 1) {
            for bx in bx_lo.max(self.bx0)..=bx_hi.min(self.bx0 + self.w - 1) {
                let Some(col) = self.column(bx, bz) else {
                    continue;
                };
                if col.count == 0 && col.lo > col.hi {
                    continue;
                }
                let was = ring(column_d2(bx, bz, old_focus)) < old_rings;
                let d2 = column_d2(bx, bz, focus);
                let now = ring(d2) < rings;
                if was && !now {
                    let mut gone = Vec::new();
                    self.column_bricks(map, bx, bz, &mut gone);
                    self.pending_remove.extend(gone);
                } else if now && !was {
                    adds.push((d2, bx, bz));
                }
            }
        }
        adds.sort_unstable();
        self.focus = focus;
        self.rings = rings;
        // Columns queued earlier and now outside are skipped when drained.
        self.pending_add
            .extend(adds.into_iter().map(|(_, bx, bz)| (bx, bz)));
        true
    }

    /// Next batch to send: up to `budget_bricks × 4` pending removals, then
    /// (once no removal is left) pending adds up to `budget_bricks`. `None`
    /// when nothing is pending.
    pub fn take_batch(&mut self, map: &BrickMap, budget_bricks: usize) -> Option<BrickUploadBatch> {
        if self.pending_remove.is_empty() && self.pending_add.is_empty() {
            return None;
        }
        let budget_bricks = budget_bricks.max(1);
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
        if self.pending_remove.is_empty() {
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
        let Some(i) = self.index(pos.x, pos.z) else {
            return;
        };
        let c = &mut self.columns[i];
        let y = clamp_y(pos.y);
        if y < c.lo || y > c.hi {
            c.lo = c.lo.min(y);
            c.hi = c.hi.max(y);
            c.count += 1;
        }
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
        let mut hist: Vec<u64> = Vec::new();
        for lz in 0..self.d {
            for lx in 0..self.w {
                let c = self.columns[(lz * self.w + lx) as usize];
                if c.count == 0 {
                    continue;
                }
                let r = ring(column_d2(self.bx0 + lx, self.bz0 + lz, focus)) as usize;
                if r >= hist.len() {
                    hist.resize(r + 1, 0);
                }
                hist[r] += u64::from(c.count);
            }
        }
        let mut total = 0u64;
        for (r, &n) in hist.iter().enumerate() {
            if total + n > self.max_bricks as u64 {
                return r as i64;
            }
            total += n;
        }
        // Everything fits: one ring past the farthest column.
        hist.len() as i64 + 1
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
    fn walking_keeps_the_window_in_sync_with_the_map() {
        let map = ground(800);
        let mut s = BrickStreamer::new(&map, [0.0, 20.0, 0.0], 4_000);
        let mut resident: HashSet<BrickPos> = s.window_positions(&map).into_iter().collect();
        let mut peak = resident.len();
        for step in 1..=12 {
            let feet = [step as f32 * 90.0, 20.0, step as f32 * 30.0];
            s.update(&map, feet);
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
        assert!(!s.update(&map, [100.0, 20.0, 0.0]));
        assert!(s.take_batch(&map, 100).is_none());
        assert!(s.update(&map, [600.0, 20.0, 0.0]));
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
        s.update(&map, [700.0, 20.0, 700.0]);
        let mut added = HashSet::new();
        while let Some(b) = s.take_batch(&map, 10_000) {
            added.extend(b.updates.iter().filter(|u| !u.removed).map(|u| u.pos));
        }
        assert!(added.contains(&far.brick()));
    }
}
