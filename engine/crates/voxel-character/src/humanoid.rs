//! Parametric organic voxel body builder (see `docs/gameplay/CHARACTERS.md`).
//!
//! One [`CharacterDef`] in, ten [`VoxelModel`]s out: head, torso, and per
//! side an upper arm, forearm, thigh and shin. Limbs are two-segment
//! chains so the walk cycle can bend knees and elbows
//! ([`crate::CharacterPose::part_matrices`]). Bodies are sculpted as
//! implicit surfaces — superellipsoid heads and torsos, tapered capsules
//! for limbs — evaluated on a sub-voxel grid of [`RES`] cells per inch, so
//! limbs read as tubes and heads as rounded volumes instead of rectangular
//! blocks. World size is unchanged: `part_matrices` bakes `scale(1 / RES)`
//! into every part matrix, so a farmer is still ≈ 67 world voxels (1.7 m)
//! tall whatever `RES` is.
//!
//! Every part is authored in character space (x right, y up, z forward,
//! origin at the feet) with its pivot at the part's rotation hinge, so mesh
//! vertices are hinge-relative and part matrices map them straight onto the
//! body.

use voxel_vehicle::{Mat, Material, VoxelModel};

use crate::character::{BodyParams, CharacterDef, CharacterPalette, HairStyle, RES};
use crate::pose::PART_COUNT;

/// Material indices shared by every part (each part registers the same
/// palette, so indices line up across the ten models).
const SKIN: Mat = 1;
const HAIR: Mat = 2;
const SHIRT: Mat = 3;
const SHIRT_DARK: Mat = 4;
const TROUSERS: Mat = 5;
const BOOTS: Mat = 6;
const BELT: Mat = 7;
const EYE: Mat = 8;

/// Dark brown eyes (and the mouth line) read on every skin tone.
const EYE_COLOR: [u8; 3] = [42, 30, 24];

/// Superellipse exponent of the torso cross-section (2 = ellipse, higher =
/// rounder box).
const TORSO_N: f32 = 2.6;
/// Superellipsoid exponent of the skull (rounder than the torso).
const HEAD_N: f32 = 2.7;

/// The ten parts of one body, each with its pivot at the rotation hinge.
#[derive(Debug, Clone)]
pub struct CharacterParts {
    pub head: VoxelModel,
    pub torso: VoxelModel,
    pub arm_l_upper: VoxelModel,
    pub arm_l_fore: VoxelModel,
    pub arm_r_upper: VoxelModel,
    pub arm_r_fore: VoxelModel,
    pub leg_l_thigh: VoxelModel,
    pub leg_l_shin: VoxelModel,
    pub leg_r_thigh: VoxelModel,
    pub leg_r_shin: VoxelModel,
}

impl CharacterParts {
    /// Parts in [`crate::PartKind`] order: head, torso, arm_l_upper,
    /// arm_l_fore, arm_r_upper, arm_r_fore, leg_l_thigh, leg_l_shin,
    /// leg_r_thigh, leg_r_shin.
    pub fn parts(&self) -> [&VoxelModel; PART_COUNT] {
        [
            &self.head,
            &self.torso,
            &self.arm_l_upper,
            &self.arm_l_fore,
            &self.arm_r_upper,
            &self.arm_r_fore,
            &self.leg_l_thigh,
            &self.leg_l_shin,
            &self.leg_r_thigh,
            &self.leg_r_shin,
        ]
    }
}

/// Registers the shared character palette on `m` (indices above match the
/// `SKIN`..`EYE` constants).
fn add_palette(m: &mut VoxelModel, p: &CharacterPalette) {
    let dark = |c: [u8; 3]| {
        [
            (c[0] as f32 * 0.72) as u8,
            (c[1] as f32 * 0.72) as u8,
            (c[2] as f32 * 0.72) as u8,
        ]
    };
    for mat in [
        Material::opaque(p.skin),
        Material::opaque(p.hair),
        Material::opaque(p.shirt),
        Material::opaque(dark(p.shirt)),
        Material::opaque(p.trousers),
        Material::opaque(p.boots),
        Material::opaque(p.belt),
        Material::opaque(EYE_COLOR),
    ] {
        m.material(mat);
    }
}

/// Smooth 0..1 ramp (`u` clamped).
fn smooth01(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Superellipse rounding factor `(1 − |v|^n)^(1/n)`, clamped at 0. Gives the
/// surface offset of a superellipse at normalised coordinate `v`.
fn se_round(n: f32, v: f32) -> f32 {
    (1.0 - v.abs().powf(n)).max(0.0).powf(1.0 / n)
}

/// Integer layout derived from [`BodyParams`]; all values are character-space
/// inches (one world voxel). Hinges match [`crate::CharacterRig`].
struct Layout {
    hip_y: f32,
    neck_y: f32,
    shoulder_y: f32,
    /// Torso half-widths: hips and shoulders.
    hip_half: f32,
    shoulder_half: f32,
    /// Torso half-depth (chest).
    depth_half: f32,
    /// Limb radius scale (`limb_thickness / 2`).
    limb_r: f32,
    /// Arm column centre x (right side) and y range.
    arm_x: f32,
    arm_top: f32,
    arm_wrist: f32,
    /// Elbow hinge height (mid-point of the arm column, matches the rig).
    elbow_y: f32,
    /// Leg column centre x (right side).
    leg_x: f32,
    /// Knee hinge height (mid-point of the leg column, matches the rig).
    knee_y: f32,
    /// Head superellipsoid centre and radii (skull, before jaw taper).
    head_cy: f32,
    head_rx: f32,
    head_ry: f32,
    head_rz: f32,
}

fn layout(body: &BodyParams) -> Layout {
    let hip_y = body.leg_length;
    let torso_h = (body.height - body.head_size - body.leg_length).max(8.0);
    let neck_y = hip_y + torso_h;
    let shoulder_y = neck_y - 2.0;
    let arm_wrist = shoulder_y - body.arm_length;
    let hs = body.head_size;
    Layout {
        hip_y,
        neck_y,
        shoulder_y,
        hip_half: body.hip_width / 2.0,
        shoulder_half: body.shoulder_width / 2.0,
        depth_half: body.torso_depth() / 2.0,
        limb_r: body.limb_thickness() / 2.0,
        // Limbs are built on their rig anchors (shoulder ±shoulder_width/2
        // + 0.5, hip ±hip_width/2 − limb_thickness/2, see `CharacterRig`):
        // the mesh pivot equals the anchor, so part matrices place the limb
        // exactly where it was sculpted instead of shifting it.
        arm_x: body.shoulder_width / 2.0 + 0.5,
        arm_top: shoulder_y + 0.7,
        arm_wrist,
        elbow_y: shoulder_y - body.arm_length / 2.0,
        leg_x: body.hip_width / 2.0 - body.limb_thickness() / 2.0,
        knee_y: hip_y / 2.0,
        // Skull: centre a quarter inch below the head's midpoint, radii
        // scaled off `head_size` so the top lands on the body height.
        head_cy: neck_y + hs / 2.0 - 0.25,
        head_rx: hs * 0.395,
        head_ry: hs * 0.523,
        head_rz: hs * 0.427,
    }
}

/// Fills cells whose centre satisfies `inside` within a box. Same as
/// [`VoxelModel::fill_where`], but the predicate works in character-space
/// **inches**: the cell centres are divided by [`RES`] before the test.
fn paint_in(
    m: &mut VoxelModel,
    min: [i32; 3],
    max: [i32; 3],
    mat: Mat,
    inside: impl Fn(f32, f32, f32) -> bool,
) {
    m.fill_where(min, max, mat, |x, y, z| inside(x / RES, y / RES, z / RES));
}

/// Authoring frame (cells, half-open) covering an inch-space box with `pad`
/// inches of margin.
fn frame_cells(lo_in: [f32; 3], hi_in: [f32; 3], pad: f32) -> ([i32; 3], [i32; 3]) {
    let min = [
        ((lo_in[0] - pad) * RES).floor() as i32,
        ((lo_in[1] - pad) * RES).floor() as i32,
        ((lo_in[2] - pad) * RES).floor() as i32,
    ];
    let max = [
        ((hi_in[0] + pad) * RES).ceil() as i32,
        ((hi_in[1] + pad) * RES).ceil() as i32,
        ((hi_in[2] + pad) * RES).ceil() as i32,
    ];
    (min, max)
}

fn torso_frame(l: &Layout) -> ([i32; 3], [i32; 3]) {
    frame_cells(
        [-l.shoulder_half - 1.0, l.hip_y - 1.5, -l.depth_half - 1.0],
        [l.shoulder_half + 1.0, l.neck_y + 1.2, l.depth_half + 1.0],
        0.5,
    )
}

fn head_frame(l: &Layout) -> ([i32; 3], [i32; 3]) {
    frame_cells(
        [-l.head_rx - 1.8, l.shoulder_y - 2.7, -l.head_rz - 3.0],
        [
            l.head_rx + 1.8,
            l.head_cy + l.head_ry + 1.0,
            l.head_rz + 1.8,
        ],
        0.5,
    )
}

/// Upper-arm frame: shoulder dome down to just past the elbow hinge. The
/// segment overlaps the joint by an inch so a bent elbow shows no gap.
fn arm_upper_frame(l: &Layout, side: f32) -> ([i32; 3], [i32; 3]) {
    let cx = side * l.arm_x;
    let r = l.limb_r * 1.15;
    frame_cells(
        [cx - r - 1.0, l.elbow_y - 1.0, -r - 1.0],
        [cx + r + 1.0, l.arm_top + 0.6, r + 1.0],
        0.5,
    )
}

/// Forearm frame: just past the elbow hinge down to the hand (plus margin).
fn arm_fore_frame(l: &Layout, side: f32) -> ([i32; 3], [i32; 3]) {
    let cx = side * l.arm_x;
    let r = l.limb_r * 1.15;
    frame_cells(
        [cx - r - 1.0, l.arm_wrist - 3.2, -r - 1.0],
        [cx + r + 1.0, l.elbow_y + 1.0, r + 1.0],
        0.5,
    )
}

/// Thigh frame: hip down to just past the knee hinge (joint overlap).
fn thigh_frame(l: &Layout, side: f32) -> ([i32; 3], [i32; 3]) {
    let cx = side * l.leg_x;
    let r = l.limb_r + 0.4;
    frame_cells(
        [cx - r - 0.5, l.knee_y - 1.0, -r - 0.5],
        [cx + r + 0.5, l.hip_y + 1.0, r + 0.5],
        0.0,
    )
}

/// Shin frame: just past the knee hinge down to the ground, wide enough for
/// the boot's forward reach.
fn shin_frame(l: &Layout, side: f32) -> ([i32; 3], [i32; 3]) {
    let cx = side * l.leg_x;
    let r = l.limb_r + 0.4;
    let boot_reach = l.limb_r + 3.4;
    // Feet rest exactly on the ground: the frame never reaches below y = 0.
    frame_cells(
        [cx - r - 0.5, 0.0, -r - 0.5],
        [cx + r + 0.5, l.knee_y + 1.0, boot_reach],
        0.0,
    )
}

/// Builds the ten parts of one character.
pub fn build_parts(def: &CharacterDef) -> CharacterParts {
    let p = &def.palette;
    let l = layout(&def.body);
    let torso = build_torso(p, &l);
    let head = build_head(p, &l, def.hair);
    CharacterParts {
        head,
        torso,
        arm_l_upper: build_arm_upper(p, &l, -1.0),
        arm_l_fore: build_arm_fore(p, &l, -1.0),
        arm_r_upper: build_arm_upper(p, &l, 1.0),
        arm_r_fore: build_arm_fore(p, &l, 1.0),
        leg_l_thigh: build_thigh(p, &l, -1.0),
        leg_l_shin: build_shin(p, &l, -1.0),
        leg_r_thigh: build_thigh(p, &l, 1.0),
        leg_r_shin: build_shin(p, &l, 1.0),
    }
}

// ---------------------------------------------------------------------------
// Torso
// ---------------------------------------------------------------------------

/// Torso half-widths (x) and half-depth (z) at height `y`: hips → shoulders
/// taper with a gentle waist dip, capped by a rounded shoulder dome.
fn torso_ab(l: &Layout, y: f32) -> (f32, f32) {
    let t = ((y - l.hip_y) / (l.neck_y - l.hip_y)).clamp(0.0, 1.1);
    let a = l.hip_half + (l.shoulder_half - l.hip_half) * t.powf(1.25);
    let waist = 1.0 - 0.08 * (-(((t - 0.38) / 0.22).powi(2))).exp();
    let b = l.depth_half * waist;
    // Shoulder dome: full width at the hinge line, collapsing towards the
    // neck so the shoulders slope instead of ending in a flat cut.
    let dome_y = l.shoulder_y + 0.4;
    let cap = if y > dome_y {
        (1.0 - ((y - dome_y) / 1.5).powi(2)).max(0.0).sqrt()
    } else {
        1.0
    };
    (a * cap, b * cap)
}

fn torso_inside(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    // Below the hips the pelvis closes off; the legs take over from there.
    if y < l.hip_y - 1.2 {
        return false;
    }
    let (a, b) = torso_ab(l, y);
    if a <= 0.0 || b <= 0.0 {
        return false;
    }
    (x / a).abs().powf(TORSO_N) + (z / b).abs().powf(TORSO_N) <= 1.0
}

/// Surface depth (z) of the torso at `(x, y)` — used to paint the bib and
/// straps onto the outer shell instead of through the whole body.
fn torso_z_surf(l: &Layout, x: f32, y: f32) -> f32 {
    let (a, b) = torso_ab(l, y);
    b * se_round(TORSO_N, x / a.max(1e-3))
}

/// Torso: shirt (optionally plaid), belt, denim bib and overall straps, and
/// a skin neck column rising above the shoulder dome.
fn build_torso(p: &CharacterPalette, l: &Layout) -> VoxelModel {
    let (min, max) = torso_frame(l);
    let mut m = VoxelModel::framed(min, max, [0.0, l.hip_y * RES, 0.0]);
    add_palette(&mut m, p);
    paint_in(&mut m, min, max, SHIRT, |x, y, z| torso_inside(l, x, y, z));
    if p.plaid {
        // Darker weave on every 4th column and row (4-inch stripes).
        let stripe = |v: f32| ((v * RES).floor() as i32).rem_euclid(8) == 0;
        paint_in(&mut m, min, max, SHIRT_DARK, |x, y, z| {
            torso_inside(l, x, y, z) && (stripe(x) || stripe(y))
        });
    }
    // Belt at the hips.
    paint_in(&mut m, min, max, BELT, |x, y, z| {
        torso_inside(l, x, y, z) && y >= l.hip_y - 0.6 && y <= l.hip_y + 1.4
    });
    // Neck: a skin column rising through the shirt dome so the head reads as
    // connected to the body from every side.
    paint_in(&mut m, min, max, SKIN, |x, y, z| {
        x * x + z * z <= 2.1 * 2.1 && y >= l.neck_y - 2.6 && y <= l.neck_y + 1.0
    });
    // Denim bib on the chest and straps over the shoulders (front + back),
    // painted onto the outer shell so the shirt shows at the sides.
    let shell = |x: f32, y: f32, z: f32| {
        let s = torso_z_surf(l, x, y);
        (z >= 0.0 && z >= s - 1.25) || (z < 0.0 && z <= -(s - 1.25))
    };
    let bib = |x: f32, y: f32| x.abs() <= 3.3 && y >= l.hip_y + 5.0 && y <= l.neck_y - 6.5;
    let strap = |x: f32, y: f32| {
        x.abs() >= 1.7 && x.abs() <= 3.6 && y >= l.hip_y + 5.0 && y <= l.neck_y - 0.4
    };
    paint_in(&mut m, min, max, TROUSERS, |x, y, z| {
        torso_inside(l, x, y, z) && (bib(x, y) || strap(x, y)) && z >= 0.0 && shell(x, y, z)
    });
    paint_in(&mut m, min, max, TROUSERS, |x, y, z| {
        torso_inside(l, x, y, z) && strap(x, y) && y >= l.hip_y + 9.0 && z < 0.0 && shell(x, y, z)
    });
    m
}

// ---------------------------------------------------------------------------
// Head
// ---------------------------------------------------------------------------

/// Jaw taper: narrow at the chin, full width at the cheekbones.
fn jaw_taper(l: &Layout, y: f32) -> f32 {
    let chin = l.head_cy - l.head_ry;
    0.64 + 0.36 * smooth01((y - chin - 0.3) / 3.6)
}

/// Skull superellipsoid, optionally puffed by `puff` inches (the hair shell).
fn head_skull(l: &Layout, x: f32, y: f32, z: f32, puff: f32) -> bool {
    let j = jaw_taper(l, y);
    let rx = (l.head_rx + puff) * j;
    let rz = (l.head_rz + puff) * j;
    let ry = l.head_ry + puff;
    (x / rx).abs().powf(HEAD_N)
        + ((y - l.head_cy) / ry).abs().powf(HEAD_N)
        + (z / rz).abs().powf(HEAD_N)
        <= 1.0
}

/// Surface depth (z) of the skull at `(x, y)` — used to stamp the eyes,
/// mouth and nose onto the face.
fn head_z_surf(l: &Layout, x: f32, y: f32) -> f32 {
    let j = jaw_taper(l, y);
    let ry = l.head_ry;
    let v = ((y - l.head_cy) / ry).abs().powf(HEAD_N);
    let rz = l.head_rz * j;
    rz * (1.0 - v).max(0.0).powf(1.0 / HEAD_N) * se_round(HEAD_N, x / (l.head_rx * j).max(1e-3))
}

/// Ear sphere centre (x is the absolute value; the caller mirrors it).
fn ear_x(l: &Layout) -> f32 {
    l.head_rx * jaw_taper(l, l.head_cy - 0.5) + 0.45
}

fn head_inside(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    if head_skull(l, x, y, z, 0.0) {
        return true;
    }
    // Ears: small spheres just outside the skull at eye level.
    let ex = ear_x(l);
    for s in [-ex, ex] {
        let dx = x - s;
        let dy = y - (l.head_cy - 0.5);
        let dz = z + 0.2;
        if dx * dx + dy * dy + dz * dz <= 0.95 * 0.95 {
            return true;
        }
    }
    // Nose: a small bump on the face.
    let ny = l.head_cy - 1.5;
    let nz = head_z_surf(l, 0.0, ny) - 0.1;
    let dx = x;
    let dy = y - ny;
    let dz = z - nz;
    dx * dx + dy * dy + dz * dz <= 0.85 * 0.85
}

/// Hair region for [`HairStyle::Short`]: the top of the head above the
/// forehead hairline, the back down to the nape, and the sides down to just
/// above the ears.
fn short_hair(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    y >= l.head_cy + 1.1
        || (z <= -1.5 && y >= l.head_cy - 1.3)
        || (x.abs() >= 3.3 && y >= l.head_cy - 0.9)
}

/// Bun knot: a sphere behind the skull.
fn bun_knot(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    let dx = x;
    let dy = y - (l.head_cy + 0.7);
    let dz = z + (l.head_rz + 1.05);
    dx * dx + dy * dy + dz * dz <= 1.5 * 1.5
}

/// Long hair fall: a curtain from the nape to just past the shoulders at
/// the back, plus side strands in front of the ears. Its own volume — it is
/// not gated on the skull, which ends at the chin.
fn long_fall(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    if y < l.shoulder_y - 1.7 || y > l.head_cy + 0.5 {
        return false;
    }
    if z <= -0.8 && z >= -(l.head_rz + 1.3) {
        let taper = 1.0 - 0.25 * smooth01((l.head_cy - 0.5 - y) / 4.5);
        if x.abs() <= 4.6 * taper {
            return true;
        }
    }
    // Side strands falling in front of the ears.
    y >= l.shoulder_y - 1.2 && (3.5..=4.6).contains(&x.abs()) && (-2.5..=1.0).contains(&z)
}

/// Head: skull with jaw taper, ears, nose, stamped eyes and mouth, and the
/// hair style baked in as a slightly puffed shell.
fn build_head(p: &CharacterPalette, l: &Layout, hair: HairStyle) -> VoxelModel {
    let (min, max) = head_frame(l);
    let mut m = VoxelModel::framed(min, max, [0.0, l.neck_y * RES, 0.0]);
    add_palette(&mut m, p);
    paint_in(&mut m, min, max, SKIN, |x, y, z| head_inside(l, x, y, z));
    // Eyes: a dark band stamped onto the front of the face.
    paint_in(&mut m, min, max, EYE, |x, y, z| {
        head_inside(l, x, y, z)
            && y >= l.head_cy - 0.85
            && y <= l.head_cy + 0.05
            && x.abs() >= 1.15
            && x.abs() <= 2.35
            && z > 0.0
            && z >= head_z_surf(l, x, y) - 0.95
    });
    // Mouth: a thin line below the nose.
    paint_in(&mut m, min, max, EYE, |x, y, z| {
        head_inside(l, x, y, z)
            && y >= l.head_cy - 3.3
            && y <= l.head_cy - 2.8
            && x.abs() <= 1.15
            && z > 0.0
            && z >= head_z_surf(l, x, y) - 0.75
    });
    // Hair: painted onto the puffed skull shell, clipped to the style's
    // region; ears and nose stay bare skin. Long hair adds its own falling
    // volume below the skull.
    paint_in(&mut m, min, max, HAIR, |x, y, z| {
        let on_shell =
            head_skull(l, x, y, z, 0.32) || (hair == HairStyle::Bun && bun_knot(l, x, y, z));
        let capped = match hair {
            HairStyle::Short => on_shell && short_hair(l, x, y, z),
            HairStyle::CapCut => on_shell && y >= l.head_cy + 2.9,
            HairStyle::Bun => on_shell && (short_hair(l, x, y, z) || bun_knot(l, x, y, z)),
            HairStyle::Long => (on_shell && short_hair(l, x, y, z)) || long_fall(l, x, y, z),
        };
        capped && !ear_inside(l, x, y, z) && !nose_inside(l, x, y, z)
    });
    m
}

fn ear_inside(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    let ex = ear_x(l);
    for s in [-ex, ex] {
        let dx = x - s;
        let dy = y - (l.head_cy - 0.5);
        let dz = z + 0.2;
        if dx * dx + dy * dy + dz * dz <= 0.95 * 0.95 {
            return true;
        }
    }
    false
}

fn nose_inside(l: &Layout, x: f32, y: f32, z: f32) -> bool {
    let ny = l.head_cy - 1.5;
    let nz = head_z_surf(l, 0.0, ny) - 0.1;
    let dx = x;
    let dy = y - ny;
    let dz = z - nz;
    dx * dx + dy * dy + dz * dz <= 0.85 * 0.85
}

// ---------------------------------------------------------------------------
// Arms
// ---------------------------------------------------------------------------

/// Arm interior at `(x, y, z)` for the column centred on `cx`: a tapered
/// capsule from wrist to shoulder plus a rounded hand.
fn arm_inside(l: &Layout, cx: f32, x: f32, y: f32, z: f32) -> bool {
    let t = ((y - l.arm_wrist) / (l.arm_top - l.arm_wrist)).clamp(0.0, 1.0);
    let r = l.limb_r * (0.72 + 0.36 * t.powf(0.85));
    // Round the shoulder cap so the arm's top is a dome, not a flat cut.
    let cap_h = 1.2;
    let cap = if y > l.arm_top - cap_h {
        (1.0 - ((y - (l.arm_top - cap_h)) / cap_h).powi(2))
            .max(0.0)
            .sqrt()
    } else {
        1.0
    };
    let dx = x - cx;
    if dx * dx + z * z <= (r * cap).powi(2) && y >= l.arm_wrist - 1.5 && y <= l.arm_top {
        return true;
    }
    // Hand: a rounded fist slightly forward of the wrist.
    let hr = l.limb_r * 0.82;
    let hy = y - (l.arm_wrist - 0.7);
    let hz = z - 0.4;
    dx * dx + hy * hy + hz * hz <= hr * hr
}

/// Upper arm: shirt sleeve on top, skin below; hinged at the shoulder. The
/// lower end overlaps the elbow hinge so a bent elbow shows no gap.
/// `side` is +1 (right) or −1 (left).
fn build_arm_upper(p: &CharacterPalette, l: &Layout, side: f32) -> VoxelModel {
    let cx = side * l.arm_x;
    let (min, max) = arm_upper_frame(l, side);
    // Pivot == rig shoulder anchor (shoulder_width/2 + 0.5, neck_y − 2).
    let mut m = VoxelModel::framed(min, max, [cx * RES, l.shoulder_y * RES, 0.0]);
    add_palette(&mut m, p);
    paint_in(&mut m, min, max, SKIN, |x, y, z| arm_inside(l, cx, x, y, z));
    // Sleeve covers the top ~38% of the arm — entirely on this segment.
    let sleeve_y = l.arm_wrist + 0.62 * (l.arm_top - l.arm_wrist);
    paint_in(&mut m, min, max, SHIRT, |x, y, z| {
        arm_inside(l, cx, x, y, z) && y >= sleeve_y
    });
    m
}

/// Forearm: bare skin plus the hand fist; hinged at the elbow. The top end
/// overlaps the elbow hinge so a bent elbow shows no gap.
fn build_arm_fore(p: &CharacterPalette, l: &Layout, side: f32) -> VoxelModel {
    let cx = side * l.arm_x;
    let (min, max) = arm_fore_frame(l, side);
    // Pivot == rig elbow anchor.
    let mut m = VoxelModel::framed(min, max, [cx * RES, l.elbow_y * RES, 0.0]);
    add_palette(&mut m, p);
    paint_in(&mut m, min, max, SKIN, |x, y, z| arm_inside(l, cx, x, y, z));
    m
}

// ---------------------------------------------------------------------------
// Legs
// ---------------------------------------------------------------------------

/// Leg interior at `(x, y, z)` for the column centred on `cx`: a tapered
/// capsule from ankle to hip.
fn leg_inside(l: &Layout, cx: f32, x: f32, y: f32, z: f32) -> bool {
    let t = ((y - 1.0) / (l.hip_y - 1.0)).clamp(0.0, 1.0);
    let r = l.limb_r * (0.74 + 0.30 * t.powf(0.9));
    let dx = x - cx;
    dx * dx + z * z <= r * r && y >= 0.0 && y <= l.hip_y + 0.8
}

/// Boot: a rounded foot reaching forward, its sole flat on the ground.
fn boot_inside(l: &Layout, cx: f32, x: f32, y: f32, z: f32) -> bool {
    let rx = l.limb_r + 0.35;
    let ry = 2.15;
    let rz = l.limb_r + 2.0;
    let dx = (x - cx) / rx;
    let dy = (y - 2.2) / ry;
    let dz = (z - 1.1) / rz;
    dx * dx + dy * dy + dz * dz <= 1.0
}

/// Thigh: trouser leg from the hip down to just past the knee hinge; the
/// overlap keeps the knee seam-free when it bends.
fn build_thigh(p: &CharacterPalette, l: &Layout, side: f32) -> VoxelModel {
    let cx = side * l.leg_x;
    let (min, max) = thigh_frame(l, side);
    // Pivot == rig hip anchor.
    let mut m = VoxelModel::framed(min, max, [cx * RES, l.hip_y * RES, 0.0]);
    add_palette(&mut m, p);
    paint_in(&mut m, min, max, TROUSERS, |x, y, z| {
        leg_inside(l, cx, x, y, z)
    });
    m
}

/// Shin: trouser below the knee hinge, boot at the bottom; hinged at the
/// knee. The boot ellipsoid is centred on [`crate::CharacterRig::ANKLE_Y`],
/// so the pose's foot roll pivots inside the boot.
fn build_shin(p: &CharacterPalette, l: &Layout, side: f32) -> VoxelModel {
    let cx = side * l.leg_x;
    let (min, max) = shin_frame(l, side);
    // Pivot == rig knee anchor.
    let mut m = VoxelModel::framed(min, max, [cx * RES, l.knee_y * RES, 0.0]);
    add_palette(&mut m, p);
    paint_in(&mut m, min, max, TROUSERS, |x, y, z| {
        leg_inside(l, cx, x, y, z)
    });
    // Boot: rounded foot plus a short shaft over the ankle.
    paint_in(&mut m, min, max, BOOTS, |x, y, z| {
        (leg_inside(l, cx, x, y, z) && y <= 4.2) || boot_inside(l, cx, x, y, z)
    });
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::{BodyParams, CharacterDef, Sex};
    use crate::rig::CharacterRig;

    fn def() -> CharacterDef {
        crate::characters::CharacterCatalog::def(1)
            .expect("default")
            .clone()
    }

    /// A non-plaid default definition (deterministic material sampling).
    fn plain_def() -> CharacterDef {
        let mut d = def();
        d.palette.plaid = false;
        d
    }

    #[test]
    fn average_body_matches_the_contract() {
        let body = BodyParams::average();
        let l = layout(&body);
        // 67 inches tall: hip 30, neck 56; the skull top lands on 67.
        assert!((l.hip_y - 30.0).abs() < 1e-3);
        assert!((l.neck_y - 56.0).abs() < 1e-3);
        assert!((l.head_cy + l.head_ry - 67.0).abs() < 0.3);
        // Torso cross-section ≈ 12 wide × 8.25 deep at the shoulders.
        assert!((l.shoulder_half * 2.0 - 12.0).abs() < 1e-3);
        assert!((l.depth_half * 2.0 - 8.25).abs() < 1e-3);
        // Limb radius ≈ thickness / 2 (5.25 → 2.625).
        assert!((l.limb_r - 2.625).abs() < 1e-3);
        // Two-segment limbs: the elbow and knee are the column mid-points
        // (arm 54 → 28, leg 30 → 0), matching `CharacterRig`.
        assert!((l.elbow_y - 41.0).abs() < 1e-3);
        assert!((l.knee_y - 15.0).abs() < 1e-3);
    }

    #[test]
    fn neck_connects_torso_to_head() {
        let def = plain_def();
        let l = layout(&def.body);
        let parts = build_parts(&def);
        // The neck is a skin column rising above the shirt dome: cells just
        // above the neck line near the torso axis must be skin.
        let y0 = (l.neck_y * RES) as i32;
        let y1 = ((l.neck_y + 0.6) * RES) as i32;
        for y in y0..y1 {
            for x in -3..4 {
                for z in -3..4 {
                    let (xi, zi) = (x as f32 / RES, z as f32 / RES);
                    if xi * xi + zi * zi <= 1.8 {
                        assert_eq!(parts.torso.at(x, y, z), SKIN, "neck cell ({x}, {y}, {z})");
                    }
                }
            }
        }
        // Shoulders stay shirt at the hinge line.
        let sx = ((l.shoulder_half - 1.0) * RES) as i32;
        let sy = ((l.shoulder_y - 0.5) * RES) as i32;
        assert_eq!(parts.torso.at(sx, sy, 0), SHIRT);
        // The head starts above the shirt dome and overlaps the neck, so
        // there is no gap between torso and head.
        let (lo, _) = parts.head.frame_bounds().expect("filled");
        assert!(lo[1] as f32 / RES < l.neck_y + 1.2);
    }

    #[test]
    fn parts_are_filled_and_hinged_at_the_rig() {
        let def = def();
        let parts = build_parts(&def);
        let l = layout(&def.body);
        for model in parts.parts() {
            assert!(model.filled_count() > 0, "empty part");
        }
        // `pivot` is stored grid-local (hinge − frame min, in cells), so
        // applying a part matrix maps hinge-relative mesh coords straight
        // onto the body.
        let (tmin, _) = torso_frame(&l);
        assert_eq!(
            parts.torso.pivot,
            [
                0.0 - tmin[0] as f32,
                l.hip_y * RES - tmin[1] as f32,
                0.0 - tmin[2] as f32
            ]
        );
        let (hmin, _) = head_frame(&l);
        assert_eq!(
            parts.head.pivot,
            [
                0.0 - hmin[0] as f32,
                l.neck_y * RES - hmin[1] as f32,
                0.0 - hmin[2] as f32
            ]
        );
        for (side, arm_u, arm_f, thigh, shin) in [
            (
                1.0,
                &parts.arm_r_upper,
                &parts.arm_r_fore,
                &parts.leg_r_thigh,
                &parts.leg_r_shin,
            ),
            (
                -1.0,
                &parts.arm_l_upper,
                &parts.arm_l_fore,
                &parts.leg_l_thigh,
                &parts.leg_l_shin,
            ),
        ] {
            let (amin, _) = arm_upper_frame(&l, side);
            assert_eq!(
                arm_u.pivot,
                [
                    side * l.arm_x * RES - amin[0] as f32,
                    l.shoulder_y * RES - amin[1] as f32,
                    0.0 - amin[2] as f32
                ]
            );
            let (fmin, _) = arm_fore_frame(&l, side);
            assert_eq!(
                arm_f.pivot,
                [
                    side * l.arm_x * RES - fmin[0] as f32,
                    l.elbow_y * RES - fmin[1] as f32,
                    0.0 - fmin[2] as f32
                ]
            );
            let (tmin, _) = thigh_frame(&l, side);
            assert_eq!(
                thigh.pivot,
                [
                    side * l.leg_x * RES - tmin[0] as f32,
                    l.hip_y * RES - tmin[1] as f32,
                    0.0 - tmin[2] as f32
                ]
            );
            let (smin, _) = shin_frame(&l, side);
            assert_eq!(
                shin.pivot,
                [
                    side * l.leg_x * RES - smin[0] as f32,
                    l.knee_y * RES - smin[1] as f32,
                    0.0 - smin[2] as f32
                ]
            );
        }
    }

    #[test]
    fn rig_anchors_sit_on_their_parts() {
        let def = def();
        let parts = build_parts(&def);
        let rig = CharacterRig::from_def(&def);
        let l = layout(&def.body);
        // Limbs are sculpted on their rig anchors, so the mesh pivot (built
        // from the layout) lands exactly on the joint — part matrices never
        // shift a limb away from where it was built.
        assert!((l.arm_x - rig.shoulder_r.x).abs() < 1e-3);
        assert!((l.shoulder_y - rig.shoulder_r.y).abs() < 1e-3);
        assert!((l.elbow_y - rig.elbow_r.y).abs() < 1e-3);
        assert!((l.leg_x - rig.hip_r.x).abs() < 1e-3);
        assert!((l.hip_y - rig.hip_r.y).abs() < 1e-3);
        assert!((l.knee_y - rig.knee_r.y).abs() < 1e-3);
        // Each anchor is inside (or on the edge of) its part's frame bounds.
        // Frame bounds are cells; anchors are inches.
        let inside = |m: &VoxelModel, p: [f32; 3]| {
            let (lo, hi) = m.frame_bounds().expect("filled");
            (0..3).all(|i| p[i] >= lo[i] as f32 / RES - 1.0 && p[i] <= hi[i] as f32 / RES + 1.0)
        };
        assert!(inside(
            &parts.arm_r_upper,
            [rig.shoulder_r.x, rig.shoulder_r.y, 0.0]
        ));
        assert!(inside(
            &parts.arm_r_fore,
            [rig.elbow_r.x, rig.elbow_r.y, 0.0]
        ));
        assert!(inside(
            &parts.arm_l_upper,
            [rig.shoulder_l.x, rig.shoulder_l.y, 0.0]
        ));
        assert!(inside(
            &parts.arm_l_fore,
            [rig.elbow_l.x, rig.elbow_l.y, 0.0]
        ));
        assert!(inside(&parts.leg_r_thigh, [rig.hip_r.x, rig.hip_r.y, 0.0]));
        assert!(inside(&parts.leg_r_shin, [rig.knee_r.x, rig.knee_r.y, 0.0]));
        assert!(inside(&parts.leg_l_thigh, [rig.hip_l.x, rig.hip_l.y, 0.0]));
        assert!(inside(&parts.leg_l_shin, [rig.knee_l.x, rig.knee_l.y, 0.0]));
        // The foot-roll pivot sits inside the boot on the shin.
        assert!(inside(
            &parts.leg_r_shin,
            [rig.ankle_r.x, rig.ankle_r.y, 0.0]
        ));
        assert!(inside(
            &parts.leg_l_shin,
            [rig.ankle_l.x, rig.ankle_l.y, 0.0]
        ));
        assert!(inside(&parts.torso, [rig.hip.x, rig.hip.y, 0.0]));
        assert!(inside(&parts.head, [rig.neck.x, rig.neck.y, 0.0]));
    }

    #[test]
    fn hair_styles_change_the_head() {
        // Hair is painted onto the skull shell, so styles differ in which
        // cells carry the HAIR material, not in total cell count.
        let base = plain_def();
        let hair_cells = |hair| {
            let mut d = base.clone();
            d.hair = hair;
            let head = build_parts(&d).head;
            let (lo, hi) = head.frame_bounds().expect("filled");
            (lo[0]..hi[0])
                .flat_map(|x| (lo[1]..hi[1]).map(move |y| (x, y)))
                .flat_map(|(x, y)| (lo[2]..hi[2]).map(move |z| (x, y, z)))
                .filter(|&(x, y, z)| head.at(x, y, z) == HAIR)
                .count()
        };
        let short = hair_cells(HairStyle::Short);
        assert!(
            hair_cells(HairStyle::CapCut) < short,
            "cap-cut is less hair"
        );
        assert!(hair_cells(HairStyle::Bun) > short, "bun adds a knot");
        assert!(
            hair_cells(HairStyle::Long) > short,
            "long falls past the cap"
        );
    }

    #[test]
    fn plaid_darkens_the_shirt() {
        let mut plain = def();
        plain.palette.plaid = false;
        let mut plaid = def();
        plaid.palette.plaid = true;
        let a = build_parts(&plain).torso;
        let b = build_parts(&plaid).torso;
        // Same shape, different cells: plaid repaints some shirt cells.
        assert_eq!(a.filled_count(), b.filled_count());
        let (lo, hi) = a.frame_bounds().expect("filled");
        let diff = (lo[0]..hi[0])
            .flat_map(|x| (lo[1]..hi[1]).map(move |y| (x, y)))
            .flat_map(|(x, y)| (lo[2]..hi[2]).map(move |z| (x, y, z)))
            .filter(|&(x, y, z)| a.at(x, y, z) != b.at(x, y, z))
            .count();
        assert!(diff > 0, "plaid should repaint shirt cells");
    }

    #[test]
    fn sex_is_unused_by_the_builder() {
        // Proportions come from BodyParams only; Sex is catalog grouping.
        let mut d = def();
        d.sex = Sex::Female;
        let a = build_parts(&d);
        assert_eq!(
            a.torso.filled_count(),
            build_parts(&def()).torso.filled_count()
        );
    }

    #[test]
    fn meshes_are_sub_voxel_resolved() {
        // Bodies are sculpted at RES cells per inch, so a part spans far
        // more cells than the old one-cell-per-inch blocks (67-inch farmer:
        // the torso alone is ~56 cells tall).
        let def = def();
        let l = layout(&def.body);
        let (lo, hi) = build_parts(&def).torso.frame_bounds().expect("filled");
        let height_cells = hi[1] - lo[1];
        assert!(
            height_cells as f32 > (l.neck_y - l.hip_y) * RES * 0.8,
            "torso should be sub-voxel resolved"
        );
    }
}
