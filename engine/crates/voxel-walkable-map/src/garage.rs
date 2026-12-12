//! Mechanic garage shutter: lifts, then retracts along the ceiling like a
//! home garage door, with a visible tension spring.

use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

fn fill_box(world: &mut BrickMap, min: [i32; 3], size: [i32; 3], id: u16) {
    if size.iter().any(|&s| s <= 0) {
        return;
    }
    world
        .fill(VoxelBox::from_min_size(VoxelPos::from_array(min), size), id)
        .expect("garage fill within edit limits");
}

/// Door opening on the garage's south face (cubes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GarageDoorSpec {
    pub x0: i32,
    pub x1: i32,
    pub z: i32,
    pub y0: i32,
    pub height: i32,
    pub panel: u16,
    pub spring: u16,
}

impl GarageDoorSpec {
    pub fn contains_xz(&self, x: f32, z: f32, radius: f32) -> bool {
        let cx = (self.x0 + self.x1) as f32 * 0.5;
        let dx = x - cx;
        let dz = z - self.z as f32;
        dx * dx + dz * dz <= radius * radius
    }
}

/// `open` is 0 closed … 1 fully open. First half lifts; second half slides
/// back into the bay (north, +Z from a south-facing door).
pub fn apply_garage_door(world: &mut BrickMap, spec: GarageDoorSpec, open: f32) {
    let open = open.clamp(0.0, 1.0);
    let thick = 3;
    // Clear the previous shutter volume (opening + ceiling track).
    let track = spec.height + 8;
    let _ = world.fill(
        VoxelBox::from_min_size(
            VoxelPos::new(spec.x0, spec.y0, spec.z - 2),
            [spec.x1 - spec.x0, spec.height + 6, track],
        ),
        voxel_bricks::AIR,
    );

    let lift = (open * 2.0).min(1.0);
    let slide = ((open - 0.5) * 2.0).max(0.0);
    let y_lift = spec.y0 + (lift * spec.height as f32).round() as i32;
    let z_slide = spec.z + (slide * (spec.height as f32 * 0.85)).round() as i32;

    if open < 0.5 {
        // Vertical shutter in the opening, rising.
        let remain = spec.y0 + spec.height - y_lift;
        if remain > 0 {
            fill_box(
                world,
                [spec.x0, y_lift, spec.z],
                [spec.x1 - spec.x0, remain, thick],
                spec.panel,
            );
        }
    } else {
        // Horizontal panel on the ceiling track, sliding inward.
        fill_box(
            world,
            [spec.x0, spec.y0 + spec.height - 2, z_slide],
            [spec.x1 - spec.x0, 3, spec.height],
            spec.panel,
        );
    }

    // Tension spring above the opening: coils tighten as the door opens.
    let coils = 10;
    let stretch = 18 - (open * 8.0).round() as i32;
    for i in 0..coils {
        let y = spec.y0 + spec.height + 4 + i * stretch / coils;
        fill_box(world, [spec.x0 + 4, y, spec.z + 6], [6, 2, 6], spec.spring);
        fill_box(world, [spec.x1 - 10, y, spec.z + 6], [6, 2, 6], spec.spring);
    }
}

/// Smooth 0..1 with a springy ease (overshoot kept tiny).
pub fn spring_step(current: f32, target: f32, dt: f32) -> f32 {
    let omega = 7.5;
    let next = current + (target - current) * (1.0 - (-omega * dt).exp());
    next.clamp(0.0, 1.0)
}
