//! CPU-side resident brick atlas + page table (mirrors GPU buffers).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use voxel_blocks::BlockId;
use voxel_bricks::{BRICK_VOXELS, BrickPos};

use crate::batch::{BrickUploadBatch, GpuBrickHeader, GpuBrickRecord};
use crate::hash::FastMap;
use crate::limits::brick_payload_bytes;

/// Initial (minimum) open-addressing page-table size. The live table grows by
/// doubling to keep load ≤ 0.5; the shader reads the live mask from uniforms.
pub const PAGE_TABLE_SIZE: usize = 65_536;

/// Hard ceiling on resident bricks (atlas buffers grow on demand up to this).
/// 4 M bricks = 2 GiB of cells, split into 16 [`ATLAS_PART_BRICKS`] parts
/// (128 MiB each). The expanded farm streams a camera window under this cap.
pub const MAX_RESIDENT_BRICKS: u32 = 1 << 22;

/// Number of 128 MiB cell bindings that cover [`MAX_RESIDENT_BRICKS`].
pub const ATLAS_CELL_PARTS: usize = 16;

/// GPU cells are one byte per cube (block ids < 256; the shader's colour table
/// has 256 entries), packed four to a `u32` word.
pub const CELL_WORDS_PER_BRICK: usize = BRICK_VOXELS / 4;

/// The shader probes at most this many page-table slots per lookup; the CPU
/// grows the table whenever an insert would need more (else bricks vanish on
/// the GPU in brick-shaped holes).
pub const MAX_PAGE_PROBES: usize = 64;

/// Bricks per GPU cell buffer: 128 MiB, the portable Vulkan minimum for one
/// storage binding (lavapipe and some drivers cap there). The shader binds
/// four parts.
pub const ATLAS_PART_BRICKS: usize = 1 << 18;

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
#[derive(Debug, Clone)]
pub struct ResidentBricks {
    /// Slot → record. Grows on demand (low slots are reused first).
    slots: Vec<Option<GpuBrickRecord>>,
    pos_to_slot: FastMap<BrickPos, u32>,
    /// Freed slots, lowest first: streamed adds fill holes in slot order,
    /// so the render thread writes them as a few contiguous runs.
    free_slots: BinaryHeap<Reverse<u32>>,
    page_table: Vec<u32>,
    pub brick_count: u32,
    /// Cumulative payload bytes applied (HUD).
    pub total_upload_bytes: u64,
    /// Peak simultaneous resident bricks (VRAM growth tests).
    pub peak_brick_count: u32,
    /// Slots whose header/cells changed since [`Self::take_dirty`].
    dirty_slots: Vec<u32>,
    /// Whole page table must be rewritten (resize / rebuild).
    page_dirty: bool,
    /// Page-table entries changed since [`Self::take_dirty`] (when the
    /// whole table is not already dirty).
    page_dirty_entries: Vec<u32>,
    /// Keep CPU cell copies after upload (see [`Self::set_retain_cells`]).
    retain_cells: bool,
}

/// What changed since the last GPU flush ([`ResidentBricks::take_dirty`]).
#[derive(Debug, Clone, Default)]
pub struct ResidentDirty {
    /// Slots to rewrite (header + cells), sorted and deduplicated.
    pub slots: Vec<u32>,
    /// Rewrite the whole page table.
    pub page_table: bool,
    /// Otherwise: page-table entries to rewrite, sorted and deduplicated.
    pub page_entries: Vec<u32>,
}

impl ResidentBricks {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            pos_to_slot: FastMap::default(),
            free_slots: BinaryHeap::new(),
            page_table: vec![0; PAGE_TABLE_SIZE],
            brick_count: 0,
            total_upload_bytes: 0,
            peak_brick_count: 0,
            dirty_slots: Vec::new(),
            page_dirty: true,
            page_dirty_entries: Vec::new(),
            retain_cells: true,
        }
    }

    /// Estimated resident VRAM for the atlas slots in use (not the full reserved buffers).
    pub fn estimated_resident_bytes(&self) -> u64 {
        self.brick_count as u64 * brick_payload_bytes()
    }

    /// Ceiling GPU atlas footprint (see [`MAX_RESIDENT_BRICKS`]).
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
        self.finish_batch(batch.upload_bytes);
        uploads
    }

    /// [`Self::apply_batch`] that moves the records instead of cloning them
    /// (the render thread owns the batches it receives).
    pub fn apply_batch_owned(&mut self, batch: BrickUploadBatch) -> u32 {
        let mut uploads = 0u32;
        for update in batch.updates {
            if update.removed {
                self.remove_brick(update.pos);
            } else if let Some(record) = update.record {
                self.upsert_brick(record);
                uploads += 1;
            }
        }
        self.finish_batch(batch.upload_bytes);
        uploads
    }

    fn finish_batch(&mut self, upload_bytes: u64) {
        self.total_upload_bytes += upload_bytes;
        self.peak_brick_count = self.peak_brick_count.max(self.brick_count);
        // Many scattered entry writes cost more than one table write.
        if self.page_dirty_entries.len() > self.page_table.len() / 8 {
            self.page_dirty = true;
            self.page_dirty_entries.clear();
        }
    }

    fn slot_index(&mut self) -> Option<u32> {
        if let Some(Reverse(slot)) = self.free_slots.pop() {
            return Some(slot);
        }
        let next = self.slots.len() as u32;
        if next >= MAX_RESIDENT_BRICKS {
            return None;
        }
        self.slots.push(None);
        Some(next)
    }

    fn upsert_brick(&mut self, record: GpuBrickRecord) {
        if let Some(&slot) = self.pos_to_slot.get(&record.pos) {
            // Same position, same slot: the page table is unchanged.
            self.slots[slot as usize] = Some(record);
            self.dirty_slots.push(slot);
            return;
        }
        let Some(slot) = self.slot_index() else {
            log::warn!(
                "voxel-upload: MAX_RESIDENT_BRICKS ({MAX_RESIDENT_BRICKS}) full; dropped {:?}",
                record.pos
            );
            return;
        };
        let pos = record.pos;
        self.pos_to_slot.insert(pos, slot);
        self.slots[slot as usize] = Some(record);
        self.brick_count = self.pos_to_slot.len() as u32;
        self.dirty_slots.push(slot);
        if self.pos_to_slot.len() * 2 > self.page_table.len() || !self.page_insert(pos, slot) {
            self.grow_page_table();
        }
    }

    /// Frees the brick's slot and deletes its page-table entry in place
    /// (backward-shift deletion keeps every other entry reachable within
    /// its probe bound, so no table rebuild). Returns true when resident.
    fn remove_brick(&mut self, pos: BrickPos) -> bool {
        let Some(slot) = self.pos_to_slot.remove(&pos) else {
            return false;
        };
        self.slots[slot as usize] = None;
        self.free_slots.push(Reverse(slot));
        self.brick_count = self.pos_to_slot.len() as u32;
        self.page_remove(pos, slot);
        true
    }

    fn mark_page_entry(&mut self, index: usize) {
        if !self.page_dirty {
            self.page_dirty_entries.push(index as u32);
        }
    }

    /// Linear-probing delete with backward shift: later entries of the same
    /// cluster move into the hole when their home slot allows it.
    fn page_remove(&mut self, pos: BrickPos, slot: u32) {
        let mask = self.page_mask();
        let want = slot + 1;
        let mut i = (mix3_page(pos.x, pos.y, pos.z) as usize) & mask;
        let mut found = false;
        for _ in 0..self.page_table.len() {
            let entry = self.page_table[i];
            if entry == want {
                found = true;
                break;
            }
            if entry == 0 {
                break;
            }
            i = (i + 1) & mask;
        }
        if !found {
            // Should not happen; keep the table consistent regardless.
            self.rebuild_page_table();
            return;
        }
        self.page_table[i] = 0;
        self.mark_page_entry(i);
        let mut j = i;
        loop {
            j = (j + 1) & mask;
            let entry = self.page_table[j];
            if entry == 0 {
                break;
            }
            let Some(Some(record)) = self.slots.get((entry - 1) as usize) else {
                continue;
            };
            let p = record.pos;
            let home = (mix3_page(p.x, p.y, p.z) as usize) & mask;
            // Move when the hole lies on the probe path home..=j.
            if (j.wrapping_sub(home) & mask) >= (j.wrapping_sub(i) & mask) {
                self.page_table[i] = entry;
                self.page_table[j] = 0;
                self.mark_page_entry(i);
                self.mark_page_entry(j);
                i = j;
            }
        }
    }

    fn page_mask(&self) -> usize {
        self.page_table.len() - 1
    }

    /// Places `pos`; false when it would sit further than [`MAX_PAGE_PROBES`]
    /// from its home slot (caller grows the table).
    fn page_insert(&mut self, pos: BrickPos, slot: u32) -> bool {
        let mask = self.page_mask();
        let mut probe = (mix3_page(pos.x, pos.y, pos.z) as usize) & mask;
        for _ in 0..MAX_PAGE_PROBES {
            let entry = &mut self.page_table[probe];
            if *entry == 0 {
                *entry = slot + 1;
                self.mark_page_entry(probe);
                return true;
            }
            probe = (probe + 1) & mask;
        }
        false
    }

    /// Rebuilds in place; doubles the table until every entry is reachable
    /// within [`MAX_PAGE_PROBES`].
    fn rebuild_page_table(&mut self) {
        let entries: Vec<(BrickPos, u32)> =
            self.pos_to_slot.iter().map(|(&p, &s)| (p, s)).collect();
        self.page_dirty = true;
        self.page_dirty_entries.clear();
        loop {
            self.page_table.fill(0);
            if entries
                .iter()
                .all(|&(pos, slot)| self.page_insert(pos, slot))
            {
                break;
            }
            let doubled = self.page_table.len() * 2;
            self.page_table = vec![0; doubled];
        }
        self.page_dirty = true;
    }

    fn grow_page_table(&mut self) {
        let doubled = self.page_table.len() * 2;
        self.page_table = vec![0; doubled];
        self.rebuild_page_table();
    }

    /// One past the highest slot ever handed out: GPU buffers must hold this many.
    /// Whether `slot` holds a brick. A freed slot is unreachable from the
    /// page table, so the GPU copy of it never needs rewriting.
    pub fn is_occupied(&self, slot: u32) -> bool {
        matches!(self.slots.get(slot as usize), Some(Some(_)))
    }

    pub fn slot_high_water(&self) -> usize {
        self.slots.len()
    }

    /// Drains what changed since the last call (for incremental GPU writes).
    pub fn take_dirty(&mut self) -> ResidentDirty {
        let mut slots = std::mem::take(&mut self.dirty_slots);
        slots.sort_unstable();
        slots.dedup();
        let mut page_entries = std::mem::take(&mut self.page_dirty_entries);
        page_entries.sort_unstable();
        page_entries.dedup();
        let page_table = std::mem::take(&mut self.page_dirty);
        if page_table {
            page_entries.clear();
        }
        ResidentDirty {
            slots,
            page_table,
            page_entries,
        }
    }

    /// GPU header for one slot (default/zero when free).
    pub fn header_at(&self, slot: u32) -> GpuBrickHeader {
        self.slots
            .get(slot as usize)
            .and_then(Option::as_ref)
            .map(GpuBrickHeader::from_record)
            .unwrap_or_default()
    }

    /// Packed cells for one slot ([`CELL_WORDS_PER_BRICK`] words; zero when free).
    pub fn cells_at(&self, slot: u32) -> Vec<u32> {
        let mut words = vec![0u32; CELL_WORDS_PER_BRICK];
        if let Some(Some(record)) = self.slots.get(slot as usize)
            && let Some(cells) = &record.cells
        {
            pack_cells(cells, &mut words);
        }
        words
    }

    pub fn headers(&self) -> Vec<GpuBrickHeader> {
        self.headers_upto(self.slots.len())
    }

    /// Headers for slots `start..end` (free slots are zero headers).
    pub fn headers_range(&self, start: usize, end: usize) -> Vec<GpuBrickHeader> {
        let end = end.min(self.slots.len());
        let start = start.min(end);
        self.slots[start..end]
            .iter()
            .map(|maybe| {
                maybe
                    .as_ref()
                    .map(GpuBrickHeader::from_record)
                    .unwrap_or_default()
            })
            .collect()
    }

    /// Headers for slots `0..end` (see [`Self::slot_high_water`]).
    pub fn headers_upto(&self, end: usize) -> Vec<GpuBrickHeader> {
        let end = end.min(self.slots.len());
        self.slots[..end]
            .iter()
            .map(|maybe| {
                maybe
                    .as_ref()
                    .map(GpuBrickHeader::from_record)
                    .unwrap_or_default()
            })
            .collect()
    }

    pub fn cells_flat(&self) -> Vec<u32> {
        self.cells_flat_upto(self.slots.len())
    }

    /// Packed cells for slots `0..end` (see [`Self::slot_high_water`]).
    pub fn cells_flat_upto(&self, end: usize) -> Vec<u32> {
        self.cells_flat_range(0, end)
    }

    /// Packed cells for slots `start..end` (one GPU part at a time).
    pub fn cells_flat_range(&self, start: usize, end: usize) -> Vec<u32> {
        let end = end.min(self.slots.len());
        let start = start.min(end);
        let mut words = vec![0u32; (end - start) * CELL_WORDS_PER_BRICK];
        for (i, maybe) in self.slots[start..end].iter().enumerate() {
            if let Some(cells) = maybe.as_ref().and_then(|r| r.cells.as_ref()) {
                let base = i * CELL_WORDS_PER_BRICK;
                pack_cells(cells, &mut words[base..base + CELL_WORDS_PER_BRICK]);
            }
        }
        words
    }

    /// Live page table (length is a power of two ≥ [`PAGE_TABLE_SIZE`]).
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

    /// Whether slots keep their CPU cell copy after [`Self::release_cells`].
    pub fn retain_cells(&self) -> bool {
        self.retain_cells
    }

    /// `false`: the renderer drops each slot's 512-byte CPU cell copy once
    /// it is on the GPU (≈ 1.2 GB saved for a 2.2 M-brick farm). The GPU
    /// atlas is then the only copy, so writes must cover exactly the dirty
    /// slots. CPU reference tracing needs `true` (the default).
    pub fn set_retain_cells(&mut self, retain: bool) {
        self.retain_cells = retain;
    }

    /// Drops the CPU cells of `slots` (no-op while retaining).
    pub fn release_cells(&mut self, slots: &[u32]) {
        if self.retain_cells {
            return;
        }
        for &slot in slots {
            if let Some(Some(record)) = self.slots.get_mut(slot as usize) {
                record.cells = None;
            }
        }
    }

    /// Slots still available under [`MAX_RESIDENT_BRICKS`].
    pub fn free_slot_count(&self) -> usize {
        MAX_RESIDENT_BRICKS as usize - self.brick_count as usize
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
        Some(u16::from(record.cells.as_ref()?[index]))
    }
}

/// Four 8-bit block ids per word, cube `4i` in the low byte.
fn pack_cells(cells: &[u8; BRICK_VOXELS], out: &mut [u32]) {
    for (i, word) in out.iter_mut().enumerate().take(CELL_WORDS_PER_BRICK) {
        let c = &cells[i * 4..i * 4 + 4];
        *word = u32::from(c[0])
            | (u32::from(c[1]) << 8)
            | (u32::from(c[2]) << 16)
            | (u32::from(c[3]) << 24);
    }
}

/// Minimum-table slot for `pos` (live tables use their own, larger mask).
pub fn page_hash(pos: BrickPos) -> usize {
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
    use crate::batch::{BrickGpuUpdate, GpuBrickRecord};
    use voxel_bricks::BrickMask;

    fn record(pos: BrickPos) -> GpuBrickRecord {
        let mut cells = [0u8; BRICK_VOXELS];
        cells[0] = 1;
        let mut mask = BrickMask::EMPTY;
        mask.set(0, true);
        GpuBrickRecord {
            pos,
            revision: 1,
            summary: crate::batch::brick_summary(&mask, &cells),
            mask,
            cells: Some(Box::new(cells)),
        }
    }

    /// Shader-style lookup: probe from home until an empty entry.
    fn lookup(r: &ResidentBricks, pos: BrickPos) -> Option<u32> {
        let table = r.page_table();
        let mask = table.len() - 1;
        let mut probe = (mix3_page(pos.x, pos.y, pos.z) as usize) & mask;
        for _ in 0..MAX_PAGE_PROBES {
            let e = table[probe];
            if e == 0 {
                return None;
            }
            if r.slots[(e - 1) as usize].as_ref().map(|r| r.pos) == Some(pos) {
                return Some(e - 1);
            }
            probe = (probe + 1) & mask;
        }
        None
    }

    #[test]
    fn deletes_keep_every_brick_reachable_without_rebuilds() {
        let mut r = ResidentBricks::new();
        let mut state = 99u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut live: Vec<BrickPos> = Vec::new();
        for round in 0..40 {
            let mut updates = Vec::new();
            for _ in 0..1500 {
                let v = next();
                let pos = BrickPos::new(
                    (v % 97) as i32 - 48,
                    ((v >> 8) % 7) as i32,
                    ((v >> 16) % 89) as i32 - 44,
                );
                updates.push(BrickGpuUpdate {
                    pos,
                    removed: false,
                    record: Some(record(pos)),
                });
            }
            // Remove roughly half of what is live.
            for (i, &pos) in live.iter().enumerate() {
                if (i as u64 + round).is_multiple_of(2) {
                    updates.push(BrickGpuUpdate {
                        pos,
                        removed: true,
                        record: None,
                    });
                }
            }
            r.apply_batch_owned(BrickUploadBatch {
                updates,
                upload_bytes: 0,
            });
            let _ = r.take_dirty();
            live = r.pos_to_slot.keys().copied().collect();
            for &pos in &live {
                assert_eq!(lookup(&r, pos), r.pos_to_slot.get(&pos).copied(), "{pos:?}");
            }
            let used = r.page_table().iter().filter(|&&e| e != 0).count();
            assert_eq!(used, live.len());
        }
    }

    #[test]
    fn small_edits_report_page_entries_not_whole_table() {
        let mut r = ResidentBricks::new();
        let a = BrickPos::new(1, 2, 3);
        r.apply_batch_owned(BrickUploadBatch {
            updates: vec![BrickGpuUpdate {
                pos: a,
                removed: false,
                record: Some(record(a)),
            }],
            upload_bytes: 0,
        });
        let first = r.take_dirty();
        assert!(first.page_table, "fresh table uploads whole");
        let b = BrickPos::new(4, 5, 6);
        r.apply_batch_owned(BrickUploadBatch {
            updates: vec![
                BrickGpuUpdate {
                    pos: b,
                    removed: false,
                    record: Some(record(b)),
                },
                BrickGpuUpdate {
                    pos: a,
                    removed: true,
                    record: None,
                },
            ],
            upload_bytes: 0,
        });
        let d = r.take_dirty();
        assert!(!d.page_table);
        assert!(!d.page_entries.is_empty() && d.page_entries.len() <= 4);
        assert_eq!(lookup(&r, b), Some(r.pos_to_slot[&b]));
        assert_eq!(lookup(&r, a), None);
    }
}
