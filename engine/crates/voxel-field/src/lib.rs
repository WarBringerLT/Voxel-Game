//! Field dirt overlay: harvest stubs, tillage, tyre sink, drive dirt.
//!
//! Map generators stay stock. This crate scans a built [`BrickMap`](voxel_bricks::BrickMap)
//! (or accepts registered columns) and stamps cheap, budgeted field state into
//! the world when harvest or a driven attachment changes a column.
//!
//! Unworked columns keep the locked ground look.

#![forbid(unsafe_code)]

pub mod calendar;
mod crop;
mod drive;
mod growth;
mod map;
mod near_queue;
mod particles;
mod progress;
mod residue;
mod stamp;
mod stream;
mod work;

pub use calendar::{
    CropCalendar, CropState, GROWTH_STEPS, RIPE_STEP, SowWindow, calendar, calendars,
};
pub use crop::{CropKind, CropPalette, ResidueRecipe};
pub use drive::{DirtKick, DriveDirt, TyreResponse, kick_drive_dirt, tyre_response_for};
pub use growth::{
    CropStatus, FieldLoadStats, GRASS_REGROW_DAYS, GrowthNow, SAME_SOWING_DAYS, Sowing,
};
pub use map::{
    Cover, FieldCell, FieldMap, FieldPrescan, FieldSettled, ResidueTiles, ScanClassifier,
    ScanStats, StampBudget, StampStats, surface_id,
};
pub use particles::{
    LIVE_CAP as PARTICLE_LIVE_CAP, ParticleDraw, ParticlePool, SPAWN_CAP as PARTICLE_SPAWN_CAP,
};
pub use progress::{FieldProgress, GrowthProgress};
pub use residue::{
    COLLECTOR_REDUCE, RESIDUE_BLOCK, RESIDUE_SEED, ResidueEffect, ResidueKind,
    SOWING_CLEARS_RESIDUE, WorkEvent, pack_residue, residue_amount, residue_amount_for,
    residue_color, residue_effect, residue_kind, residue_kind_for, slab_height,
};
pub use stamp::{FURROW_WIDTH, SEED_ROW_SPACING, cover_surface, support_y};
pub use stream::{FIELD_TILE, TileSummary};
pub use work::{AttachmentKind, AttachmentSpec, DrivePose, HarvestReport, WorkReport};

/// Default plough working width (~3.0 m).
pub const PLOUGH_WIDTH_M: f32 = 3.0;
/// Default harrow working width (~4.0 m).
pub const HARROW_WIDTH_M: f32 = 4.0;
/// Grass liters credited for one mown / collected hay column.
pub const HAY_LITERS_PER_COLUMN: f32 = 1.6;
/// Grain liters from one ripe wheat column at full yield (≈1800 L per 0.2 ha).
pub const WHEAT_LITERS_PER_COLUMN: f32 = 0.00058;
/// Seed liters from one ripe sunflower column at full yield (≈1200 L per
/// 0.2 ha: bulkier than it is heavy, but far less than wheat).
pub const SUNFLOWER_LITERS_PER_COLUMN: f32 = 0.00039;

/// Tank liters per ripe column for the crops a combine can take.
pub const fn liters_per_column(crop: CropKind) -> Option<f32> {
    match crop {
        CropKind::Wheat => Some(WHEAT_LITERS_PER_COLUMN),
        CropKind::Sunflower => Some(SUNFLOWER_LITERS_PER_COLUMN),
        _ => None,
    }
}

/// Collector hopper capacity (liters).
pub const COLLECTOR_CAPACITY_L: f32 = 800.0;
/// Trailer capacity (liters).
pub const TRAILER_CAPACITY_L: f32 = 20_000.0;
