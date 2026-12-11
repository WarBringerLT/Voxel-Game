//! CPU → GPU brick residency (WP-E05 walkable minimum) + E07 skip grids.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};

use voxel_blocks::BlockId;
use voxel_bricks::{BRICK_VOXELS, Brick, BrickMap, BrickMask, BrickPos, DirtyBrick};

use crate::skip::{BrickLocalAabb, ColumnSkipGrid};

/// Open-addressing page table size (must match `march.wgsl`).
pub const PAGE_TABLE_SIZE: usize = 16_384;

/// Maximum resident bricks for Stage 1 walkable builds (full E05 raises this).
pub const MAX_RESIDENT_BRICKS: u32 = 8_192;

/// Page-table mix — **must match** `mix3` in `shaders/march.wgsl` (32-bit).
///
/// Do not reuse `voxel_bricks`' 64-bit `mix3` here: the shader only has `u32`
/// multiplies. A CPU/GPU hash mismatch empties every `brick_slot` lookup
/// (resident bricks + solid beige frames with no voxels).
fn mix3_page(x: i32, y: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9);
    h = (h ^ (y as u32)).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (z as u32)).wrapping_mul(0x1656_67B1);
    h ^ (h >> 16)
}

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
}

/// Incremental upload batch drained from [`BrickMap::drain_dirty`] on the sim thread.
#[derive(Debug, Default)]
pub struct BrickUploadBatch {
    pub updates: Vec<BrickGpuUpdate>,
    /// Bytes queued for HUD / perf (cell + mask payload, approximate).
    pub upload_bytes: u64,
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

/// Drains the world's dirty set and builds one batch (call on the sim thread).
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

fn build_batch_from_dirty(dirty: &[DirtyBrick], map: &BrickMap) -> BrickUploadBatch {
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

impl GpuBrickRecord {
    fn payload_bytes(&self) -> u64 {
        64 + (BRICK_VOXELS as u64 * 2)
    }
}

/// GPU layout mirrors `march.wgsl` `BrickHeader` (includes local solid AABB).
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

impl GpuBrickHeader {
    pub fn from_record(record: &GpuBrickRecord) -> Self {
        let mut mask = [0u32; 16];
        let words = record.mask.words();
        for (i, word) in words.iter().enumerate() {
            mask[i * 2] = (*word & 0xFFFF_FFFF) as u32;
            mask[i * 2 + 1] = (*word >> 32) as u32;
        }
        let aabb = BrickLocalAabb::from_mask(&record.mask);
        Self {
            pos: [
                record.pos.x,
                record.pos.y,
                record.pos.z,
                record.revision as i32,
            ],
            mask,
            aabb_min: [
                aabb.min[0] as u32,
                aabb.min[1] as u32,
                aabb.min[2] as u32,
                0,
            ],
            aabb_max: [
                aabb.max[0] as u32,
                aabb.max[1] as u32,
                aabb.max[2] as u32,
                0,
            ],
        }
    }
}

/// Resident set on the CPU side of the render thread; builds page table + buffers.
#[derive(Debug)]
pub struct ResidentBricks {
    slots: Vec<Option<GpuBrickRecord>>,
    pos_to_slot: HashMap<BrickPos, u32>,
    free_slots: Vec<u32>,
    page_table: Vec<u32>,
    column_grid: ColumnSkipGrid,
    pub brick_count: u32,
    pub total_upload_bytes: u64,
}

impl ResidentBricks {
    pub fn new() -> Self {
        Self {
            slots: vec![None; MAX_RESIDENT_BRICKS as usize],
            pos_to_slot: HashMap::new(),
            free_slots: (0..MAX_RESIDENT_BRICKS).rev().collect(),
            page_table: vec![0; PAGE_TABLE_SIZE],
            column_grid: ColumnSkipGrid::empty(),
            brick_count: 0,
            total_upload_bytes: 0,
        }
    }

    pub fn apply_batch(&mut self, batch: &BrickUploadBatch) -> u32 {
        let mut uploads = 0u32;
        for update in &batch.updates {
            if update.removed {
                self.remove_brick(update.pos);
            } else if let Some(record) = &update.record {
                self.upsert_brick(record.clone());
                uploads += 1;
            }
        }
        self.total_upload_bytes += batch.upload_bytes;
        if uploads > 0 || !batch.updates.is_empty() {
            self.rebuild_column_grid();
        }
        uploads
    }

    fn slot_index(&mut self) -> Option<u32> {
        self.free_slots.pop()
    }

    fn upsert_brick(&mut self, record: GpuBrickRecord) {
        if let Some(&slot) = self.pos_to_slot.get(&record.pos) {
            self.slots[slot as usize] = Some(record);
            self.rebuild_page_table();
            return;
        }
        let Some(slot) = self.slot_index() else {
            log::warn!(
                "voxel-march: MAX_RESIDENT_BRICKS ({MAX_RESIDENT_BRICKS}) full; dropped {:?}",
                record.pos
            );
            return;
        };
        self.pos_to_slot.insert(record.pos, slot);
        self.slots[slot as usize] = Some(record);
        self.brick_count = self.pos_to_slot.len() as u32;
        self.rebuild_page_table();
    }

    fn remove_brick(&mut self, pos: BrickPos) {
        let Some(slot) = self.pos_to_slot.remove(&pos) else {
            return;
        };
        self.slots[slot as usize] = None;
        self.free_slots.push(slot);
        self.brick_count = self.pos_to_slot.len() as u32;
        self.rebuild_page_table();
    }

    fn rebuild_page_table(&mut self) {
        self.page_table.fill(0);
        for (&pos, &slot) in &self.pos_to_slot {
            let key = page_hash(pos);
            let mut probe = key;
            for _ in 0..PAGE_TABLE_SIZE {
                let entry = &mut self.page_table[probe];
                if *entry == 0 {
                    *entry = slot + 1;
                    break;
                }
                probe = (probe + 1) & (PAGE_TABLE_SIZE - 1);
            }
        }
    }

    pub fn headers(&self) -> Vec<GpuBrickHeader> {
        let mut out = vec![GpuBrickHeader::default(); MAX_RESIDENT_BRICKS as usize];
        for (slot, maybe) in self.slots.iter().enumerate() {
            if let Some(record) = maybe {
                out[slot] = GpuBrickHeader::from_record(record);
            }
        }
        out
    }

    pub fn cells_flat(&self) -> Vec<u32> {
        let mut words = vec![0u32; MAX_RESIDENT_BRICKS as usize * (BRICK_VOXELS / 2)];
        for (slot, maybe) in self.slots.iter().enumerate() {
            let Some(record) = maybe else {
                continue;
            };
            let base = slot * (BRICK_VOXELS / 2);
            for i in 0..BRICK_VOXELS / 2 {
                let lo = record.cells[i * 2] as u32;
                let hi = record.cells[i * 2 + 1] as u32;
                words[base + i] = lo | (hi << 16);
            }
        }
        words
    }

    pub fn page_table(&self) -> &[u32] {
        &self.page_table
    }

    pub fn has_brick(&self, pos: BrickPos) -> bool {
        self.pos_to_slot.contains_key(&pos)
    }

    pub fn record_at(&self, pos: BrickPos) -> Option<&GpuBrickRecord> {
        let slot = self.pos_to_slot.get(&pos)?;
        self.slots[*slot as usize].as_ref()
    }

    pub fn column_grid(&self) -> &ColumnSkipGrid {
        &self.column_grid
    }

    fn rebuild_column_grid(&mut self) {
        self.column_grid = ColumnSkipGrid::from_bricks(
            self.slots
                .iter()
                .filter_map(|slot| slot.as_ref().map(|r| (r.pos, &r.mask))),
        );
    }

    /// Reads a cell through the same lookup path the shader uses (tests).
    pub fn cell_at_voxel(&self, voxel: voxel_bricks::VoxelPos) -> Option<BlockId> {
        let brick_pos = voxel.brick();
        let slot = self.pos_to_slot.get(&brick_pos)?;
        let record = self.slots[*slot as usize].as_ref()?;
        let index = voxel.index_in_brick();
        if !record.mask.get(index) {
            return None;
        }
        Some(record.cells[index])
    }
}

fn page_hash(pos: BrickPos) -> usize {
    (mix3_page(pos.x, pos.y, pos.z) as usize) & (PAGE_TABLE_SIZE - 1)
}

impl Default for ResidentBricks {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_bricks::{BrickPos, VoxelPos};

    #[test]
    fn gpu_brick_header_matches_wgsl_112_bytes() {
        // pos(16) + mask(64) + aabb_min(16) + aabb_max(16) — synced since WP-E07.
        assert_eq!(std::mem::size_of::<GpuBrickHeader>(), 112);
    }

    #[test]
    fn drain_and_resident_round_trip() {
        let mut map = BrickMap::new();
        map.set(VoxelPos::new(1, 0, 2), 3);
        let batch = drain_upload_batch(&mut map);
        assert_eq!(batch.updates.len(), 1);
        let mut res = ResidentBricks::new();
        res.apply_batch(&batch);
        assert_eq!(res.brick_count, 1);
        assert_eq!(res.cell_at_voxel(VoxelPos::new(1, 0, 2)), Some(3));
        map.set(VoxelPos::new(1, 0, 2), 0);
        let batch = drain_upload_batch(&mut map);
        res.apply_batch(&batch);
        assert_eq!(res.brick_count, 0);
    }

    #[test]
    fn page_hash_matches_wgsl_mix3_vectors() {
        let vectors = [
            ([0, 0, 0], 0u32),
            ([0, 0, -3], 3_170_661_393u32),
            ([0, 0, -2], 3_545_490_381u32),
            ([15, 0, 12], 2_880_860_849u32),
            ([-7, 1, -1], 588_819_463u32),
        ];
        for (xyz, expected) in vectors {
            let h = mix3_page(xyz[0], xyz[1], xyz[2]);
            assert_eq!(h, expected, "mix3_page{xyz:?}");
            assert_eq!(
                page_hash(BrickPos::new(xyz[0], xyz[1], xyz[2])),
                (expected as usize) & (PAGE_TABLE_SIZE - 1)
            );
        }
    }
}
