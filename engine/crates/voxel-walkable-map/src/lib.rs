//! Procedural walkable test map (WP-C06).
//!
//! Builds a small [`BrickMap`] suitable for WP-I01 / WP-P00: flat ground, a
//! terraced hill, 1-voxel steps, a stone wall, an overhang, and several block
//! types from `assets/blocks.toml`. **Not** stock id [`STOCK_MAP_ID`].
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
    Landmarks, PLAYFIELD_HALF_METERS, SpawnPose, WalkableMap, WalkableMapMeta, build_walkable_map,
};

/// Stable content id for saves and I01 wiring. **Not** `homestead_01`.
pub const STOCK_MAP_ID: &str = "walkable_test_01";

/// Half-extent of the horizontal playfield on X and Z (voxels). Full span is `2 ×` this.
pub const PLAYFIELD_HALF_VOXELS: i32 = 192;

/// Inclusive-min / exclusive-max bounds of every solid placed by [`build_walkable_map`].
pub const MAP_BOUNDS_MIN: [i32; 3] = [-PLAYFIELD_HALF_VOXELS, -8, -PLAYFIELD_HALF_VOXELS];
pub const MAP_BOUNDS_MAX: [i32; 3] = [PLAYFIELD_HALF_VOXELS, 24, PLAYFIELD_HALF_VOXELS];
