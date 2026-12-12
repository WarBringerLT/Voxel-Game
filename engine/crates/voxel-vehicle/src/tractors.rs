//! Tractor catalog: the parked mid tractor plus models in the same look.
//!
//! Every tractor is authored like [`crate::tractor`]: inch cubes, red paint,
//! white roof cap, yellow bonnet stripe, lugged tyres, dished red rims,
//! four-post glass cab, exhaust, beacon. Proportions change with the job;
//! the paint and the voxel language stay the same.
//!
//! Hitch points are in vehicle space: origin at the rear-axle centre on the
//! ground, `+x` right, `+y` up, `+z` forward, units cubes (1 inch). An
//! attachment meets the hitch by putting its own mating pin on that point,
//! with its forward axis along the tractor's forward axis.

use crate::articulated::{Articulated, Part};
use crate::model::{Material, VoxelModel};
use crate::sim::DriveSpec;
use crate::tractor::{TRACTOR_SIZE, tractor_front_hitch, tractor_hitch, tractor_parts};

/// Which tractor a map or shop can park.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TractorKind {
    /// The current farm tractor. Rear drawbar; front point is the bumper.
    Mid,
    /// Compact yard tractor. Same paint, shorter wheelbase and lower cab.
    Utility,
    /// Grass-tutorial tractor. Front three-point sized for a front mower.
    Mower,
    /// Longer field tractor. Bigger rear tyres, taller cab, same family.
    Field,
}

impl TractorKind {
    /// Catalog order. The mid tractor stays first so existing spawn code
    /// can keep treating it as the default.
    pub const ALL: [TractorKind; 4] = [Self::Mid, Self::Utility, Self::Mower, Self::Field];

    /// Stable id a map or save can store.
    pub fn id(self) -> &'static str {
        match self {
            Self::Mid => "mid",
            Self::Utility => "utility",
            Self::Mower => "mower",
            Self::Field => "field",
        }
    }

    /// New models added beside the current tractor. The mid tractor is the
    /// look baseline and is not in this list.
    pub const NEW: [TractorKind; 3] = [Self::Utility, Self::Mower, Self::Field];

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// Where an attachment pins on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitchMount {
    /// Rear drawbar. Trailed tools, including the current plough, drill and
    /// sprayer, meet this point. Same point as [`tractor_hitch`] on the mid
    /// tractor.
    RearDrawbar,
    /// Front mount. A front mower meets this point and hangs ahead of it.
    FrontThreePoint,
}

/// One hitch on a tractor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hitch {
    /// Pin in vehicle space (rear-axle centre, `+z` forward, cubes).
    pub point: [f32; 3],
    pub mount: HitchMount,
}

/// Static description a map can park and an attachment can hitch to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TractorDef {
    pub kind: TractorKind,
    pub id: &'static str,
    pub name: &'static str,
    pub spec: DriveSpec,
    pub front: Hitch,
    pub rear: Hitch,
    /// True when the front hitch is a three-point built to carry the
    /// grass-tutorial front mower.
    pub carries_front_mower: bool,
}

/// Catalog entry for `kind`.
pub fn tractor_def(kind: TractorKind) -> TractorDef {
    let look = look(kind);
    TractorDef {
        kind,
        id: kind.id(),
        name: look.name,
        spec: spec_of(kind),
        front: Hitch {
            point: front_hitch(kind),
            mount: HitchMount::FrontThreePoint,
        },
        rear: Hitch {
            point: rear_hitch(kind),
            mount: HitchMount::RearDrawbar,
        },
        carries_front_mower: kind == TractorKind::Mower,
    }
}

/// Drive spec for `kind`. [`TractorKind::Mid`] matches [`crate::tractor_spec`].
pub fn spec_of(kind: TractorKind) -> DriveSpec {
    if kind == TractorKind::Mid {
        return crate::tractor::tractor_spec();
    }
    let l = look(kind);
    let rear_c = (l.rear_wheel[0] + l.rear_wheel[1]) as f32 * 0.5;
    let front_c = (l.front_wheel[0] + l.front_wheel[1]) as f32 * 0.5;
    let w = l.size[0] as f32;
    DriveSpec {
        wheelbase: l.front_z - l.rear_z,
        rear_track: (w - rear_c) - rear_c,
        front_track: (w - front_c) - front_c,
        half_width: l.cx as f32 - 12.0,
        rear_overhang: l.rear_z - 4.0,
        front_overhang: l.size[2] as f32 - l.rear_z,
        height: l.cab_y1 as f32 + 10.0,
        max_forward_ms: l.max_forward_ms,
        max_reverse_ms: 4.0,
        accel_ms2: l.accel_ms2,
        gentle_brake_ms2: 2.2,
        hard_brake_ms2: 7.0,
        rolling_ms2: 0.35,
        engine_brake_ms2: 0.8,
        max_steer_rad: l.max_steer,
        steer_rate_rad_s: 1.4,
        fuel_capacity_l: l.fuel_l,
        fuel_idle_lph: 2.2,
        fuel_full_lph: l.fuel_full_lph,
        idle_rpm: 850.0,
        max_rpm: 2300.0,
        mass_kg: l.mass_kg,
        max_step: 14.0,
        seat_eye: [0.0, l.cab_y0 as f32 + 48.0, 4.0],
        exit_offset: [-(l.cx as f32 + 28.0), 0.0, 24.0],
    }
}

/// Rear drawbar pin in vehicle space.
pub fn rear_hitch(kind: TractorKind) -> [f32; 3] {
    if kind == TractorKind::Mid {
        return tractor_hitch();
    }
    let l = look(kind);
    [0.0, 20.0, 2.0 - l.rear_z]
}

/// Front hitch pin in vehicle space. The mower tractor's pin sits at the
/// end of its three-point arms, ahead of the nose.
pub fn front_hitch(kind: TractorKind) -> [f32; 3] {
    if kind == TractorKind::Mid {
        return tractor_front_hitch();
    }
    let l = look(kind);
    let z = if kind == TractorKind::Mower {
        l.size[2] as f32 - 2.0
    } else {
        l.size[2] as f32 - 4.0
    };
    [0.0, l.front_hitch_y, z - l.rear_z]
}

/// Model with wheels, pivot at the rear-axle centre on the ground.
pub fn model_of(kind: TractorKind) -> VoxelModel {
    if kind == TractorKind::Mid {
        return crate::tractor::tractor_model();
    }
    build(kind, true).0
}

/// Articulated parts for play: body, rolling rear wheels, steered fronts.
pub fn parts_of(kind: TractorKind) -> Articulated {
    if kind == TractorKind::Mid {
        return tractor_parts();
    }
    let l = look(kind);
    let (body, wheels) = build(kind, false);
    let mut a = Articulated {
        parts: Vec::new(),
        origin: [l.cx as f32, 0.0, l.rear_z],
    };
    let hinge = body.pivot;
    let b = a.push(Part::new("body", body, hinge).shadow());
    for (name, model, hinge, radius, steers) in wheels {
        let mut part = Part::new(name, model, hinge).child_of(b).wheel(radius);
        if steers {
            part = part.steering();
        }
        a.push(part);
    }
    a
}

struct Look {
    name: &'static str,
    size: [i32; 3],
    cx: i32,
    rear_z: f32,
    front_z: f32,
    rear_r: f32,
    front_r: f32,
    rear_wheel: [i32; 2],
    front_wheel: [i32; 2],
    bonnet_x: i32,
    bonnet_z0: i32,
    bonnet_z1: i32,
    bonnet_y0: i32,
    bonnet_top: i32,
    cab_x: i32,
    cab_z0: i32,
    cab_z1: i32,
    cab_y0: i32,
    cab_y1: i32,
    front_hitch_y: f32,
    mass_kg: f32,
    max_forward_ms: f32,
    accel_ms2: f32,
    max_steer: f32,
    fuel_l: f32,
    fuel_full_lph: f32,
}

fn look(kind: TractorKind) -> Look {
    match kind {
        TractorKind::Mid => Look {
            name: "Mid tractor",
            size: TRACTOR_SIZE,
            cx: 62,
            rear_z: 52.0,
            front_z: 160.0,
            rear_r: 34.5,
            front_r: 21.5,
            rear_wheel: [2, 26],
            front_wheel: [14, 29],
            bonnet_x: 40,
            bonnet_z0: 98,
            bonnet_z1: 186,
            bonnet_y0: 50,
            bonnet_top: 84,
            cab_x: 30,
            cab_z0: 24,
            cab_z1: 96,
            cab_y0: 54,
            cab_y1: 122,
            front_hitch_y: 28.0,
            mass_kg: 5200.0,
            max_forward_ms: 11.1,
            accel_ms2: 2.0,
            max_steer: 0.62,
            fuel_l: 160.0,
            fuel_full_lph: 22.0,
        },
        // Shorter yard tractor: same cab language, lower roof, tighter turn.
        TractorKind::Utility => Look {
            name: "Utility tractor",
            size: [108, 116, 168],
            cx: 54,
            rear_z: 44.0,
            front_z: 124.0,
            rear_r: 27.0,
            front_r: 17.0,
            rear_wheel: [2, 22],
            front_wheel: [12, 26],
            bonnet_x: 34,
            bonnet_z0: 78,
            bonnet_z1: 148,
            bonnet_y0: 42,
            bonnet_top: 72,
            cab_x: 26,
            cab_z0: 18,
            cab_z1: 76,
            cab_y0: 46,
            cab_y1: 104,
            front_hitch_y: 22.0,
            mass_kg: 3100.0,
            max_forward_ms: 8.3,
            accel_ms2: 2.2,
            max_steer: 0.70,
            fuel_l: 90.0,
            fuel_full_lph: 14.0,
        },
        // Tutorial tractor: mid proportions, nose opened for a front mower.
        TractorKind::Mower => Look {
            name: "Mower tractor",
            size: [124, 128, 228],
            cx: 62,
            rear_z: 50.0,
            front_z: 152.0,
            rear_r: 32.5,
            front_r: 20.5,
            rear_wheel: [2, 26],
            front_wheel: [14, 29],
            bonnet_x: 40,
            bonnet_z0: 96,
            bonnet_z1: 184,
            bonnet_y0: 48,
            bonnet_top: 82,
            cab_x: 30,
            cab_z0: 22,
            cab_z1: 94,
            cab_y0: 52,
            cab_y1: 118,
            front_hitch_y: 20.0,
            mass_kg: 4300.0,
            max_forward_ms: 9.7,
            accel_ms2: 2.0,
            max_steer: 0.64,
            fuel_l: 130.0,
            fuel_full_lph: 18.0,
        },
        // Longer field tractor: bigger rear tyres, taller cab, same paint.
        TractorKind::Field => Look {
            name: "Field tractor",
            size: [140, 150, 240],
            cx: 70,
            rear_z: 60.0,
            front_z: 188.0,
            rear_r: 40.0,
            front_r: 24.0,
            rear_wheel: [2, 30],
            front_wheel: [16, 34],
            bonnet_x: 44,
            bonnet_z0: 112,
            bonnet_z1: 214,
            bonnet_y0: 56,
            bonnet_top: 96,
            cab_x: 34,
            cab_z0: 26,
            cab_z1: 110,
            cab_y0: 62,
            cab_y1: 136,
            front_hitch_y: 26.0,
            mass_kg: 7100.0,
            max_forward_ms: 12.5,
            accel_ms2: 1.8,
            max_steer: 0.55,
            fuel_l: 220.0,
            fuel_full_lph: 28.0,
        },
    }
}

type WheelPart = (&'static str, VoxelModel, [f32; 3], f32, bool);

fn build(kind: TractorKind, with_wheels: bool) -> (VoxelModel, Vec<WheelPart>) {
    let l = look(kind);
    let mut m = VoxelModel::new(l.size, [l.cx as f32, 0.0, l.rear_z]);
    let p = Palette::new(&mut m);
    let mut wheels = Vec::new();
    if with_wheels {
        paint_wheel(
            &mut m,
            &p,
            l.rear_wheel[0],
            l.rear_wheel[1],
            l.rear_r,
            l.rear_z,
            l.rear_r,
            true,
        );
        paint_wheel(
            &mut m,
            &p,
            l.front_wheel[0],
            l.front_wheel[1],
            l.front_r,
            l.front_z,
            l.front_r,
            true,
        );
    } else {
        let w = l.size[0];
        for (name, x0, x1, r, cz, left, steers) in [
            (
                "rear_left",
                l.rear_wheel[0],
                l.rear_wheel[1],
                l.rear_r,
                l.rear_z,
                true,
                false,
            ),
            (
                "rear_right",
                w - l.rear_wheel[1],
                w - l.rear_wheel[0],
                l.rear_r,
                l.rear_z,
                false,
                false,
            ),
            (
                "front_left",
                l.front_wheel[0],
                l.front_wheel[1],
                l.front_r,
                l.front_z,
                true,
                true,
            ),
            (
                "front_right",
                w - l.front_wheel[1],
                w - l.front_wheel[0],
                l.front_r,
                l.front_z,
                false,
                true,
            ),
        ] {
            let ri = r.ceil() as i32 + 2;
            let mut wm = VoxelModel::framed(
                [x0 - 3, 0, cz as i32 - ri],
                [x1 + 3, (2.0 * r) as i32 + 3, cz as i32 + ri + 1],
                [(x0 + x1) as f32 * 0.5, r, cz],
            )
            .with_palette(&m);
            paint_wheel(&mut wm, &p, x0, x1, r, cz, r, left);
            wheels.push((name, wm, [(x0 + x1) as f32 * 0.5, r, cz], r, steers));
        }
    }

    // Axles and a front beam, same steel as the mid tractor.
    m.cylinder_x(l.rear_wheel[1], l.cx, l.rear_r, l.rear_z, 4.0, p.steel);
    m.cylinder_x(l.front_wheel[1], l.cx, l.front_r, l.front_z, 3.0, p.steel);
    m.fill(
        [l.front_wheel[1], l.front_r as i32 - 4, l.front_z as i32 - 4],
        [l.cx - l.front_wheel[1], 8, 8],
        p.steel,
    );

    // Chassis and engine.
    m.fill(
        [l.cx - 26, 22, (l.rear_z as i32) - 22],
        [26, 24, 48],
        p.steel,
    );
    m.fill(
        [l.bonnet_x + 2, 18, l.bonnet_z0 - 20],
        [(l.cx - l.bonnet_x - 2) * 2, 20, 36],
        p.steel,
    );
    m.fill(
        [l.bonnet_x + 4, 28, l.bonnet_z0],
        [
            (l.cx - l.bonnet_x - 4) * 2,
            20,
            l.bonnet_z1 - l.bonnet_z0 - 8,
        ],
        p.red_dark,
    );
    m.fill(
        [l.bonnet_x + 6, 20, l.bonnet_z0 + 4],
        [
            (l.cx - l.bonnet_x - 6) * 2,
            8,
            l.bonnet_z1 - l.bonnet_z0 - 16,
        ],
        p.black,
    );

    // Bonnet: rounded top, slight nose taper, side vents, yellow stripe.
    let bonnet_len = (l.bonnet_z1 - l.bonnet_z0).max(1) as f32;
    for z in l.bonnet_z0..l.bonnet_z1 {
        let taper = ((z - l.bonnet_z0) as f32 / bonnet_len * 4.0) as i32;
        let x0 = l.bonnet_x + taper;
        let top = l.bonnet_top - taper / 2;
        for x in x0..l.cx {
            let edge = x - x0;
            let round = if edge < 6 {
                6 - ((36 - (6 - edge) * (6 - edge)) as f32).sqrt() as i32
            } else {
                0
            };
            for y in l.bonnet_y0..top - round {
                m.set(x, y, z, p.red);
            }
        }
    }
    let vent_z0 = l.bonnet_z0 + 12;
    let vent_z1 = l.bonnet_z1 - 16;
    for z in (vent_z0..vent_z1).step_by(7) {
        m.fill([l.bonnet_x, l.bonnet_y0 + 8, z], [3, 12, 3], p.grille);
    }
    m.fill(
        [l.bonnet_x, l.bonnet_top - 10, l.bonnet_z0 + 6],
        [2, 3, (l.bonnet_z1 - l.bonnet_z0 - 16).max(8)],
        p.decal,
    );

    // Grille, headlights, amber markers.
    let nose = l.bonnet_z1;
    m.fill(
        [l.bonnet_x + 4, l.bonnet_y0 - 2, nose],
        [
            (l.cx - l.bonnet_x - 4) * 2,
            l.bonnet_top - l.bonnet_y0 - 4,
            3,
        ],
        p.grille,
    );
    let mut y = l.bonnet_y0 + 2;
    while y < l.bonnet_top - 6 {
        m.fill(
            [l.bonnet_x + 6, y, nose + 2],
            [(l.cx - l.bonnet_x - 6) * 2, 2, 1],
            p.steel_light,
        );
        y += 4;
    }
    m.fill(
        [l.bonnet_x + 4, l.bonnet_top - 16, nose + 2],
        [8, 8, 2],
        p.head,
    );
    m.fill(
        [l.bonnet_x + 4, l.bonnet_y0 + 4, nose + 2],
        [8, 5, 2],
        p.amber,
    );

    // Front: weights on utility and field; the mower tractor carries a
    // three-point instead, so a front deck has a clear place to sit.
    if kind == TractorKind::Mower {
        paint_front_three_point(&mut m, &p, &l);
    } else {
        let weight_z = nose + 4;
        for k in 0..4 {
            m.fill(
                [l.bonnet_x - 4, 16 + k * 6, weight_z],
                [(l.cx - l.bonnet_x + 4) * 2, 5, 10],
                p.steel,
            );
        }
        m.fill(
            [l.bonnet_x - 6, l.bonnet_y0 - 4, weight_z],
            [(l.cx - l.bonnet_x + 6) * 2, 4, 12],
            p.black,
        );
        paint_front_pin(&mut m, &p, &l);
    }

    // Front mudguards.
    for i in 0..=22 {
        let a = std::f32::consts::PI * (0.14 + 0.72 * i as f32 / 22.0);
        let (s, c) = a.sin_cos();
        let (y, z) = (
            l.front_r + (l.front_r + 4.0) * s,
            l.front_z + (l.front_r + 4.0) * c,
        );
        m.fill(
            [l.front_wheel[0] - 2, y as i32, z as i32 - 1],
            [l.front_wheel[1] - l.front_wheel[0] + 2, 3, 3],
            p.red,
        );
    }

    // Rear fenders, lights, tank, steps.
    for i in 0..=36 {
        let a = std::f32::consts::PI * (0.04 + 0.92 * i as f32 / 36.0);
        let (s, c) = a.sin_cos();
        let rr = l.rear_r + 6.0;
        let (y, z) = (l.rear_r + rr * s, l.rear_z + rr * c);
        m.fill(
            [0, y as i32, z as i32 - 1],
            [l.rear_wheel[1] + 4, 4, 3],
            p.red,
        );
    }
    m.fill(
        [1, (l.rear_r as i32) + 6, l.rear_z as i32 + 36],
        [5, 4, 3],
        p.amber,
    );
    m.fill(
        [1, (l.rear_r as i32) + 6, l.rear_z as i32 - 38],
        [5, 6, 3],
        p.tail,
    );
    m.fill(
        [l.rear_wheel[1] + 2, 24, l.cab_z1 - 6],
        [12, 18, 14],
        p.black,
    );
    for k in 0..3 {
        m.fill(
            [l.rear_wheel[1], 18 + k * 10, l.cab_z0 + 40],
            [10, 2, 12],
            p.steel_light,
        );
    }

    // Cab: floor, posts, glass, white roof cap, work lights, mirror.
    let (cx0, cz0, cz1, cy0, cy1) = (l.cab_x, l.cab_z0, l.cab_z1, l.cab_y0, l.cab_y1);
    m.fill([cx0, cy0 - 4, cz0], [l.cx - cx0, 4, cz1 - cz0], p.black);
    let mid_z = (cz0 + cz1) / 2;
    for z in [cz0, cz1 - 4, mid_z] {
        m.fill([cx0, cy0, z], [4, cy1 - cy0, 4], p.black);
    }
    m.fill(
        [cx0, cy0 + 2, cz0 + 4],
        [1, cy1 - cy0 - 4, (mid_z - cz0 - 6).max(4)],
        p.glass,
    );
    m.fill(
        [cx0, cy0 + 2, mid_z + 4],
        [1, cy1 - cy0 - 4, (cz1 - 4 - mid_z - 4).max(4)],
        p.glass,
    );
    m.fill(
        [cx0 + 4, cy0 + 2, cz1 - 2],
        [l.cx - cx0 - 4, cy1 - cy0 - 4, 1],
        p.glass,
    );
    m.fill(
        [cx0 + 4, cy0 + 18, cz0],
        [l.cx - cx0 - 4, cy1 - cy0 - 20, 1],
        p.glass,
    );
    m.fill([cx0 + 4, cy0, cz0], [l.cx - cx0 - 4, 18, 2], p.red_dark);
    m.fill([cx0 - 1, cy0 + 32, mid_z - 4], [1, 2, 5], p.steel_light);
    m.fill([cx0, cy0 + 16, cz0], [1, 2, cz1 - cz0], p.black);
    m.fill(
        [cx0 - 4, cy1, cz0 - 4],
        [l.cx - cx0 + 4, 5, cz1 - cz0 + 8],
        p.red,
    );
    m.fill(
        [cx0 - 2, cy1 + 5, cz0 - 2],
        [l.cx - cx0 + 2, 2, cz1 - cz0 + 4],
        p.white,
    );
    m.fill([cx0 - 4, cy1 - 2, cz1 + 2], [l.cx - cx0 + 4, 2, 6], p.black);
    m.fill([cx0 - 2, cy1 + 1, cz1 + 3], [6, 4, 2], p.head);
    m.fill([cx0 - 2, cy1 + 1, cz0 - 5], [6, 3, 2], p.tail);
    m.line(
        [cx0 as f32, (cy1 - 14) as f32, (cz1 - 2) as f32],
        [8.0, (cy1 - 8) as f32, (cz1 + 2) as f32],
        0.8,
        p.black,
    );
    m.fill([4, cy1 - 16, cz1], [6, 12, 2], p.black);
    m.fill([5, cy1 - 14, cz1 + 2], [4, 8, 1], p.steel_light);

    // Seat and dash.
    m.fill([l.cx - 12, cy0, cz0 + 12], [12, 8, 16], p.seat);
    m.fill([l.cx - 12, cy0 + 8, cz0 + 8], [12, 22, 5], p.seat);
    m.fill(
        [l.bonnet_x + 2, cy0 + 16, cz1 - 12],
        [(l.cx - l.bonnet_x - 2) * 2, 8, 8],
        p.black,
    );
    m.fill([l.cx - 6, cy0 + 24, cz1 - 10], [6, 3, 3], p.gauge);

    // Rear hitch: lower links, hooks, and the drawbar the pin sits on.
    let hook_z = 4;
    m.line(
        [(l.cx - 16) as f32, 24.0, (l.rear_z - 24.0)],
        [(l.cx - 18) as f32, 16.0, 6.0],
        1.5,
        p.steel,
    );
    m.line(
        [(l.cx - 16) as f32, 42.0, (l.rear_z - 26.0)],
        [(l.cx - 16) as f32, 28.0, 10.0],
        1.2,
        p.steel_light,
    );
    m.fill([l.cx - 20, 13, hook_z], [5, 5, 4], p.black);

    m.mirror_x_left_to_right();

    // Asymmetric bits, same places as the mid tractor: exhaust on the
    // right, pre-cleaner on the left, beacon, wheel, PTO, plate, drawbar.
    let ex = (l.cx + 16) as f32;
    let stack_z = (l.cab_z1 + 14) as f32;
    m.cylinder_y(l.bonnet_y0 + 28, l.cab_y1 + 6, ex, stack_z, 2.4, p.black);
    m.cylinder_y(l.cab_y1 + 4, l.cab_y1 + 8, ex, stack_z, 3.0, p.steel);
    let ax = (l.cx - 16) as f32;
    m.cylinder_y(
        l.bonnet_y0 + 28,
        l.bonnet_y0 + 54,
        ax,
        stack_z - 2.0,
        2.0,
        p.black,
    );
    m.cylinder_y(
        l.bonnet_y0 + 54,
        l.bonnet_y0 + 64,
        ax,
        stack_z - 2.0,
        4.6,
        p.black,
    );
    m.cylinder_y(
        cy1 + 7,
        cy1 + 11,
        (cx0 + 8) as f32,
        (cz0 + 8) as f32,
        3.2,
        p.amber,
    );
    m.line(
        [l.cx as f32, (cy0 + 8) as f32, (cz1 - 12) as f32],
        [l.cx as f32, (cy0 + 28) as f32, (cz1 - 20) as f32],
        1.0,
        p.black,
    );
    for k in 0..24 {
        let a = k as f32 / 24.0 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let wy = cy0 + 29;
        let wz = cz1 - 20;
        m.set(l.cx + (c * 8.0) as i32, wy, wz + (s * 7.0) as i32, p.black);
        m.set(
            l.cx + (c * 8.0) as i32,
            wy + 1,
            wz + (s * 7.0) as i32,
            p.black,
        );
    }
    m.cylinder_x(l.cx - 3, l.cx + 3, 28.0, 14.0, 2.4, p.steel_light);
    m.line(
        [l.cx as f32, 46.0, 22.0],
        [l.cx as f32, 36.0, 4.0],
        1.4,
        p.steel,
    );
    m.fill([l.cx - 8, 12, 16], [16, 8, 2], p.white);
    m.fill([l.cx - 5, 16, -1], [10, 4, 24], p.steel);
    m.cylinder_y(15, 25, l.cx as f32, 3.0, 2.0, p.steel_light);
    m.fill([l.cx - 10, 20, 18], [20, 12, 4], p.black);

    (m, wheels)
}

fn paint_front_pin(m: &mut VoxelModel, p: &Palette, l: &Look) {
    let z = l.size[2] - 6;
    m.fill(
        [l.cx - 6, l.front_hitch_y as i32 - 3, z - 4],
        [12, 6, 8],
        p.steel,
    );
    m.cylinder_y(
        l.front_hitch_y as i32 - 4,
        l.front_hitch_y as i32 + 6,
        l.cx as f32,
        z as f32,
        2.0,
        p.steel_light,
    );
}

fn paint_front_three_point(m: &mut VoxelModel, p: &Palette, l: &Look) {
    let nose = l.bonnet_z1;
    let pin_z = l.size[2] - 3;
    let pin_y = l.front_hitch_y;
    // Mounting plate under the grille.
    m.fill([l.cx - 16, 28, nose + 2], [32, 16, 6], p.black);
    // Lower arms, left then mirrored by the later mirror call. Author the
    // left arm only; the mirror copies it.
    m.line(
        [(l.cx - 14) as f32, 34.0, (nose + 4) as f32],
        [(l.cx - 12) as f32, pin_y, pin_z as f32],
        1.6,
        p.steel,
    );
    m.fill([l.cx - 15, pin_y as i32 - 2, pin_z - 3], [5, 5, 5], p.black);
    // Top link and the centre pin the mower meets.
    m.line(
        [l.cx as f32, 46.0, (nose + 4) as f32],
        [l.cx as f32, pin_y + 8.0, (pin_z - 2) as f32],
        1.3,
        p.steel_light,
    );
    m.fill([l.cx - 4, pin_y as i32 - 2, pin_z - 2], [8, 4, 6], p.steel);
    m.cylinder_y(
        pin_y as i32 - 5,
        pin_y as i32 + 6,
        l.cx as f32,
        pin_z as f32,
        2.2,
        p.steel_light,
    );
}

struct Palette {
    red: u8,
    red_dark: u8,
    tyre: u8,
    tyre_lug: u8,
    rim: u8,
    hub: u8,
    steel: u8,
    steel_light: u8,
    black: u8,
    grille: u8,
    glass: u8,
    white: u8,
    seat: u8,
    head: u8,
    tail: u8,
    amber: u8,
    gauge: u8,
    decal: u8,
}

impl Palette {
    fn new(m: &mut VoxelModel) -> Self {
        Self {
            red: m.material(Material::paint([196, 22, 18], 0.55)),
            red_dark: m.material(Material::paint([142, 14, 12], 0.4)),
            tyre: m.material(Material::opaque([30, 30, 32])),
            tyre_lug: m.material(Material::opaque([22, 22, 24])),
            rim: m.material(Material::paint([176, 30, 22], 0.5)),
            hub: m.material(Material::opaque([70, 70, 74])),
            steel: m.material(Material::paint([88, 90, 96], 0.3)),
            steel_light: m.material(Material::paint([150, 154, 160], 0.5)),
            black: m.material(Material::opaque([24, 24, 26])),
            grille: m.material(Material::opaque([36, 36, 40])),
            glass: m.material(Material::glass([150, 190, 210])),
            white: m.material(Material::paint([236, 234, 226], 0.3)),
            seat: m.material(Material::opaque([48, 46, 44])),
            head: m.material(Material::lamp([255, 244, 214])),
            tail: m.material(Material::lamp([235, 30, 24])),
            amber: m.material(Material::lamp([255, 150, 20])),
            gauge: m.material(Material::lamp([120, 220, 160])),
            decal: m.material(Material::paint([240, 210, 60], 0.3)),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_wheel(
    m: &mut VoxelModel,
    p: &Palette,
    x0: i32,
    x1: i32,
    cy: f32,
    cz: f32,
    r: f32,
    outer_left: bool,
) {
    m.cylinder_x(x0, x1, cy, cz, r - 2.0, p.tyre);
    let lugs = (r * 0.85) as i32;
    for x in x0..x1 {
        let t = (x - x0) as f32 / (x1 - x0).max(1) as f32;
        for k in 0..lugs {
            let a = (k as f32 / lugs.max(1) as f32) * std::f32::consts::TAU + (t - 0.5).abs() * 0.5;
            for dr in 0..3 {
                let rr = r - 2.0 + dr as f32;
                for w in -1..=1 {
                    let aw = a + w as f32 * 0.6 / r;
                    let (sw, cw) = aw.sin_cos();
                    m.set(x, (cy + sw * rr) as i32, (cz + cw * rr) as i32, p.tyre_lug);
                }
            }
        }
    }
    let face = if outer_left { x0 } else { x1 - 2 };
    m.cylinder_x(face, face + 2, cy, cz, r * 0.62, p.rim);
    m.cylinder_x(face, face + 2, cy, cz, r * 0.5, 0);
    m.cylinder_x(face + 2, face + 3, cy, cz, r * 0.5, p.red_dark);
    for k in 0..6 {
        let a = k as f32 / 6.0 * std::f32::consts::TAU + 0.3;
        let (s, c) = a.sin_cos();
        m.cylinder_x(
            face + 2,
            face + 3,
            cy + s * r * 0.34,
            cz + c * r * 0.34,
            r * 0.075,
            p.black,
        );
    }
    m.cylinder_x(face + 1, face + 3, cy, cz, r * 0.2, p.hub);
    for k in 0..8 {
        let a = k as f32 / 8.0 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        m.cylinder_x(
            face,
            face + 1,
            cy + s * r * 0.15,
            cz + c * r * 0.15,
            1.2,
            p.steel_light,
        );
    }
    m.fill_where(
        [face, (cy - r) as i32, (cz - r) as i32],
        [face + 2, (cy + r) as i32 + 1, (cz + r) as i32 + 1],
        p.black,
        |_, y, z| {
            let d = ((y - cy).powi(2) + (z - cz).powi(2)).sqrt();
            d > r * 0.62 && d < r * 0.68
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::build_mesh;

    #[test]
    fn catalog_hitches_and_mower_flag() {
        let mid = tractor_def(TractorKind::Mid);
        assert_eq!(mid.rear.point, tractor_hitch());
        assert_eq!(mid.front.point, tractor_front_hitch());
        assert!(!mid.carries_front_mower);
        assert_eq!(mid.rear.mount, HitchMount::RearDrawbar);
        assert_eq!(mid.front.mount, HitchMount::FrontThreePoint);

        let mut mowers = 0;
        for kind in TractorKind::ALL {
            let def = tractor_def(kind);
            assert_eq!(def.id, kind.id());
            assert!(
                def.rear.point[2] < 0.0,
                "{kind:?} rear hitch {:?}",
                def.rear
            );
            assert!(
                def.front.point[2] > def.spec.wheelbase,
                "{kind:?} front hitch {:?}",
                def.front
            );
            assert!(def.front.point[1] > 8.0 && def.front.point[1] < 40.0);
            assert!(def.rear.point[1] > 8.0 && def.rear.point[1] < 32.0);
            if def.carries_front_mower {
                mowers += 1;
                assert_eq!(kind, TractorKind::Mower);
            }
            assert_eq!(TractorKind::parse(kind.id()), Some(kind));
        }
        assert_eq!(mowers, 1);
        assert_eq!(TractorKind::NEW.len(), 3);
    }

    #[test]
    fn new_tractors_mesh_and_sit_on_the_ground() {
        for kind in TractorKind::NEW {
            let model = model_of(kind);
            assert!(
                model.filled_count() > 40_000,
                "{kind:?} only {} cells",
                model.filled_count()
            );
            let mesh = build_mesh(&model);
            assert!(mesh.opaque_indices > 0);
            let lowest = mesh
                .vertices
                .iter()
                .map(|v| v.pos[1])
                .fold(f32::MAX, f32::min);
            assert!(lowest.abs() < 1.5, "{kind:?} lowest {lowest}");
            let parts = parts_of(kind);
            assert_eq!(parts.parts.len(), 5, "{kind:?}");
            let spec = spec_of(kind);
            assert!(spec.wheelbase > 60.0);
            assert!(spec.mass_kg > 2000.0);
        }
    }

    #[test]
    fn mid_spec_stays_the_current_tractor() {
        assert_eq!(spec_of(TractorKind::Mid), crate::tractor::tractor_spec());
        assert_eq!(rear_hitch(TractorKind::Mid), tractor_hitch());
    }
}
