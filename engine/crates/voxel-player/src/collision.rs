//! Swept upright AABB movement against [`SolidWorld`].

use voxel_bricks::VoxelPos;

use crate::config::PlayerConfig;
use crate::world::SolidWorld;

/// Small separation so resting on a floor does not count as overlap.
const SKIN: f32 = 0.001;

const SWEEP_ITERATIONS: u32 = 16;

/// Move `feet` by `delta`, resolving collisions. Returns whether the body is
/// supported from below after the move.
pub fn move_and_collide(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    delta: [f32; 3],
) -> CollisionResult {
    let mut hit_ceiling = false;
    let mut hit_floor = false;

    for axis in [1usize, 0, 2] {
        let d = delta[axis];
        if d == 0.0 {
            continue;
        }
        let moved = sweep_axis(feet, config, world, axis, d);
        if axis == 1 {
            if d > 0.0 && moved < d - SKIN {
                hit_ceiling = true;
            }
            if d < 0.0 && moved > d + SKIN {
                hit_floor = true;
            }
        }
    }

    let grounded = is_grounded(feet, config, world);
    CollisionResult {
        grounded,
        hit_ceiling,
        hit_floor,
    }
}

/// Try horizontal motion, including a one-cube step up when blocked.
pub fn move_horizontal_with_step(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    delta_x: f32,
    delta_z: f32,
) -> bool {
    if delta_x == 0.0 && delta_z == 0.0 {
        return false;
    }

    let start = *feet;
    let mut trial = start;
    apply_planar_sweep(&mut trial, config, world, delta_x, delta_z);
    if planar_move_complete(start, trial, delta_x, delta_z) {
        *feet = trial;
        return true;
    }

    if !is_grounded(&start, config, world) {
        *feet = trial;
        return false;
    }

    let mut raised = start;
    raised[1] += config.step_height;
    if overlaps_solid(&raised, config, world) {
        *feet = trial;
        return false;
    }
    apply_planar_sweep(&mut raised, config, world, delta_x, delta_z);
    if planar_move_complete(start, raised, delta_x, delta_z) {
        *feet = raised;
        return true;
    }

    *feet = trial;
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CollisionResult {
    pub grounded: bool,
    pub hit_ceiling: bool,
    pub hit_floor: bool,
}

fn apply_planar_sweep(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    delta_x: f32,
    delta_z: f32,
) {
    if delta_x != 0.0 {
        sweep_axis(feet, config, world, 0, delta_x);
    }
    if delta_z != 0.0 {
        sweep_axis(feet, config, world, 2, delta_z);
    }
}

fn planar_move_complete(before: [f32; 3], after: [f32; 3], delta_x: f32, delta_z: f32) -> bool {
    (after[0] - before[0] - delta_x).abs() < SKIN && (after[2] - before[2] - delta_z).abs() < SKIN
}

fn sweep_axis(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    axis: usize,
    delta: f32,
) -> f32 {
    if delta == 0.0 {
        return 0.0;
    }
    if !collides_at_offset(*feet, config, world, axis, delta) {
        feet[axis] += delta;
        return delta;
    }
    if collides_at_offset(*feet, config, world, axis, 0.0) {
        return 0.0;
    }

    let mut lo = 0.0f32;
    let mut hi = delta;
    for _ in 0..SWEEP_ITERATIONS {
        let mid = (lo + hi) * 0.5;
        if collides_at_offset(*feet, config, world, axis, mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let applied = if delta > 0.0 { lo } else { hi };
    feet[axis] += applied;
    applied
}

fn collides_at_offset(
    feet: [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    axis: usize,
    offset: f32,
) -> bool {
    let mut trial = feet;
    trial[axis] += offset;
    overlaps_solid(&trial, config, world)
}

fn overlaps_solid(feet: &[f32; 3], config: &PlayerConfig, world: &impl SolidWorld) -> bool {
    world.box_hits_solid(config.body_aabb(*feet, true))
}

/// Highest feet Y that stands on solid under the capsule footprint, if any.
pub fn support_feet_y(
    feet: [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
) -> Option<f32> {
    let r = config.capsule_radius * 0.9;
    let min_x = (feet[0] - r).floor() as i32;
    let max_x = (feet[0] + r).ceil() as i32;
    let min_z = (feet[2] - r).floor() as i32;
    let max_z = (feet[2] + r).ceil() as i32;
    let scan_top = feet[1].floor() as i32 + 1;
    const SCAN_DEPTH: i32 = 512;
    let scan_bottom = scan_top.saturating_sub(SCAN_DEPTH);
    let mut best = None::<i32>;
    for x in min_x..=max_x {
        for z in min_z..=max_z {
            let mut y = scan_top;
            while y >= scan_bottom {
                if world.is_solid_at(VoxelPos::new(x, y, z)) {
                    best = Some(best.map_or(y, |b| b.max(y)));
                    break;
                }
                y -= 1;
            }
        }
    }
    best.map(|y| y as f32 + 1.0)
}

/// If the body is at or slightly above a support surface, snap feet onto it.
pub fn snap_to_support(feet: &mut [f32; 3], config: &PlayerConfig, world: &impl SolidWorld) {
    let Some(surface) = support_feet_y(*feet, config, world) else {
        return;
    };
    if feet[1] <= surface + 0.25 {
        feet[1] = surface;
    }
}

pub fn is_grounded(feet: &[f32; 3], config: &PlayerConfig, world: &impl SolidWorld) -> bool {
    support_feet_y(*feet, config, world).is_some_and(|surface| feet[1] <= surface + 0.05)
}
