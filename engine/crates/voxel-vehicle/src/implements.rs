//! Towed farm implements: models, specs and towing.
//!
//! | Implement | Real counterpart | Working width | Fold (X) |
//! |---|---|---|---|
//! | Plough | 6-furrow semi-mounted, variable-width swing beam | 4.0 m | beam swings out 46°, then lowers into the soil (4 s) |
//! | Seed drill | Trailed pneumatic combination drill (disc harrow, tyre packer, double-disc coulters, seed hopper with central distributor head) | 4.0 m | 0.5 m wings flip over onto the frame: 3.0 m transport (3.5 s) |
//! | Sprayer | Trailed field sprayer with a 2 500 L tank (liquid fertilizer) | 8.0 m | booms lift out of the transport cradles, swing out, lower (5 s) |
//! | Front mower | Front-mounted disc mower on the tractor nose | 2.2 m | deck lifts for transport |
//! | Grass collector | Trailed pickup collector with an 800 L hopper and a rear discharge elevator (U) that pours into a trailer | 2.0 m | pickup lowers to work (raise / lower) |
//! | Trailer | Trailed box for grass, grain and bags (20 000 L) | — | hitch only |
//!
//! Frame of every implement: origin on the ground under its axle (the
//! no-slip point it is towed about), `x` right, `y` up, `z` forward to the
//! drawbar eye. Parts are authored in the working (open) pose unless noted.
//!
//! Towing ([`ImplementState::follow`]) is trailer kinematics: the axle is
//! dragged toward the tractor's hitch at the drawbar length, so implements
//! swing in behind on turns instead of being bolted to the tractor.

use glam::{Mat4, Vec3};
use voxel_bricks::VOXEL_SIZE_M;
use voxel_player::SolidWorld;

use crate::articulated::{Articulated, Motion, Part, PoseInput};
use crate::model::{Mat, Material, VoxelModel};
use crate::sim::{
    MAX_GRADE, Probe, RESCUE_LIFT, SampleHit, TerrainTest, TowLoad, classify_sample, probe_ground,
    surface_above,
};

/// Banks this high (cubes) under an implement body are ground it rides
/// over (its wheels snap onto them); taller solid is a wall.
const IMPLEMENT_CLIMB: f32 = 26.0;

/// Which tractor pin an implement uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HitchMount {
    /// Tractor nose; the implement is pushed ahead.
    Front,
    /// Tractor drawbar (or the collector's rear pin for the trailer).
    Rear,
}

/// Starter implements plus the tutorial grass set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplementKind {
    Plough,
    Seeder,
    Sprayer,
    FrontMower,
    GrassCollector,
    GrassTrailer,
}

/// What the implement does while it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolEffect {
    Plough,
    Seed,
    Fertilize,
    Mow,
    Collect,
    /// Trailer: carries load, no field pass.
    Carry,
}

impl ImplementKind {
    pub const ALL: [ImplementKind; 6] = [
        Self::Plough,
        Self::Seeder,
        Self::Sprayer,
        Self::FrontMower,
        Self::GrassCollector,
        Self::GrassTrailer,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plough => "Plough",
            Self::Seeder => "Seed drill",
            Self::Sprayer => "Fertilizer sprayer",
            Self::FrontMower => "Front mower",
            Self::GrassCollector => "Grass collector",
            Self::GrassTrailer => "Trailer",
        }
    }

    pub fn effect(self) -> ToolEffect {
        match self {
            Self::Plough => ToolEffect::Plough,
            Self::Seeder => ToolEffect::Seed,
            Self::Sprayer => ToolEffect::Fertilize,
            Self::FrontMower => ToolEffect::Mow,
            Self::GrassCollector => ToolEffect::Collect,
            Self::GrassTrailer => ToolEffect::Carry,
        }
    }

    /// Powered tools have their own On / Off switch (rotor or discs): they
    /// cut only while lowered AND on.
    pub fn needs_power(self) -> bool {
        matches!(self, Self::FrontMower)
    }

    /// Verbs for the X key: (open, close) — "unfold"/"fold", or "lower"/"raise" for tools that only lift.
    pub fn fold_verbs(self) -> (&'static str, &'static str) {
        match self {
            Self::FrontMower | Self::GrassCollector => ("lower", "raise"),
            Self::GrassTrailer => ("", ""),
            _ => ("unfold", "fold"),
        }
    }

    /// Words for the pose: (open, closed), e.g. ("Unfolded", "Folded (transport)") or ("Lowered", "Raised (transport)").
    pub fn pose_words(self) -> (&'static str, &'static str) {
        match self {
            Self::FrontMower | Self::GrassCollector => ("Lowered", "Raised (transport)"),
            Self::GrassTrailer => ("", ""),
            _ => ("Unfolded", "Folded (transport)"),
        }
    }

    /// Has a discharge elevator that unloads into a trailer.
    pub fn unloads(self) -> bool {
        matches!(self, Self::GrassCollector)
    }

    pub fn mount(self) -> HitchMount {
        match self {
            Self::FrontMower => HitchMount::Front,
            _ => HitchMount::Rear,
        }
    }
}

/// Static characteristics of an implement.
#[derive(Debug, Clone, PartialEq)]
pub struct ImplementSpec {
    pub kind: ImplementKind,
    pub mass_kg: f32,
    /// Speed caps (km/h) folded and unfolded.
    pub max_kmh_closed: f32,
    pub max_kmh_open: f32,
    /// Soil drag while working (m/s² at full working speed).
    pub draft_ms2: f32,
    /// Seconds for a full fold / unfold.
    pub fold_secs: f32,
    /// Drawbar eye (frame coordinates).
    pub hitch: [f32; 3],
    /// Half track of the load wheels (cubes) for roll; 0 = single wheel.
    pub half_track: f32,
    /// Tool bar ends in the frame, authored on part `tool_part`.
    pub tool_bar: [[f32; 3]; 2],
    pub tool_part: usize,
    /// Body box for collisions: half width folded / open, z range, height.
    pub half_width_closed: f32,
    pub half_width_open: f32,
    pub z_range: [f32; 2],
    pub height: f32,
    /// Main wheel radius (cubes) — how far the wheels roll per cube.
    pub wheel_radius: f32,
    /// Front nose or rear drawbar.
    pub mount: HitchMount,
    /// Hopper / trailer capacity in liters (0 = none).
    pub capacity_l: f32,
    /// Optional rear pin so a trailer can chain behind this implement.
    pub rear_hitch: Option<[f32; 3]>,
    /// Discharge mouth: part index and the point authored on that part; posed
    /// with aux = 1 it is where unloading pours.
    pub spout: Option<(usize, [f32; 3])>,
    /// Seconds to swing the discharge out / in.
    pub unload_secs: f32,
}

impl ImplementSpec {
    /// Working width in metres (from the tool bar when fully open).
    pub fn working_width_m(&self, parts: &Articulated) -> f32 {
        let pose = PoseInput {
            fold: 1.0,
            ..PoseInput::default()
        };
        let a = parts.posed_point(self.tool_part, self.tool_bar[0], pose);
        let b = parts.posed_point(self.tool_part, self.tool_bar[1], pose);
        // Width across the travel direction (the bar may run diagonally).
        (a[0] - b[0]).abs() * VOXEL_SIZE_M
    }

    /// Tow load for a fold state; `working` adds soil drag.
    pub fn load(&self, fold: f32, working: bool) -> TowLoad {
        let kmh = if fold > 0.001 {
            self.max_kmh_open
        } else {
            self.max_kmh_closed
        };
        TowLoad {
            mass_kg: self.mass_kg,
            max_speed_ms: kmh / 3.6,
            draft_ms2: if working { self.draft_ms2 } else { 0.0 },
        }
    }

    /// Drawbar length (eye → axle, along the frame's z axis).
    pub fn drawbar_length(&self) -> f32 {
        (self.hitch[2].powi(2) + self.hitch[0].powi(2)).sqrt()
    }
}

/// Builds an implement: its parts and spec.
pub fn implement(kind: ImplementKind) -> (Articulated, ImplementSpec) {
    match kind {
        ImplementKind::Plough => plough(),
        ImplementKind::Seeder => seed_drill(),
        ImplementKind::Sprayer => sprayer(),
        ImplementKind::FrontMower => front_mower(),
        ImplementKind::GrassCollector => grass_collector(),
        ImplementKind::GrassTrailer => grass_trailer(),
    }
}

// ---------------------------------------------------------------------------
// Shared authoring helpers
// ---------------------------------------------------------------------------

/// Palette shared by one implement's parts.
struct Paint {
    frame: Mat,
    frame_dark: Mat,
    accent: Mat,
    steel: Mat,
    polished: Mat,
    /// Worn soil-working steel (discs, coulters): matte, not mirror-bright.
    disc: Mat,
    black: Mat,
    tyre: Mat,
    rim: Mat,
    hose: Mat,
    white: Mat,
    red_lamp: Mat,
    amber_lamp: Mat,
    warn_red: Mat,
    yellow: Mat,
}

fn palette(frame: [u8; 3], frame_dark: [u8; 3], accent: [u8; 3]) -> (VoxelModel, Paint) {
    let mut m = VoxelModel::new([1, 1, 1], [0.0; 3]);
    let paint = Paint {
        frame: m.material(Material::paint(frame, 0.45)),
        frame_dark: m.material(Material::paint(frame_dark, 0.35)),
        accent: m.material(Material::paint(accent, 0.4)),
        steel: m.material(Material::paint([96, 98, 104], 0.3)),
        polished: m.material(Material::paint([172, 176, 180], 0.7)),
        disc: m.material(Material::paint([126, 128, 130], 0.45)),
        black: m.material(Material::opaque([26, 26, 28])),
        tyre: m.material(Material::opaque([30, 30, 32])),
        rim: m.material(Material::paint([150, 152, 150], 0.4)),
        hose: m.material(Material::opaque([18, 18, 20])),
        white: m.material(Material::paint([236, 236, 230], 0.35)),
        red_lamp: m.material(Material::lamp([230, 30, 22])),
        amber_lamp: m.material(Material::lamp([255, 150, 20])),
        warn_red: m.material(Material::paint([200, 30, 24], 0.3)),
        yellow: m.material(Material::paint([238, 196, 40], 0.35)),
    };
    (m, paint)
}

fn part_grid(min: [i32; 3], max: [i32; 3], hinge: [f32; 3], pal: &VoxelModel) -> VoxelModel {
    VoxelModel::framed(min, max, hinge).with_palette(pal)
}

/// Implement wheel: tyre with tread, rim, hub (axis along X).
#[allow(clippy::too_many_arguments)]
fn wheel(
    m: &mut VoxelModel,
    p: &Paint,
    x0: i32,
    x1: i32,
    cy: f32,
    cz: f32,
    r: f32,
    outer_left: bool,
) {
    // Tyre carcass reaches the tread blocks so none float.
    m.cylinder_x(x0, x1, cy, cz, r - 1.0, p.tyre);
    // Tread blocks.
    let n = (r * 0.9) as i32;
    for k in 0..n {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let off = if k % 2 == 0 { 0 } else { (x1 - x0) / 3 };
        for x in x0 + off..(x0 + off + (x1 - x0) * 2 / 3).min(x1) {
            m.set(
                x,
                (cy + s * (r - 0.5)).floor() as i32,
                (cz + c * (r - 0.5)).floor() as i32,
                p.black,
            );
        }
    }
    let face = if outer_left { x0 } else { x1 - 2 };
    m.cylinder_x(face, face + 2, cy, cz, r * 0.6, p.rim);
    m.cylinder_x(face, face + 2, cy, cz, r * 0.45, 0);
    m.cylinder_x(face + 2, face + 3, cy, cz, r * 0.45, p.rim);
    m.cylinder_x(face + 1, face + 3, cy, cz, r * 0.18, p.steel);
    for k in 0..5 {
        let a = k as f32 / 5.0 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        m.cylinder_x(
            face + 1,
            face + 2,
            cy + s * r * 0.3,
            cz + c * r * 0.3,
            r * 0.07,
            p.black,
        );
    }
}

/// Drawbar eye ring around `(x, y, z)` (vertical pin hole).
fn eye(m: &mut VoxelModel, p: &Paint, x: f32, y: f32, z: f32) {
    m.cylinder_y(y as i32 - 3, y as i32 + 3, x, z, 5.0, p.steel);
    m.cylinder_y(y as i32 - 3, y as i32 + 3, x, z, 2.2, 0);
}

/// Folding parking jack (stand) under the drawbar.
fn jack(m: &mut VoxelModel, p: &Paint, x: f32, z: f32, top: i32) {
    m.cylinder_y(3, top, x, z, 2.2, p.steel);
    m.cylinder_y(top - 10, top + 2, x, z, 3.0, p.frame_dark);
    m.block(
        [x as i32 - 5, 0, z as i32 - 5],
        [x as i32 + 5, 2, z as i32 + 5],
        p.steel,
    );
    // Crank handle.
    m.line(
        [x, top as f32 + 2.0, z],
        [x + 8.0, top as f32 + 4.0, z],
        0.8,
        p.black,
    );
}

/// Rear warning board: red/white diagonal stripes, with lamps.
#[allow(clippy::too_many_arguments)]
fn warning_board(
    m: &mut VoxelModel,
    p: &Paint,
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    z: i32,
    lamps: bool,
) {
    for x in x0..=x1 {
        for y in y0..=y1 {
            let stripe = (x + y).rem_euclid(10) < 5;
            m.set(x, y, z, if stripe { p.warn_red } else { p.white });
        }
    }
    if lamps {
        m.block([x0, y0 - 5, z], [x0 + 4, y0 - 2, z], p.red_lamp);
        m.block([x1 - 4, y0 - 5, z], [x1, y0 - 2, z], p.amber_lamp);
    }
}

// ---------------------------------------------------------------------------
// Plough: 6-furrow semi-mounted swing-beam plough, 4.0 m.
// ---------------------------------------------------------------------------

/// Beam pivot (top of the headstock turntable).
const PLOUGH_PIVOT: [f32; 3] = [0.0, 40.0, 250.0];
/// Body positions along the beam (z of each share point area).
const PLOUGH_BODIES: [i32; 6] = [215, 179, 143, 107, 71, 35];
/// Beam swing when working (radians; negative swings the tail right).
const PLOUGH_SWING: f32 = -0.80;
/// Lift of the beam when folded (bodies clear the ground).
const PLOUGH_LIFT: f32 = 30.0;
/// Depth / transport wheel hub (beam frame, beam lowered) and radius.
const PLOUGH_WHEEL: [f32; 3] = [14.0, 17.0, -18.0];
const PLOUGH_WHEEL_R: f32 = 17.0;

fn plough() -> (Articulated, ImplementSpec) {
    // Blue frame, steel bodies, yellow details.
    let (pal, p) = palette([30, 78, 160], [20, 52, 110], [238, 196, 40]);
    let mut a = Articulated::default();

    // --- headstock (fixed): drawbar eye, A-frame, mast, turntable ---------
    let mut head = part_grid([-40, 0, 240], [41, 96, 312], [0.0, 0.0, 0.0], &pal);
    eye(&mut head, &p, 0.0, 24.0, 300.0);
    head.block([-4, 20, 284], [4, 27, 296], p.frame);
    for side in [-1.0f32, 1.0] {
        head.line([0.0, 24.0, 290.0], [side * 28.0, 32.0, 262.0], 2.6, p.frame);
        // Lower-link pins on the cross tube.
        head.cylinder_x(
            (side * 34.0) as i32 - 3,
            (side * 34.0) as i32 + 4,
            32.0,
            262.0,
            2.5,
            p.steel,
        );
    }
    head.block([-30, 28, 258], [30, 35, 266], p.frame);
    // Mast with top-link bracket.
    head.block([-6, 35, 259], [6, 84, 265], p.frame);
    head.block([-3, 80, 262], [3, 90, 268], p.frame_dark);
    head.line([0.0, 84.0, 262.0], [0.0, 46.0, 248.0], 2.0, p.frame);
    // Turntable / swing pivot housing and swing cylinder anchor.
    head.cylinder_y(30, 52, PLOUGH_PIVOT[0], PLOUGH_PIVOT[2], 11.0, p.frame_dark);
    head.cylinder_y(52, 55, PLOUGH_PIVOT[0], PLOUGH_PIVOT[2], 6.0, p.steel);
    head.block([8, 36, 244], [18, 48, 256], p.frame);
    // Parking stand.
    jack(&mut head, &p, -12.0, 276.0, 28);
    // Hydraulic hoses to the tractor.
    head.line([4.0, 50.0, 256.0], [3.0, 30.0, 296.0], 0.9, p.hose);
    head.line([-4.0, 50.0, 256.0], [-3.0, 30.0, 296.0], 0.9, p.hose);
    a.push(Part::new("headstock", head, [0.0; 3]).shadow());

    // --- beam with six bodies (authored straight, lowered) ----------------
    let piv = PLOUGH_PIVOT;
    let mut beam = part_grid([-24, -8, -6], [42, 60, 262], piv, &pal);
    // Main box beam with a top hose run.
    beam.block([-6, 34, 8], [6, 46, 252], p.frame);
    beam.block([-7, 33, 236], [7, 47, 252], p.frame_dark);
    beam.line([0.0, 47.5, 20.0], [0.0, 47.5, 240.0], 0.8, p.hose);
    for (i, &zb) in PLOUGH_BODIES.iter().enumerate() {
        plough_body(&mut beam, &p, zb, i);
    }
    // Rear: tail plate, castor arm out behind the beam with the sleeve of
    // the depth / transport wheel's king pin, warning board with lamps.
    beam.block([-8, 30, 0], [8, 48, 10], p.frame);
    beam.block([-4, 38, PLOUGH_WHEEL[2] as i32 - 6], [4, 46, 2], p.frame);
    beam.block(
        [4, 38, PLOUGH_WHEEL[2] as i32 - 6],
        [PLOUGH_WHEEL[0] as i32, 46, PLOUGH_WHEEL[2] as i32 + 6],
        p.frame,
    );
    // King-pin sleeve (the wheel's post slides in it: depth setting).
    beam.cylinder_y(38, 62, PLOUGH_WHEEL[0], PLOUGH_WHEEL[2], 4.5, p.frame_dark);
    beam.block(
        [PLOUGH_WHEEL[0] as i32 - 2, 62, PLOUGH_WHEEL[2] as i32 - 2],
        [PLOUGH_WHEEL[0] as i32 + 2, 66, PLOUGH_WHEEL[2] as i32 + 2],
        p.accent,
    );
    warning_board(&mut beam, &p, -9, 9, 50, 58, 1, true);
    let b = a.push(
        Part::new("beam", beam, piv)
            .child_of(0)
            .stage(
                Motion::RotY {
                    closed: 0.0,
                    open: PLOUGH_SWING,
                },
                0.0,
                0.6,
            )
            .stage(
                Motion::Move {
                    closed: [0.0, PLOUGH_LIFT, 0.0],
                    open: [0.0; 3],
                },
                0.6,
                1.0,
            ),
    );
    // Castor fork behind the beam. It castors straight while the beam
    // swings out (counter-turn) and stays on the ground while the beam
    // lifts (its post slides up the sleeve), so it carries the plough's
    // tail in transport and sets depth at work. The fork itself is locked
    // to the beam: rolling does not spin the legs, crown or post.
    let (wx, wy, wz) = (PLOUGH_WHEEL[0], PLOUGH_WHEEL[1], PLOUGH_WHEEL[2]);
    let r = PLOUGH_WHEEL_R;
    let mut fork = part_grid(
        [wx as i32 - 12, -1, wz as i32 - r as i32 - 2],
        [wx as i32 + 13, 76, wz as i32 + r as i32 + 3],
        PLOUGH_WHEEL,
        &pal,
    );
    // Fork legs, crown and the post up into the sleeve.
    for side in [-1.0f32, 1.0] {
        let lx = wx + side * 8.0;
        fork.line(
            [lx, wy, wz],
            [lx, wy + r + 3.0, wz + 4.0],
            1.4,
            p.frame_dark,
        );
        fork.cylinder_x(lx as i32 - 1, lx as i32 + 2, wy, wz, 2.6, p.steel);
    }
    fork.block(
        [wx as i32 - 9, wy as i32 + r as i32 + 2, wz as i32 + 1],
        [wx as i32 + 10, wy as i32 + r as i32 + 5, wz as i32 + 7],
        p.frame_dark,
    );
    fork.cylinder_y(wy as i32 + r as i32 + 4, 74, wx, wz, 2.8, p.polished);
    let mount = a.push(
        Part::new("wheel_fork", fork, PLOUGH_WHEEL)
            .child_of(b)
            .stage(
                Motion::RotY {
                    closed: 0.0,
                    open: -PLOUGH_SWING,
                },
                0.0,
                0.6,
            )
            .stage(
                Motion::Move {
                    closed: [0.0, -PLOUGH_LIFT, 0.0],
                    open: [0.0; 3],
                },
                0.6,
                1.0,
            ),
    );
    // Depth / transport tyre on the fork hub. Only this part rolls.
    let mut w = part_grid(
        [
            wx as i32 - 6,
            wy as i32 - r as i32 - 1,
            wz as i32 - r as i32 - 2,
        ],
        [
            wx as i32 + 6,
            wy as i32 + r as i32 + 2,
            wz as i32 + r as i32 + 3,
        ],
        PLOUGH_WHEEL,
        &pal,
    );
    wheel(&mut w, &p, wx as i32 - 5, wx as i32 + 5, wy, wz, r, true);
    a.push(Part::new("wheel", w, PLOUGH_WHEEL).child_of(mount).wheel(r));

    let spec = ImplementSpec {
        kind: ImplementKind::Plough,
        mass_kg: 1650.0,
        max_kmh_closed: 25.0,
        max_kmh_open: 12.0,
        draft_ms2: 1.4,
        fold_secs: 4.0,
        hitch: [0.0, 24.0, 300.0],
        half_track: 0.0,
        // First body's landside edge to the last body's share wing.
        tool_bar: [
            [-10.0, 0.0, PLOUGH_BODIES[0] as f32],
            [30.0, 0.0, PLOUGH_BODIES[5] as f32],
        ],
        tool_part: b,
        half_width_closed: 30.0,
        half_width_open: 95.0,
        z_range: [-37.0, 305.0],
        height: 92.0,
        wheel_radius: PLOUGH_WHEEL_R,
        mount: HitchMount::Rear,
        capacity_l: 0.0,
        rear_hitch: None,
        spout: None,
        unload_secs: 0.0,
    };
    (a, spec)
}

/// One plough body under the beam at `zb`: leg, frog, share, twisted
/// mouldboard, landside, skimmer and disc coulter.
fn plough_body(m: &mut VoxelModel, p: &Paint, zb: i32, index: usize) {
    let zf = zb as f32;
    // Leg (curved standard) from the beam down to the frog.
    for y in 8..34 {
        let lean = ((34 - y) as f32 * 0.25) as i32;
        m.block([-3, y, zb - 4 + lean], [3, y, zb + 3 + lean], p.frame);
    }
    // Break-back spring stack beside the leg.
    m.cylinder_y(34, 46, 8.0, zf + 6.0, 3.0, p.accent);
    // Frog.
    m.block([-4, 2, zb - 8], [4, 9, zb + 8], p.steel);
    // Share: pointed wedge reaching forward and right, in the soil.
    for z in 0..22 {
        let t = z as f32 / 21.0;
        let right = (2.0 + 22.0 * (1.0 - t)) as i32;
        let zz = zb + 12 - z;
        for x in -3..=right {
            m.set(x, -4, zz, p.steel);
            m.set(x, -5, zz, p.steel);
        }
    }
    // Mouldboard: a twisted plate that lifts and turns soil to the right.
    for ui in 0..=40 {
        let u = ui as f32 / 40.0;
        for vi in 0..=28 {
            let v = vi as f32 / 28.0;
            let x = 2.0 + 24.0 * u * (0.35 + 0.65 * v) + 5.0 * v * v;
            let y = -4.0 + 30.0 * v;
            let z = zf + 6.0 - 38.0 * u;
            let mat = if v > 0.9 { p.steel } else { p.polished };
            m.set(x as i32, y as i32, z as i32, mat);
            m.set(x as i32 + 1, y as i32, z as i32, mat);
        }
    }
    // Landside on the left.
    m.block([-5, -5, zb - 30], [-4, 4, zb + 6], p.steel);
    // Skimmer: small mouldboard ahead on its own arm.
    m.line([0.0, 34.0, zf + 20.0], [1.0, 10.0, zf + 24.0], 1.4, p.frame);
    for ui in 0..=14 {
        let u = ui as f32 / 14.0;
        for vi in 0..=9 {
            let v = vi as f32 / 9.0;
            let x = 1.0 + 10.0 * u * (0.4 + 0.6 * v);
            m.set(
                x as i32,
                (v * 10.0) as i32,
                (zf + 30.0 - 12.0 * u) as i32,
                p.polished,
            );
        }
    }
    // Disc coulter ahead of each body (cuts the furrow wall).
    if index < PLOUGH_BODIES.len() {
        m.cylinder_x(-7, -5, 6.0, zf + 22.0, 12.0, p.disc);
        m.cylinder_x(-8, -4, 6.0, zf + 22.0, 2.5, p.steel);
        m.line(
            [-6.0, 34.0, zf + 16.0],
            [-6.0, 8.0, zf + 22.0],
            1.3,
            p.frame,
        );
    }
}

// ---------------------------------------------------------------------------
// Seed drill: trailed pneumatic combination drill, 4.0 m, folding wings.
// ---------------------------------------------------------------------------

const DRILL_HALF: i32 = 79; // 4.0 m / 2
/// Centre section half width (3.0 m transport) and wing hinge height: the
/// 0.5 m wings flip over onto the frame top for transport.
const DRILL_CENTRE: i32 = 59;
const DRILL_HINGE_Y: f32 = 50.0;
const COULTER_Z: i32 = -40;

fn seed_drill() -> (Articulated, ImplementSpec) {
    // Green hopper, orange accents, graphite frame.
    let (pal, p) = palette([46, 120, 62], [60, 62, 68], [236, 120, 30]);
    let mut a = Articulated::default();
    let cw = DRILL_CENTRE;

    // --- centre section (fixed) -------------------------------------------
    let mut c = part_grid([-64, -4, -76], [65, 160, 212], [0.0; 3], &pal);
    eye(&mut c, &p, 0.0, 24.0, 200.0);
    // V drawbar with cross braces.
    for side in [-1.0f32, 1.0] {
        c.line(
            [0.0, 24.0, 194.0],
            [side * 40.0, 46.0, 72.0],
            2.8,
            p.frame_dark,
        );
    }
    c.line([-14.0, 34.0, 140.0], [14.0, 34.0, 140.0], 2.0, p.frame_dark);
    c.line([-28.0, 40.0, 104.0], [28.0, 40.0, 104.0], 2.0, p.frame_dark);
    jack(&mut c, &p, 10.0, 176.0, 28);
    c.line([3.0, 30.0, 192.0], [4.0, 50.0, 80.0], 0.9, p.hose);
    c.line([-3.0, 30.0, 192.0], [-4.0, 50.0, 80.0], 0.9, p.hose);
    drill_section(&mut c, &p, -cw, cw);
    // Tyre packer (six tyres) on the axle.
    c.cylinder_x(-cw, cw + 1, 20.0, 0.0, 3.0, p.steel);
    for cx in [-50, -30, -10, 10, 30, 50] {
        packer_tyre(&mut c, &p, cx);
    }
    // Seed hopper: tapered bottom, lid, level window, stripe.
    for y in 54..66 {
        let shrink = ((66 - y) as f32 * 1.1) as i32;
        c.block(
            [-34 + shrink, y, -24 + shrink],
            [34 - shrink, y, 50 - shrink],
            p.frame,
        );
    }
    c.block([-34, 66, -24], [34, 146, 50], p.frame);
    c.block([-36, 146, -26], [36, 150, 52], p.frame_dark);
    c.block([-36, 150, -12], [-24, 152, 40], p.frame_dark); // lid hinge rail
    c.block([-35, 124, -25], [35, 129, 51], p.accent);
    c.block([-35, 84, 28], [-35, 136, 36], p.white);
    for y in (86..136).step_by(8) {
        c.block([-36, y, 28], [-36, y, 36], p.black);
    }
    // Metering unit and blower fan at the front of the hopper.
    c.block([-14, 52, 50], [14, 66, 58], p.black);
    c.cylinder_z(50, 62, 20.0, 86.0, 12.0, p.frame_dark);
    c.cylinder_z(61, 63, 20.0, 86.0, 8.0, p.black);
    c.line([20.0, 74.0, 56.0], [6.0, 60.0, 56.0], 2.0, p.black);
    // Rear platform with railing; ladder up the left side.
    c.block([-30, 96, -42], [30, 98, -26], p.steel);
    for x in (-30..=30).step_by(10) {
        c.block([x, 98, -42], [x, 120, -42], p.yellow);
    }
    c.block([-30, 120, -42], [30, 121, -42], p.yellow);
    for y in (46..98).step_by(9) {
        c.block([-46, y, -40], [-38, y + 1, -38], p.steel);
    }
    c.block([-46, 44, -40], [-46, 104, -38], p.steel);
    c.block([-38, 44, -40], [-38, 104, -38], p.steel);
    // Central distributor head on its tower, seed hoses to every coulter.
    c.cylinder_y(50, 84, 0.0, -34.0, 3.0, p.steel);
    c.cylinder_y(84, 94, 0.0, -34.0, 10.0, p.white);
    c.cylinder_y(94, 97, 0.0, -34.0, 6.0, p.frame_dark);
    let mut x = -cw + 2;
    while x < cw {
        c.line(
            [0.0, 88.0, -34.0],
            [x as f32, 42.0, COULTER_Z as f32 + 16.0],
            0.7,
            p.hose,
        );
        x += 5;
    }
    // Lamps and warning boards at the back corners.
    warning_board(&mut c, &p, -cw, -cw + 10, 56, 66, -31, true);
    warning_board(&mut c, &p, cw - 10, cw, 56, 66, -31, true);
    c.block([-cw, 50, -31], [-cw + 10, 55, -31], p.frame_dark);
    c.block([cw - 10, 50, -31], [cw, 55, -31], p.frame_dark);
    a.push(Part::new("centre", c, [0.0; 3]).shadow());

    // --- wings: flip over onto the frame top for transport ----------------
    for side in [-1i32, 1] {
        let (x0, x1) = if side < 0 {
            (-DRILL_HALF, -cw - 1)
        } else {
            (cw + 1, DRILL_HALF)
        };
        let hinge = [side as f32 * cw as f32, DRILL_HINGE_Y, 10.0];
        let mut w = part_grid([x0 - 3, -4, -76], [x1 + 4, 60, 80], hinge, &pal);
        drill_section(&mut w, &p, x0, x1);
        w.cylinder_x(x0, x1 + 1, 20.0, 0.0, 3.0, p.steel);
        packer_tyre(&mut w, &p, side * 70);
        // Hinge knuckles at the frame top, fold cylinder.
        for z in [-26, 40, 66] {
            w.cylinder_z(z, z + 6, hinge[0], hinge[1], 3.5, p.steel);
        }
        w.line(
            [side as f32 * 61.0, 46.0, 20.0],
            [side as f32 * 74.0, 44.0, 20.0],
            1.6,
            p.polished,
        );
        // End plate with transport warning board and side lamp.
        let xe = side * (DRILL_HALF + 1);
        for y in 18i32..=50 {
            for z in -60..=72 {
                let stripe = (y + z).rem_euclid(12) < 6;
                let edge = !(22..=46).contains(&y) || !(-56..=68).contains(&z);
                let mat = if edge {
                    p.frame_dark
                } else if stripe {
                    p.warn_red
                } else {
                    p.white
                };
                w.set(xe, y, z, mat);
            }
        }
        w.block([xe, 40, 70], [xe, 44, 72], p.amber_lamp);
        // Seed hoses from the frame edge to the wing's coulters.
        let mut x = x0 + 2;
        while x < x1 {
            w.line(
                [side as f32 * (cw as f32 - 3.0), 48.0, -26.0],
                [x as f32, 42.0, COULTER_Z as f32 + 16.0],
                0.7,
                p.hose,
            );
            x += 5;
        }
        let closed = side as f32 * 3.05;
        a.push(
            Part::new(if side < 0 { "wing_left" } else { "wing_right" }, w, hinge)
                .child_of(0)
                .stage(Motion::RotZ { closed, open: 0.0 }, 0.0, 1.0),
        );
    }

    let spec = ImplementSpec {
        kind: ImplementKind::Seeder,
        mass_kg: 2600.0,
        max_kmh_closed: 25.0,
        max_kmh_open: 15.0,
        draft_ms2: 0.6,
        fold_secs: 3.5,
        hitch: [0.0, 24.0, 200.0],
        half_track: 40.0,
        tool_bar: [
            [-DRILL_HALF as f32, 0.0, COULTER_Z as f32],
            [DRILL_HALF as f32, 0.0, COULTER_Z as f32],
        ],
        tool_part: 0,
        half_width_closed: 61.0,
        half_width_open: 82.0,
        z_range: [-74.0, 205.0],
        height: 152.0,
        wheel_radius: 20.0,
        mount: HitchMount::Rear,
        capacity_l: 0.0,
        rear_hitch: None,
        spout: None,
        unload_secs: 0.0,
    };
    (a, spec)
}

/// Frame, disc harrow, coulters and follow harrow of one drill section
/// spanning `x0..=x1`.
fn drill_section(m: &mut VoxelModel, p: &Paint, x0: i32, x1: i32) {
    // Front and rear frame beams, side rails.
    m.block([x0, 40, 62], [x1, 50, 74], p.frame_dark);
    m.block([x0, 40, -30], [x1, 48, -22], p.frame_dark);
    m.block([x0, 44, -22], [x0 + 2, 48, 62], p.frame_dark);
    m.block([x1 - 2, 44, -22], [x1, 48, 62], p.frame_dark);
    // Two rows of short-disc harrow discs on arms.
    for (row, z) in [(0, 54.0f32), (1, 38.0f32)] {
        let mut x = x0 + 3 + row * 5;
        while x <= x1 - 2 {
            m.cylinder_x(x, x + 2, 8.0, z, 9.0, p.disc);
            m.cylinder_x(x - 1, x + 3, 8.0, z, 2.0, p.steel);
            m.line(
                [x as f32 + 1.0, 42.0, z + 10.0],
                [x as f32 + 1.0, 10.0, z + 1.0],
                1.0,
                p.accent,
            );
            x += 10;
        }
    }
    // Double-disc coulters on spring arms with press wheels (12.7 cm).
    let mut x = x0 + 2;
    while x < x1 {
        let xf = x as f32;
        m.line(
            [xf, 40.0, -22.0],
            [xf, 8.0, COULTER_Z as f32 + 2.0],
            0.9,
            p.accent,
        );
        m.cylinder_x(x - 1, x + 1, 5.0, COULTER_Z as f32, 6.0, p.disc);
        m.cylinder_x(x - 1, x + 1, 4.0, COULTER_Z as f32 - 10.0, 4.0, p.black);
        x += 5;
    }
    // Follow harrow: spring tines trailing the coulters.
    m.block([x0, 24, -58], [x1, 26, -56], p.steel);
    let mut x = x0 + 1;
    while x <= x1 {
        m.line(
            [x as f32, 24.0, -57.0],
            [x as f32, 0.0, -66.0],
            0.6,
            p.steel,
        );
        x += 6;
    }
}

/// One tyre of the packer row at lateral centre `cx` (on the axle).
fn packer_tyre(m: &mut VoxelModel, p: &Paint, cx: i32) {
    m.cylinder_x(cx - 8, cx + 8, 20.0, 0.0, 19.0, p.tyre);
    // Matrix tread chevrons.
    for k in 0..18 {
        let a = k as f32 / 18.0 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        for dx in -6i32..=6 {
            let shift = (dx.abs() as f32 * 0.04) * if k % 2 == 0 { 1.0 } else { -1.0 };
            let (s2, c2) = (a + shift).sin_cos();
            let _ = (s, c);
            m.set(
                cx + dx,
                (20.0 + s2 * 19.5) as i32,
                (c2 * 19.5) as i32,
                p.black,
            );
        }
    }
    m.cylinder_x(cx - 9, cx - 7, 20.0, 0.0, 9.0, p.rim);
    m.cylinder_x(cx + 7, cx + 9, 20.0, 0.0, 9.0, p.rim);
}

// ---------------------------------------------------------------------------
// Sprayer: trailed field sprayer, 2 500 L tank, 8.0 m boom.
// ---------------------------------------------------------------------------

const BOOM_Z: f32 = -60.0;
const BOOM_HINGE_X: f32 = 46.0;
const BOOM_TIP_X: i32 = 157;
const BOOM_LIFT: f32 = 46.0;

fn sprayer() -> (Articulated, ImplementSpec) {
    // White tank, dark green chassis, yellow boom details.
    let (pal, p) = palette([38, 92, 58], [30, 64, 42], [238, 196, 40]);
    let mut a = Articulated::default();

    // --- chassis + tank (fixed) -------------------------------------------
    let mut c = part_grid([-60, -2, -56], [61, 140, 196], [0.0; 3], &pal);
    eye(&mut c, &p, 0.0, 24.0, 186.0);
    c.line([0.0, 24.0, 180.0], [0.0, 36.0, 120.0], 3.2, p.frame);
    c.line([0.0, 36.0, 124.0], [-16.0, 38.0, 100.0], 2.6, p.frame);
    c.line([0.0, 36.0, 124.0], [16.0, 38.0, 100.0], 2.6, p.frame);
    jack(&mut c, &p, -8.0, 160.0, 30);
    c.line([3.0, 30.0, 180.0], [6.0, 46.0, 112.0], 0.9, p.hose);
    c.line([-3.0, 30.0, 180.0], [-6.0, 46.0, 112.0], 0.9, p.hose);
    // Chassis rails and axle.
    c.block([-18, 32, -50], [-12, 42, 104], p.frame);
    c.block([12, 32, -50], [18, 42, 104], p.frame);
    c.block([-34, 26, -4], [34, 34, 4], p.frame_dark);
    // Mudguards over the wheels.
    for side in [-1.0f32, 1.0] {
        for i in 0..=24 {
            let ang = std::f32::consts::PI * (0.1 + 0.8 * i as f32 / 24.0);
            let (s, co) = ang.sin_cos();
            let (y, z) = (30.0 + 36.0 * s, 36.0 * co);
            let (xa, xb) = if side < 0.0 { (-53, -31) } else { (31, 53) };
            c.block(
                [xa, y as i32, z as i32 - 1],
                [xb, y as i32 + 2, z as i32 + 1],
                p.frame,
            );
        }
    }
    // Tank: rounded rectangle section, rounded ends.
    c.fill_where([-41, 42, -36], [42, 122, 116], p.white, |x, y, z| {
        let sx = x / 40.0;
        let sy = (y - 82.0) / 39.0;
        let sz = (z - 40.0) / 75.0;
        sx.powi(4) + sy.powi(4) <= 1.0 && sz.powi(6) + (sy.max(0.0)).powi(6) * 0.3 <= 1.0
    });
    // Sump / base band, label stripe, fill dome, level gauge.
    c.block([-36, 42, -26], [36, 48, 106], p.frame_dark);
    c.fill_where([-41, 76, -36], [42, 81, 116], p.frame, |x, y, z| {
        let sx = x / 40.5;
        let sy = (y - 82.0) / 39.5;
        let sz = (z - 40.0) / 75.5;
        sx.powi(4) + sy.powi(4) <= 1.0 && sz.powi(6) <= 1.0
    });
    c.cylinder_y(118, 126, 0.0, 90.0, 11.0, p.white);
    c.cylinder_y(126, 129, 0.0, 90.0, 8.0, p.yellow);
    c.block([22, 54, 113], [25, 112, 114], p.white);
    for y in (58..112).step_by(9) {
        c.block([22, y, 115], [25, y, 115], p.black);
    }
    // Clean-water tank (front) and induction hopper + control box (left).
    c.block([-30, 44, 112], [30, 70, 124], p.white);
    c.block([-56, 46, 66], [-44, 64, 86], p.frame_dark);
    c.cylinder_y(64, 78, -50.0, 76.0, 7.0, p.yellow);
    c.block([-48, 80, 44], [-42, 96, 60], p.black);
    // Boom lift mast at the back (parallelogram posts and links).
    c.block([-26, 30, -50], [-20, 118, -44], p.frame);
    c.block([20, 30, -50], [26, 118, -44], p.frame);
    c.block([-26, 112, -50], [26, 118, -44], p.frame);
    c.line([-23.0, 52.0, -48.0], [-23.0, 64.0, -54.0], 1.6, p.steel);
    c.line([23.0, 52.0, -48.0], [23.0, 64.0, -54.0], 1.6, p.steel);
    // Transport cradles on the tank sides (the folded booms rest here).
    for side in [-1i32, 1] {
        c.block([side * 40, 66, 84], [side * 50, 68, 92], p.steel);
        c.block([side * 50, 68, 84], [side * 50, 76, 92], p.steel);
    }
    // Rear lamps.
    c.block([-34, 40, -52], [-28, 44, -50], p.red_lamp);
    c.block([28, 40, -52], [34, 44, -50], p.red_lamp);
    let chassis = a.push(Part::new("chassis", c, [0.0; 3]).shadow());

    // Wheels.
    for side in [-1i32, 1] {
        let cx = side as f32 * 42.0;
        let mut w = part_grid(
            [side * 42 - 9, -1, -32],
            [side * 42 + 10, 62, 33],
            [cx, 30.0, 0.0],
            &pal,
        );
        wheel(
            &mut w,
            &p,
            side * 42 - 8,
            side * 42 + 8,
            30.0,
            0.0,
            30.0,
            side < 0,
        );
        a.push(
            Part::new(
                if side < 0 {
                    "wheel_left"
                } else {
                    "wheel_right"
                },
                w,
                [cx, 30.0, 0.0],
            )
            .child_of(chassis)
            .wheel(30.0),
        );
    }

    // --- boom centre section (lifts into transport) ------------------------
    let hinge = [0.0, 30.0, BOOM_Z];
    let mut b = part_grid([-50, 16, -70], [51, 70, -46], hinge, &pal);
    boom_truss(&mut b, &p, -46, 46, 36.0);
    // Mount plates to the lift links.
    b.block([-26, 26, -58], [-20, 64, -54], p.frame);
    b.block([20, 26, -58], [26, 64, -54], p.frame);
    let centre = a.push(
        Part::new("boom_centre", b, hinge)
            .child_of(chassis)
            // Lowered to spraying height only once the booms are out;
            // closing lifts first, then the booms swing in.
            .stage(
                Motion::Move {
                    closed: [0.0, BOOM_LIFT, 0.0],
                    open: [0.0; 3],
                },
                0.78,
                1.0,
            ),
    );
    // Wings: swing from alongside the tank (transport) out to the sides.
    for side in [-1i32, 1] {
        let hx = side as f32 * BOOM_HINGE_X;
        let wh = [hx, 30.0, BOOM_Z];
        let (x0, x1) = if side < 0 {
            (-BOOM_TIP_X, -47)
        } else {
            (47, BOOM_TIP_X)
        };
        let mut w = part_grid([x0 - 4, 16, -70], [x1 + 5, 60, -48], wh, &pal);
        boom_truss(&mut w, &p, x0, x1, if side < 0 { -1.0 } else { 1.0 });
        // Hinge block and breakaway tip.
        w.block([hx as i32 - 3, 24, -64], [hx as i32 + 3, 40, -56], p.frame);
        let tip = side * BOOM_TIP_X;
        warning_board(
            &mut w,
            &p,
            tip.min(tip + side * 2),
            tip.max(tip + side * 2),
            26,
            38,
            -58,
            false,
        );
        let closed = if side < 0 {
            std::f32::consts::FRAC_PI_2
        } else {
            -std::f32::consts::FRAC_PI_2
        };
        a.push(
            Part::new(if side < 0 { "boom_left" } else { "boom_right" }, w, wh)
                .child_of(centre)
                .stage(Motion::RotY { closed, open: 0.0 }, 0.05, 0.75),
        );
    }
    let spec = ImplementSpec {
        kind: ImplementKind::Sprayer,
        mass_kg: 2400.0,
        max_kmh_closed: 30.0,
        max_kmh_open: 18.0,
        draft_ms2: 0.15,
        fold_secs: 5.0,
        hitch: [0.0, 24.0, 186.0],
        half_track: 42.0,
        tool_bar: [
            [-BOOM_TIP_X as f32, 0.0, BOOM_Z],
            [BOOM_TIP_X as f32, 0.0, BOOM_Z],
        ],
        tool_part: centre,
        half_width_closed: 54.0,
        half_width_open: 160.0,
        z_range: [-70.0, 190.0],
        height: 130.0,
        wheel_radius: 30.0,
        mount: HitchMount::Rear,
        capacity_l: 0.0,
        rear_hitch: None,
        spout: None,
        unload_secs: 0.0,
    };
    (a, spec)
}

/// Boom truss along x (`x0..=x1`), top / bottom tubes, verticals,
/// diagonals and nozzle bodies every 50 cm. `dir` sets which end tapers
/// (wings taper toward their tips; the centre passes `36.0` as height).
fn boom_truss(m: &mut VoxelModel, p: &Paint, x0: i32, x1: i32, dir: f32) {
    let z = BOOM_Z as i32;
    let tall = |x: i32| -> i32 {
        if dir.abs() > 2.0 {
            12
        } else {
            let t = ((x as f32 * dir) - 46.0).max(0.0) / 111.0;
            (12.0 - 6.0 * t) as i32
        }
    };
    for x in x0..=x1 {
        let h = tall(x);
        let bottom = 24;
        m.block([x, bottom, z - 2], [x, bottom + 2, z + 1], p.steel);
        m.block([x, bottom + h, z - 2], [x, bottom + h + 2, z + 1], p.steel);
        // Rear hose and drip line.
        m.set(x, bottom - 1, z + 2, p.hose);
    }
    let mut x = x0;
    let mut up = true;
    while x <= x1 {
        let h = tall(x);
        m.block([x, 24, z - 1], [x + 1, 24 + h, z], p.steel);
        let nx = (x + 12).min(x1);
        let (ya, yb) = if up {
            (24.0, 24.0 + h as f32)
        } else {
            (24.0 + h as f32, 24.0)
        };
        m.line(
            [x as f32, ya, z as f32],
            [nx as f32, yb, z as f32],
            0.8,
            p.steel,
        );
        up = !up;
        x += 12;
    }
    // Nozzle bodies (yellow) with black tips every 20 cubes (≈ 50 cm).
    let mut x = x0 + 2;
    while x <= x1 {
        m.block([x - 1, 20, z - 1], [x + 1, 23, z + 1], p.yellow);
        m.set(x, 19, z, p.black);
        x += 20;
    }
}

// ---------------------------------------------------------------------------
// Tutorial grass set: front mower, collector, trailer. Same voxel farm look
// as the tractor (paint, steel, lamps, warning boards).
// ---------------------------------------------------------------------------

const MOWER_HALF: i32 = 43; // 2.2 m
const MOWER_HITCH_Z: f32 = -78.0;
const COLLECTOR_HALF: i32 = 40; // 2.0 m
pub(crate) const TRAILER_HALF: i32 = 46;

fn front_mower() -> (Articulated, ImplementSpec) {
    let (pal, p) = palette([196, 22, 18], [142, 14, 12], [238, 196, 40]);
    let mut a = Articulated::default();
    let mut body = part_grid([-50, -2, -86], [51, 48, 46], [0.0; 3], &pal);
    eye(&mut body, &p, 0.0, 22.0, MOWER_HITCH_Z);
    // A-frame back to the deck, matching the tractor's steel hitch.
    for side in [-1.0f32, 1.0] {
        body.line(
            [0.0, 22.0, MOWER_HITCH_Z + 6.0],
            [side * 18.0, 28.0, -18.0],
            2.4,
            p.steel,
        );
    }
    body.block([-22, 22, -22], [22, 30, -8], p.frame_dark);
    // Deck with a yellow stripe and side skirts.
    body.block([-MOWER_HALF, 10, -16], [MOWER_HALF, 22, 28], p.frame);
    body.block([-MOWER_HALF, 18, -16], [MOWER_HALF, 21, 28], p.accent);
    body.block(
        [-MOWER_HALF - 2, 8, -18],
        [-MOWER_HALF, 24, 30],
        p.frame_dark,
    );
    body.block([MOWER_HALF, 8, -18], [MOWER_HALF + 2, 24, 30], p.frame_dark);
    // Disc row under the leading edge.
    let mut x = -MOWER_HALF + 6;
    while x <= MOWER_HALF - 6 {
        body.cylinder_y(4, 10, x as f32, 26.0, 7.0, p.disc);
        body.cylinder_y(3, 5, x as f32, 26.0, 2.4, p.steel);
        x += 12;
    }
    // Gauge wheels.
    for side in [-1i32, 1] {
        wheel(
            &mut body,
            &p,
            side * 28 - 4,
            side * 28 + 4,
            10.0,
            -4.0,
            10.0,
            side < 0,
        );
    }
    jack(&mut body, &p, -10.0, MOWER_HITCH_Z + 16.0, 24);
    warning_board(&mut body, &p, -12, 12, 24, 34, -17, true);
    let deck = a.push(Part::new("deck", body, [0.0; 3]).shadow().stage(
        Motion::Move {
            closed: [0.0, 14.0, 0.0],
            open: [0.0; 3],
        },
        0.0,
        1.0,
    ));
    let spec = ImplementSpec {
        kind: ImplementKind::FrontMower,
        mass_kg: 420.0,
        max_kmh_closed: 25.0,
        max_kmh_open: 12.0,
        draft_ms2: 0.35,
        fold_secs: 1.6,
        hitch: [0.0, 22.0, MOWER_HITCH_Z],
        half_track: 28.0,
        tool_bar: [
            [-MOWER_HALF as f32, 0.0, 26.0],
            [MOWER_HALF as f32, 0.0, 26.0],
        ],
        tool_part: deck,
        half_width_closed: 46.0,
        half_width_open: 48.0,
        z_range: [-84.0, 34.0],
        height: 42.0,
        wheel_radius: 10.0,
        mount: HitchMount::Front,
        capacity_l: 0.0,
        rear_hitch: None,
        spout: None,
        unload_secs: 0.0,
    };
    (a, spec)
}

/// Pivot of the discharge elevator on the hopper's rear rim brackets.
const ELEVATOR_PIVOT: [f32; 3] = [0.0, 87.0, -54.0];
/// Far (upper) end of the elevator when deployed.
const ELEVATOR_END: [f32; 3] = [0.0, 112.0, -171.0];
/// Mouth of the discharge hood, authored on the elevator part.
const SPOUT_POINT: [f32; 3] = [0.0, 98.0, -171.0];

fn grass_collector() -> (Articulated, ImplementSpec) {
    let (pal, p) = palette([46, 120, 62], [30, 78, 42], [238, 196, 40]);
    let mut a = Articulated::default();

    // ---- Chassis: axle, rails, tub, hopper, gooseneck, feed duct. ----
    let mut c = part_grid([-52, -2, -100], [52, 100, 130], [0.0; 3], &pal);
    // Axle reaching the wheel hubs.
    c.cylinder_x(-27, 28, 18.0, 0.0, 3.5, p.steel);
    // Frame rails resting on the axle, with cross members.
    c.block([-22, 20, -60], [-18, 26, 52], p.frame_dark);
    c.block([18, 20, -60], [22, 26, 52], p.frame_dark);
    for (z0, z1) in [(-60, -58), (-2, 2), (48, 52)] {
        c.block([-22, 20, z0], [22, 26, z1], p.frame_dark);
    }
    // Lower tub between the wheels, upper hopper overhanging them.
    c.block([-24, 22, -56], [24, 38, 46], p.frame);
    c.block([-36, 38, -56], [36, 78, 46], p.frame);
    // Mudguards under the upper body, with an outer lip.
    for side in [-1i32, 1] {
        let (x0, x1) = if side < 0 { (-40, -26) } else { (26, 40) };
        c.block([x0, 37, -22], [x1, 38, 22], p.frame_dark);
        let (l0, l1) = if side < 0 { (-40, -39) } else { (39, 40) };
        c.block([l0, 31, -22], [l1, 38, 22], p.frame_dark);
    }
    // Yellow accent band around the upper body (front left to the duct).
    c.block([-37, 56, -57], [-37, 60, 47], p.accent);
    c.block([37, 56, -57], [37, 60, 47], p.accent);
    c.block([-37, 56, -57], [37, 60, -57], p.accent);
    c.block([-37, 56, 47], [37, 60, 47], p.accent);
    // Side slats and level windows, one voxel proud of the walls.
    for x in [-37i32, 37] {
        c.block([x, 66, -48], [x, 67, 38], p.steel);
        c.block([x, 70, -48], [x, 71, 38], p.steel);
        c.block([x, 44, -30], [x, 52, 30], p.white);
        for z in [-48, -24, 0, 24, 38] {
            c.block([x, 44, z], [x, 54, z + 1], p.steel);
        }
    }
    // Top rim: four bars around the open hopper.
    c.block([-37, 76, -58], [37, 80, -56], p.frame_dark);
    c.block([-37, 76, 46], [37, 80, 48], p.frame_dark);
    c.block([-37, 76, -58], [-35, 80, 48], p.frame_dark);
    c.block([35, 76, -58], [37, 80, 48], p.frame_dark);
    // Rear warning board on the rear wall, lamps touching the wall.
    warning_board(&mut c, &p, -20, 20, 40, 52, -57, true);
    // Feed duct on the front face with a hood and the elevator's rest.
    c.block([-18, 20, 46], [18, 78, 56], p.frame_dark);
    c.block([-20, 76, 44], [20, 79, 58], p.frame);
    c.block([-9, 80, 46], [9, 80, 54], p.steel);
    c.block([-9, 81, 46], [-9, 83, 54], p.steel);
    c.block([9, 81, 46], [9, 83, 54], p.steel);
    // Gooseneck drawbar: two beams in from the front of the body, one neck
    // down to the eye, so the pickup fits underneath.
    for side in [-1.0f32, 1.0] {
        c.line(
            [side * 20.0, 44.0, 48.0],
            [0.0, 44.0, 92.0],
            2.5,
            p.frame_dark,
        );
    }
    c.line([0.0, 44.0, 92.0], [0.0, 24.0, 114.0], 3.0, p.frame_dark);
    eye(&mut c, &p, 0.0, 24.0, 118.0);
    jack(&mut c, &p, 0.0, 100.0, 34);
    // Rear trailer pin: two beams from the rear cross member to the eye.
    for side in [-1.0f32, 1.0] {
        c.line([side * 18.0, 23.0, -58.0], [0.0, 22.0, -84.0], 2.5, p.steel);
    }
    eye(&mut c, &p, 0.0, 22.0, -88.0);
    // Hinge brackets for the discharge elevator on the rear rim.
    c.block([12, 78, -58], [16, 92, -50], p.frame_dark);
    c.block([-16, 78, -58], [-12, 92, -50], p.frame_dark);
    let chassis = a.push(Part::new("hopper", c, [0.0; 3]).shadow());

    for side in [-1i32, 1] {
        let cx = side as f32 * 32.0;
        let mut w = part_grid(
            [side * 32 - 8, -1, -22],
            [side * 32 + 9, 40, 23],
            [cx, 18.0, 0.0],
            &pal,
        );
        wheel(
            &mut w,
            &p,
            side * 32 - 6,
            side * 32 + 6,
            18.0,
            0.0,
            18.0,
            side < 0,
        );
        a.push(
            Part::new(
                if side < 0 {
                    "wheel_left"
                } else {
                    "wheel_right"
                },
                w,
                [cx, 18.0, 0.0],
            )
            .child_of(chassis)
            .wheel(18.0),
        );
    }

    // ---- Pickup: authored lowered; raising tips its nose up. ----
    let hinge = [0.0, 24.0, 54.0];
    let mut u = part_grid([-52, -2, 50], [52, 34, 90], hinge, &pal);
    u.cylinder_x(-44, 45, 24.0, 56.0, 3.0, p.steel);
    u.block([41, 6, 54], [44, 28, 82], p.frame_dark);
    u.block([-44, 6, 54], [-41, 28, 82], p.frame_dark);
    // Reel on its shaft between the plates, cover over it.
    u.cylinder_x(-40, 41, 14.0, 70.0, 7.0, p.frame_dark);
    u.cylinder_x(-42, 43, 14.0, 70.0, 2.0, p.steel);
    u.block([-42, 22, 58], [42, 26, 80], p.frame);
    // Spring tines reaching the ground.
    let mut x = -40;
    while x <= 40 {
        u.line([x as f32, 14.0, 70.0], [x as f32, 1.5, 79.0], 0.7, p.steel);
        x += 4;
    }
    // Gauge wheels outside the plates on stub axles.
    for side in [-1i32, 1] {
        let (x0, x1) = if side < 0 { (-49, -45) } else { (45, 49) };
        if side < 0 {
            u.cylinder_x(-49, -40, 6.0, 76.0, 1.5, p.steel);
        } else {
            u.cylinder_x(41, 50, 6.0, 76.0, 1.5, p.steel);
        }
        wheel(&mut u, &p, x0, x1, 6.0, 76.0, 6.0, side < 0);
    }
    let pickup = a.push(Part::new("pickup", u, hinge).child_of(chassis).stage(
        Motion::RotX {
            closed: -0.32,
            open: 0.0,
        },
        0.0,
        1.0,
    ));

    // ---- Discharge elevator: authored deployed, stows along the roof. ----
    let [px, py, pz] = ELEVATOR_PIVOT;
    let mut e = part_grid([-20, 76, -185], [20, 124, -44], ELEVATOR_PIVOT, &pal);
    e.line(ELEVATOR_PIVOT, ELEVATOR_END, 6.0, p.frame);
    // Belt along the top of the tube.
    e.line(
        [px, py + 5.5, pz - 4.0],
        [
            ELEVATOR_END[0],
            ELEVATOR_END[1] + 5.5,
            ELEVATOR_END[2] + 4.0,
        ],
        1.5,
        p.frame_dark,
    );
    // Side rails and cross ribs.
    for side in [-1.0f32, 1.0] {
        e.line(
            [side * 7.0, py + 1.0, pz - 6.0],
            [side * 7.0, ELEVATOR_END[1] - 1.0, ELEVATOR_END[2] + 5.0],
            1.5,
            p.steel,
        );
    }
    for k in 1..=9 {
        let t = k as f32 / 10.0;
        let y = py + (ELEVATOR_END[1] - py) * t;
        let z = pz + (ELEVATOR_END[2] - pz) * t;
        e.line([-7.0, y, z], [7.0, y, z], 1.0, p.frame_dark);
    }
    // Pivot pin through the chassis brackets.
    e.cylinder_x(-16, 17, py, pz, 3.0, p.steel);
    // Discharge hood around the far end, mouth pointing down.
    e.block([-8, 96, -178], [8, 116, -164], p.frame_dark);
    e.block([-5, 96, -175], [5, 100, -167], 0);
    let elevator = a.push(
        Part::new("elevator", e, ELEVATOR_PIVOT)
            .child_of(chassis)
            .aux_stage(
                Motion::RotX {
                    closed: 2.932,
                    open: 0.0,
                },
                0.0,
                1.0,
            ),
    );

    let spec = ImplementSpec {
        kind: ImplementKind::GrassCollector,
        mass_kg: 980.0,
        max_kmh_closed: 25.0,
        max_kmh_open: 12.0,
        draft_ms2: 0.4,
        fold_secs: 1.8,
        hitch: [0.0, 24.0, 118.0],
        half_track: 32.0,
        tool_bar: [
            [-COLLECTOR_HALF as f32, 0.0, 74.0],
            [COLLECTOR_HALF as f32, 0.0, 74.0],
        ],
        tool_part: pickup,
        half_width_closed: 46.0,
        half_width_open: 49.0,
        z_range: [-94.0, 124.0],
        height: 106.0,
        wheel_radius: 18.0,
        mount: HitchMount::Rear,
        capacity_l: 800.0,
        rear_hitch: Some([0.0, 22.0, -88.0]),
        spout: Some((elevator, SPOUT_POINT)),
        unload_secs: 3.0,
    };
    (a, spec)
}

fn grass_trailer() -> (Articulated, ImplementSpec) {
    let (pal, p) = palette([196, 22, 18], [142, 14, 12], [236, 234, 226]);
    let mut a = Articulated::default();
    let mut c = part_grid([-52, -2, -90], [53, 78, 148], [0.0; 3], &pal);
    eye(&mut c, &p, 0.0, 24.0, 136.0);
    c.line([0.0, 24.0, 130.0], [0.0, 32.0, 70.0], 3.0, p.frame);
    jack(&mut c, &p, -3.0, 110.0, 28);
    // Box sides, floor, and a cream top rail.
    c.block(
        [-TRAILER_HALF, 28, -78],
        [TRAILER_HALF, 32, 72],
        p.frame_dark,
    );
    c.block(
        [-TRAILER_HALF, 32, -78],
        [-TRAILER_HALF + 3, 70, 72],
        p.frame,
    );
    c.block([TRAILER_HALF - 3, 32, -78], [TRAILER_HALF, 70, 72], p.frame);
    c.block([-TRAILER_HALF, 32, -78], [TRAILER_HALF, 70, -74], p.frame);
    c.block([-TRAILER_HALF, 32, 68], [TRAILER_HALF, 70, 72], p.frame);
    c.block([-TRAILER_HALF, 68, -78], [TRAILER_HALF, 72, 72], p.accent);
    // Mesh-looking slats on the sides.
    for z in (-70..64).step_by(8) {
        c.block(
            [-TRAILER_HALF - 1, 36, z],
            [-TRAILER_HALF, 64, z + 2],
            p.steel,
        );
        c.block(
            [TRAILER_HALF, 36, z],
            [TRAILER_HALF + 1, 64, z + 2],
            p.steel,
        );
    }
    warning_board(&mut c, &p, -16, 16, 40, 52, -79, true);
    let chassis = a.push(Part::new("box", c, [0.0; 3]).shadow());
    for (name, z, left) in [
        ("axle_front_l", 22.0, true),
        ("axle_front_r", 22.0, false),
        ("axle_rear_l", -28.0, true),
        ("axle_rear_r", -28.0, false),
    ] {
        let side = if left { -1 } else { 1 };
        let cx = side as f32 * 38.0;
        let mut w = part_grid(
            [side * 38 - 8, -1, z as i32 - 22],
            [side * 38 + 9, 42, z as i32 + 23],
            [cx, 18.0, z],
            &pal,
        );
        wheel(
            &mut w,
            &p,
            side * 38 - 6,
            side * 38 + 6,
            18.0,
            z,
            18.0,
            left,
        );
        a.push(
            Part::new(name, w, [cx, 18.0, z])
                .child_of(chassis)
                .wheel(18.0),
        );
    }
    let spec = ImplementSpec {
        kind: ImplementKind::GrassTrailer,
        mass_kg: 1100.0,
        max_kmh_closed: 30.0,
        max_kmh_open: 30.0,
        draft_ms2: 0.1,
        fold_secs: 0.4,
        hitch: [0.0, 24.0, 136.0],
        half_track: 38.0,
        tool_bar: [[-8.0, 0.0, 0.0], [8.0, 0.0, 0.0]],
        tool_part: chassis,
        half_width_closed: 50.0,
        half_width_open: 50.0,
        z_range: [-86.0, 140.0],
        height: 74.0,
        wheel_radius: 18.0,
        mount: HitchMount::Rear,
        capacity_l: 20_000.0,
        rear_hitch: None,
        spout: None,
        unload_secs: 0.0,
    };
    (a, spec)
}

// ---------------------------------------------------------------------------
// Towing state
// ---------------------------------------------------------------------------

/// Live state of one implement.
#[derive(Debug, Clone, PartialEq)]
pub struct ImplementState {
    pub kind: ImplementKind,
    /// Axle (frame origin) on the ground, world cubes.
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// 0 = folded (transport), 1 = unfolded (working).
    pub fold: f32,
    /// Where the fold is heading (X toggles it).
    pub fold_target: f32,
    pub attached: bool,
    /// Distance the wheels rolled (cubes).
    pub rolled: f32,
    /// World XZ of the tool bar ends last tick while working.
    pub last_bar: Option<[[f32; 2]; 2]>,
    /// Wear 0..1 (1 = new).
    pub condition: f32,
    /// Discharge pose: 0 = stowed, 1 = out.
    pub unload: f32,
    /// Where the discharge is heading (U toggles it).
    pub unload_target: f32,
}

impl ImplementState {
    pub fn parked(kind: ImplementKind, pos: [f32; 3], yaw: f32) -> Self {
        Self {
            kind,
            pos,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            fold: 0.0,
            fold_target: 0.0,
            attached: false,
            rolled: 0.0,
            last_bar: None,
            condition: 1.0,
            unload: 0.0,
            unload_target: 0.0,
        }
    }

    /// Frame (axle origin, x right, y up, z forward) → world matrix.
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_translation(Vec3::from(self.pos))
            * Mat4::from_rotation_y(self.yaw)
            * Mat4::from_rotation_x(-self.pitch)
            * Mat4::from_rotation_z(-self.roll)
    }

    pub fn to_world(&self, local: [f32; 3]) -> [f32; 3] {
        self.matrix().transform_point3(Vec3::from(local)).to_array()
    }

    /// Unfolded far enough to work the soil.
    pub fn working_pose(&self) -> bool {
        self.fold >= 0.999
    }

    /// Doing field work: in working pose and, for powered tools, switched on.
    pub fn cutting(&self, powered: bool, needs_power: bool) -> bool {
        self.working_pose() && (powered || !needs_power)
    }

    /// True while folding or unfolding.
    pub fn moving(&self) -> bool {
        (self.fold - self.fold_target).abs() > 1e-4
    }

    /// Advances the fold animation toward its target.
    pub fn animate(&mut self, spec: &ImplementSpec, dt: f32) {
        let step = dt / spec.fold_secs.max(0.1);
        if self.fold < self.fold_target {
            self.fold = (self.fold + step).min(self.fold_target);
        } else {
            self.fold = (self.fold - step).max(self.fold_target);
        }
        if spec.spout.is_some() {
            let step = dt / spec.unload_secs.max(0.1);
            if self.unload < self.unload_target {
                self.unload = (self.unload + step).min(self.unload_target);
            } else {
                self.unload = (self.unload - step).max(self.unload_target);
            }
        }
    }

    /// Toggles the discharge elevator (U). Returns the new target.
    pub fn toggle_unload(&mut self) -> f32 {
        self.unload_target = if self.unload_target > 0.5 { 0.0 } else { 1.0 };
        self.unload_target
    }

    /// Discharge fully out and wanted out: unloading may pour.
    pub fn unloading_pose(&self) -> bool {
        self.unload >= 0.999 && self.unload_target > 0.5
    }

    /// Discharge mouth in world space with the elevator fully out.
    pub fn spout_world(&self, spec: &ImplementSpec, parts: &Articulated) -> Option<[f32; 3]> {
        let (part, point) = spec.spout?;
        let pose = PoseInput {
            fold: self.fold,
            rolled: 0.0,
            steer: 0.0,
            aux: 1.0,
        };
        Some(self.to_world(parts.posed_point(part, point, pose)))
    }

    /// True when the discharge mouth is over the open box of `trailer`.
    pub fn spout_over(
        &self,
        spec: &ImplementSpec,
        parts: &Articulated,
        trailer: &ImplementState,
    ) -> bool {
        if trailer.kind != ImplementKind::GrassTrailer {
            return false;
        }
        let Some(w) = self.spout_world(spec, parts) else {
            return false;
        };
        let p = trailer.matrix().inverse().transform_point3(Vec3::from(w));
        p.x.abs() <= (TRAILER_HALF + 8) as f32
            && (-86.0..=80.0).contains(&p.z)
            && (50.0..=160.0).contains(&p.y)
    }

    /// Toggles folding (X). Returns the new target.
    pub fn toggle_fold(&mut self) -> f32 {
        self.fold_target = if self.fold_target > 0.5 { 0.0 } else { 1.0 };
        self.fold_target
    }

    /// Drawbar eye in world space.
    pub fn eye_world(&self, spec: &ImplementSpec) -> [f32; 3] {
        self.to_world(spec.hitch)
    }

    /// Follows a hitch `hitch` (world). Rear implements trail like a
    /// trailer; a front mower stays rigid ahead of the nose pin.
    /// `tractor_yaw` bounds the jack-knife angle. Returns the distance the
    /// axle moved (cubes, signed: negative when reversing).
    pub fn follow(
        &mut self,
        spec: &ImplementSpec,
        hitch: [f32; 3],
        tractor_yaw: f32,
        world: &impl SolidWorld,
        dt: f32,
    ) -> f32 {
        if spec.mount == HitchMount::Front {
            return self.follow_front(spec, hitch, tractor_yaw, world, dt);
        }
        let len = spec.drawbar_length();
        let before = [self.pos[0], self.pos[2]];
        let d = [hitch[0] - self.pos[0], hitch[2] - self.pos[2]];
        let dl = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
        let mut yaw = d[0].atan2(d[1]);
        // Jack-knife limit: the drawbar can turn ±75° from the tractor.
        let limit = 1.3f32;
        let mut rel = wrap(yaw - tractor_yaw);
        if rel.abs() > limit {
            rel = rel.clamp(-limit, limit);
            yaw = tractor_yaw + rel;
        }
        let _ = dl;
        self.yaw = yaw;
        self.pos[0] = hitch[0] - yaw.sin() * len;
        self.pos[2] = hitch[2] - yaw.cos() * len;
        let moved = [self.pos[0] - before[0], self.pos[2] - before[1]];
        let dist = (moved[0] * moved[0] + moved[1] * moved[1]).sqrt();
        let forward = moved[0] * yaw.sin() + moved[1] * yaw.cos();
        let signed = if forward >= 0.0 { dist } else { -dist };
        self.rolled += signed;
        self.settle(spec, Some(hitch[1]), world, dt);
        signed
    }

    fn follow_front(
        &mut self,
        spec: &ImplementSpec,
        hitch: [f32; 3],
        tractor_yaw: f32,
        world: &impl SolidWorld,
        dt: f32,
    ) -> f32 {
        let len = spec.drawbar_length();
        let before = [self.pos[0], self.pos[2]];
        self.yaw = tractor_yaw;
        let (s, c) = self.yaw.sin_cos();
        // Hitch sits behind the deck (negative z). Axle is `len` ahead of the pin.
        self.pos[0] = hitch[0] + s * len;
        self.pos[2] = hitch[2] + c * len;
        let moved = [self.pos[0] - before[0], self.pos[2] - before[1]];
        let dist = (moved[0] * moved[0] + moved[1] * moved[1]).sqrt();
        let forward = moved[0] * s + moved[1] * c;
        let signed = if forward >= 0.0 { dist } else { -dist };
        self.rolled += signed;
        self.settle(spec, Some(hitch[1]), world, dt);
        signed
    }

    /// Rear pin in world space, when this implement can tow another.
    pub fn rear_hitch_world(&self, spec: &ImplementSpec) -> Option<[f32; 3]> {
        spec.rear_hitch.map(|p| self.to_world(p))
    }

    /// Puts the wheels on the ground; the front rests on the hitch (or on
    /// its stand when parked). The search follows the hitch up and down
    /// hills (the tractor already climbed there), a wheel that ends up
    /// inside the ground is put back on top, and nothing below the search
    /// (land not built yet) leaves the implement where it is.
    pub fn settle(
        &mut self,
        spec: &ImplementSpec,
        hitch_y: Option<f32>,
        world: &impl SolidWorld,
        dt: f32,
    ) {
        let (s, c) = self.yaw.sin_cos();
        let right = [c, -s];
        let len = spec.drawbar_length().max(1.0);
        // Where the axle should be by the hitch, within what the drawbar
        // allows on a slope.
        let by_hitch = hitch_y.map(|y| y - spec.hitch[1]);
        let reach = 16.0 + len * MAX_GRADE;
        let from = match by_hitch {
            Some(h) => self.pos[1].clamp(h - reach, h + reach),
            None => self.pos[1],
        };
        let up = 16.0 + by_hitch.map_or(0.0, |h| (h - from).max(0.0));
        let sample = |off: f32, pos: [f32; 3], from: f32| -> Option<f32> {
            let (x, z) = (pos[0] + right[0] * off, pos[2] + right[1] * off);
            match probe_ground(world, x, z, from, up, 400.0) {
                Probe::Ground(g) => Some(g),
                // Inside the ground (or a wall it was dragged into): its top.
                Probe::Wall => surface_above(world, x, z, from, 600.0),
                Probe::Void => None,
            }
        };
        let (l, r) = if spec.half_track > 0.0 {
            (
                sample(-spec.half_track, self.pos, from),
                sample(spec.half_track, self.pos, from),
            )
        } else {
            let g = sample(0.0, self.pos, from);
            (g, g)
        };
        let (l, r) = match (l, r) {
            (Some(l), Some(r)) => (l, r),
            (Some(g), None) | (None, Some(g)) => (g, g),
            // No land within reach (not built yet): hold.
            (None, None) => (self.pos[1], self.pos[1]),
        };
        let ground = (l + r) * 0.5;
        let k = (dt * 12.0).min(1.0);
        if ground > self.pos[1] {
            // Never sink into the ground (also lifts a buried implement).
            self.pos[1] = ground;
        } else if by_hitch.is_none() && self.pos[1] - ground > RESCUE_LIFT {
            // Parked and left hanging (land rebuilt lower): drop onto it.
            self.pos[1] = ground;
        } else if by_hitch.is_some() {
            // Attached: stick to slopes (no floating down a hill).
            self.pos[1] += (ground - self.pos[1]) * (dt * 30.0).min(1.0);
        } else {
            self.pos[1] += (ground - self.pos[1]) * k;
        }
        let roll = if spec.half_track > 0.0 {
            ((l - r) / (2.0 * spec.half_track)).atan()
        } else {
            0.0
        };
        self.roll += (roll - self.roll) * k;
        let front_y = match by_hitch {
            Some(y) => y,
            None => {
                // Parked: the stand holds the eye at its built height.
                let eye = [self.pos[0] + s * len, self.pos[1], self.pos[2] + c * len];
                sample(0.0, eye, self.pos[1]).unwrap_or(self.pos[1])
            }
        };
        let pitch = ((front_y - self.pos[1]) / len).atan();
        self.pitch += (pitch - self.pitch) * k;
    }

    /// Tool bar ends (world XZ) in the current pose.
    pub fn bar_world(&self, spec: &ImplementSpec, parts: &Articulated) -> [[f32; 2]; 2] {
        let pose = PoseInput {
            fold: self.fold,
            rolled: self.rolled,
            steer: 0.0,
            aux: self.unload,
        };
        let a = self.to_world(parts.posed_point(spec.tool_part, spec.tool_bar[0], pose));
        let b = self.to_world(parts.posed_point(spec.tool_part, spec.tool_bar[1], pose));
        [[a[0], a[2]], [b[0], b[2]]]
    }

    /// Collision box half width for the current fold.
    pub fn half_width(&self, spec: &ImplementSpec) -> f32 {
        spec.half_width_closed + (spec.half_width_open - spec.half_width_closed) * self.fold
    }

    /// World points around the body that must stay out of walls: the
    /// corners and centre of every posed part box, at frame height (34 and
    /// 70 cubes above the wheels' ground, tilted with the frame's pitch and
    /// roll so a long implement on a slope samples its own height). Parts
    /// that only reach into the soil (shares, coulters) have no samples.
    pub fn body_samples(&self, parts: &Articulated) -> Vec<[f32; 3]> {
        self.body_samples_on_plane(parts)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    }

    /// [`Self::body_samples`] with the frame's ground height under each.
    fn body_samples_on_plane(&self, parts: &Articulated) -> Vec<([f32; 3], f32)> {
        let (sy, cy) = self.yaw.sin_cos();
        let (tp, tr) = (self.pitch.tan(), self.roll.tan());
        let lift = |x: f32, z: f32| {
            let (dx, dz) = (x - self.pos[0], z - self.pos[2]);
            let fwd = dx * sy + dz * cy;
            let side = dx * cy - dz * sy;
            fwd * tp - side * tr
        };
        let mut out = Vec::new();
        for b in crate::collide::implement_boxes(parts, self) {
            for h in [34.0, 70.0] {
                let y = self.pos[1] + h;
                if y < b.y0 || y >= b.y1 {
                    continue;
                }
                for (sr, sf) in [
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (-1.0, 1.0),
                    (1.0, 1.0),
                    (0.0, 0.0),
                ] {
                    let r = sr * (b.half[0] - 1.0).max(0.0);
                    let f = sf * (b.half[1] - 1.0).max(0.0);
                    let x = b.center[0] + b.right[0] * r + b.fwd[0] * f;
                    let z = b.center[1] + b.right[1] * r + b.fwd[1] * f;
                    let tilt = lift(x, z);
                    out.push(([x, y + tilt, z], self.pos[1] + tilt));
                }
            }
        }
        out
    }

    /// Body sample points inside obstacles (walls, trunks, fences) or past
    /// the world edge. Banks and gently rising ground under the implement
    /// are terrain, not walls ([`classify_sample`], toward the axle).
    pub fn body_hits(&self, parts: &Articulated, world: &impl SolidWorld) -> usize {
        self.body_scan(parts, world).0
    }

    /// `(blocking samples, of which past the world edge)`.
    pub fn body_scan(&self, parts: &Articulated, world: &impl SolidWorld) -> (usize, usize) {
        let (mut hits, mut edge) = (0, 0);
        for (w, plane_y) in self.body_samples_on_plane(parts) {
            if !world.is_solid_at(voxel_bricks::VoxelPos::new(
                w[0].floor() as i32,
                w[1].floor() as i32,
                w[2].floor() as i32,
            )) {
                continue;
            }
            let (dx, dz) = (self.pos[0] - w[0], self.pos[2] - w[2]);
            let d = dx.hypot(dz);
            let inward = if d > 1.0 {
                [dx / d, dz / d]
            } else {
                [0.0, 0.0]
            };
            let t = TerrainTest {
                plane_y,
                climb: IMPLEMENT_CLIMB,
                reach: 16.0,
            };
            match classify_sample(world, w, inward, &t) {
                SampleHit::Obstacle => hits += 1,
                SampleHit::Edge => {
                    hits += 1;
                    edge += 1;
                }
                SampleHit::Free | SampleHit::Terrain => {}
            }
        }
        (hits, edge)
    }

    /// Pose for drawing.
    pub fn pose(&self) -> PoseInput {
        PoseInput {
            fold: self.fold,
            rolled: self.rolled,
            steer: 0.0,
            aux: self.unload,
        }
    }
}

fn wrap(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI
}

#[cfg(test)]
mod tests {

    /// Collision follows the fold: the unfolded plough's swung tail is
    /// inside its boxes, the folded one's boxes stay narrow, and the
    /// castor wheel points along the plough in both poses.
    #[test]
    fn plough_boxes_and_wheel_follow_the_fold() {
        let (parts, spec) = implement(ImplementKind::Plough);
        let mut st = ImplementState::parked(ImplementKind::Plough, [0.0, 0.0, 0.0], 0.0);
        let tail = [0.0, 40.0, 5.0];
        let beam = spec.tool_part;
        let span = |st: &ImplementState| {
            let boxes = crate::collide::implement_boxes(&parts, st);
            let w = st.to_world(parts.posed_point(beam, tail, st.pose()));
            let inside = boxes.iter().any(|b| b.contains(w));
            let max_x = boxes
                .iter()
                .map(|b| b.center[0] + b.half[0] * b.right[0].abs() + b.half[1] * b.fwd[0].abs())
                .fold(f32::MIN, f32::max);
            (inside, max_x, w)
        };
        let (inside, closed_x, _) = span(&st);
        assert!(inside, "folded tail outside the boxes");
        st.fold = 1.0;
        st.fold_target = 1.0;
        let (inside, open_x, tail_w) = span(&st);
        assert!(inside, "unfolded tail {tail_w:?} outside the boxes");
        assert!(
            open_x > closed_x + 60.0,
            "open {open_x} vs closed {closed_x}"
        );
        // Castor wheel axle stays across the travel direction.
        let wheel = parts.parts.iter().position(|p| p.name == "wheel").unwrap();
        for fold in [0.0, 1.0] {
            let pose = PoseInput {
                fold,
                rolled: 0.0,
                steer: 0.0,
                aux: 0.0,
            };
            let d = parts.deltas(pose)[wheel];
            let axle = d.transform_vector3(Vec3::X);
            assert!(axle.x > 0.99, "wheel axle {axle:?} at fold {fold}");
            // Tyre bottom stays on the ground (frame y 0).
            let hub = parts.posed_point(wheel, PLOUGH_WHEEL, pose);
            assert!(
                (hub[1] - PLOUGH_WHEEL_R).abs() < 1.5,
                "hub {hub:?} at fold {fold}"
            );
        }
    }

    /// The rear tyre rolls; the castor fork that holds it stays with the beam.
    #[test]
    fn plough_rear_tyre_spins_without_the_fork() {
        let (parts, _) = implement(ImplementKind::Plough);
        let fork = parts
            .parts
            .iter()
            .position(|p| p.name == "wheel_fork")
            .unwrap();
        let wheel = parts.parts.iter().position(|p| p.name == "wheel").unwrap();
        assert_eq!(parts.parts[wheel].parent, Some(fork));
        assert!(parts.parts[fork].joint.wheel_radius.is_none());
        assert_eq!(parts.parts[wheel].joint.wheel_radius, Some(PLOUGH_WHEEL_R));

        let rest = PoseInput::default();
        let rolled = PoseInput {
            rolled: PLOUGH_WHEEL_R * std::f32::consts::FRAC_PI_2,
            ..PoseInput::default()
        };
        // A cube on the post of the fork.
        let post = [PLOUGH_WHEEL[0], 70.0, PLOUGH_WHEEL[2]];
        let post0 = parts.posed_point(fork, post, rest);
        let post1 = parts.posed_point(fork, post, rolled);
        assert!(
            (post0[0] - post1[0]).abs() < 0.05
                && (post0[1] - post1[1]).abs() < 0.05
                && (post0[2] - post1[2]).abs() < 0.05,
            "fork moved while the tyre rolled: {post0:?} -> {post1:?}"
        );
        // Top of the tyre moves forward (a quarter turn).
        let crown = [
            PLOUGH_WHEEL[0],
            PLOUGH_WHEEL[1] + PLOUGH_WHEEL_R - 1.0,
            PLOUGH_WHEEL[2],
        ];
        let crown0 = parts.posed_point(wheel, crown, rest);
        let crown1 = parts.posed_point(wheel, crown, rolled);
        assert!(
            crown1[2] > crown0[2] + 8.0,
            "tyre crown should roll forward: {crown0:?} -> {crown1:?}"
        );
        // Hub stays on the fork.
        let hub0 = parts.posed_point(wheel, PLOUGH_WHEEL, rest);
        let hub1 = parts.posed_point(wheel, PLOUGH_WHEEL, rolled);
        assert!((hub0[0] - hub1[0]).abs() < 0.05 && (hub0[1] - hub1[1]).abs() < 0.05);
    }

    use super::*;
    use crate::mesh::build_mesh;
    use voxel_bricks::VoxelPos;

    #[test]
    fn working_widths_match_the_spec_sheet() {
        for (kind, want) in [
            (ImplementKind::Plough, 4.0),
            (ImplementKind::Seeder, 4.0),
            (ImplementKind::Sprayer, 8.0),
            (ImplementKind::FrontMower, 2.2),
            (ImplementKind::GrassCollector, 2.0),
        ] {
            let (parts, spec) = implement(kind);
            let w = spec.working_width_m(&parts);
            assert!((w - want).abs() < 0.15, "{kind:?} works {w:.2} m");
        }
    }

    #[test]
    fn every_part_meshes_and_folded_is_narrower() {
        for kind in ImplementKind::ALL {
            let (parts, spec) = implement(kind);
            let mut total = 0;
            let mut meshes = Vec::new();
            for p in &parts.parts {
                let mesh = build_mesh(&p.model);
                assert!(!mesh.indices.is_empty(), "{kind:?} {} is empty", p.name);
                total += mesh.indices.len() / 3;
                meshes.push(mesh);
            }
            assert!(total < 1_500_000, "{kind:?}: {total} triangles");
            // Width of the posed geometry, folded vs open.
            let width = |fold: f32| {
                let pose = PoseInput {
                    fold,
                    ..PoseInput::default()
                };
                let mats = parts.part_matrices(pose);
                let mut lo = f32::MAX;
                let mut hi = f32::MIN;
                for (m, mesh) in mats.iter().zip(&meshes) {
                    for v in &mesh.vertices {
                        let x = m.transform_point3(Vec3::from(v.pos)).x;
                        lo = lo.min(x);
                        hi = hi.max(x);
                    }
                }
                (hi - lo) * VOXEL_SIZE_M
            };
            let (closed, open) = (width(0.0), width(1.0));
            match kind {
                ImplementKind::Plough | ImplementKind::Seeder | ImplementKind::Sprayer => {
                    assert!(closed < 3.3, "{kind:?} transport width {closed:.2} m");
                    assert!(
                        open > closed + 0.8,
                        "{kind:?} open {open:.2} vs closed {closed:.2}"
                    );
                }
                _ => {
                    assert!(
                        closed < 3.2 && open < 3.2,
                        "{kind:?} width {closed:.2}/{open:.2}"
                    );
                }
            }
            let _ = spec;
        }
    }

    #[test]
    fn plough_bodies_are_in_the_soil_only_when_open() {
        let (parts, spec) = implement(ImplementKind::Plough);
        let share = [0.0, -4.0, PLOUGH_BODIES[2] as f32];
        let open = parts.posed_point(
            spec.tool_part,
            share,
            PoseInput {
                fold: 1.0,
                ..PoseInput::default()
            },
        );
        let closed = parts.posed_point(spec.tool_part, share, PoseInput::default());
        assert!(open[1] < 0.0, "working share below ground: {open:?}");
        assert!(
            closed[1] > 20.0,
            "transport share clear of the ground: {closed:?}"
        );
        // Working, the beam trails to the right of the hitch line.
        assert!(open[0] > 40.0, "{open:?}");
    }

    #[test]
    fn towing_trails_behind_and_swings_in_on_turns() {
        struct Flat;
        impl SolidWorld for Flat {
            fn box_hits_solid(&self, _: voxel_bricks::Aabb) -> bool {
                false
            }
            fn is_solid_at(&self, p: VoxelPos) -> bool {
                p.y < 0
            }
        }
        let (_parts, spec) = implement(ImplementKind::Seeder);
        let len = spec.drawbar_length();
        let mut s = ImplementState::parked(ImplementKind::Seeder, [0.0, 0.0, -len], 0.0);
        s.attached = true;
        // Hitch drives east in a quarter circle; the drill follows inside.
        let r = 600.0f32;
        let mut moved = 0.0;
        for i in 0..=200 {
            let a = i as f32 / 200.0 * std::f32::consts::FRAC_PI_2;
            let hitch = [r - r * a.cos(), 24.0, r * a.sin()];
            moved += s.follow(&spec, hitch, a, &Flat, 1.0 / 60.0);
            let e = s.eye_world(&spec);
            let gap = ((e[0] - hitch[0]).powi(2) + (e[2] - hitch[2]).powi(2)).sqrt();
            assert!(gap < 1.0, "eye stays on the hitch ({gap})");
        }
        assert!(moved > 800.0, "rolled forward: {moved}");
        assert!(
            s.yaw > 1.2 && s.yaw < std::f32::consts::FRAC_PI_2 + 0.01,
            "yaw {}",
            s.yaw
        );
        // Off-tracking: the axle runs inside the hitch's circle.
        let rad = ((s.pos[0] - r).powi(2) + s.pos[2].powi(2)).sqrt();
        assert!(rad < r - 5.0, "axle radius {rad}");
    }

    #[test]
    fn fold_animation_takes_its_time() {
        let (_p, spec) = implement(ImplementKind::Sprayer);
        let mut s = ImplementState::parked(ImplementKind::Sprayer, [0.0; 3], 0.0);
        s.toggle_fold();
        let mut t = 0.0;
        while s.moving() {
            s.animate(&spec, 1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        assert!((2.0..=5.1).contains(&t), "unfold took {t:.2} s");
        assert!(s.working_pose());
    }

    #[test]
    fn front_mower_sits_ahead_of_the_nose_pin() {
        struct Flat;
        impl SolidWorld for Flat {
            fn box_hits_solid(&self, _: voxel_bricks::Aabb) -> bool {
                false
            }
            fn is_solid_at(&self, p: VoxelPos) -> bool {
                p.y < 0
            }
        }
        let (_parts, spec) = implement(ImplementKind::FrontMower);
        assert_eq!(spec.mount, HitchMount::Front);
        let len = spec.drawbar_length();
        let mut s = ImplementState::parked(ImplementKind::FrontMower, [0.0, 0.0, len], 0.0);
        s.attached = true;
        let hitch = [0.0, 22.0, 0.0];
        s.follow(&spec, hitch, 0.0, &Flat, 1.0 / 60.0);
        assert!(
            s.pos[2] > hitch[2] + 40.0,
            "deck ahead of hitch: {:?}",
            s.pos
        );
        let e = s.eye_world(&spec);
        let gap = ((e[0] - hitch[0]).powi(2) + (e[2] - hitch[2]).powi(2)).sqrt();
        assert!(gap < 1.5, "mower hitch on the nose pin ({gap})");
        let front = crate::tractor_front_hitch();
        let rear = crate::tractor_rear_hitch();
        assert!(front[2] > rear[2] + 80.0, "front {front:?} rear {rear:?}");
    }

    #[test]
    fn collector_has_a_rear_pin_for_the_trailer() {
        let (_p, spec) = implement(ImplementKind::GrassCollector);
        let rear = spec.rear_hitch.expect("collector rear hitch");
        assert!(rear[2] < 0.0, "{rear:?}");
        let (_t, trailer) = implement(ImplementKind::GrassTrailer);
        assert!(trailer.capacity_l > spec.capacity_l);
        assert_eq!(trailer.mount, HitchMount::Rear);
    }
}
