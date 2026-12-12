//! Mechanic garage shutter: a sectional door that rides up the opening and
//! back under the ceiling like a home garage door, wound by a torsion spring
//! above the opening.

use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

fn fill_box(world: &mut BrickMap, min: [i32; 3], size: [i32; 3], id: u16) {
    if size.iter().any(|&s| s <= 0) {
        return;
    }
    crate::region::fill(
        world,
        VoxelBox::from_min_size(VoxelPos::from_array(min), size),
        id,
    )
    .expect("garage fill within edit limits");
}

/// Door opening on the garage's south face (cubes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GarageDoorSpec {
    pub x0: i32,
    pub x1: i32,
    /// Outer face of the wall the door sits in (the bay runs toward +Z).
    pub z: i32,
    pub y0: i32,
    pub height: i32,
    pub panel: u16,
    pub spring: u16,
}

/// Wall thickness of the garage shell the door sits in.
const WALL: i32 = 4;
/// Door panel thickness.
const PANEL: i32 = 3;

impl GarageDoorSpec {
    pub fn contains_xz(&self, x: f32, z: f32, radius: f32) -> bool {
        let cx = (self.x0 + self.x1) as f32 * 0.5;
        let dx = x - cx;
        let dz = z - self.z as f32;
        dx * dx + dz * dz <= radius * radius
    }

    /// How far the fully open door sits back past the bend (cubes).
    fn overrun(&self) -> i32 {
        self.height / 5
    }

    /// Track length past the bend: room for the whole door plus overrun.
    fn track_len(&self) -> i32 {
        self.height + self.overrun()
    }

    /// Y of the horizontal track (panel underside), just below the lintel.
    fn track_y(&self) -> i32 {
        self.y0 + self.height - PANEL
    }

    /// Everything the door and spring can occupy, as `(min, size)` boxes.
    fn swept(&self) -> [([i32; 3], [i32; 3]); 3] {
        let w = self.x1 - self.x0;
        [
            // Opening (in the wall plane, below the lintel).
            ([self.x0, self.y0, self.z], [w, self.height, PANEL]),
            // Ceiling track behind the wall.
            (
                [self.x0, self.track_y(), self.z + WALL],
                [w, PANEL, self.track_len()],
            ),
            // Torsion spring and shaft above the opening, behind the lintel.
            (
                [self.x0, self.y0 + self.height + 4, self.z + WALL + 2],
                [w, 10, 10],
            ),
        ]
    }
}

/// Draws the door at `open` (0 closed … 1 fully open).
///
/// The door is one panel strip `height` long riding a track that runs up the
/// opening and bends back under the ceiling. Opening slides the strip along
/// the track: the bottom edge lifts while the top sections roll back, and
/// for the last stretch the whole door slides further back. Each call clears
/// only the track and spring volume, so repeated calls leave nothing behind.
pub fn apply_garage_door(world: &mut BrickMap, spec: GarageDoorSpec, open: f32) {
    let open = open.clamp(0.0, 1.0);
    for (min, size) in spec.swept() {
        fill_box(world, min, size, voxel_bricks::AIR);
    }

    let h = spec.height;
    let w = spec.x1 - spec.x0;
    // Door occupies track distance `t .. t + h`: `0..h` is the vertical run
    // (from the floor up), beyond `h` the horizontal run (from the wall back).
    let t = (open * (h + spec.overrun()) as f32).round() as i32;
    let vertical = (t.min(h), (t + h).min(h));
    if vertical.1 > vertical.0 {
        fill_box(
            world,
            [spec.x0, spec.y0 + vertical.0, spec.z],
            [w, vertical.1 - vertical.0, PANEL],
            spec.panel,
        );
    }
    let flat = ((t - h).max(0), t);
    if flat.1 > flat.0 {
        fill_box(
            world,
            [spec.x0, spec.track_y(), spec.z + WALL + flat.0],
            [w, PANEL, flat.1 - flat.0],
            spec.panel,
        );
    }
    // Section joints: a darker seam every fifth of the door (reads as panels).
    let seam = spec.spring;
    for k in 1..5 {
        let d = t + k * h / 5;
        if d < h {
            fill_box(world, [spec.x0, spec.y0 + d, spec.z], [w, 1, 1], seam);
        } else {
            fill_box(
                world,
                [spec.x0, spec.track_y() + PANEL - 1, spec.z + WALL + d - h],
                [w, 1, 1],
                seam,
            );
        }
    }

    // Torsion spring: a shaft across the opening with a coil either side of
    // the centre drum. Closed, the spring is wound tight (close coils); as the
    // door opens it unwinds and the coils spread.
    let shaft_y = spec.y0 + h + 8;
    let shaft_z = spec.z + WALL + 6;
    fill_box(
        world,
        [spec.x0 + 2, shaft_y, shaft_z],
        [w - 4, 2, 2],
        spec.spring,
    );
    let pitch = 3 + (open * 3.0).round() as i32;
    let coil_len = w / 3;
    for side in [spec.x0 + 8, spec.x1 - 8 - coil_len] {
        let mut x = side;
        while x < side + coil_len {
            fill_box(world, [x, shaft_y - 2, shaft_z - 2], [1, 6, 6], spec.spring);
            x += pitch;
        }
    }
    // Drums at the shaft ends carry the lift cables down the track.
    for x in [spec.x0 + 1, spec.x1 - 5] {
        fill_box(world, [x, shaft_y - 3, shaft_z - 3], [4, 8, 8], spec.panel);
    }
}

/// Smooth 0..1 ease toward `target` (critically damped, no overshoot).
pub fn spring_step(current: f32, target: f32, dt: f32) -> f32 {
    let omega = 7.5;
    let next = current + (target - current) * (1.0 - (-omega * dt).exp());
    next.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_bricks::AIR;

    const SHELL: u16 = 5;
    const PANEL_ID: u16 = 6;
    const SPRING_ID: u16 = 7;

    /// A small garage shell (front wall with an opening and a lintel).
    fn garage() -> (BrickMap, GarageDoorSpec) {
        let mut world = BrickMap::new();
        let spec = GarageDoorSpec {
            x0: 20,
            x1: 120,
            z: 0,
            y0: 1,
            height: 80,
            panel: PANEL_ID,
            spring: SPRING_ID,
        };
        // Floor, front wall, back wall.
        fill_box(&mut world, [0, 0, 0], [140, 1, 200], SHELL);
        fill_box(&mut world, [0, 1, 0], [140, 120, WALL], SHELL);
        fill_box(&mut world, [0, 1, 196], [140, 120, WALL], SHELL);
        fill_box(&mut world, [spec.x0, spec.y0, 0], [100, 80, WALL], AIR);
        (world, spec)
    }

    fn snapshot(world: &BrickMap) -> Vec<u16> {
        let mut out = Vec::new();
        for z in -2..200 {
            for y in 0..122 {
                for x in 0..140 {
                    out.push(world.get(VoxelPos::new(x, y, z)));
                }
            }
        }
        out
    }

    #[test]
    fn closed_door_fills_the_opening_and_open_door_clears_it() {
        let (mut world, spec) = garage();
        apply_garage_door(&mut world, spec, 0.0);
        let mid = (spec.x0 + spec.x1) / 2;
        for y in spec.y0..spec.y0 + spec.height {
            assert_ne!(
                world.get(VoxelPos::new(mid, y, spec.z + 1)),
                AIR,
                "gap at y={y}"
            );
        }
        apply_garage_door(&mut world, spec, 1.0);
        for y in spec.y0..spec.track_y() {
            assert_eq!(
                world.get(VoxelPos::new(mid, y, spec.z + 1)),
                AIR,
                "door at y={y}"
            );
        }
        // The door now lies on the ceiling track behind the wall.
        let on_track = (0..spec.track_len())
            .filter(|d| world.get(VoxelPos::new(mid, spec.track_y(), spec.z + WALL + d)) != AIR)
            .count();
        assert_eq!(on_track, spec.height as usize);
    }

    #[test]
    fn lintel_stays_whole() {
        let (mut world, spec) = garage();
        for step in 0..=20 {
            apply_garage_door(&mut world, spec, step as f32 / 20.0);
        }
        for x in spec.x0..spec.x1 {
            for y in spec.y0 + spec.height..spec.y0 + spec.height + 6 {
                assert_eq!(
                    world.get(VoxelPos::new(x, y, 1)),
                    SHELL,
                    "lintel cut at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn door_motion_is_continuous_and_leaves_nothing_behind() {
        let (mut world, spec) = garage();
        apply_garage_door(&mut world, spec, 0.0);
        let closed = snapshot(&world);
        let count = |w: &BrickMap| {
            snapshot(w)
                .iter()
                .filter(|&&id| id == PANEL_ID || id == SPRING_ID)
                .count()
        };
        let mut previous_lift = 0;
        for step in 0..=40 {
            let open = step as f32 / 40.0;
            apply_garage_door(&mut world, spec, open);
            // The bottom edge never drops while opening.
            let mid = (spec.x0 + spec.x1) / 2;
            let lift = (spec.y0..spec.y0 + spec.height)
                .find(|&y| world.get(VoxelPos::new(mid, y, spec.z + 1)) != AIR)
                .map_or(spec.height, |y| y - spec.y0);
            assert!(lift >= previous_lift, "door dropped at open={open}");
            previous_lift = lift;
        }
        let open_count = count(&world);
        for step in (0..=40).rev() {
            apply_garage_door(&mut world, spec, step as f32 / 40.0);
        }
        assert_eq!(
            snapshot(&world),
            closed,
            "a full cycle must restore the closed door"
        );
        // Door and spring keep their size (no smearing between steps).
        let (mut fresh, _) = garage();
        apply_garage_door(&mut fresh, spec, 1.0);
        assert_eq!(open_count, count(&fresh));
    }
}
