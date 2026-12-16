//! Header models and the detached header that stands in the world.

use std::f32::consts::TAU;

use glam::{Mat4, Vec3};

use super::body::{MOUNT_Z, Paint, palette};
use super::spec::{HeaderSpec, HeaderStyle};
use super::yaw_box;
use crate::articulated::{Articulated, Part, PoseInput};
use crate::collide::YawBox;
use crate::draw::{MeshId, VehicleInstance, articulated_instances};
use crate::model::VoxelModel;

/// Cutter bar position along z.
pub(super) const KNIFE_Z: f32 = 200.0;
const TROUGH_HINGE: [f32; 3] = [0.0, 19.0, 182.0];
const GRAIN_REEL_HINGE: [f32; 3] = [0.0, 36.0, 194.0];
const SUN_REEL_HINGE: [f32; 3] = [0.0, 34.0, 190.0];

/// Parts of one header, authored in the combine's frame, lowered: `header`,
/// `trough_auger` and the spinning `reel`.
pub fn header_parts(spec: &HeaderSpec) -> Articulated {
    let (pal, p) = palette();
    let grid = |min, max, hinge| VoxelModel::framed(min, max, hinge).with_palette(&pal);
    let h = spec.half_width();
    let mut a = Articulated::default();

    let hinge = [0.0, 6.0, MOUNT_Z];
    let mut frame = grid([-h, 0, 170], [h, 64, 226], hinge);
    match spec.style {
        HeaderStyle::Grain => paint_grain(&mut frame, &p, h),
        HeaderStyle::Sunflower => paint_sunflower(&mut frame, &p, h),
    }
    let frame = a.push(Part::new("header", frame, hinge).shadow());

    let [_, ty, tz] = TROUGH_HINGE;
    let mut trough = grid([-h, 8, 172], [h, 31, 193], TROUGH_HINGE);
    trough.cylinder_x(-h + 3, h - 3, ty, tz, 3.0, p.steel);
    for x in -h + 3..h - 3 {
        // Flights of opposite hand feed the crop to the centre.
        let turn = (x as f32 + 0.5).abs() * 0.35;
        for r in 3..=7 {
            for w in -1..=1 {
                let (s, c) = (turn + w as f32 * 0.12).sin_cos();
                let y = (ty + s * r as f32).floor() as i32;
                let z = (tz + c * r as f32).floor() as i32;
                trough.set(x, y, z, p.polished);
            }
        }
    }
    a.push(Part::new("trough_auger", trough, TROUGH_HINGE).child_of(frame));

    let (hinge, bats, radius, bat) = match spec.style {
        HeaderStyle::Grain => (GRAIN_REEL_HINGE, 5, 12.0, p.yellow),
        HeaderStyle::Sunflower => (SUN_REEL_HINGE, 4, 7.0, p.orange),
    };
    let [_, cy, cz] = hinge;
    let mut reel = grid([-h, 16, 174], [h, 56, 210], hinge);
    reel.cylinder_x(-h + 3, h - 3, cy, cz, 2.0, p.steel);
    let spokes = (h / 40).max(2);
    for k in 0..bats {
        let (s, c) = (k as f32 / bats as f32 * TAU).sin_cos();
        let (y, z) = (cy + radius * s, cz + radius * c);
        let (yi, zi) = (y.floor() as i32, z.floor() as i32);
        reel.block([-h + 4, yi, zi], [h - 5, yi + 1, zi + 1], bat);
        for x in (-h + 7..h - 6).step_by(8) {
            reel.block([x, yi - 2, zi], [x, yi - 1, zi], p.black);
        }
        for i in 0..=spokes {
            let x = -h as f32 + 4.5 + i as f32 * (2 * h - 9) as f32 / spokes as f32;
            reel.line([x, cy, cz], [x, y, z], 0.8, p.black);
        }
    }
    a.push(Part::new("reel", reel, hinge).child_of(frame));
    a
}

/// Parts common to both styles, left half: trough floor, back wall, end
/// sheet, reel arm, hazard marker and a parking stand.
fn paint_trough(m: &mut VoxelModel, p: &Paint, h: i32, wall_top: i32, axle: [f32; 3]) {
    m.block([-h, 6, 172], [-1, 7, 196], p.steel);
    m.block([-h, 8, 170], [-1, wall_top, 172], p.red);
    m.block([-h, wall_top + 1, 170], [-1, wall_top + 2, 172], p.black);
    m.block([-h, 24, 170], [-1, 27, 170], p.white);
    m.block([-h, 6, 170], [-h + 2, 30, 198], p.red);
    m.block([-h, 31, 170], [-h + 2, 32, 190], p.black);
    let x = -h as f32 + 2.5;
    m.line(
        [x, wall_top as f32, 171.0],
        [x, axle[1], axle[2]],
        1.2,
        p.black,
    );
    m.block([-h, 33, 170], [-h + 4, 38, 170], p.amber);
    m.block([-h + 10, 0, 176], [-h + 13, 5, 180], p.black);
}

fn paint_grain(m: &mut VoxelModel, p: &Paint, h: i32) {
    paint_trough(m, p, h, 40, GRAIN_REEL_HINGE);
    // Long pointed side divider.
    let x = -h as f32 + 1.5;
    for y in [10.0, 18.0, 26.0] {
        m.line([x, y, 196.0], [x, 7.0, 207.0], 1.2, p.yellow);
    }
    // Cutter bar with guard teeth.
    m.block([-h + 3, 5, 197], [-1, 6, 199], p.black);
    for x in (-h + 4..-2).step_by(6) {
        m.block([x, 5, 200], [x + 1, 5, 202], p.polished);
    }
    m.mirror_frame_x();
}

fn paint_sunflower(m: &mut VoxelModel, p: &Paint, h: i32) {
    paint_trough(m, p, h, 46, SUN_REEL_HINGE);
    // Slatted deflector that keeps the heads in.
    for x in (-h + 2..-1).step_by(7) {
        m.block([x, 49, 170], [x + 1, 58, 171], p.steel);
    }
    m.block([-h, 59, 170], [-1, 60, 171], p.red);
    m.mirror_frame_x();

    // Catch pans with a snout between each pair and at both ends.
    let count = (2 * h / 18).max(1);
    let pitch = (2 * h - 10) as f32 / count as f32;
    let centre = |k: i32| -h as f32 + 5.0 + k as f32 * pitch;
    for k in 0..count {
        let (a, b) = (centre(k) as i32 + 4, centre(k + 1) as i32 - 5);
        m.block([a, 8, 196], [b, 8, 213], p.orange);
        m.block([a, 9, 212], [b, 10, 213], p.yellow);
    }
    for k in 0..=count {
        let x = centre(k);
        for z in 196..224 {
            let t = (z - 196) as f32 / 28.0;
            let half = 4.5 * (1.0 - t) + 0.6;
            let top = 9.0 + 11.0 * (1.0 - t);
            let mat = if z >= 217 { p.yellow } else { p.green };
            m.block(
                [(x - half).floor() as i32, 5, z],
                [(x + half) as i32 - 1, top as i32, z],
                mat,
            );
        }
        m.line([x, 21.0, 196.0], [x, 10.0, 220.0], 0.6, p.polished);
    }
}

/// A header standing on the ground, waiting to be picked up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetachedHeader {
    pub spec: &'static HeaderSpec,
    /// Mount point (middle of its back wall) on the ground, world cubes.
    pub pos: [f32; 3],
    /// Heading of the combine that would pick it up.
    pub yaw: f32,
    /// Wear 0..1.
    pub condition: f32,
}

impl DetachedHeader {
    pub fn new(spec: &'static HeaderSpec, pos: [f32; 3], yaw: f32) -> Self {
        Self {
            spec,
            pos,
            yaw,
            condition: 1.0,
        }
    }

    /// Player collision box.
    pub fn boxes(&self) -> [YawBox; 1] {
        let h = self.spec.half_width() as f32;
        let z = [0.0, self.spec.front_z() - MOUNT_Z];
        [yaw_box(self.pos, self.yaw, [-h, h], [0.0, 48.0], z)]
    }

    /// True when a player at `eye` looking along `dir` is within `reach`.
    pub fn in_reach(&self, eye: [f32; 3], dir: [f32; 3], reach: f32) -> bool {
        let [b] = self.boxes();
        (0..=(reach / 4.0) as i32).any(|i| {
            let t = i as f32 * 4.0;
            b.contains([0, 1, 2].map(|k| eye[k] + dir[k] * t))
        })
    }

    /// Draw instances; `parts` comes from [`header_parts`] for this spec.
    pub fn instances(
        &self,
        parts: &Articulated,
        meshes: &[MeshId],
        lamps_on: bool,
    ) -> Vec<VehicleInstance> {
        let world = Mat4::from_translation(Vec3::from(self.pos))
            * Mat4::from_rotation_y(self.yaw)
            * Mat4::from_translation(Vec3::new(0.0, 0.0, -MOUNT_Z));
        articulated_instances(parts, meshes, world, PoseInput::default(), lamps_on, 0.0)
    }
}
