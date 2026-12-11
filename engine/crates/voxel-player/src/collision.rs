//! Swept upright AABB movement against [`SolidWorld`].

use voxel_bricks::VoxelPos;

use crate::config::PlayerConfig;
use crate::world::SolidWorld;

/// Small separation so resting on a floor does not count as overlap.
const SKIN: f32 = 0.001;

const SWEEP_ITERATIONS: u32 = 16;

/// Max motion along one axis per sweep segment (voxels). Keeps thin floors from
/// being skipped when vertical speed is clamped above one cube.
const MAX_SWEEP_SEGMENT: f32 = 0.5;

/// Move `feet` by `delta`, resolving collisions. Returns whether the body is
/// supported from below after the move.
pub fn move_and_collide(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    delta: [f32; 3],
) -> CollisionResult {
    resolve_penetration(feet, config, world);

    let mut hit_ceiling = false;
    let mut hit_floor = false;

    // Resolve vertical first so horizontal slides do not dig into floors.
    for axis in [1usize, 0, 2] {
        let d = delta[axis];
        if d == 0.0 {
            continue;
        }
        let moved = sweep_axis_segmented(feet, config, world, axis, d);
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

/// Try horizontal motion; when blocked, step up to `config.step_height`, move,
/// then settle back down onto the real surface (stairs, voxel slopes, kerbs).
/// Returns true when the full planar move was applied.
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

    resolve_penetration(feet, config, world);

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

    // Lift as far as the head room allows (up to step height), sweep, then
    // drop back onto whatever is under the body.
    let mut raised = start;
    let lift = sweep_axis_segmented(&mut raised, config, world, 1, config.step_height);
    if lift <= SKIN {
        *feet = trial;
        return false;
    }
    apply_planar_sweep(&mut raised, config, world, delta_x, delta_z);
    sweep_axis_segmented(&mut raised, config, world, 1, -lift);

    // Keep whichever attempt got further (a slope may still stop a stride
    // part-way, but never worse than sliding along it).
    let progress = |p: &[f32; 3]| {
        let dx = p[0] - start[0];
        let dz = p[2] - start[2];
        dx * delta_x + dz * delta_z
    };
    if progress(&raised) > progress(&trial) + SKIN {
        *feet = raised;
        return planar_move_complete(start, raised, delta_x, delta_z);
    }
    *feet = trial;
    false
}

/// Ground-follow when walking downhill: drop onto support up to `max_drop`
/// below the feet instead of leaving the ground for a frame.
pub fn stick_to_ground(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    max_drop: f32,
) {
    let mut probe = *feet;
    let moved = sweep_axis_segmented(&mut probe, config, world, 1, -max_drop);
    if moved > -max_drop + SKIN {
        // Hit support within range.
        *feet = probe;
    }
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
        sweep_axis_segmented(feet, config, world, 0, delta_x);
    }
    if delta_z != 0.0 {
        sweep_axis_segmented(feet, config, world, 2, delta_z);
    }
}

fn planar_move_complete(before: [f32; 3], after: [f32; 3], delta_x: f32, delta_z: f32) -> bool {
    (after[0] - before[0] - delta_x).abs() < SKIN && (after[2] - before[2] - delta_z).abs() < SKIN
}

fn sweep_axis_segmented(
    feet: &mut [f32; 3],
    config: &PlayerConfig,
    world: &impl SolidWorld,
    axis: usize,
    delta: f32,
) -> f32 {
    if delta == 0.0 {
        return 0.0;
    }
    let sign = delta.signum();
    let mut remaining = delta.abs();
    let mut moved = 0.0f32;
    while remaining > 0.0 {
        let step = remaining.min(MAX_SWEEP_SEGMENT) * sign;
        let applied = sweep_axis(feet, config, world, axis, step);
        moved += applied;
        if (applied - step).abs() > SKIN {
            break;
        }
        remaining -= step.abs();
    }
    moved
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
        // Already intersecting — do not dig further; [`resolve_penetration`]
        // pulls the body out.
        return 0.0;
    }

    // Binary search the last non-colliding offset. `lo` is always safe;
    // `hi` is always colliding (or the rejected full delta).
    //
    // Important: apply `lo`, never `hi`. Using `hi` for negative deltas used to
    // plant feet slightly inside the floor; with the toe bias that embed was
    // invisible to the next query and could accumulate into a fall-through.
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
    feet[axis] += lo;
    lo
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

/// Push the capsule up onto support (or out of an overlapping solid) when the
/// body AABB intersects the world.
pub fn resolve_penetration(feet: &mut [f32; 3], config: &PlayerConfig, world: &impl SolidWorld) {
    if !overlaps_solid(feet, config, world) {
        return;
    }
    if let Some(surface) = support_feet_y(*feet, config, world) {
        if surface >= feet[1] - config.capsule_height {
            feet[1] = surface;
            if !overlaps_solid(feet, config, world) {
                return;
            }
        }
    }
    // Walk upward until free (capped) — recovers from deep embeds.
    let start = feet[1];
    let mut y = 0.0f32;
    while y <= config.capsule_height + 2.0 {
        feet[1] = start + y;
        if !overlaps_solid(feet, config, world) {
            return;
        }
        y += 0.25;
    }
    feet[1] = start;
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
    // Include the cube the feet currently occupy so slight penetration still
    // finds the supporting voxel.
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
    // Allow a small drop onto the surface and a tiny embed from sweep error.
    if (feet[1] - surface).abs() <= 0.25 {
        feet[1] = surface;
    }
}

pub fn is_grounded(feet: &[f32; 3], config: &PlayerConfig, world: &impl SolidWorld) -> bool {
    if let Some(surface) = support_feet_y(*feet, config, world) {
        if (feet[1] - surface).abs() <= 0.05 {
            return true;
        }
    }
    // Short downward probe: stopped early ⇒ solid support immediately below.
    let mut probe = *feet;
    let requested = -0.08f32;
    let moved = sweep_axis(&mut probe, config, world, 1, requested);
    moved > requested + SKIN
}
