//! Re-exports WP-E05 upload types from [`voxel_upload`], plus E07 skip-grid residency.
//!
//! Page-table hashing lives in `voxel-upload` (`mix3_page`) and **must match**
//! `shaders/march.wgsl` (blank-render #30).

use voxel_bricks::BrickPos;
use voxel_upload::ResidentBricks as UploadResident;

use crate::skip::{ColumnSkipGrid, TILE_BRICKS};

pub use voxel_upload::{
    ATLAS_PART_BRICKS, BrickGpuUpdate, BrickStreamer, BrickUploadBatch, CELL_WORDS_PER_BRICK,
    DeviceLimitRequest, EvictHint, GpuBrickHeader, GpuBrickRecord, MAX_MACRO_GRID_SIDE,
    MAX_RESIDENT_BRICKS, PAGE_TABLE_SIZE, ResidentDirty, STREAM_STEP_CUBES, UPLOAD_CHUNK_BRICKS,
    UploadBudget, UploadCounters, UploadQueue, batch_all_bricks, batch_brick_positions,
    batch_bricks_near, batch_residency_delta, drain_upload_batch, macro_channel,
    macro_grid_buffer_bytes, mix3_page, nearest_brick_positions, page_hash, required_device_limits,
    upload_channel,
};
pub use voxel_upload::{
    MacroWordBatch, OwnedBatch, UploadBuilder, bricks_in_flight, note_bricks_applied,
};

/// Brick columns per side of the GPU column skip grid: a fixed toroidal
/// window round the camera (8 B/column on the GPU = 32 MiB). The sim's
/// resident window (radius ≤ ~780 columns round a focus leading the player)
/// fits inside it; resident columns transiently outside just read empty.
pub const GPU_GRID_COLUMNS: u32 = 2048;

/// Brick columns the focus may drift from the grid centre (per axis) before
/// the window re-centres on it, in whole tiles.
pub const GRID_RECENTRE_SLACK: i32 = 2 * TILE_BRICKS;

/// Resident atlas mirror + column skip grid (WP-E05 + WP-E07).
///
/// Budgeted queue / atlas slots live in `voxel-upload`; this wrapper patches
/// the E07 height/canopy column grid after each applied batch. The grid is a
/// fixed-size toroidal window ([`ColumnSkipGrid::move_origin`]) re-centred
/// on the camera via [`Self::set_focus`].
#[derive(Debug)]
pub struct ResidentBricks {
    inner: UploadResident,
    column_grid: ColumnSkipGrid,
    /// Brick Ys resident in each brick column (incremental grid updates and
    /// refilling columns that enter the grid window).
    stacks: voxel_upload::FastMap<(i32, i32), Vec<i32>>,
    /// The grid window has been placed (first focus or first batch).
    grid_placed: bool,
    pub brick_count: u32,
    pub total_upload_bytes: u64,
}

impl ResidentBricks {
    pub fn new() -> Self {
        Self::with_grid_columns(GPU_GRID_COLUMNS)
    }

    /// A resident set whose skip grid window is `columns²` brick columns
    /// (rounded up to whole tiles). Tests use small windows.
    pub fn with_grid_columns(columns: u32) -> Self {
        let half = (columns / 2) as i32;
        Self {
            inner: UploadResident::new(),
            column_grid: ColumnSkipGrid::window(columns, columns, -half, -half),
            stacks: voxel_upload::FastMap::default(),
            grid_placed: false,
            brick_count: 0,
            total_upload_bytes: 0,
        }
    }

    pub fn apply_batch(&mut self, batch: &BrickUploadBatch) -> u32 {
        self.apply_batch_owned(batch.clone())
    }

    /// Applies a batch the caller owns (no record clones). The column skip
    /// grid is patched per touched column — never rebuilt from the whole
    /// resident set — so streaming a new window costs work proportional to
    /// the batch, not to the 2 M resident bricks. Columns outside the grid
    /// window are only tracked in `stacks` (filled when they enter).
    pub fn apply_batch_owned(&mut self, batch: BrickUploadBatch) -> u32 {
        // Eviction steering (T1.2): streamed batches carry the live window;
        // edit-queue batches have the default hint (no window info), so keep
        // the last known steering instead of clearing it — in-window pinning
        // must survive between streamed batches.
        if batch.hint.window_r2 > 0.0 {
            self.inner.set_evict_hint(batch.hint);
        }
        // Water-mark drain BEFORE the batch's adds: evicting first frees
        // slots so the adds land without tripping inline eviction.
        self.inner.maybe_evict();
        let mut moves: Vec<(BrickPos, bool)> =
            batch.updates.iter().map(|u| (u.pos, u.removed)).collect();
        let uploads = self.inner.apply_batch_owned(batch);
        self.brick_count = self.inner.brick_count;
        self.total_upload_bytes = self.inner.total_upload_bytes;
        // Evicted columns leave the resident set like removals: patch the
        // stacks / skip grid so ghost columns are not traced.
        moves.extend(self.inner.take_evicted().into_iter().map(|pos| (pos, true)));
        if moves.is_empty() {
            return uploads;
        }
        let mut touched: Vec<(i32, i32)> = Vec::with_capacity(moves.len() / 2 + 1);
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for (pos, _) in moves {
            let key = (pos.x, pos.z);
            let ys = self.stacks.entry(key).or_default();
            let resident = self.inner.has_brick(pos);
            match (ys.iter().position(|&y| y == pos.y), resident) {
                (None, true) => ys.push(pos.y),
                (Some(i), false) => {
                    ys.swap_remove(i);
                }
                _ => {}
            }
            if !resident && ys.is_empty() {
                self.stacks.remove(&key);
            }
            touched.push(key);
            x0 = x0.min(pos.x);
            z0 = z0.min(pos.z);
            x1 = x1.max(pos.x);
            z1 = z1.max(pos.z);
        }
        if !self.grid_placed {
            // No camera yet: centre the window on the first data.
            self.place_grid((x0 + x1) / 2, (z0 + z1) / 2);
        }
        touched.sort_unstable();
        touched.dedup();
        let grid = &mut self.column_grid;
        let inner = &self.inner;
        for (bx, bz) in touched {
            if !grid.contains(bx, bz) {
                continue;
            }
            let stack = self.stacks.get(&(bx, bz));
            let bricks = stack.into_iter().flatten().filter_map(|&y| {
                let pos = BrickPos::new(bx, y, bz);
                inner.record_at(pos).map(|r| (pos, &r.mask))
            });
            grid.set_column(bx, bz, bricks);
        }
        uploads
    }

    /// Re-centres the skip grid window on brick column `(bx, bz)` (the
    /// camera) once it drifts more than [`GRID_RECENTRE_SLACK`] from the
    /// centre. Returns true when the window moved (GPU words are dirty).
    pub fn set_focus(&mut self, bx: i32, bz: i32) -> bool {
        if self.grid_placed {
            let (cx, cz) = self.grid_centre();
            if (bx - cx).abs() <= GRID_RECENTRE_SLACK && (bz - cz).abs() <= GRID_RECENTRE_SLACK {
                return false;
            }
        }
        self.place_grid(bx, bz)
    }

    /// Resizes the skip grid window to `columns²` brick columns (rounded up
    /// to whole tiles), keeping its centre, and refills it from the resident
    /// set. Returns false (and does nothing) when the size is unchanged.
    /// The new grid is dirty everywhere: the next GPU write is a whole one.
    pub fn set_grid_columns(&mut self, columns: u32) -> bool {
        let t = TILE_BRICKS as u32;
        let size = columns.max(1).div_ceil(t) * t;
        let old = &self.column_grid;
        if old.size_x == size && old.size_z == size {
            return false;
        }
        let (cx, cz) = self.grid_centre();
        let half = (size / 2) as i32;
        let mut grid = ColumnSkipGrid::window(size, size, cx - half, cz - half);
        let inner = &self.inner;
        for (&(bx, bz), ys) in &self.stacks {
            if !grid.contains(bx, bz) {
                continue;
            }
            let bricks = ys.iter().filter_map(|&y| {
                let pos = BrickPos::new(bx, y, bz);
                inner.record_at(pos).map(|r| (pos, &r.mask))
            });
            grid.set_column(bx, bz, bricks);
        }
        self.column_grid = grid;
        true
    }

    /// Centre brick column of the skip grid window.
    pub fn grid_centre(&self) -> (i32, i32) {
        let g = &self.column_grid;
        (
            g.origin_bx + (g.size_x / 2) as i32,
            g.origin_bz + (g.size_z / 2) as i32,
        )
    }

    /// Moves the window so `(bx, bz)` is (tile-snapped) central and refills
    /// the columns that entered from `stacks`.
    fn place_grid(&mut self, bx: i32, bz: i32) -> bool {
        self.grid_placed = true;
        let g = &mut self.column_grid;
        let rects = g.move_origin(bx - (g.size_x / 2) as i32, bz - (g.size_z / 2) as i32);
        if rects.is_empty() {
            return false;
        }
        let area: u64 = rects
            .iter()
            .map(|r| (r[2] - r[0]) as u64 * (r[3] - r[1]) as u64)
            .sum();
        let inner = &self.inner;
        let fill = |grid: &mut ColumnSkipGrid, bx: i32, bz: i32, ys: &[i32]| {
            let bricks = ys.iter().filter_map(|&y| {
                let pos = BrickPos::new(bx, y, bz);
                inner.record_at(pos).map(|r| (pos, &r.mask))
            });
            grid.set_column(bx, bz, bricks);
        };
        if area > self.stacks.len() as u64 {
            // Big jump (teleport / first placement): walk the resident set.
            for (&(bx, bz), ys) in &self.stacks {
                if rects
                    .iter()
                    .any(|r| bx >= r[0] && bx < r[2] && bz >= r[1] && bz < r[3])
                {
                    fill(g, bx, bz, ys);
                }
            }
        } else {
            for r in &rects {
                for bz in r[1]..r[3] {
                    for bx in r[0]..r[2] {
                        if let Some(ys) = self.stacks.get(&(bx, bz)) {
                            fill(g, bx, bz, ys);
                        }
                    }
                }
            }
        }
        true
    }

    /// Drains changed slots / page table since the last GPU flush.
    pub fn take_dirty(&mut self) -> ResidentDirty {
        self.inner.take_dirty()
    }

    pub fn header_at(&self, slot: u32) -> GpuBrickHeader {
        self.inner.header_at(slot)
    }

    pub fn cells_at(&self, slot: u32) -> Vec<u32> {
        self.inner.cells_at(slot)
    }

    pub fn headers(&self) -> Vec<GpuBrickHeader> {
        self.inner.headers()
    }

    pub fn cells_flat(&self) -> Vec<u32> {
        self.inner.cells_flat()
    }

    /// See [`voxel_upload::ResidentBricks::is_occupied`].
    pub fn is_occupied(&self, slot: u32) -> bool {
        self.inner.is_occupied(slot)
    }

    /// One past the highest occupied atlas slot.
    pub fn slot_high_water(&self) -> usize {
        self.inner.slot_high_water()
    }

    pub fn headers_upto(&self, end: usize) -> Vec<GpuBrickHeader> {
        self.inner.headers_upto(end)
    }

    pub fn headers_range(&self, start: usize, end: usize) -> Vec<GpuBrickHeader> {
        self.inner.headers_range(start, end)
    }

    pub fn cells_flat_upto(&self, end: usize) -> Vec<u32> {
        self.inner.cells_flat_upto(end)
    }

    pub fn cells_flat_range(&self, start: usize, end: usize) -> Vec<u32> {
        self.inner.cells_flat_range(start, end)
    }

    pub fn page_table(&self) -> &[u32] {
        self.inner.page_table()
    }

    pub fn has_brick(&self, pos: BrickPos) -> bool {
        self.inner.has_brick(pos)
    }

    pub fn record_at(&self, pos: BrickPos) -> Option<&GpuBrickRecord> {
        self.inner.record_at(pos)
    }

    pub fn column_grid(&self) -> &ColumnSkipGrid {
        &self.column_grid
    }

    pub fn cell_at_voxel(&self, voxel: voxel_bricks::VoxelPos) -> Option<voxel_blocks::BlockId> {
        self.inner.cell_at_voxel(voxel)
    }

    /// See [`voxel_upload::ResidentBricks::set_retain_cells`].
    pub fn set_retain_cells(&mut self, retain: bool) {
        self.inner.set_retain_cells(retain);
    }

    pub fn retain_cells(&self) -> bool {
        self.inner.retain_cells()
    }

    pub fn release_cells(&mut self, slots: &[u32]) {
        self.inner.release_cells(slots);
    }

    /// Mutable grid for the renderer's dirty-range GPU writes.
    pub fn column_grid_mut(&mut self) -> &mut ColumnSkipGrid {
        &mut self.column_grid
    }
}

impl Default for ResidentBricks {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_brick_header_matches_wgsl_112_bytes() {
        // pos(16) + mask(64) + aabb_min(16) + aabb_max(16) — synced since WP-E07.
        assert_eq!(std::mem::size_of::<GpuBrickHeader>(), 112);
    }

    /// Incremental column patches match a from-scratch grid after a
    /// streaming-style mix of adds and removals, and GPU dirty ranges cover
    /// every changed word.
    #[test]
    fn incremental_grid_matches_full_rebuild() {
        use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};
        use voxel_upload::batch_all_bricks;
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::new(VoxelPos::new(-200, 0, -200), VoxelPos::new(200, 12, 200)),
            1,
        )
        .unwrap();
        map.fill(
            VoxelBox::new(VoxelPos::new(16, 12, 16), VoxelPos::new(24, 70, 30)),
            1,
        )
        .unwrap();
        let _ = map.drain_dirty();
        let mut resident = ResidentBricks::new();
        resident.apply_batch_owned(batch_all_bricks(&map));
        // The renderer flushes (tiles) before its first whole write.
        assert!(resident.column_grid_mut().take_gpu_dirty().is_none());
        let mut mirror = resident.column_grid().gpu_words();
        // Remove the tower and a strip, then add a new tall brick.
        map.fill(
            VoxelBox::new(VoxelPos::new(16, 12, 16), VoxelPos::new(24, 70, 30)),
            0,
        )
        .unwrap();
        map.fill(
            VoxelBox::new(VoxelPos::new(-200, 0, 0), VoxelPos::new(200, 12, 8)),
            0,
        )
        .unwrap();
        map.set(VoxelPos::new(-100, 90, -100), 1);
        resident.apply_batch_owned(voxel_upload::drain_upload_batch(&mut map));
        let ranges = resident
            .column_grid_mut()
            .take_gpu_dirty()
            .expect("no re-layout for edits inside the grid");
        let grid = resident.column_grid();
        let mut scratch = Vec::new();
        for r in ranges {
            scratch.clear();
            grid.gpu_words_range(r.start, r.end, &mut scratch);
            mirror[r.start..r.end].copy_from_slice(&scratch);
        }
        assert_eq!(mirror, grid.gpu_words(), "dirty ranges missed a change");
        let full = ColumnSkipGrid::from_bricks(map.iter_bricks().map(|(p, b)| (p, b.mask())));
        for bz in -26..26 {
            for bx in -26..26 {
                assert_eq!(grid.column(bx, bz), full.column(bx, bz), "({bx},{bz})");
            }
        }
        assert_eq!(grid.max_solid_y(), full.max_solid_y());
    }

    /// Height (brick-local layer) of the one test brick in column (bx, bz).
    fn drive_height(bx: i32, bz: i32) -> i32 {
        (bx.wrapping_mul(31) ^ bz.wrapping_mul(17)).rem_euclid(8)
    }

    fn drive_record(bx: i32, bz: i32) -> GpuBrickRecord {
        let mut mask = voxel_bricks::BrickMask::EMPTY;
        mask.set(64 * drive_height(bx, bz) as usize, true);
        GpuBrickRecord {
            pos: BrickPos::new(bx, 0, bz),
            revision: 1,
            mask,
            cells: None,
            summary: [0, 0],
        }
    }

    /// Square resident window of `r` columns round `c`, as a delta batch.
    fn drive_batch(old: Option<(i32, i32)>, new: (i32, i32), r: i32) -> BrickUploadBatch {
        let inside = |c: (i32, i32), x: i32, z: i32| (x - c.0).abs() <= r && (z - c.1).abs() <= r;
        let mut updates = Vec::new();
        if let Some(o) = old {
            for z in o.1 - r..=o.1 + r {
                for x in o.0 - r..=o.0 + r {
                    if !inside(new, x, z) {
                        updates.push(BrickGpuUpdate {
                            pos: BrickPos::new(x, 0, z),
                            removed: true,
                            record: None,
                        });
                    }
                }
            }
        }
        for z in new.1 - r..=new.1 + r {
            for x in new.0 - r..=new.0 + r {
                if old.is_none_or(|o| !inside(o, x, z)) {
                    updates.push(BrickGpuUpdate {
                        pos: BrickPos::new(x, 0, z),
                        removed: false,
                        record: Some(drive_record(x, z)),
                    });
                }
            }
        }
        BrickUploadBatch {
            updates,
            upload_bytes: 0,
            hint: Default::default(),
        }
    }

    /// Shader `column_at`: logical rect test, then mod-indexed slot.
    fn shader_column(grid: &ColumnSkipGrid, gpu: &[i32], bx: i32, bz: i32) -> (i32, i32) {
        let (ix, iz) = (bx - grid.origin_bx, bz - grid.origin_bz);
        if ix < 0 || iz < 0 || ix as u32 >= grid.size_x || iz as u32 >= grid.size_z {
            return (i32::MAX, i32::MIN);
        }
        let px = bx.rem_euclid(grid.size_x as i32) as usize;
        let pz = bz.rem_euclid(grid.size_z as i32) as usize;
        let idx = (pz * grid.size_x as usize + px) * 2;
        (gpu[idx], gpu[idx + 1])
    }

    /// Drives a resident window ~2 km (10 000 brick columns) across the
    /// world, the sim focus leading the camera. The grid never re-lays (no
    /// whole rewrite after the first flush, fixed size) and a GPU mirror
    /// patched only by dirty ranges reads every column back correctly
    /// through the shader's mod-indexing.
    #[test]
    fn driving_kilometres_never_relays_the_grid() {
        const GRID: u32 = 256;
        const R: i32 = 32;
        let mut resident = ResidentBricks::with_grid_columns(GRID);
        let mut focus = (0, 0);
        resident.apply_batch_owned(drive_batch(None, focus, R));
        resident.set_focus(0, 0);
        assert!(resident.column_grid_mut().take_gpu_dirty().is_none());
        let mut gpu = resident.column_grid().gpu_words();
        let words = resident.column_grid().gpu_word_count();
        let (sx, sz) = (resident.column_grid().size_x, resident.column_grid().size_z);
        let mut scratch = Vec::new();
        for step in 1..=210 {
            let next = (step * 48, step * 12 - (step / 50) * 600);
            resident.apply_batch_owned(drive_batch(Some(focus), next, R));
            focus = next;
            // The camera trails the streaming focus.
            resident.set_focus(focus.0 - 40, focus.1 - 10);
            let ranges = resident
                .column_grid_mut()
                .take_gpu_dirty()
                .unwrap_or_else(|| panic!("whole rewrite at step {step}"));
            let grid = resident.column_grid();
            assert_eq!((grid.size_x, grid.size_z), (sx, sz));
            assert_eq!(grid.gpu_word_count(), words);
            for r in ranges {
                scratch.clear();
                grid.gpu_words_range(r.start, r.end, &mut scratch);
                gpu[r.start..r.end].copy_from_slice(&scratch);
            }
            if step % 15 != 0 && step != 210 {
                continue;
            }
            assert_eq!(gpu, grid.gpu_words(), "step {step}: mirror drifted");
            for bz in grid.origin_bz..grid.origin_bz + sz as i32 {
                for bx in grid.origin_bx..grid.origin_bx + sx as i32 {
                    let (mn, mx) = shader_column(grid, &gpu, bx, bz);
                    if (bx - focus.0).abs() <= R && (bz - focus.1).abs() <= R {
                        let h = drive_height(bx, bz);
                        assert_eq!(mx, h, "step {step} ({bx},{bz})");
                        assert!(mn <= h);
                        // Coarse tile covers the column (absolute tile, mod-indexed).
                        let tx = bx.div_euclid(8).rem_euclid(grid.tiles_x as i32) as usize;
                        let tz = bz.div_euclid(8).rem_euclid(grid.tiles_z as i32) as usize;
                        let base = grid.columns().len() * 2;
                        assert!(gpu[base + tz * grid.tiles_x as usize + tx] >= h);
                    } else {
                        assert!(mn > mx, "step {step} ({bx},{bz}) should be empty");
                    }
                }
            }
            // Outside the logical rect: empty, even where a slot is live.
            let (ox, oz) = (grid.origin_bx, grid.origin_bz);
            assert!(grid.column(ox + sx as i32, oz).is_empty());
            let (mn, mx) = shader_column(grid, &gpu, focus.0 + sx as i32, focus.1);
            assert!(mn > mx);
        }
    }

    /// Growing and shrinking the window keeps its centre and refills every
    /// resident column inside it; the next GPU write is a whole one; the
    /// same size again is a no-op.
    #[test]
    fn resizing_the_grid_refills_it() {
        let mut resident = ResidentBricks::with_grid_columns(64);
        resident.apply_batch_owned(drive_batch(None, (0, 0), 70));
        resident.set_focus(0, 0);
        let _ = resident.column_grid_mut().take_gpu_dirty();
        let centre = resident.grid_centre();
        for (want, size) in [(256, 256), (130, 136), (64, 64), (512, 512)] {
            assert!(resident.set_grid_columns(want), "resize to {want}");
            assert!(!resident.set_grid_columns(want), "same size twice");
            let grid = resident.column_grid();
            assert_eq!((grid.size_x, grid.size_z), (size, size));
            assert!((resident.grid_centre().0 - centre.0).abs() <= 8);
            assert!((resident.grid_centre().1 - centre.1).abs() <= 8);
            let (ox, oz) = (grid.origin_bx, grid.origin_bz);
            for bz in oz - 2..oz + size as i32 + 2 {
                for bx in ox - 2..ox + size as i32 + 2 {
                    let col = grid.column(bx, bz);
                    let resident_here = bx.abs() <= 70 && bz.abs() <= 70;
                    if grid.contains(bx, bz) && resident_here {
                        assert_eq!(col.max_solid_y, drive_height(bx, bz), "({bx},{bz})");
                    } else {
                        assert!(col.is_empty(), "({bx},{bz}) should be empty");
                    }
                }
            }
            assert!(
                resident.column_grid_mut().take_gpu_dirty().is_none(),
                "a resized grid is rewritten whole"
            );
            let grid = resident.column_grid();
            assert_eq!(grid.max_solid_y(), Some(7), "tiles refreshed");
        }
    }

    /// Cost of driving 2 km with the real 2048² grid and a sim-sized
    /// window (radius 780 columns): the GPU words each step writes.
    #[test]
    #[ignore = "timing; run with --ignored --nocapture"]
    fn drive_two_km_cost() {
        let mut resident = ResidentBricks::new();
        let r = 780;
        let mut focus = (0, 0);
        resident.apply_batch_owned(drive_batch(None, focus, r));
        resident.set_focus(0, 0);
        let _ = resident.column_grid_mut().take_gpu_dirty();
        let start = std::time::Instant::now();
        let (mut max_words, mut total_words) = (0usize, 0usize);
        let mut scratch = Vec::new();
        let mut grid_time = std::time::Duration::ZERO;
        for step in 1..=10_000 / 20 {
            let next = (step * 20, 0);
            resident.apply_batch_owned(drive_batch(Some(focus), next, r));
            focus = next;
            let t = std::time::Instant::now();
            resident.set_focus(focus.0 - 150, focus.1);
            let ranges = resident
                .column_grid_mut()
                .take_gpu_dirty()
                .expect("no relayout");
            let mut words = 0;
            for rg in ranges {
                scratch.clear();
                resident
                    .column_grid()
                    .gpu_words_range(rg.start, rg.end, &mut scratch);
                words += rg.end - rg.start;
            }
            grid_time += t.elapsed();
            max_words = max_words.max(words);
            total_words += words;
        }
        eprintln!(
            "2 km drive: {:?} total ({grid_time:?} grid recentre + ranges), \
             max {} KiB / step, {} MiB total grid upload (old: whole grid + \
             residue re-upload every ~256 columns)",
            start.elapsed(),
            max_words * 4 / 1024,
            total_words * 4 / (1024 * 1024)
        );
    }
}
