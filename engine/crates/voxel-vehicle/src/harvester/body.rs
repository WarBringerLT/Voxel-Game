//! The combine itself: body, cab, grain tank, engine deck, feeder house,
//! two-section unloading auger and wheels.

use std::f32::consts::{PI, TAU};

use crate::articulated::{Articulated, Motion, Part};
use crate::model::{Mat, Material, VoxelModel};

pub(super) const WHEELBASE: f32 = 130.0;
pub(super) const REAR_R: f32 = 22.0;
pub(super) const FRONT_R: f32 = 36.0;
/// Where a header pins to the feeder house.
pub(super) const MOUNT_Z: f32 = 170.0;
/// Feeder house rear hinge.
pub(super) const FEEDER_HINGE: [f32; 3] = [0.0, 52.0, 140.0];
/// Auger pivot on top of the grain tank.
pub(super) const AUGER_PIVOT: [f32; 3] = [-46.0, 120.0, 86.0];
/// Hinge between the two auger sections.
const AUGER_ELBOW: [f32; 3] = [-100.0, 120.0, 92.0];
/// Open spout mouth.
pub(super) const SPOUT: [f32; 3] = [-152.0, 106.0, 86.0];

pub(super) struct Paint {
    pub red: Mat,
    pub red_dark: Mat,
    pub white: Mat,
    pub black: Mat,
    pub tyre: Mat,
    pub rim: Mat,
    pub steel: Mat,
    pub polished: Mat,
    pub glass: Mat,
    pub seat: Mat,
    pub yellow: Mat,
    pub orange: Mat,
    pub green: Mat,
    pub grain: Mat,
    pub seed: Mat,
    pub head: Mat,
    pub tail: Mat,
    pub amber: Mat,
}

pub(super) fn palette() -> (VoxelModel, Paint) {
    let mut m = VoxelModel::new([1, 1, 1], [0.0; 3]);
    let paint = Paint {
        red: m.material(Material::paint([196, 22, 18], 0.55)),
        red_dark: m.material(Material::paint([142, 14, 12], 0.4)),
        white: m.material(Material::paint([236, 234, 226], 0.3)),
        black: m.material(Material::opaque([24, 24, 26])),
        tyre: m.material(Material::opaque([30, 30, 32])),
        rim: m.material(Material::paint([176, 30, 22], 0.5)),
        steel: m.material(Material::paint([88, 90, 96], 0.3)),
        polished: m.material(Material::paint([150, 154, 160], 0.5)),
        glass: m.material(Material::glass([150, 190, 210])),
        seat: m.material(Material::opaque([48, 46, 44])),
        yellow: m.material(Material::paint([240, 210, 60], 0.3)),
        orange: m.material(Material::paint([226, 120, 24], 0.3)),
        green: m.material(Material::paint([52, 96, 48], 0.3)),
        grain: m.material(Material::opaque([214, 172, 72])),
        seed: m.material(Material::opaque([66, 56, 48])),
        head: m.material(Material::lamp([255, 244, 214])),
        tail: m.material(Material::lamp([235, 30, 24])),
        amber: m.material(Material::lamp([255, 150, 20])),
    };
    (m, paint)
}

/// The combine without a header. Part names: `body`, `grain`, `seed`,
/// `feeder`, `auger_inner`, `auger_outer` and four wheels.
pub fn harvester_parts() -> Articulated {
    let (pal, p) = palette();
    let grid = |min, max, hinge| VoxelModel::framed(min, max, hinge).with_palette(&pal);
    let mut a = Articulated::default();

    let mut body = grid([-72, 0, -30], [72, 142, 172], [0.0; 3]);
    paint_body(&mut body, &p);
    let body = a.push(Part::new("body", body, [0.0; 3]).shadow());

    // Crop surfaces, hidden inside the body while the tank is empty.
    for (name, mat) in [("grain", p.grain), ("seed", p.seed)] {
        let hinge = [0.0, 90.0, 62.0];
        let mut surface = grid([-38, 87, 32], [38, 92, 94], hinge);
        surface.block([-37, 88, 33], [36, 90, 92], mat);
        a.push(Part::new(name, surface, hinge).child_of(body));
    }

    let mut feeder = grid([-20, 6, 138], [20, 64, 172], FEEDER_HINGE);
    for z in 140..171 {
        let low = 40 - (z - 140);
        feeder.block([-18, low, z], [17, low + 20, z], p.red_dark);
        feeder.block([-19, low + 8, z], [-19, low + 11, z], p.black);
        feeder.block([18, low + 8, z], [18, low + 11, z], p.black);
    }
    a.push(Part::new("feeder", feeder, FEEDER_HINGE).child_of(body));

    let [px, py, pz] = AUGER_PIVOT;
    let [ex, ..] = AUGER_ELBOW;
    let mut inner = grid([-106, 112, 78], [-40, 128, 94], AUGER_PIVOT);
    inner.cylinder_x(ex as i32, px as i32 + 4, py, pz, 5.0, p.red);
    inner.cylinder_x(ex as i32, ex as i32 + 4, py, pz, 6.5, p.black);
    inner.cylinder_x(-76, -73, py, pz, 6.0, p.white);
    let inner = a.push(
        Part::new("auger_inner", inner, AUGER_PIVOT)
            .child_of(body)
            .stage(
                Motion::RotY {
                    closed: -PI / 2.0,
                    open: 0.0,
                },
                0.0,
                0.7,
            ),
    );
    let mut outer = grid([-160, 100, 78], [-96, 128, 96], AUGER_ELBOW);
    outer.cylinder_x(-154, ex as i32, py, pz, 4.5, p.red);
    outer.cylinder_x(ex as i32 - 4, ex as i32, py, pz, 6.0, p.black);
    outer.block([-156, 108, 82], [-148, 124, 90], p.red_dark);
    outer.block([-156, 104, 82], [-148, 107, 90], p.black);
    a.push(
        Part::new("auger_outer", outer, AUGER_ELBOW)
            .child_of(inner)
            .stage(
                Motion::RotY {
                    closed: PI,
                    open: 0.0,
                },
                0.3,
                1.0,
            ),
    );

    for (name, x0, x1, z, r, left, steers) in [
        ("front_left", -72, -46, WHEELBASE, FRONT_R, true, false),
        ("front_right", 46, 72, WHEELBASE, FRONT_R, false, false),
        ("rear_left", -54, -38, 0.0, REAR_R, true, true),
        ("rear_right", 38, 54, 0.0, REAR_R, false, true),
    ] {
        let hinge = [(x0 + x1) as f32 * 0.5, r, z];
        let ri = r as i32 + 2;
        let mut w = grid(
            [x0 - 1, 0, z as i32 - ri],
            [x1 + 1, 2 * ri, z as i32 + ri],
            hinge,
        );
        paint_wheel(&mut w, &p, x0, x1, r, z, left);
        let mut part = Part::new(name, w, hinge).child_of(body).wheel(r);
        if steers {
            part = part.steering();
        }
        a.push(part);
    }
    a
}

/// Lugged tyre with a dished red rim (axle along X), resting on y = 0.
fn paint_wheel(m: &mut VoxelModel, p: &Paint, x0: i32, x1: i32, r: f32, z: f32, left: bool) {
    m.cylinder_x(x0, x1, r, z, r - 1.5, p.tyre);
    // A multiple of four so one lug sits exactly on the ground.
    let lugs = (r * 0.9) as i32 / 4 * 4;
    for k in 0..lugs {
        let (s, c) = (k as f32 / lugs as f32 * TAU).sin_cos();
        let off = if k % 2 == 0 { 0 } else { (x1 - x0) / 3 };
        for x in x0 + off..x0 + off + (x1 - x0) * 2 / 3 {
            m.set(
                x,
                (r + s * (r - 0.5)) as i32,
                (z + c * (r - 0.5)) as i32,
                p.black,
            );
        }
    }
    let face = if left { x0 } else { x1 - 2 };
    m.cylinder_x(face, face + 2, r, z, r * 0.6, p.rim);
    m.cylinder_x(face, face + 2, r, z, r * 0.45, 0);
    m.cylinder_x(face + 2, face + 3, r, z, r * 0.45, p.red_dark);
    m.cylinder_x(face + 1, face + 3, r, z, r * 0.18, p.steel);
    for k in 0..6 {
        let (s, c) = (k as f32 / 6.0 * TAU).sin_cos();
        let hub = if left { face + 1 } else { face };
        m.set(
            hub,
            (r + s * r * 0.3) as i32,
            (z + c * r * 0.3) as i32,
            p.polished,
        );
    }
}

fn paint_body(m: &mut VoxelModel, p: &Paint) {
    // Left half (x < 0), mirrored below.
    m.block([-26, 24, -20], [-1, 45, 140], p.steel);
    m.cylinder_x(-46, 0, FRONT_R, WHEELBASE, 5.0, p.steel);
    m.cylinder_x(-38, 0, REAR_R, 0.0, 3.0, p.steel);
    // Threshing body: stripe, side louvres, service panel seams, chute.
    m.block([-40, 46, -24], [-1, 91, 112], p.red);
    m.block([-41, 70, -24], [-41, 74, 112], p.white);
    m.block([-41, 67, -24], [-41, 68, 112], p.yellow);
    for z in (0..60).step_by(8) {
        m.block([-41, 50, z], [-41, 62, z + 3], p.black);
    }
    for z in [66, 96] {
        m.block([-41, 48, z], [-41, 64, z], p.red_dark);
        m.block([-42, 56, z + 4], [-42, 57, z + 8], p.polished);
    }
    m.block([-32, 30, -27], [-1, 56, -25], p.black);
    for y in (34..56).step_by(5) {
        m.block([-30, y, -28], [-1, y, -28], p.steel);
    }
    m.block([-38, 80, -25], [-32, 86, -25], p.tail);
    m.block([-30, 80, -25], [-27, 86, -25], p.amber);
    // Engine deck behind the tank, with vent slats on top and side.
    m.block([-40, 92, -24], [-1, 105, 27], p.red_dark);
    for z in (-20..24).step_by(5) {
        m.block([-34, 106, z], [-6, 106, z + 2], p.black);
        m.block([-41, 95, z], [-41, 102, z + 2], p.black);
    }
    m.block([-40, 106, -24], [-37, 106, 27], p.white);
    // Grain tank: open box on top of the body with a flared rim.
    m.block([-40, 92, 30], [-38, 125, 95], p.red);
    m.block([-40, 92, 30], [-1, 125, 32], p.red);
    m.block([-40, 92, 93], [-1, 125, 95], p.red);
    m.block([-41, 108, 30], [-41, 111, 95], p.white);
    m.block([-42, 125, 29], [-39, 126, 96], p.black);
    m.block([-42, 125, 29], [-1, 126, 31], p.black);
    m.block([-42, 125, 94], [-1, 126, 96], p.black);
    // Front drive wheel mudguards.
    for i in 0..=28 {
        let (s, c) = (PI * (0.12 + 0.76 * i as f32 / 28.0)).sin_cos();
        let rr = FRONT_R + 5.0;
        let (y, z) = ((FRONT_R + rr * s) as i32, (WHEELBASE + rr * c) as i32);
        m.block([-70, y, z - 1], [-41, y + 1, z + 1], p.red);
    }
    // Cab: platform, pillars, glass all round, roof with white cap.
    m.block([-24, 46, 112], [-1, 71, 139], p.red);
    m.block([-32, 72, 112], [-1, 76, 157], p.black);
    for z in [112, 133, 155] {
        m.block([-30, 77, z], [-28, 127, z + 2], p.black);
    }
    m.block([-30, 80, 115], [-30, 125, 132], p.glass);
    m.block([-30, 80, 136], [-30, 125, 154], p.glass);
    m.block([-27, 77, 157], [-1, 127, 157], p.glass);
    m.block([-27, 96, 112], [-1, 127, 112], p.glass);
    m.block([-27, 77, 112], [-1, 95, 113], p.red_dark);
    m.block([-31, 96, 137], [-31, 97, 142], p.polished);
    m.block([-33, 128, 108], [-1, 131, 161], p.red);
    m.block([-31, 132, 110], [-1, 133, 159], p.white);
    // Work lights front and rear, mirrors on arms.
    for x in [-29, -18] {
        m.block([x, 128, 162], [x + 5, 130, 162], p.head);
    }
    m.block([-28, 128, 107], [-23, 130, 107], p.head);
    m.line([-30.0, 116.0, 156.0], [-44.0, 112.0, 164.0], 0.8, p.black);
    m.block([-48, 102, 163], [-43, 116, 165], p.black);
    m.block([-47, 104, 162], [-44, 114, 162], p.polished);
    // Headlights and markers under the cab.
    m.block([-23, 62, 140], [-17, 67, 140], p.head);
    m.block([-15, 62, 140], [-12, 67, 140], p.amber);
    // Seat.
    m.block([-8, 77, 122], [-1, 86, 134], p.seat);
    m.block([-8, 87, 120], [-1, 106, 123], p.seat);
    m.mirror_frame_x();

    // Ladder with handrails to the cab (left).
    for y in [18, 28, 40, 52, 64] {
        m.block([-45, y, 116], [-31, y + 1, 127], p.polished);
    }
    for z in [115.0, 128.0] {
        m.line([-45.0, 18.0, z], [-45.0, 66.0, z], 0.8, p.black);
        m.line([-45.0, 66.0, z], [-33.0, 100.0, z], 0.8, p.yellow);
    }
    // Exhaust stack with cap and heat shield (right), air intake (left).
    m.cylinder_y(100, 140, 34.0, 4.0, 3.5, p.black);
    m.cylinder_y(112, 126, 34.0, 4.0, 4.5, p.steel);
    m.cylinder_y(138, 141, 34.0, 4.0, 4.5, p.polished);
    m.cylinder_y(106, 116, -28.0, -12.0, 3.0, p.black);
    m.cylinder_y(116, 123, -28.0, -12.0, 6.0, p.black);
    // Steering column and wheel, beacon, auger turret.
    m.line([0.0, 77.0, 148.0], [0.0, 96.0, 140.0], 1.0, p.black);
    m.line([-7.0, 97.0, 140.0], [7.0, 97.0, 140.0], 0.8, p.black);
    m.cylinder_y(134, 138, 20.0, 116.0, 3.5, p.amber);
    let [px, py, pz] = AUGER_PIVOT;
    m.cylinder_y(80, py as i32, px, pz, 4.5, p.red_dark);
    m.cylinder_y(py as i32 - 7, py as i32 - 4, px, pz, 6.0, p.black);
}
