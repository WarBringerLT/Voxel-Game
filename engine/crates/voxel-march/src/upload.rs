//! Re-exports WP-E05 upload types from [`voxel_upload`], plus E07 skip-grid residency.
//!
//! Page-table hashing lives in `voxel-upload` (`mix3_page`) and **must match**
//! `shaders/march.wgsl` (blank-render #30).

use std::collections::{HashMap, HashSet};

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
        let uploads = self.inner.apply_batch(batch);
        self.brick_count = self.inner.brick_count;
        self.total_upload_bytes = self.inner.total_upload_bytes;
        if batch.updates.is_empty() {
            return uploads;
        }
        let mut touched = HashSet::new();
        for update in &batch.updates {
            let key = (update.pos.x, update.pos.z);
            touched.insert(key);
            let ys = self.stacks.entry(key).or_default();
            let resident = self.inner.has_brick(update.pos);
            match (ys.iter().position(|&y| y == update.pos.y), resident) {
                (None, true) => ys.push(update.pos.y),
                (Some(i), false) => {
                    ys.swap_remove(i);
                }
                _ => {}
            }
        }
        // Small edit batches patch their columns; big loads (or edits that
        // grow the footprint) rebuild the whole grid once.
        let inside = touched
            .iter()
            .all(|&(bx, bz)| self.column_grid.contains(bx, bz));
        if inside && touched.len() < 4096 {
            for (bx, bz) in touched {
                let ys = self.stacks.get(&(bx, bz)).cloned().unwrap_or_default();
                let inner = &self.inner;
                let stack = ys.iter().filter_map(|&y| {
                    let pos = BrickPos::new(bx, y, bz);
                    inner.record_at(pos).map(|r| (pos, &r.mask))
                });
                self.column_grid.set_column(bx, bz, stack);
            }
        } else {
            self.rebuild_column_grid();
        }
        uploads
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

    fn rebuild_column_grid(&mut self) {
        self.column_grid = ColumnSkipGrid::from_bricks(self.inner.iter_masks());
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
}
