//! Field dirt overlay: harvest stubs, tillage, tyre sink, drive dirt.
//!
//! Map generators stay stock. This crate scans a built [`BrickMap`](voxel_bricks::BrickMap)
//! (or accepts registered columns) and stamps cheap, budgeted field state into
//! the world when harvest or a driven attachment changes a column.
//!
//! Unworked columns keep the locked ground look.

#![forbid(unsafe_code)]

mod crop;
mod drive;
mod map;
mod stamp;
mod work;

pub use crop::{CropKind, CropPalette, ResidueRecipe};
pub use drive::{DirtKick, DriveDirt, TyreResponse, kick_drive_dirt, tyre_response_for};
pub use map::{Cover, FieldCell, FieldMap, ScanStats, StampBudget, StampStats, surface_id};
pub use stamp::{FURROW_WIDTH, SEED_ROW_SPACING, cover_surface, support_y};
pub use work::{AttachmentKind, AttachmentSpec, DrivePose, WorkReport};

/// Default plough working width (~3.0 m).
pub const PLOUGH_WIDTH_M: f32 = 3.0;
/// Default harrow working width (~4.0 m).
pub const HARROW_WIDTH_M: f32 = 4.0;
