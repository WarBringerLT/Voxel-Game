//! Per-frame upload caps and pending dirty queue.

use std::collections::{HashMap, VecDeque};

use voxel_bricks::{BrickMap, BrickPos, DirtyBrick};

use crate::batch::{BrickGpuUpdate, BrickUploadBatch, EvictHint, build_batch_from_dirty};
use crate::limits::brick_payload_bytes;

/// Soft per-frame caps (PERFORMANCE GPU upload bucket ≈ 1.5 ms).
///
/// Defaults keep a dirty storm from flooding a single frame while still
/// draining a C06-sized edit set in a handful of ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadBudget {
    /// Max bricks transferred this frame (creates + updates + removes).
    pub max_bricks: u32,
    /// Max payload bytes this frame (removes count as 0 payload bytes).
    pub max_bytes: u64,
}

impl UploadBudget {
    /// Default Stage 1 caps: 256 bricks **or** 1 MiB, whichever hits first.
    pub const fn stage1_default() -> Self {
        Self {
            max_bricks: 256,
            max_bytes: 1 << 20,
        }
    }
}

impl Default for UploadBudget {
    fn default() -> Self {
        Self::stage1_default()
    }
}

/// Queryable HUD / acceptance counters (WP-E05 / E12 / E11).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UploadCounters {
    /// Bricks waiting in the budget queue (not yet uploaded this frame).
    pub dirty_pending: u32,
    /// Bricks uploaded in the last [`UploadQueue::take_budgeted`] call.
    pub uploads_last_frame: u32,
    /// Payload bytes uploaded in the last budgeted take.
    pub upload_bytes_last_frame: u64,
    /// Cumulative payload bytes through the queue (lifetime of this queue).
    pub upload_bytes_total: u64,
    /// Cumulative bricks uploaded (lifetime).
    pub uploads_total: u64,
}

/// Pending dirty drain with per-frame brick/MB caps.
///
/// Absorb the world's dirty set with [`enqueue_dirty`] (coalesces by position),
/// then emit a capped [`BrickUploadBatch`] with [`take_budgeted`].
#[derive(Debug)]
pub struct UploadQueue {
    budget: UploadBudget,
    /// FIFO of pending updates; HashMap coalesces duplicate positions.
    order: VecDeque<BrickPos>,
    pending: HashMap<BrickPos, BrickGpuUpdate>,
    counters: UploadCounters,
}

impl UploadQueue {
    pub fn new(budget: UploadBudget) -> Self {
        Self {
            budget,
            order: VecDeque::new(),
            pending: HashMap::new(),
            counters: UploadCounters::default(),
        }
    }

    pub fn with_default_budget() -> Self {
        Self::new(UploadBudget::default())
    }

    pub fn budget(&self) -> UploadBudget {
        self.budget
    }

    pub fn set_budget(&mut self, budget: UploadBudget) {
        self.budget = budget;
    }

    pub fn counters(&self) -> UploadCounters {
        let mut c = self.counters;
        c.dirty_pending = self.pending.len() as u32;
        c
    }

    pub fn dirty_pending(&self) -> usize {
        self.pending.len()
    }

    /// Drains [`BrickMap::drain_dirty`] into the pending queue (snapshots brick data now).
    /// Returns the drained entries so the caller can fan them out to other
    /// consumers of brick edits (the macro summaries, `voxel-stream::macros`).
    pub fn enqueue_dirty(&mut self, map: &mut BrickMap) -> Vec<DirtyBrick> {
        let dirty = map.drain_dirty();
        if dirty.is_empty() {
            self.counters.dirty_pending = self.pending.len() as u32;
            return dirty;
        }
        let batch = build_batch_from_dirty(&dirty, map);
        for update in batch.updates {
            self.push_update(update);
        }
        self.counters.dirty_pending = self.pending.len() as u32;
        dirty
    }

    /// Enqueues an already-built batch (tests / bootstrap splitting).
    pub fn enqueue_batch(&mut self, batch: BrickUploadBatch) {
        for update in batch.updates {
            self.push_update(update);
        }
        self.counters.dirty_pending = self.pending.len() as u32;
    }

    fn push_update(&mut self, update: BrickGpuUpdate) {
        let pos = update.pos;
        if self.pending.insert(pos, update).is_none() {
            self.order.push_back(pos);
        }
    }

    /// Pops a batch respecting [`UploadBudget`]. Remaining dirty stays queued.
    pub fn take_budgeted(&mut self) -> BrickUploadBatch {
        let mut updates = Vec::new();
        let mut upload_bytes = 0u64;
        let max_bricks = self.budget.max_bricks as usize;
        let max_bytes = self.budget.max_bytes;

        while updates.len() < max_bricks {
            let Some(pos) = self.order.pop_front() else {
                break;
            };
            let Some(update) = self.pending.remove(&pos) else {
                continue;
            };
            let bytes = update_payload_bytes(&update);
            if !updates.is_empty() && upload_bytes + bytes > max_bytes {
                // Put it back; byte cap reached.
                self.order.push_front(pos);
                self.pending.insert(pos, update);
                break;
            }
            upload_bytes += bytes;
            updates.push(update);
        }

        self.counters.uploads_last_frame = updates.len() as u32;
        self.counters.upload_bytes_last_frame = upload_bytes;
        self.counters.upload_bytes_total += upload_bytes;
        self.counters.uploads_total += updates.len() as u64;
        self.counters.dirty_pending = self.pending.len() as u32;

        BrickUploadBatch {
            updates,
            upload_bytes,
            // Edit-queue batches carry no window info; the render wrapper
            // keeps the last streamed hint instead of clearing it (see
            // `ResidentBricks::apply_batch_owned`).
            hint: EvictHint::default(),
        }
    }

    /// Drains everything pending without caps (tests / forced flush).
    pub fn take_all(&mut self) -> BrickUploadBatch {
        let previous = self.budget;
        self.budget = UploadBudget {
            max_bricks: u32::MAX,
            max_bytes: u64::MAX,
        };
        let batch = self.take_budgeted();
        self.budget = previous;
        batch
    }
}

impl Default for UploadQueue {
    fn default() -> Self {
        Self::with_default_budget()
    }
}

fn update_payload_bytes(update: &BrickGpuUpdate) -> u64 {
    if update.removed {
        0
    } else {
        brick_payload_bytes()
    }
}
