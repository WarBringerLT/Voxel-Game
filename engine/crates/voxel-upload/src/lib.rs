//! WP-E05 budgeted CPU→GPU brick upload.
//!
//! # Integration
//!
//! | Role | Type | Contract |
//! |---|---|---|
//! | Sim drain | [`UploadQueue`] | `enqueue_dirty` each tick; `take_budgeted` → send [`BrickUploadBatch`] |
//! | Bootstrap | [`batch_all_bricks`] | Uncapped initial residency (C06 / fixtures) |
//! | Render | [`ResidentBricks`] | Apply batches; reuse slots; free on remove |
//! | Large maps | [`BrickStreamer`] | Window of bricks round the player; budgeted adds, edits outside dropped |
//! | HUD / E12 | [`UploadCounters`] | Dirty pending, last-frame bricks/MB, totals |
//! | Device | [`DeviceLimitRequest`] | Raise wgpu storage/buffer limits for the atlas |
//!
//! Coordinates match [`voxel_bricks`]. Page-table size must match `voxel-march` WGSL.
//!
//! Non-scope: WGSL feature (E06), leave-world debris draw (E09).

#![forbid(unsafe_code)]

mod batch;
mod budget;
mod builder;
mod hash;
mod limits;
mod macro_words;
mod resident;
mod stream;

pub use batch::{
    BrickGpuUpdate, BrickUploadBatch, EvictHint, GpuBrickHeader, GpuBrickRecord, OwnedBatch,
    UPLOAD_CHUNK_BRICKS, batch_all_bricks, batch_brick_positions, batch_bricks_near,
    batch_residency_delta, brick_summary, drain_upload_batch, mask_aabb, nearest_brick_positions,
    upload_channel,
};
pub use budget::{UploadBudget, UploadCounters, UploadQueue};
pub use builder::{UploadBuilder, bricks_in_flight, note_bricks_applied};
pub use hash::{FastHasher, FastMap};
pub use limits::{
    DeviceLimitRequest, MAX_MACRO_GRID_SIDE, atlas_cells_bytes, atlas_headers_bytes,
    atlas_page_table_bytes, atlas_total_bytes, brick_payload_bytes, macro_grid_buffer_bytes,
    required_device_limits,
};
pub use macro_words::{MacroWordBatch, macro_channel};
pub use resident::{
    ATLAS_CELL_PARTS, ATLAS_PART_BRICKS, CELL_WORDS_PER_BRICK, MAX_PAGE_PROBES,
    MAX_RESIDENT_BRICKS, PAGE_TABLE_SIZE, ResidentBricks, ResidentDirty, high_water_bricks,
    mix3_page, page_hash,
};
pub use stream::{BrickStreamer, STREAM_STEP_CUBES};
