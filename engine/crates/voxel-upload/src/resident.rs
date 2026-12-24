//! CPU-side resident brick atlas + page table (mirrors GPU buffers).

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::time::{Duration, Instant};

use voxel_blocks::BlockId;
use voxel_bricks::{BRICK_SIZE, BRICK_VOXELS, BrickPos};

use crate::batch::{BrickUploadBatch, EvictHint, GpuBrickHeader, GpuBrickRecord};
use crate::hash::FastMap;
use crate::limits::brick_payload_bytes;
use crate::stream::column_d2;

/// Initial (minimum) open-addressing page-table size. The live table grows by
/// doubling to keep load ≤ 0.5; the shader reads the live mask from uniforms.
pub const PAGE_TABLE_SIZE: usize = 65_536;

/// Hard ceiling on resident bricks (atlas buffers grow on demand up to this).
/// 4 M bricks = 2 GiB of cells, split into 16 [`ATLAS_PART_BRICKS`] parts
/// (128 MiB each). The expanded farm streams a camera window under this cap.
pub const MAX_RESIDENT_BRICKS: u32 = 1 << 22;

/// Water marks for distance-ranked eviction, as fractions of the capacity
/// (hysteresis): start draining above the high mark, stop at the low mark,
/// so the boundary does not thrash (and the TAAU history stays stable).
pub const EVICT_HIGH_WATER: f32 = 0.85;
pub const EVICT_LOW_WATER: f32 = 0.60;

/// High water in bricks: above this count [`ResidentBricks::maybe_evict`]
/// drains toward the low water. Window budgets (the loader's initial
/// window, live view-distance budgets) must stay at or below it — a
/// window above the mark floods the atlas and the drain then fights the
/// upload, so the loader's "whole window resident" gate can never be met
/// (loading deadlock, found during Phase 3 probing).
pub fn high_water_bricks(capacity: u32) -> usize {
    (capacity as f32 * EVICT_HIGH_WATER) as usize
}

/// Bricks evicted per [`ResidentBricks::maybe_evict`] call: bounded CPU
/// work per tick (a 100 k-brick purge in one call would be a frame scar).
const EVICT_BATCH: u32 = 8_192;

/// Bricks one inline eviction frees when an upsert finds no free slot
/// (T1.2; at most once per applied batch, then rate-limited drops).
const EVICT_INLINE: usize = 1_024;

/// One eviction candidate in the lazy distance heap: the largest key pops
/// first. The key is the velocity-adjusted column distance² stamped when the
/// brick was inserted (see [`ResidentBricks::evict_key`]), so victims behind
/// the movement come out first. `epoch` matches [`ResidentBricks::slot_epoch`]:
/// entries whose slot was freed or recycled are dropped on pop; pinned
/// (in-window) columns go back for later.
#[derive(Debug, Clone, Copy)]
struct EvictCand {
    key: f32,
    slot: u32,
    epoch: u32,
}

impl PartialEq for EvictCand {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.slot == other.slot && self.epoch == other.epoch
    }
}

impl Eq for EvictCand {}

impl PartialOrd for EvictCand {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EvictCand {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key
            .partial_cmp(&other.key)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.slot.cmp(&self.slot))
    }
}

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
    /// Slot ceiling ([`MAX_RESIDENT_BRICKS`]); water marks scale with it.
    capacity: u32,
    /// Bumped whenever a slot is (re)allocated; heap entries whose `epoch`
    /// differs are stale (see [`EvictCand`]).
    slot_epoch: Vec<u32>,
    /// Lazy max-heap of eviction candidates (farthest / behind-movement
    /// first). Stale and pinned entries are filtered on pop.
    evict_heap: BinaryHeap<EvictCand>,
    /// Latest steering from the streamer (see [`EvictHint`]).
    hint: EvictHint,
    /// True between the high- and low-water crossings (once-per-cycle logs).
    evicting: bool,
    /// Evicted positions since the last [`Self::take_evicted`]: the render
    /// wrapper patches its column stacks / skip grid for them.
    evicted_pending: Vec<BrickPos>,
    /// Inline eviction already ran for the current apply batch (T1.2: once
    /// per batch, then rate-limited drops instead of thrashing).
    inline_evict_used: bool,
    /// Rate limit for the "capacity full" drop warning (1/sec).
    drop_warn_at: Option<Instant>,
    /// Bricks dropped because the atlas stayed full after eviction.
    dropped_total: u64,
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
            capacity: MAX_RESIDENT_BRICKS,
            slot_epoch: Vec::new(),
            evict_heap: BinaryHeap::new(),
            hint: EvictHint::default(),
            evicting: false,
            evicted_pending: Vec::new(),
            inline_evict_used: false,
            drop_warn_at: None,
            dropped_total: 0,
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
        self.inline_evict_used = false;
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
        self.inline_evict_used = false;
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
        if next >= self.capacity {
            return None;
        }
        self.slots.push(None);
        self.slot_epoch.push(0);
        Some(next)
    }

    fn upsert_brick(&mut self, record: GpuBrickRecord) {
        if let Some(&slot) = self.pos_to_slot.get(&record.pos) {
            // Same position, same slot: the page table is unchanged.
            self.slots[slot as usize] = Some(record);
            self.dirty_slots.push(slot);
            return;
        }
        let mut slot = self.slot_index();
        if slot.is_none() && !self.inline_evict_used {
            // Atlas full: free slots by distance-ranked eviction before
            // giving up. Once per apply batch — the water-mark drain in
            // [`Self::maybe_evict`] normally keeps this off the hot path.
            self.inline_evict_used = true;
            self.drain_evictions(EVICT_INLINE as u32);
            slot = self.slot_index();
        }
        let Some(slot) = slot else {
            self.note_drop(&record.pos);
            return;
        };
        let pos = record.pos;
        self.pos_to_slot.insert(pos, slot);
        self.slots[slot as usize] = Some(record);
        self.brick_count = self.pos_to_slot.len() as u32;
        self.dirty_slots.push(slot);
        // Eviction candidate: bump the slot epoch so heap entries queued
        // for a previous occupant of this slot are recognised as stale on
        // pop (slot recycling must not evict the new brick twice or miss
        // it).
        let epoch = self.slot_epoch[slot as usize] + 1;
        self.slot_epoch[slot as usize] = epoch;
        self.evict_heap.push(EvictCand {
            key: self.evict_key(pos),
            slot,
            epoch,
        });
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
        self.release_slot(slot);
        true
    }

    /// Frees `slot` (already removed from `pos_to_slot`) and deletes its
    /// page-table entry; shared by removals and eviction.
    fn release_slot(&mut self, slot: u32) {
        let Some(Some(record)) = self.slots.get(slot as usize) else {
            return;
        };
        let pos = record.pos;
        self.slots[slot as usize] = None;
        self.free_slots.push(Reverse(slot));
        self.brick_count = self.pos_to_slot.len() as u32;
        self.page_remove(pos, slot);
    }

    /// Counts a drop and rate-limits the warning to 1/sec: the atlas stayed
    /// full even after inline eviction (e.g. every candidate is pinned).
    fn note_drop(&mut self, pos: &BrickPos) {
        self.dropped_total += 1;
        let now = Instant::now();
        if self
            .drop_warn_at
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
        {
            log::warn!(
                "voxel-upload: capacity ({}) full after eviction; dropped {:?} ({} total)",
                self.capacity,
                pos,
                self.dropped_total
            );
            self.drop_warn_at = Some(now);
        }
    }

    /// Slot ceiling for small-scale tests; water marks scale with it.
    /// Production keeps [`MAX_RESIDENT_BRICKS`]. Shrinking below the
    /// current count makes [`Self::maybe_evict`] drain toward the new
    /// low water.
    pub fn set_capacity(&mut self, capacity: u32) {
        self.capacity = capacity.max(1);
    }

    /// Current slot ceiling (see [`Self::set_capacity`]).
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// Bricks dropped because the atlas stayed full after eviction (T1.2
    /// counter; the warning itself is rate-limited).
    pub fn dropped_brick_count(&self) -> u64 {
        self.dropped_total
    }

    /// Latest eviction steering (see [`EvictHint`]); the render wrapper
    /// stamps it from every batch before applying.
    pub fn set_evict_hint(&mut self, hint: EvictHint) {
        self.hint = hint;
    }

    /// Velocity-adjusted eviction key for `pos` under the current hint:
    /// column distance² minus the movement-aligned term, so bricks behind
    /// the camera score highest (evicted first) and driving forward does
    /// not evict-then-immediately-refetch. Without window info the key is
    /// the plain distance².
    fn evict_key(&self, pos: BrickPos) -> f32 {
        let d2 = column_d2(pos.x, pos.z, self.hint.focus) as f32;
        if self.hint.window_r2 <= 0.0 {
            return d2;
        }
        let v = self.hint.velocity;
        let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
        if !len.is_finite() || len <= f32::EPSILON {
            return d2;
        }
        let half = BRICK_SIZE as f32 * 0.5;
        let cx = pos.x as f32 * BRICK_SIZE as f32 + half;
        let cz = pos.z as f32 * BRICK_SIZE as f32 + half;
        let ahead = ((cx - self.hint.focus[0]) * v[0] + (cz - self.hint.focus[1]) * v[1]) / len;
        let radius = (self.hint.window_r2 as f32).sqrt();
        d2 - ahead * radius
    }

    /// Water-mark drain (T1.2): above [`EVICT_HIGH_WATER`] of capacity,
    /// evict distance-ranked bricks down toward [`EVICT_LOW_WATER`], at most
    /// [`EVICT_BATCH`] per call. The hysteresis keeps the boundary from
    /// thrashing (and the TAAU history stable); each crossing logs once.
    pub fn maybe_evict(&mut self) {
        let hi = high_water_bricks(self.capacity);
        let lo = (self.capacity as f32 * EVICT_LOW_WATER) as usize;
        let count = self.brick_count as usize;
        if !self.evicting {
            if count <= hi {
                return;
            }
            self.evicting = true;
            log::info!(
                "voxel-upload: resident {count} above high water {hi}/{}; draining toward {lo}",
                self.capacity
            );
        } else if count <= lo {
            self.evicting = false;
            log::info!("voxel-upload: resident {count} drained to low water {lo}; eviction idle");
            return;
        }
        // Drain toward the low water only, bounded by the per-call budget:
        // one call must not empty the heap past hysteresis.
        let want = (count - lo.min(count)) as u32;
        self.drain_evictions(want.min(EVICT_BATCH));
    }

    /// Evicts up to `budget` bricks — farthest / most behind-movement
    /// first — and returns how many went. Pinned (in-window) and stale
    /// entries are skipped; the pop budget (≈4×budget + 128) bounds the
    /// wasted pops when most candidates are pinned.
    fn drain_evictions(&mut self, budget: u32) -> u32 {
        let window_r2 = self.hint.window_r2;
        let mut evicted = 0u32;
        let pop_budget = budget.saturating_mul(4).saturating_add(128);
        for _ in 0..pop_budget {
            if evicted >= budget {
                break;
            }
            let Some(cand) = self.evict_heap.pop() else {
                break;
            };
            let occupied = matches!(self.slots.get(cand.slot as usize), Some(Some(_)))
                && cand.epoch == self.slot_epoch[cand.slot as usize];
            if !occupied {
                continue; // stale: slot freed or recycled
            }
            if window_r2 > 0.0 {
                let d2 = self.slots[cand.slot as usize]
                    .as_ref()
                    .map_or(f64::MAX, |r| {
                        column_d2(r.pos.x, r.pos.z, self.hint.focus) as f64
                    });
                if d2 < window_r2 {
                    // In-window: `restream` only queues columns that enter
                    // the window, so evicting this brick would leave a hole
                    // nothing refills. Keep it pinned.
                    self.evict_heap.push(cand);
                    continue;
                }
            }
            self.evict_slot(cand.slot);
            evicted += 1;
        }
        evicted
    }

    /// Evicts one candidate slot (page-table delete via
    /// [`Self::release_slot`]) and queues it for the render wrapper's
    /// column patching.
    fn evict_slot(&mut self, slot: u32) {
        let Some(Some(record)) = self.slots.get(slot as usize) else {
            return;
        };
        let pos = record.pos;
        self.pos_to_slot.remove(&pos);
        self.release_slot(slot);
        self.evicted_pending.push(pos);
    }

    /// Drains positions evicted since the last call (the render wrapper
    /// patches its column stacks / skip grid for them).
    pub fn take_evicted(&mut self) -> Vec<BrickPos> {
        std::mem::take(&mut self.evicted_pending)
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

    /// Slots still available under the capacity ([`Self::set_capacity`]).
    pub fn free_slot_count(&self) -> usize {
        self.capacity.saturating_sub(self.brick_count) as usize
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
                hint: Default::default(),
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
            hint: Default::default(),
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
            hint: Default::default(),
        });
        let d = r.take_dirty();
        assert!(!d.page_table);
        assert!(!d.page_entries.is_empty() && d.page_entries.len() <= 4);
        assert_eq!(lookup(&r, b), Some(r.pos_to_slot[&b]));
        assert_eq!(lookup(&r, a), None);
    }

    fn batch_of(positions: &[BrickPos]) -> BrickUploadBatch {
        BrickUploadBatch {
            updates: positions
                .iter()
                .map(|&pos| BrickGpuUpdate {
                    pos,
                    removed: false,
                    record: Some(record(pos)),
                })
                .collect(),
            upload_bytes: 0,
            hint: Default::default(),
        }
    }

    /// T1.7 hysteresis: 1000 synthetic inserts across the high water must
    /// drain exactly to the low water and then go idle — no oscillation in
    /// the [lo, hi] band, one latch per crossing (the TAAU history stays
    /// stable while the resident count breathes around the marks).
    #[test]
    fn water_marks_drain_once_and_stay_idle_in_the_band() {
        const COUNT: u32 = 1_000;
        let mut r = ResidentBricks::new();
        r.set_capacity(COUNT);
        let hi = (COUNT as f32 * EVICT_HIGH_WATER) as usize;
        let lo = (COUNT as f32 * EVICT_LOW_WATER) as usize;
        assert_eq!((hi, lo), (850, 600));

        // Phase A/B: 851 inserts (≤ capacity, so no inline eviction) over a
        // 40×22 column patch. One brick over the high water latches the
        // drain; a single call empties it to the low water (want 251 <
        // EVICT_BATCH).
        let near: Vec<BrickPos> = (0..851)
            .map(|i| BrickPos::new(i % 40 - 20, 0, i / 40 - 12))
            .collect();
        r.apply_batch_owned(batch_of(&near[..hi]));
        r.maybe_evict();
        r.maybe_evict();
        assert_eq!(r.brick_count as usize, hi, "drain below high water");
        assert!(r.take_evicted().is_empty());
        r.apply_batch_owned(batch_of(&near[hi..]));
        r.maybe_evict();
        assert_eq!(r.brick_count as usize, lo);
        let evicted = r.take_evicted();
        assert_eq!(evicted.len(), hi + 1 - lo);
        for &pos in &evicted {
            assert!(!r.has_brick(pos));
            assert!(lookup(&r, pos).is_none(), "{pos:?} still probes");
        }
        // Idle again: repeated calls evict nothing more.
        r.maybe_evict();
        r.maybe_evict();
        assert_eq!(r.brick_count as usize, lo);
        assert!(r.take_evicted().is_empty());

        // The band: 200 fresh inserts (still under the high water) are
        // accepted without a drain.
        let fresh: Vec<BrickPos> = (0..251)
            .map(|i| BrickPos::new(100 + i % 51, 0, i / 51))
            .collect();
        r.apply_batch_owned(batch_of(&fresh[..200]));
        assert_eq!(r.brick_count as usize, lo + 200);
        r.maybe_evict();
        assert_eq!(r.brick_count as usize, lo + 200, "drain inside the band");

        // Over the mark again: a fresh latch drains to the low water — and
        // because the fresh patch sits far past the near one, the drain
        // takes exactly the fresh columns (farthest-first, at scale).
        r.apply_batch_owned(batch_of(&fresh[200..]));
        assert_eq!(r.brick_count as usize, hi + 1);
        r.maybe_evict();
        assert_eq!(r.brick_count as usize, lo);
        let evicted = r.take_evicted();
        assert_eq!(evicted.len(), hi + 1 - lo);
        let mut expected = fresh.clone();
        expected.sort();
        let mut got = evicted;
        got.sort();
        assert_eq!(got, expected);

        // Every survivor (the near survivors of the first drain) still
        // probes through the shader's rule; nothing was dropped.
        let residents: Vec<BrickPos> = r.iter_masks().map(|(pos, _)| pos).collect();
        assert_eq!(residents.len(), lo);
        for pos in residents {
            assert!(near.contains(&pos), "{pos:?} is not a near survivor");
            assert!(lookup(&r, pos).is_some(), "{pos:?} unreachable");
        }
        assert_eq!(r.dropped_brick_count(), 0);
    }

    /// T1.7 eviction order: the water-mark drain takes the bricks farthest
    /// from the focus first and leaves the near ring resident; every
    /// evicted position probes as empty afterwards.
    #[test]
    fn evict_farthest_first_and_keep_the_near_ring() {
        let mut r = ResidentBricks::new();
        r.set_capacity(100); // hi = 85, lo = 60
        let positions: Vec<BrickPos> = (0..100).map(|x| BrickPos::new(x, 0, 0)).collect();
        r.apply_batch_owned(batch_of(&positions));
        assert_eq!(r.brick_count, 100);
        // No window: every brick is a candidate, ranked by distance².
        r.set_evict_hint(EvictHint::default());
        r.maybe_evict();
        assert_eq!(r.brick_count, 60);
        let evicted = r.take_evicted();
        assert_eq!(evicted.len(), 40);
        let mut expected: Vec<BrickPos> = (60..100).map(|x| BrickPos::new(x, 0, 0)).collect();
        expected.sort();
        let mut got = evicted.clone();
        got.sort();
        assert_eq!(got, expected);
        for x in 0..60 {
            let pos = BrickPos::new(x, 0, 0);
            assert!(
                r.has_brick(pos),
                "{pos:?} evicted while nearer bricks stayed"
            );
            assert!(lookup(&r, pos).is_some());
        }
        for &pos in &evicted {
            assert!(lookup(&r, pos).is_none(), "{pos:?} still probes");
        }
        assert_eq!(r.dropped_brick_count(), 0);
    }

    /// T1.7 velocity prefetch: with the window moving forward, the brick
    /// behind the focus outranks its ahead twin of the same distance and
    /// leaves first — driving forward must not evict-then-refetch the road
    /// ahead. A/B against a zero-velocity run: pure distance² would evict
    /// the ahead twin first (59536 > 55696), the velocity term flips it.
    #[test]
    fn eviction_prefers_bricks_behind_the_movement() {
        let xs = [
            BrickPos::new(-30, 0, 0),
            BrickPos::new(30, 0, 0),
            BrickPos::new(5, 0, 0),
        ];
        let pinned = [
            BrickPos::new(-1, 0, 0),
            BrickPos::new(0, 0, 0),
            BrickPos::new(1, 0, 0),
        ];
        let run = |velocity: [f32; 2]| {
            let mut r = ResidentBricks::new();
            r.set_capacity(6); // hi = 5, lo = 3
            // Keys are stamped at insert time (the lazy heap never
            // restamps), so the hint must precede the batch — the game's
            // wrapper stamps it from every batch for the same reason.
            // Window radius 20 cubes: the three pinned columns (centre
            // d² ≤ 144) stay; the rest are candidates.
            r.set_evict_hint(EvictHint {
                focus: [0.0, 0.0],
                velocity,
                window_r2: 400.0,
            });
            let mut all = xs.to_vec();
            all.extend_from_slice(&pinned);
            r.apply_batch_owned(batch_of(&all));
            r.maybe_evict();
            assert_eq!(r.brick_count, 3, "drain must reach the low water");
            for &pos in &pinned {
                assert!(r.has_brick(pos), "pinned {pos:?} evicted");
            }
            r.take_evicted()
        };
        // Driving +x: key = d² − ahead·radius puts x = −30 (behind) above
        // x = +30 (ahead) despite the smaller plain distance.
        let moving = run([1.0, 0.0]);
        assert_eq!(
            moving[0],
            BrickPos::new(-30, 0, 0),
            "behind brick left first"
        );
        assert_eq!(moving[1], BrickPos::new(30, 0, 0));
        // Standing still: plain distance² puts the ahead twin first.
        let still = run([0.0, 0.0]);
        assert_eq!(
            still[0],
            BrickPos::new(30, 0, 0),
            "distance ranking flipped"
        );
        assert_eq!(still[1], BrickPos::new(-30, 0, 0));
    }

    /// T1.7 window pinning + page-table consistency after eviction: in-window
    /// bricks are never evicted even when the drain pops them (the streamer
    /// only refills columns that enter the window, so evicting one would
    /// leave a hole nothing refills), and every survivor still probes
    /// through the shader's rule while every evicted position reads empty.
    #[test]
    fn window_pins_and_evicted_positions_probe_empty() {
        let mut r = ResidentBricks::new();
        r.set_capacity(12); // hi = 10, lo = 7
        // Nine columns inside a 500-cube window (centre d² ≤ 26 896) and
        // three far outside (d² ≥ 633 616).
        let inside: Vec<BrickPos> = [0, 5, 10, -5, -10, 15, -15, 20, -20]
            .map(|x| BrickPos::new(x, 0, 0))
            .to_vec();
        let outside: Vec<BrickPos> = [100, -100, 200].map(|x| BrickPos::new(x, 0, 0)).to_vec();
        let mut all = inside.clone();
        all.extend_from_slice(&outside);
        r.apply_batch_owned(batch_of(&all));
        assert_eq!(r.brick_count, 12);
        r.set_evict_hint(EvictHint {
            focus: [0.0, 0.0],
            velocity: [0.0; 2],
            window_r2: 250_000.0,
        });
        // Drain wants 5: the three outside columns go, then the drain pops
        // the nine pinned entries and pushes each back — the count stops
        // at 9, not at the low water (pinning beats the budget).
        r.maybe_evict();
        assert_eq!(r.brick_count, 9);
        for &pos in &inside {
            assert!(r.has_brick(pos), "in-window {pos:?} was evicted");
            assert!(lookup(&r, pos).is_some(), "in-window {pos:?} unreachable");
        }
        for &pos in &outside {
            assert!(!r.has_brick(pos));
            assert!(lookup(&r, pos).is_none(), "{pos:?} still probes");
        }
        // Page-table consistency: exactly one live entry per resident,
        // every entry points at an occupied slot (no ghost bricks).
        let table = r.page_table();
        let live: usize = table.iter().filter(|&&e| e != 0).count();
        assert_eq!(live, 9);
        for &e in table {
            if e != 0 {
                assert!(r.is_occupied(e - 1));
            }
        }
        assert_eq!(r.dropped_brick_count(), 0);
    }

    /// T1.7 slot recycling: a freed slot reused by a new brick must not be
    /// evicted twice or missed by the lazy heap — the epoch stamp filters
    /// the stale entry, the new occupant carries a fresh one. Also pins the
    /// hysteresis latch semantics: once drained, the latch stays armed
    /// until a call observes the low water, so an insert above the low
    /// water is evicted once (exactly the overflow, never a double pop of
    /// the stale entry) and the next call releases the latch.
    #[test]
    fn evicted_slot_recycles_without_ghost_or_double_eviction() {
        let mut r = ResidentBricks::new();
        r.set_capacity(100); // hi = 85, lo = 60
        let positions: Vec<BrickPos> = (0..100).map(|x| BrickPos::new(x, 0, 0)).collect();
        r.apply_batch_owned(batch_of(&positions));
        r.maybe_evict();
        assert_eq!(r.brick_count, 60);
        // The drain freed slots 60..99 (columns x = 60..99 evicted).
        let evicted = r.take_evicted();
        let recycled = *evicted.iter().max().unwrap();
        assert_eq!(recycled, BrickPos::new(99, 0, 0));
        // The far column lands in the lowest free slot with a bumped epoch;
        // its old heap entry (and the other 39) are now stale.
        r.apply_batch_owned(batch_of(&[recycled]));
        assert_eq!(r.brick_count, 61);
        assert!(r.has_brick(recycled));
        assert!(lookup(&r, recycled).is_some());
        // Armed latch (the first drain left it on): one overflow brick,
        // exactly one eviction — the stale entry must not pop the slot a
        // second time (that would drop the count to 59).
        r.maybe_evict();
        assert_eq!(r.brick_count, 60, "recycled brick double-evicted");
        assert!(!r.has_brick(recycled));
        // Exactly the one overflow brick went (the stale entry contributed
        // nothing), and the pending list is drained before the next call.
        assert_eq!(r.take_evicted(), vec![recycled]);
        // The next call observes the low water and releases the latch.
        r.maybe_evict();
        assert!(r.take_evicted().is_empty(), "latch not released");
        // Second recycle: the slot takes the brick again (fresh epoch) and
        // a full drain past the high water treats it as a normal target —
        // the 25 fresh far columns plus the recycled brick (26th farthest).
        r.apply_batch_owned(batch_of(&[recycled]));
        let far: Vec<BrickPos> = (200..225).map(|x| BrickPos::new(x, 0, 0)).collect();
        r.apply_batch_owned(batch_of(&far));
        assert_eq!(r.brick_count, 86);
        r.maybe_evict();
        assert_eq!(r.brick_count, 60);
        for x in 0..60 {
            let pos = BrickPos::new(x, 0, 0);
            assert!(r.has_brick(pos), "{pos:?} vanished");
            assert!(lookup(&r, pos).is_some());
        }
        assert!(!r.has_brick(recycled), "recycled brick not a valid target");
        let table = r.page_table();
        let live: usize = table.iter().filter(|&&e| e != 0).count();
        assert_eq!(live, 60);
        for &e in table {
            if e != 0 {
                assert!(r.is_occupied(e - 1), "dangling page entry");
            }
        }
        assert_eq!(r.dropped_brick_count(), 0);
    }
}
