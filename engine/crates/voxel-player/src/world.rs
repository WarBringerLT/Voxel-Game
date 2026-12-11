//! Abstraction over solid queries for unit tests and [`BrickMap`](voxel_bricks::BrickMap).

use voxel_bricks::{Aabb, BrickMap, VoxelPos};

/// Solid voxel queries used by the controller (backed by E02 collision API).
pub trait SolidWorld {
    fn box_hits_solid(&self, aabb: Aabb) -> bool;
    fn is_solid_at(&self, pos: VoxelPos) -> bool;
}

impl SolidWorld for BrickMap {
    fn box_hits_solid(&self, aabb: Aabb) -> bool {
        BrickMap::box_hits_solid(self, aabb)
    }

    fn is_solid_at(&self, pos: VoxelPos) -> bool {
        BrickMap::is_solid_at(self, pos)
    }
}
