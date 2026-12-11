//! Walkable farm map (WP-C06 → farm look).
//!
//! Builds a [`BrickMap`] for WP-I01 / WP-P00 whose field / road / woodland
//! layout is a designed farm (mood from `docs/art/refs/07-homestead-map-v1.png`):
//! ~117 × 78 m with machinery-width roads and tracks, field plots, a woodland
//! border and a real-scale farmyard (house, barn, machine shed, tractor).
//! Flora (grass tufts, flowers, crops, leaves) is walk-through. **Not** stock
//! id `homestead_01` (that crate owns the full 1280² envelope).
//!
//! # Example
//!
//! ```
//! use voxel_walkable_map::{build_walkable_map, STOCK_MAP_ID, WalkableMap};
//! use voxel_bricks::{VoxelPos, AIR};
//!
//! let WalkableMap { world, meta } = build_walkable_map(0);
//! assert_eq!(meta.stock_map_id, STOCK_MAP_ID);
//! let l = meta.landmarks;
//! assert_eq!(world.get(l.spawn_air), AIR);
//! assert!(world.is_solid_at(l.spawn_solid_under));
//! ```

#![forbid(unsafe_code)]

mod generate;

pub use generate::{
    BuildStage, Landmarks, PLAYFIELD_SIZE_METERS, SpawnPose, WalkableMap, WalkableMapMeta,
    build_walkable_map, build_walkable_map_with_progress,
};

/// Stable content id for saves and I01 wiring. **Not** `homestead_01`.
pub const STOCK_MAP_ID: &str = "walkable_test_01";

/// Map extent in cubes along X / Z (≈ 117 × 78 m): roads are real width
/// (5 m asphalt, 3.5 m farm tracks) so machinery fits.
pub const MAP_SIZE_X: i32 = 4608;
pub const MAP_SIZE_Z: i32 = 3072;

/// Inclusive-min / exclusive-max bounds of every solid placed by [`build_walkable_map`].
pub const MAP_BOUNDS_MIN: [i32; 3] = [-MAP_SIZE_X / 2, -64, -MAP_SIZE_Z / 2];
/// Max Y clears the tallest conifers and the barn ridge.
pub const MAP_BOUNDS_MAX: [i32; 3] = [MAP_SIZE_X / 2, 900, MAP_SIZE_Z / 2];
