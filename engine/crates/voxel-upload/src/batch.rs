//! Brick upload batch records (shared by budget queue and resident set).

use std::sync::mpsc::{self, Receiver, Sender};

use voxel_bricks::{BRICK_VOXELS, Brick, BrickMap, BrickMask, BrickPos, DirtyBrick};

use crate::limits::brick_payload_bytes;

/// One GPU-bound brick record. Cells are stored as bytes: the atlas and the
/// march shader already use 8-bit ids, and the expanded farm streams millions
/// of bricks on the CPU beside the world.
#[derive(Debug, Clone)]
pub struct GpuBrickRecord {
    pub pos: BrickPos,
    pub revision: u32,
    pub mask: BrickMask,
    /// 8-bit cells; `None` once the resident set released its CPU copy
    /// after the GPU write ([`crate::ResidentBricks::set_retain_cells`]).
    pub cells: Option<Box<[u8; BRICK_VOXELS]>>,
}

impl GpuBrickRecord {
    pub fn from_brick(pos: BrickPos, brick: &Brick) -> Self {
        let mut wide = [0u16; BRICK_VOXELS];
        brick.copy_cells(&mut wide);
        let mut cells = [0u8; BRICK_VOXELS];
        for (dst, src) in cells.iter_mut().zip(wide) {
            debug_assert!(src < 256, "GPU atlas stores 8-bit block ids");
            *dst = src as u8;
        }
        Self {
            pos,
            revision: brick.revision(),
            mask: *brick.mask(),
            cells: Some(Box::new(cells)),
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

/// Bricks uploaded in one batch while streaming the expanded farm.
pub const UPLOAD_CHUNK_BRICKS: usize = 120_000;

/// Brick positions nearest `focus`, capped at `max_bricks`.
pub fn nearest_brick_positions(
    map: &BrickMap,
    focus: [f32; 3],
    max_bricks: usize,
) -> Vec<BrickPos> {
    let mut scored: Vec<(i64, BrickPos)> = map
        .iter_bricks()
        .map(|(pos, _)| {
            let c = pos.min_voxel();
            let dx = c.x as i64 + 4 - focus[0] as i64;
            let dy = c.y as i64 + 4 - focus[1] as i64;
            let dz = c.z as i64 + 4 - focus[2] as i64;
            (dx * dx + dy * dy + dz * dz, pos)
        })
        .collect();
    scored.sort_unstable_by_key(|(d, _)| *d);
    scored.truncate(max_bricks.min(scored.len()));
    scored.into_iter().map(|(_, pos)| pos).collect()
}

/// Upload records for an explicit brick list.
pub fn batch_brick_positions(map: &BrickMap, positions: &[BrickPos]) -> BrickUploadBatch {
    let mut updates = Vec::with_capacity(positions.len());
    let mut upload_bytes = 0u64;
    for &pos in positions {
        let Some(brick) = map.brick(pos) else {
            continue;
        };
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

/// Uploads the bricks nearest `focus` (cube units), capped at `max_bricks`.
///
/// The expanded farm holds more bricks than the GPU atlas; callers stream a
/// camera window and send removals when the window moves.
pub fn batch_bricks_near(
    map: &BrickMap,
    focus: [f32; 3],
    max_bricks: usize,
) -> (BrickUploadBatch, Vec<BrickPos>) {
    let kept = nearest_brick_positions(map, focus, max_bricks);
    let batch = batch_brick_positions(map, &kept);
    (batch, kept)
}

/// Diff two resident sets into one upload batch (adds + removals).
pub fn batch_residency_delta(
    map: &BrickMap,
    previous: &[BrickPos],
    next: &[BrickPos],
) -> BrickUploadBatch {
    use std::collections::HashSet;
    let prev: HashSet<BrickPos> = previous.iter().copied().collect();
    let want: HashSet<BrickPos> = next.iter().copied().collect();
    let mut updates = Vec::new();
    let mut upload_bytes = 0u64;
    for pos in prev.difference(&want) {
        updates.push(BrickGpuUpdate {
            pos: *pos,
            removed: true,
            record: None,
        });
    }
    for pos in want.difference(&prev) {
        let Some(brick) = map.brick(*pos) else {
            continue;
        };
        let record = GpuBrickRecord::from_brick(*pos, brick);
        upload_bytes += record.payload_bytes();
        updates.push(BrickGpuUpdate {
            pos: *pos,
            removed: false,
            record: Some(record),
        });
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
    }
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
    mask_aabb(mask.words())
}

/// Inclusive local solid AABB from the eight 64-bit layer words (bit
/// `x + 8z` of word `y`). Bit tricks instead of a 512-cube walk: header
/// building runs for every streamed brick.
pub fn mask_aabb(words: &[u64; 8]) -> ([u8; 3], [u8; 3]) {
    let mut plane = 0u64;
    let (mut y0, mut y1) = (8u8, 0u8);
    for (y, &w) in words.iter().enumerate() {
        if w != 0 {
            plane |= w;
            y0 = y0.min(y as u8);
            y1 = y as u8;
        }
    }
    if plane == 0 {
        return ([255, 255, 255], [0, 0, 0]);
    }
    let (mut z0, mut z1) = (8u8, 0u8);
    let mut rows = 0u8;
    for z in 0..8u8 {
        let row = (plane >> (z * 8)) as u8;
        if row != 0 {
            rows |= row;
            z0 = z0.min(z);
            z1 = z;
        }
    }
    let x0 = rows.trailing_zeros() as u8;
    let x1 = 7 - rows.leading_zeros() as u8;
    ([x0, y0, z0], [x1, y1, z1])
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

    /// The bit-trick AABB matches a plain walk over every cube.
    #[test]
    fn mask_aabb_matches_cube_walk() {
        let mut state = 0x1234_5678_9abc_def0u64;
        for case in 0..300 {
            let mut mask = BrickMask::EMPTY;
            let n = case % 9;
            for _ in 0..n {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                mask.set((state % 512) as usize, true);
            }
            let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
            for i in 0..512usize {
                if mask.get(i) {
                    let p = [(i % 8) as u8, (i / 64) as u8, ((i / 8) % 8) as u8];
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
            }
            if n == 0 {
                hi = [0; 3];
            }
            assert_eq!(mask_aabb(mask.words()), (lo, hi), "case {case}");
        }
    }
}
