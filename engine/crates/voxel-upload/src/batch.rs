//! Brick upload batch records (shared by budget queue and resident set).

use std::sync::mpsc::{self, Receiver, Sender};

use voxel_blocks::BlockId;
use voxel_bricks::{BRICK_VOXELS, Brick, BrickMap, BrickMask, BrickPos, DirtyBrick};

use crate::limits::brick_payload_bytes;

/// One GPU-bound brick record (expanded to raw `u16` cells at upload).
#[derive(Debug, Clone)]
pub struct GpuBrickRecord {
    pub pos: BrickPos,
    pub revision: u32,
    pub mask: BrickMask,
    pub cells: [BlockId; BRICK_VOXELS],
}

impl GpuBrickRecord {
    pub fn from_brick(pos: BrickPos, brick: &Brick) -> Self {
        let mut cells = [0u16; BRICK_VOXELS];
        brick.copy_cells(&mut cells);
        Self {
            pos,
            revision: brick.revision(),
            mask: *brick.mask(),
            cells,
        }
    }

    pub fn payload_bytes(&self) -> u64 {
        brick_payload_bytes()
    }
}

/// Incremental upload batch drained from [`BrickMap`] dirty tracking.
#[derive(Debug, Default, Clone)]
pub struct BrickUploadBatch {
    pub updates: Vec<BrickGpuUpdate>,
    /// Bytes queued for HUD / perf (cell + mask payload, approximate).
    pub upload_bytes: u64,
}

impl BrickUploadBatch {
    pub fn is_empty(&self) -> bool {
        self.updates.is_empty()
    }

    pub fn brick_count(&self) -> u32 {
        self.updates.len() as u32
    }
}

/// One create/update/remove.
#[derive(Debug, Clone)]
pub struct BrickGpuUpdate {
    pub pos: BrickPos,
    pub removed: bool,
    pub record: Option<GpuBrickRecord>,
}

/// Creates an unbounded sim → render channel for [`BrickUploadBatch`].
pub fn upload_channel() -> (Sender<BrickUploadBatch>, Receiver<BrickUploadBatch>) {
    mpsc::channel()
}

/// Drains the world's dirty set and builds one uncapped batch (call on the sim thread).
///
/// Prefer [`crate::UploadQueue`] for per-frame caps under edit storms.
pub fn drain_upload_batch(map: &mut BrickMap) -> BrickUploadBatch {
    let dirty = map.drain_dirty();
    build_batch_from_dirty(&dirty, map)
}

/// Uploads every non-empty brick once (initial load of C06 / test maps).
pub fn batch_all_bricks(map: &BrickMap) -> BrickUploadBatch {
    let mut updates = Vec::new();
    let mut upload_bytes = 0u64;
    for (pos, brick) in map.iter_bricks() {
        let record = GpuBrickRecord::from_brick(pos, brick);
        upload_bytes += record.payload_bytes();
        updates.push(BrickGpuUpdate {
            pos,
            removed: false,
            record: Some(record),
        });
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
    }
}

pub(crate) fn build_batch_from_dirty(dirty: &[DirtyBrick], map: &BrickMap) -> BrickUploadBatch {
    let mut updates = Vec::with_capacity(dirty.len());
    let mut upload_bytes = 0u64;
    for entry in dirty {
        if entry.revision == 0 {
            updates.push(BrickGpuUpdate {
                pos: entry.pos,
                removed: true,
                record: None,
            });
        } else if let Some(brick) = map.brick(entry.pos) {
            let record = GpuBrickRecord::from_brick(entry.pos, brick);
            upload_bytes += record.payload_bytes();
            updates.push(BrickGpuUpdate {
                pos: entry.pos,
                removed: false,
                record: Some(record),
            });
        }
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
    }
}

/// GPU layout mirrors `march.wgsl` `BrickHeader` (includes local solid AABB for E07).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuBrickHeader {
    pub pos: [i32; 4],
    pub mask: [u32; 16],
    /// Inclusive local min (x,y,z) + pad.
    pub aabb_min: [u32; 4],
    /// Inclusive local max (x,y,z) + pad; empty ⇒ max < min.
    pub aabb_max: [u32; 4],
}

/// Inclusive local solid AABB inside an 8³ brick (`max < min` ⇒ empty).
/// Duplicated here so `voxel-upload` stays free of `voxel-march` / E07 deps.
fn local_aabb_from_mask(mask: &voxel_bricks::BrickMask) -> ([u8; 3], [u8; 3]) {
    if mask.is_empty() {
        return ([255, 255, 255], [0, 0, 0]);
    }
    let mut min = [7u8, 7u8, 7u8];
    let mut max = [0u8, 0u8, 0u8];
    for y in 0..8u8 {
        let word = mask.words()[y as usize];
        if word == 0 {
            continue;
        }
        for z in 0..8u8 {
            for x in 0..8u8 {
                let bit = u64::from(x) + u64::from(z) * 8;
                if (word >> bit) & 1 == 0 {
                    continue;
                }
                min[0] = min[0].min(x);
                min[1] = min[1].min(y);
                min[2] = min[2].min(z);
                max[0] = max[0].max(x);
                max[1] = max[1].max(y);
                max[2] = max[2].max(z);
            }
        }
    }
    (min, max)
}

impl GpuBrickHeader {
    pub fn from_record(record: &GpuBrickRecord) -> Self {
        let mut mask = [0u32; 16];
        let words = record.mask.words();
        for (i, word) in words.iter().enumerate() {
            mask[i * 2] = (*word & 0xFFFF_FFFF) as u32;
            mask[i * 2 + 1] = (*word >> 32) as u32;
        }
        let (aabb_min, aabb_max) = local_aabb_from_mask(&record.mask);
        Self {
            pos: [
                record.pos.x,
                record.pos.y,
                record.pos.z,
                record.revision as i32,
            ],
            mask,
            aabb_min: [
                u32::from(aabb_min[0]),
                u32::from(aabb_min[1]),
                u32::from(aabb_min[2]),
                0,
            ],
            aabb_max: [
                u32::from(aabb_max[0]),
                u32::from(aabb_max[1]),
                u32::from(aabb_max[2]),
                0,
            ],
        }
    }
}

#[cfg(test)]
mod header_size {
    use super::*;
    #[test]
    fn gpu_brick_header_matches_wgsl() {
        assert_eq!(std::mem::size_of::<GpuBrickHeader>(), 112);
    }
}
