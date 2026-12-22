//! Walkable farm map (WP-C06 → farm look).
//!
//! Builds a [`BrickMap`] for WP-I01 / WP-P00 whose field / road / woodland
//! layout is a designed farm (mood from `docs/art/refs/07-homestead-map-v1.png`):
//! ~304 × 203 m with machinery-width roads and tracks, field plots, a woodland
//! border and a real-scale farmstead (farmhouse, drive-in barn, outbuildings, tractor).
//! Flora (grass tufts, flowers, crops, leaves) is walk-through. **Not** stock
//! id `homestead_01` (that crate owns the full 1280² envelope).
//!
//! # Example
//!
//! The full farm ([`build_walkable_map`]) needs several GB of RAM. To look at
//! part of it, build a [`MapRegion`]; cubes inside match the full build.
//!
//! ```
//! use voxel_walkable_map::{build_walkable_map_region, MapRegion, STOCK_MAP_ID, WalkableMap};
//! use voxel_bricks::{VoxelPos, AIR};
//!
//! // The farmyard around the spawn point.
//! let WalkableMap { world, meta } =
//!     build_walkable_map_region(0, MapRegion::around(3820, -1610, 64));
//! assert_eq!(meta.stock_map_id, STOCK_MAP_ID);
//! let l = meta.landmarks;
//! assert_eq!(world.get(l.spawn_air), AIR);
//! assert!(world.is_solid_at(l.spawn_solid_under));
//! ```

#![forbid(unsafe_code)]

mod cache;
mod crops;
mod garage;
mod generate;
mod overview;
mod region;
mod world;

pub use cache::{
    CacheError, GENERATOR_VERSION, OverviewImage, cache_fingerprint, load_world_cache,
    save_world_cache,
};
pub use crops::{
    CropBlocks, CropKind, CropLook, GrowthStage, MAX_FLORA_HEIGHT, PlantRecipe, PlotCrop,
    TALL_REACH, TALL_VARIANTS, TallSite, assign_plot, is_tall_crop, start_stage, tall_cell,
    tall_site, tall_wobble, taller,
};
pub use garage::{GarageDoorSpec, apply_garage_door, spring_step};
pub use generate::frontier::{
    FRONTIER_CHUNK, FRONTIER_CUBES_PER_PX, FRONTIER_KEY, FrontierField, FrontierLayout,
    FrontierOverview, MAX_FIELD_M2, STATION_MIN_SPACING, StationSite, build_frontier_chunk,
    frontier_chunk_rects,
};
pub use generate::petrol::{PetrolStation, RoadSide};
pub use generate::village::{
    LandmarkKind, LandmarkSite, VillageBuilding, VillageBuildingKind, VillageSite,
};
pub use generate::{
    BuildStage, Landmarks, PLAYFIELD_SIZE_METERS, PORCH_STEP, ShopStand, SpawnPose, WalkableMap,
    WalkableMapMeta, build_walkable_map, build_walkable_map_region,
    build_walkable_map_with_progress, home_field_rects, shop_stand, shop_stands,
    starter_field_rects, walkable_solid_table,
};
pub use overview::{OVERVIEW_CUBES_PER_PX, PlotInfo, PlotLayout, group_thousands, render_overview};
pub use region::MapRegion;
pub use world::{
    Poi, PoiKind, WORLD_BOUNDS_MAX, WORLD_BOUNDS_MIN, WORLD_SCALE, WORLD_SIZE_X, WORLD_SIZE_Z,
    core_pois, in_core, in_world, new_world_seed,
};

/// Stable content id for saves and I01 wiring. **Not** `homestead_01`.
pub const STOCK_MAP_ID: &str = "walkable_test_01";

/// Map extent in cubes along X / Z (≈ 304 × 203 m): about 30% larger on
/// each axis than the previous 234 × 156 m farm (owner, 2026-12-12).
/// Road curves stay in world coordinates so the starter yard, barn and
/// fields beside the house keep their places; the extra land is the outer
/// ring. Roads stay real width (5 m asphalt, 3.5 m farm tracks).
pub const MAP_SIZE_X: i32 = 11968;
pub const MAP_SIZE_Z: i32 = 8000;

/// Inclusive-min / exclusive-max bounds of every solid placed by [`build_walkable_map`].
pub const MAP_BOUNDS_MIN: [i32; 3] = [-MAP_SIZE_X / 2, -64, -MAP_SIZE_Z / 2];
/// Max Y clears the tallest conifers and the barn ridge.
pub const MAP_BOUNDS_MAX: [i32; 3] = [MAP_SIZE_X / 2, 900, MAP_SIZE_Z / 2];
