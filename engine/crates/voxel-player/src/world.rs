//! Abstraction over solid queries for unit tests and [`BrickMap`](voxel_bricks::BrickMap).

use voxel_bricks::{Aabb, BrickMap, VoxelPos};

/// Solid voxel queries used by the controller (backed by E02 collision API).
pub trait SolidWorld {
    fn box_hits_solid(&self, aabb: Aabb) -> bool;
    fn is_solid_at(&self, pos: VoxelPos) -> bool;

    /// True when column `(x, z)` is solid only because it lies past an
    /// invisible world-edge wall (nothing was hit there). Callers ask this
    /// only for cells they already found solid, so the default world (no
    /// edge) costs nothing.
    fn is_world_edge(&self, _x: i32, _z: i32) -> bool {
        false
    }
}

impl SolidWorld for BrickMap {
    fn box_hits_solid(&self, aabb: Aabb) -> bool {
        BrickMap::box_hits_solid(self, aabb)
    }

    fn is_solid_at(&self, pos: VoxelPos) -> bool {
        BrickMap::is_solid_at(self, pos)
    }
}
