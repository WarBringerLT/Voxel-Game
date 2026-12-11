//! Fixed-step flight. Reads solids; never writes bricks while flying.

use voxel_bricks::{Aabb, BrickMap, VoxelPos, meters_to_voxels};

use crate::store::{DebrisState, DebrisStore};

/// Integration tuning for CPU debris (voxel units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebrisConfig {
    /// Gravity magnitude (voxels/s²).
    pub gravity: f32,
    /// Speed below which a supported cube becomes [`DebrisState::Settling`].
    pub rest_speed: f32,
    /// Horizontal / vertical bounce damping on solid hits (0..=1).
    pub bounce: f32,
    /// Max substep displacement per axis (cubes) to reduce tunneling.
    pub max_step: f32,
}

impl Default for DebrisConfig {
    fn default() -> Self {
        Self {
            gravity: meters_to_voxels(9.81),
            rest_speed: 1.5,
            bounce: 0.15,
            max_step: 0.9,
        }
    }
}

impl DebrisStore {
    /// Advance every cube one fixed step.
    ///
    /// **Contract:** this function never calls [`BrickMap::set`]. Collisions are
    /// read-only queries. Resting cubes flip to [`DebrisState::Settling`] and stay
    /// leave-world (pile stamp is WP-P01).
    pub fn fixed_update(&mut self, dt: f32, world: &BrickMap, config: &DebrisConfig) {
        if dt <= 0.0 || self.is_empty() {
            return;
        }
        for cube in self.cubes_mut() {
            if matches!(cube.state, DebrisState::Settling) {
                continue;
            }
            cube.vel[1] -= config.gravity * dt;

            let mut disp = [cube.vel[0] * dt, cube.vel[1] * dt, cube.vel[2] * dt];
            for d in &mut disp {
                *d = d.clamp(-config.max_step, config.max_step);
            }

            // Axis-separated sweeps against solid voxels.
            for axis in 0..3 {
                let mut next = cube.pos;
                next[axis] += disp[axis];
                if cube_hits_solid(world, next) {
                    // Nudge out of the solid and damp that axis.
                    if disp[axis] > 0.0 {
                        next[axis] = next[axis].floor() - 0.5001;
                    } else if disp[axis] < 0.0 {
                        next[axis] = next[axis].floor() + 1.5001;
                    }
                    cube.vel[axis] *= -config.bounce;
                    if axis == 1 && disp[axis] < 0.0 {
                        // Landing: kill residual downward speed after bounce damp.
                        if cube.vel[1].abs() < config.rest_speed {
                            cube.vel = [0.0, 0.0, 0.0];
                        }
                    }
                    // Re-resolve if still overlapping (rare at max_step < 1).
                    if cube_hits_solid(world, next) {
                        next[axis] = cube.pos[axis];
                        cube.vel[axis] = 0.0;
                    }
                }
                cube.pos = next;
            }

            let speed_sq =
                cube.vel[0] * cube.vel[0] + cube.vel[1] * cube.vel[1] + cube.vel[2] * cube.vel[2];
            if speed_sq < config.rest_speed * config.rest_speed && has_support(world, cube.pos) {
                cube.vel = [0.0, 0.0, 0.0];
                cube.state = DebrisState::Settling;
                cube.land_pile = Some(VoxelPos::from_world([
                    cube.pos[0],
                    cube.pos[1] - 0.5,
                    cube.pos[2],
                ]));
            }
        }
    }
}

fn cube_aabb(centre: [f32; 3]) -> Aabb {
    // Slightly inset so face-kissing support does not count as penetration.
    Aabb::from_center_half_extents(centre, [0.48, 0.48, 0.48])
}

fn cube_hits_solid(world: &BrickMap, centre: [f32; 3]) -> bool {
    world.box_hits_solid(cube_aabb(centre))
}

fn has_support(world: &BrickMap, centre: [f32; 3]) -> bool {
    let feet = [centre[0], centre[1] - 0.51, centre[2]];
    let probe = Aabb::from_center_half_extents(feet, [0.4, 0.05, 0.4]);
    world.box_hits_solid(probe)
}
