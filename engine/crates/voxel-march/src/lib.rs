//! WP-E06 primary ray marcher + WP-E07 skips / heatmap (GPU bricks from [`voxel_upload`] / WP-E05).
//!
//! # Integration (WP-P00 / WP-I01)
//!
//! | Role | Type | Contract |
//! |---|---|---|
//! | Player / fly-cam | [`CameraSnapshot`] | Eye in **cube units**; yaw 0 = north (+Z); pitch up positive. |
//! | Simulation snapshot | [`MarchView`] | `march_camera()` each tick; renderer lerps via `SimView::alpha`. |
//! | World → GPU | [`UploadQueue`], [`upload_channel`], [`batch_all_bricks`] | Sim enqueues dirty; budgeted batches → render. |
//! | Render | [`MarchRenderer`] | `Renderer` impl; factory on `vx-render`; draws into [`RenderTarget`]. |
//! | Fly stub | [`FlyCamera`] | WASD + mouse until P00. |
//! | HUD / E12 | [`MarchHudCounters`] | Resident bricks, dirty pending, upload MB, heatmap flag. |
//! | Skips / E07 | [`SkipFlags`], [`ColumnSkipGrid`] | Empty-brick + height + canopy AABB; F4 step heatmap. |
//! | Tests | [`cpu_trace`] | CPU brick/cube DDA reference + step A/B vs baseline. |
//!
//! Coordinates and units match [`voxel_bricks`] and `docs/architecture/ENGINE.md`.
//! Deferred: LOD rings (E08), cascades (E10).
//! Height samples here are interim until WP-E03 owns a shared height map.

#![forbid(unsafe_code)]

mod camera;
mod cpu_trace;
mod fly;
mod renderer;
mod skip;
mod upload;

pub use camera::{CameraSnapshot, MarchView};
pub use cpu_trace::{
    MAX_TRACE_STEPS, TraceHit, TraceOptions, TraceResult, TraceStats, trace_brick_map,
    trace_brick_map_stats, trace_camera_center, trace_resident, trace_resident_stats,
};
pub use fly::FlyCamera;
pub use renderer::{MarchHudCounters, MarchRenderer};
pub use skip::{BrickLocalAabb, ColumnSkip, ColumnSkipGrid, SkipFlags};
pub use upload::{
    BrickGpuUpdate, BrickUploadBatch, DeviceLimitRequest, GpuBrickRecord, MAX_RESIDENT_BRICKS,
    PAGE_TABLE_SIZE, ResidentBricks, UploadBudget, UploadCounters, UploadQueue, batch_all_bricks,
    drain_upload_batch, mix3_page, page_hash, required_device_limits, upload_channel,
};
