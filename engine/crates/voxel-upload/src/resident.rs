//! CPU-side resident brick atlas + page table (mirrors GPU buffers).

use std::collections::HashMap;

use voxel_blocks::BlockId;
use voxel_bricks::{BRICK_VOXELS, BrickPos};

use crate::batch::{BrickUploadBatch, GpuBrickHeader, GpuBrickRecord};
use crate::limits::brick_payload_bytes;

/// Open-addressing page table size (must match `march.wgsl`).
/// Sized for ~0.5 load at the Stage 1 walkable 4× campus (~12–15 k bricks).
pub const PAGE_TABLE_SIZE: usize = 32_768;

/// Maximum resident bricks for Stage 1 (atlas buffers sized from this).
/// Raised so a ~4×-area walkable pad with soft hills stays fully resident.
pub const MAX_RESIDENT_BRICKS: u32 = 16_384;

/// Page-table mix — **must match** `mix3` in `voxel-march` `shaders/march.wgsl` (32-bit).
///
/// Do not reuse `voxel_bricks`' 64-bit `mix3` here: the shader only has `u32`
/// multiplies. A CPU/GPU hash mismatch empties every `brick_slot` lookup
/// (resident bricks + solid beige frames with no voxels). See blank-render #30.
pub fn mix3_page(x: i32, y: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9);
    h = (h ^ (y as u32)).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (z as u32)).wrapping_mul(0x1656_67B1);
    h ^ (h >> 16)
}

/// Resident set on the CPU side of the render thread; builds page table + buffers.
#[derive(Debug)]
pub struct ResidentBricks {
    slots: Vec<Option<GpuBrickRecord>>,
    pos_to_slot: HashMap<BrickPos, u32>,
    free_slots: Vec<u32>,
    page_table: Vec<u32>,
    pub brick_count: u32,
    /// Cumulative payload bytes applied (HUD).
    pub total_upload_bytes: u64,
    /// Peak simultaneous resident bricks (VRAM growth tests).
    pub peak_brick_count: u32,
}

impl ResidentBricks {
    pub fn new() -> Self {
        Self {
            slots: vec![None; MAX_RESIDENT_BRICKS as usize],
            pos_to_slot: HashMap::new(),
            free_slots: (0..MAX_RESIDENT_BRICKS).rev().collect(),
            page_table: vec![0; PAGE_TABLE_SIZE],
            brick_count: 0,
            total_upload_bytes: 0,
            peak_brick_count: 0,
        }
    }

    /// Estimated resident VRAM for the atlas slots in use (not the full reserved buffers).
    pub fn estimated_resident_bytes(&self) -> u64 {
        self.brick_count as u64 * brick_payload_bytes()
    }

    /// Reserved GPU atlas footprint (fixed buffer sizes).
    pub fn reserved_atlas_bytes(&self) -> u64 {
        crate::limits::atlas_total_bytes()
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
        self.peak_brick_count = self.peak_brick_count.max(self.brick_count);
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
                "voxel-upload: MAX_RESIDENT_BRICKS ({MAX_RESIDENT_BRICKS}) full; dropped {:?}",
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

    /// Iterates resident `(pos, mask)` pairs (E07 column/skip rebuild).
    pub fn iter_masks(&self) -> impl Iterator<Item = (BrickPos, &voxel_bricks::BrickMask)> + '_ {
        self.slots
            .iter()
            .filter_map(|slot| slot.as_ref().map(|r| (r.pos, &r.mask)))
    }

    pub fn free_slot_count(&self) -> usize {
        self.free_slots.len()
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

pub fn page_hash(pos: BrickPos) -> usize {
    (mix3_page(pos.x, pos.y, pos.z) as usize) & (PAGE_TABLE_SIZE - 1)
}

impl Default for ResidentBricks {
    fn default() -> Self {
        Self::new()
    }
}
