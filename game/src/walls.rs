//! The world edge as an invisible wall: everything past the world limits
//! (the open world, 10× the designed farm per axis) counts as solid, so the
//! player and vehicles stop there instead of walking into the void. The
//! farm's own edge has no wall any more: the open world continues there.

use voxel_bricks::{Aabb, BrickMap, VoxelPos};
use voxel_player::SolidWorld;
use voxel_walkable_map::{WORLD_BOUNDS_MAX as MAP_BOUNDS_MAX, WORLD_BOUNDS_MIN as MAP_BOUNDS_MIN};

/// How far (cubes) past an edge or above the sky counts as truly lost.
const LOST_SIDE: f32 = 200.0;
const LOST_ABOVE: f32 = 4_000.0;

/// The brick world walled in at the world edges.
pub(crate) struct Walled<'a>(pub &'a BrickMap);

impl SolidWorld for Walled<'_> {
    fn box_hits_solid(&self, aabb: Aabb) -> bool {
        aabb.min[0] < MAP_BOUNDS_MIN[0] as f32
            || aabb.max[0] > MAP_BOUNDS_MAX[0] as f32
            || aabb.min[2] < MAP_BOUNDS_MIN[2] as f32
            || aabb.max[2] > MAP_BOUNDS_MAX[2] as f32
            || self.0.box_hits_solid(aabb)
    }

    fn is_solid_at(&self, pos: VoxelPos) -> bool {
        outside(pos.x, pos.z) || self.0.is_solid_at(pos)
    }

    fn is_world_edge(&self, x: i32, z: i32) -> bool {
        outside(x, z)
    }
}

/// Past the world limits (four compares; vehicles ask only after a hit).
#[inline]
fn outside(x: i32, z: i32) -> bool {
    x < MAP_BOUNDS_MIN[0]
        || x >= MAP_BOUNDS_MAX[0]
        || z < MAP_BOUNDS_MIN[2]
        || z >= MAP_BOUNDS_MAX[2]
}

/// Whether `feet` is under the map, far outside it or far above it: only then
/// is the player sent back to spawn.
pub(crate) fn is_lost(feet: [f32; 3], bounds: voxel_bricks::VoxelBox) -> bool {
    feet[0] < bounds.min.x as f32 - LOST_SIDE
        || feet[0] > bounds.max.x as f32 + LOST_SIDE
        || feet[2] < bounds.min.z as f32 - LOST_SIDE
        || feet[2] > bounds.max.z as f32 + LOST_SIDE
        || feet[1] < bounds.min.y as f32
        || feet[1] > bounds.max.y as f32 + LOST_ABOVE
}
