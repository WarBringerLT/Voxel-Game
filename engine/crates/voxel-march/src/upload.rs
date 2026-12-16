//! Re-exports WP-E05 upload types from [`voxel_upload`], plus E07 skip-grid residency.
//!
//! Page-table hashing lives in `voxel-upload` (`mix3_page`) and **must match**
//! `shaders/march.wgsl` (blank-render #30).

use std::collections::HashMap;

use voxel_bricks::BrickPos;
use voxel_upload::ResidentBricks as UploadResident;

use crate::skip::ColumnSkipGrid;

pub use voxel_upload::{
    ATLAS_PART_BRICKS, BrickGpuUpdate, BrickStreamer, BrickUploadBatch, CELL_WORDS_PER_BRICK,
    DeviceLimitRequest, GpuBrickHeader, GpuBrickRecord, MAX_RESIDENT_BRICKS, PAGE_TABLE_SIZE,
    ResidentDirty, STREAM_STEP_CUBES, UPLOAD_CHUNK_BRICKS, UploadBudget, UploadCounters,
    UploadQueue, batch_all_bricks, batch_brick_positions, batch_bricks_near, batch_residency_delta,
    drain_upload_batch, mix3_page, nearest_brick_positions, page_hash, required_device_limits,
    upload_channel,
};

/// Most brick columns the GPU skip grid may span (8 bytes each) before it
/// is re-laid round the resident set (open world; ~128 MiB).
const MAX_GRID_COLUMNS: u64 = 4096 * 4096;

/// Resident atlas mirror + interim column skip grid (WP-E05 + WP-E07).
///
/// Budgeted queue / atlas slots live in `voxel-upload`; this wrapper rebuilds
/// the E07 height/canopy column grid after each applied batch.
#[derive(Debug)]
pub struct ResidentBricks {
    inner: UploadResident,
    column_grid: ColumnSkipGrid,
    /// Brick Ys resident in each brick column (incremental grid updates).
    stacks: HashMap<(i32, i32), Vec<i32>>,
    pub brick_count: u32,
    pub total_upload_bytes: u64,
}

impl ResidentBricks {
    pub fn new() -> Self {
        Self {
            inner: UploadResident::new(),
            column_grid: ColumnSkipGrid::empty(),
            stacks: HashMap::new(),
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
    /// the batch, not to the 2 M resident bricks.
    pub fn apply_batch_owned(&mut self, batch: BrickUploadBatch) -> u32 {
        if batch.updates.is_empty() {
            return self.inner.apply_batch_owned(batch);
        }
        let mut touched: Vec<(i32, i32)> = Vec::with_capacity(batch.updates.len() / 2 + 1);
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let moves: Vec<(BrickPos, bool)> =
            batch.updates.iter().map(|u| (u.pos, u.removed)).collect();
        let uploads = self.inner.apply_batch_owned(batch);
        self.brick_count = self.inner.brick_count;
        self.total_upload_bytes = self.inner.total_upload_bytes;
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
        touched.sort_unstable();
        touched.dedup();
        // Grow with a wide margin so a walking window rarely re-lays the
        // GPU grid (it stops growing once it covers the map).
        self.column_grid.ensure_contains(x0, z0, x1, z1, 256);
        // Open world: the resident window moves across a world far larger
        // than the GPU grid should be. Past the cap, re-lay the grid round
        // the resident columns only (bricks left behind are already gone).
        let cells = u64::from(self.column_grid.size_x) * u64::from(self.column_grid.size_z);
        if cells > MAX_GRID_COLUMNS {
            self.relayout_grid();
            return uploads;
        }
        let inner = &self.inner;
        for (bx, bz) in touched {
            let stack = self.stacks.get(&(bx, bz));
            let bricks = stack.into_iter().flatten().filter_map(|&y| {
                let pos = BrickPos::new(bx, y, bz);
                inner.record_at(pos).map(|r| (pos, &r.mask))
            });
            self.column_grid.set_column(bx, bz, bricks);
        }
        uploads
    }

    /// Rebuilds the column grid round the resident columns (+ margin).
    fn relayout_grid(&mut self) {
        let (mut x0, mut z0, mut x1, mut z1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(bx, bz) in self.stacks.keys() {
            x0 = x0.min(bx);
            z0 = z0.min(bz);
            x1 = x1.max(bx);
            z1 = z1.max(bz);
        }
        self.column_grid = ColumnSkipGrid::empty();
        if x0 > x1 {
            return;
        }
        self.column_grid.ensure_contains(x0, z0, x1, z1, 256);
        let inner = &self.inner;
        for (&(bx, bz), ys) in &self.stacks {
            let bricks = ys.iter().filter_map(|&y| {
                let pos = BrickPos::new(bx, y, bz);
                inner.record_at(pos).map(|r| (pos, &r.mask))
            });
            self.column_grid.set_column(bx, bz, bricks);
        }
        log::info!(
            "column grid re-laid round {} resident columns ({}×{})",
            self.stacks.len(),
            self.column_grid.size_x,
            self.column_grid.size_z
        );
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
        let mut mirror = resident.column_grid().gpu_words();
        let _ = resident.column_grid_mut().take_gpu_dirty();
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
}
