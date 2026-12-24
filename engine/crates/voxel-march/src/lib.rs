//! WP-E06 primary ray marcher + WP-E07 skips / heatmap + WP-E08 LOD ring 1 + WP-E10 cascades
//! (GPU bricks from [`voxel_upload`] / WP-E05).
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
//! | HUD / E12 | [`MarchHudCounters`] | Resident bricks, dirty pending, upload MB, heatmap flag, shadow technique. |
//! | Skips / E07 | [`SkipFlags`], [`ColumnSkipGrid`] | Empty-brick + height + canopy AABB; F4 step heatmap. |
//! | LOD / E08 | [`LodConfig`], [`LodScale`], [`select_lod`] | Near 1× / far 2× virtual cubes + hysteresis. |
//! | Shadows / E10 | [`ShadowTechnique`], [`ShadowQuality`] | Cascades default; Ray taps/Off stubs; F5 / `--shadow`. |
//! | Tests | [`cpu_trace`] | CPU brick/cube DDA reference + step A/B vs baseline. |
//!
//! Coordinates and units match [`voxel_bricks`] and `docs/architecture/ENGINE.md`.
//! Deferred: LOD rings 2–3 (4× / heightfield), leave-world debris (E09).
//! Height samples here are interim until WP-E03 owns a shared height map.

#![forbid(unsafe_code)]

mod beam;
mod camera;
mod cpu_trace;
mod fly;
mod fx;
mod lod;
mod post;
mod precip;
mod renderer;
mod shadow;
mod skip;
mod staging;
mod taa;
mod upload;
mod work;

pub use camera::{CameraSnapshot, MarchView};
pub use cpu_trace::{
    MAX_TRACE_STEPS, TraceHit, TraceOptions, TraceResult, TraceStats, trace_brick_map,
    trace_brick_map_stats, trace_camera_center, trace_resident, trace_resident_stats,
};
pub use fly::FlyCamera;
pub use fx::{CLOUD_HEIGHT, VisualFx};
pub use lod::{LodConfig, LodConfigError, LodScale, select_lod, snap_voxel};
pub use precip::{MAX_RAIN_PARTICLES, MAX_SNOW_PARTICLES, PRECIP_BOX, particle_counts};
pub use renderer::{
    BRICK_BOX_FOOTPRINT, DEFAULT_SHADOW_DISTANCE, FIELD_PROXY_DITHER, FIELD_PROXY_FOOTPRINT,
    FarLod, HQ_SHADOW_STEP, MARCH_DEPTH_FORMAT, MARCH_DEPTH_NEAR, MarchHudCounters, MarchRenderer,
    SceneLighting, SceneWeather,
};
pub use shadow::{ShadowQuality, ShadowTechnique, heightfield_cascade_lit};
pub use skip::{
    BrickLocalAabb, ColumnSkip, ColumnSkipGrid, GridWordRange, PROXY_MAX_OVERHANG, PROXY_SAFE_BIAS,
    SkipFlags,
};
pub use upload::{
    BrickGpuUpdate, BrickStreamer, BrickUploadBatch, DeviceLimitRequest, EvictHint, GpuBrickRecord,
    MAX_MACRO_GRID_SIDE, MAX_RESIDENT_BRICKS, PAGE_TABLE_SIZE, ResidentBricks, STREAM_STEP_CUBES,
    UPLOAD_CHUNK_BRICKS, UploadBudget, UploadCounters, UploadQueue, batch_all_bricks,
    batch_brick_positions, batch_bricks_near, batch_residency_delta, drain_upload_batch,
    macro_channel, macro_grid_buffer_bytes, mix3_page, nearest_brick_positions, page_hash,
    required_device_limits, upload_channel,
};
pub use upload::{
    MacroWordBatch, OwnedBatch, UploadBuilder, bricks_in_flight, note_bricks_applied,
};
pub use work::{LIVE_CAP, SPAWN_CAP, WorkParticle, WorkPool};
