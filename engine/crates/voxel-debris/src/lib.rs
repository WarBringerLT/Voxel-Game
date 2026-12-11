//! Leave-world debris entity cubes (WP-E09).
//!
//! Flying cut material lives in [`DebrisStore`], **not** in [`BrickMap`](voxel_bricks::BrickMap).
//! A cut removes solids from the world **once** (one dirty burst), then flight is entity-only —
//! never animate by rewriting brick cells every frame ([PHYSICS.md] / [PERFORMANCE.md]).
//!
//! # Integration
//!
//! | Role | API |
//! |---|---|
//! | Cut / spawn | [`CutQuery`], [`DebrisStore::cut_and_leave`] |
//! | Fixed step | [`DebrisStore::fixed_update`] (reads solids; does **not** write bricks while flying) |
//! | Render snapshot | [`DebrisStore::instances`] → [`DebrisInstance`] |
//! | Draw after march | [`DebrisDrawer`] into [`RenderTarget`](voxel_engine::app::RenderTarget) |
//!
//! Settle → piles (world stamp / `UpsertPile`) is **WP-P01**. This package keeps resting cubes as
//! [`DebrisState::Settling`] entities so airborne work stays leave-world.
//!
//! [PHYSICS.md]: ../../../../docs/architecture/PHYSICS.md
//! [PERFORMANCE.md]: ../../../../docs/architecture/PERFORMANCE.md

#![forbid(unsafe_code)]

mod cut;
mod draw;
mod integrate;
mod snapshot;
mod store;

pub use cut::{CutCause, CutQuery, CutShape, CutStats};
pub use draw::DebrisDrawer;
pub use integrate::DebrisConfig;
pub use snapshot::DebrisInstance;
pub use store::{DebrisCube, DebrisId, DebrisState, DebrisStore};

/// Soft cap for CPU rigid debris before GPU flight plans (PHYSICS.md).
pub const CPU_RIGID_SOFT_CAP: usize = 256;
/// Crowd threshold where GPU plans take over (PHYSICS.md / PERFORMANCE.md).
pub const GPU_PLAN_THRESHOLD: usize = 4096;
/// WP-E09 acceptance: 1k airborne without a per-frame brick dirty storm.
pub const E09_AIRBORNE_ACCEPTANCE: usize = 1000;

#[cfg(test)]
mod tests;
