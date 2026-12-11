//! WP-E05-min brick upload + WP-E06 primary ray marcher.
//!
//! # Integration (WP-P00 / WP-I01)
//!
//! | Role | Type | Contract |
//! |---|---|---|
//! | Player / fly-cam | [`CameraSnapshot`] | Eye in **cube units**; yaw 0 = north (+Z); pitch up positive. |
//! | Simulation snapshot | [`MarchView`] | `march_camera()` each tick; renderer lerps via `SimView::alpha`. |
//! | World → GPU | [`upload_channel`], [`drain_upload_batch`], [`batch_all_bricks`] | Sim drains [`BrickMap`] and sends [`BrickUploadBatch`] to render. |
//! | Render | [`MarchRenderer`] | `Renderer` impl; factory on `vx-render`; draws into [`RenderTarget`]. |
//! | Fly stub | [`FlyCamera`] | WASD + mouse until P00. |
//! | HUD / E12 | [`MarchHudCounters`] | Resident brick count + upload bytes (full caps land in E05). |
//! | Tests | [`cpu_trace`] | CPU brick/cube DDA reference vs GPU colours. |
//!
//! Coordinates and units match [`voxel_bricks`] and `docs/architecture/ENGINE.md`.
//! Deferred: LOD rings (E08), height/canopy skips (E07), cascades (E10), strict upload caps (full E05).

#![forbid(unsafe_code)]

mod camera;
mod cpu_trace;
mod fly;
mod renderer;
mod upload;

pub use camera::{CameraSnapshot, MarchView};
pub use cpu_trace::{
    MAX_TRACE_STEPS, TraceHit, trace_brick_map, trace_camera_center, trace_resident,
};
pub use fly::FlyCamera;
pub use renderer::{MarchHudCounters, MarchRenderer};
pub use upload::{
    BrickGpuUpdate, BrickUploadBatch, GpuBrickRecord, MAX_RESIDENT_BRICKS, PAGE_TABLE_SIZE,
    ResidentBricks, batch_all_bricks, drain_upload_batch, upload_channel,
};
