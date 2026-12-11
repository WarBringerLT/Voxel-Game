//! Sparse **8³** brick storage for Voxel-Game (WP-E02).
//!
//! This crate is the authoritative CPU world volume. It has **no GPU
//! dependency**. Three Stage 1 callers build against it in parallel:
//!
//! | Caller | Package | Entry points |
//! |---|---|---|
//! | Ray-marched renderer | WP-E05 / E06 | [`BrickMap::brick`], [`BrickMap::is_brick_empty`], [`BrickMap::drain_dirty`], [`Brick::revision`], [`Brick::mask`], [`BrickMap::max_solid_y`] |
//! | Player / gravity | physics | [`BrickMap::is_solid_at`], [`BrickMap::box_hits_solid`] |
//! | Test map generator | WP-C02 | [`BrickMap::fill`], [`BrickMap::write_box`], [`BrickMap::set`] |
//!
//! # Coordinates and units
//!
//! Every axis assumption lives in [`coords`]. Defaults:
//!
//! - **+X east, +Y up, +Z north**; origin at the map centre
//! - One voxel = one inch = [`VOXEL_SIZE_M`] metres
//! - World-space positions are in **voxel units** (not metres)
//! - Linear indices run east-fast, then north, then up
//!
//! # Brick encodings
//!
//! | Kind | When | Payload |
//! |---|---|---|
//! | Constant | Uniform non-air | 0 B heap |
//! | Palette | ≤ 16 distinct ids | 544 B |
//! | Raw | Palette overflow | 1024 B |
//!
//! Empty bricks are omitted from the map. See [`brick`] for mask bit order.
//!
//! # Example
//!
//! ```
//! use voxel_bricks::{Aabb, BrickMap, BrickPos, VoxelBox, VoxelPos};
//!
//! let mut world = BrickMap::new();
//! world.set(VoxelPos::new(0, 0, 0), 1);
//! assert_eq!(world.get(VoxelPos::new(0, 0, 0)), 1);
//! assert!(world.is_solid_at(VoxelPos::new(0, 0, 0)));
//!
//! world
//!     .fill(
//!         VoxelBox::from_min_size(VoxelPos::new(-8, 0, -8), [16, 1, 16]),
//!         2,
//!     )
//!     .unwrap();
//! assert!(!world.is_brick_empty(BrickPos::new(-1, 0, -1)));
//!
//! let dirty = world.drain_dirty();
//! assert!(!dirty.is_empty());
//! assert!(world.box_hits_solid(Aabb::new([0.0, 0.0, 0.0], [1.0, 1.0, 1.0])));
//! ```
//!
//! Design contracts: `docs/architecture/{ENGINE,DATA,PERFORMANCE}.md`.

#![forbid(unsafe_code)]

pub mod brick;
pub mod coords;
pub mod height;
pub mod solid;
pub mod world;

pub use brick::{Brick, BrickEncoding, BrickMask};
pub use coords::{
    AXIS_EAST, AXIS_NORTH, AXIS_UP, Aabb, BRICK_SHIFT, BRICK_SIZE, BRICK_VOXELS, BrickPos,
    CHUNK_BRICK_COUNT, CHUNK_BRICK_SHIFT, CHUNK_BRICKS, CHUNK_SHIFT, CHUNK_SIZE, ChunkPos,
    LINEAR_AXIS_ORDER, VOXEL_SIZE_M, VoxelBox, VoxelPos, brick_index_in_chunk,
    brick_local_in_chunk, meters_to_voxels, voxel_index_in_brick, voxel_local_in_brick,
    voxels_to_meters,
};
pub use height::{ColumnPos, HeightMap};
pub use solid::SolidTable;
pub use voxel_blocks::{AIR, BlockId};
pub use world::{BrickMap, DirtyBrick, EditError, MAX_CHUNKS_PER_EDIT};
