//! Parametric voxel body builder (see `docs/gameplay/CHARACTERS.md`).
//!
//! One [`CharacterDef`] in, six [`VoxelModel`]s out: head, torso, arm_l,
//! arm_r, leg_l, leg_r. Every part is authored in character space (x right,
//! y up, z forward, origin at the feet) with its pivot at the part's
//! rotation hinge, so mesh vertices are hinge-relative and
//! [`crate::CharacterPose::part_matrices`] maps them straight onto the body.
//!
//! Proportions come from [`BodyParams`]; the average 67-voxel farmer is
//! laid out as: torso 12 wide × 7 deep × 27 tall (y 30..56), head 9 × 10 × 9
//! (y 57..66), arms 4 × 4 columns hanging from the shoulders (y 29..54),
//! legs 4 × 4 columns from the hips to the ground (y 0..29).

use voxel_vehicle::{Mat, Material, VoxelModel};

use crate::character::{BodyParams, CharacterDef, CharacterPalette, HairStyle};
use crate::pose::PART_COUNT;

/// Material indices shared by every part (each part registers the same
/// palette, so indices line up across the six models).
const SKIN: Mat = 1;
const HAIR: Mat = 2;
const SHIRT: Mat = 3;
const SHIRT_DARK: Mat = 4;
const TROUSERS: Mat = 5;
const BOOTS: Mat = 6;
const BELT: Mat = 7;
const EYE: Mat = 8;

/// Dark brown eyes read on every skin tone.
const EYE_COLOR: [u8; 3] = [42, 30, 24];

/// The six parts of one body, each with its pivot at the rotation hinge.
#[derive(Debug, Clone)]
pub struct CharacterParts {
    pub head: VoxelModel,
    pub torso: VoxelModel,
    pub arm_l: VoxelModel,
    pub arm_r: VoxelModel,
    pub leg_l: VoxelModel,
    pub leg_r: VoxelModel,
}

impl CharacterParts {
    /// Parts in [`crate::PartKind`] order: head, torso, arm_l, arm_r,
    /// leg_l, leg_r.
    pub fn parts(&self) -> [&VoxelModel; PART_COUNT] {
        [
            &self.head,
            &self.torso,
            &self.arm_l,
            &self.arm_r,
            &self.leg_l,
            &self.leg_r,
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

/// Integer layout derived from [`BodyParams`]; all values are character-space
/// cell coordinates (inclusive unless noted).
struct Layout {
    hip_y: i32,
    neck_y: i32,
    shoulder_y: i32,
    /// Torso cross-section, inclusive.
    tx0: i32,
    tx1: i32,
    tz0: i32,
    tz1: i32,
    /// Head block, inclusive.
    hx0: i32,
    hx1: i32,
    hy0: i32,
    hy1: i32,
    hz0: i32,
    hz1: i32,
    /// Eye row.
    eye_y: i32,
    /// Limb thickness (cells).
    t: i32,
    /// Arm column x range (inclusive) and y range, right side.
    ax0: i32,
    ax1: i32,
    ay0: i32,
    ay1: i32,
    /// Limb z range (inclusive), shared by arms and legs.
    lz0: i32,
    lz1: i32,
    /// Leg column x range (inclusive), right side.
    lx0: i32,
    lx1: i32,
    /// Hinges (character space): shoulder and hip, right side.
    shoulder_x: f32,
    leg_x: f32,
}

fn layout(body: &BodyParams) -> Layout {
    let hip_y = body.leg_length.round() as i32;
    let torso_h = (body.height - body.head_size - body.leg_length)
        .max(8.0)
        .round() as i32;
    let neck_y = hip_y + torso_h;
    let shoulder_y = neck_y - 2;
    let sw = body.shoulder_width.round() as i32;
    let d = body.torso_depth().round() as i32;
    let hs = body.head_size.round() as i32;
    let t = body.limb_thickness().round() as i32;
    let tx0 = -(sw / 2);
    let tx1 = tx0 + sw - 1;
    let tz0 = -(d / 2);
    let tz1 = tz0 + d - 1;
    let hw = hs - 1;
    let hx0 = -(hw / 2);
    let hx1 = hx0 + hw - 1;
    let hz0 = -(hw / 2);
    let hz1 = hz0 + hw - 1;
    let arm_len = body.arm_length.round() as i32;
    // Leg column: centred on the hip joint (rig-consistent), rounded to cells.
    let leg_x = body.hip_width / 2.0 - body.limb_thickness() / 2.0;
    let lx0 = (leg_x - t as f32 / 2.0).round() as i32;
    Layout {
        hip_y,
        neck_y,
        shoulder_y,
        tx0,
        tx1,
        tz0,
        tz1,
        hx0,
        hx1,
        hy0: neck_y,
        hy1: neck_y + hs - 1,
        hz0,
        hz1,
        eye_y: neck_y + ((hs as f32) * 0.4).round() as i32,
        t,
        ax0: tx1 + 1,
        ax1: tx1 + t,
        ay0: shoulder_y - arm_len,
        ay1: shoulder_y - 1,
        lz0: -(t / 2),
        lz1: -(t / 2) + t - 1,
        lx0,
        lx1: lx0 + t - 1,
        shoulder_x: body.shoulder_width / 2.0 + 0.5,
        leg_x,
    }
}

/// Builds the six parts of one character.
pub fn build_parts(def: &CharacterDef) -> CharacterParts {
    let p = &def.palette;
    let l = layout(&def.body);
    let torso = build_torso(p, &l);
    let head = build_head(p, &l, def.hair);
    let arm_r = build_arm(p, &l, 1);
    let arm_l = build_arm(p, &l, -1);
    let leg_r = build_leg(p, &l, 1);
    let leg_l = build_leg(p, &l, -1);
    CharacterParts {
        head,
        torso,
        arm_l,
        arm_r,
        leg_l,
        leg_r,
    }
}

/// Torso: shirt (optionally plaid), belt, denim bib and overall straps.
fn build_torso(p: &CharacterPalette, l: &Layout) -> VoxelModel {
    let mut m = VoxelModel::framed(
        [l.tx0, l.hip_y, l.tz0],
        [l.tx1 + 1, l.neck_y, l.tz1 + 1],
        [0.0, l.hip_y as f32, 0.0],
    );
    add_palette(&mut m, p);
    m.fill(
        [l.tx0, l.hip_y, l.tz0],
        [l.tx1 - l.tx0 + 1, l.neck_y - l.hip_y, l.tz1 - l.tz0 + 1],
        SHIRT,
    );
    if p.plaid {
        // Darker weave on every 4th column and row.
        for y in l.hip_y..l.neck_y {
            for x in l.tx0..=l.tx1 {
                if x.rem_euclid(4) == 0 || y.rem_euclid(4) == 0 {
                    for z in l.tz0..=l.tz1 {
                        m.set(x, y, z, SHIRT_DARK);
                    }
                }
            }
        }
    }
    // Belt at the hips.
    m.block([l.tx0, l.hip_y, l.tz0], [l.tx1, l.hip_y + 1, l.tz1], BELT);
    // Denim bib on the chest and straps over the shoulders (front + back).
    let bib_w = ((l.tx1 - l.tx0 + 1) as f32 * 0.5).round() as i32;
    let bx0 = -(bib_w / 2);
    let bx1 = bx0 + bib_w - 1;
    let by0 = l.hip_y + 6;
    let by1 = l.neck_y - 7;
    m.block([bx0, by0, l.tz1], [bx1, by1, l.tz1], TROUSERS);
    for x in [bx0, bx0 + 1, bx1 - 1, bx1] {
        m.block([x, by1, l.tz1], [x, l.neck_y - 1, l.tz1], TROUSERS);
        m.block([x, by1, l.tz0], [x, l.neck_y - 1, l.tz0], TROUSERS);
    }
    m
}

/// Short hair: cap over the crown, back and sides down to eye level. Shared
/// by [`HairStyle::Short`] and (as its base) [`HairStyle::Bun`].
fn short_cap(m: &mut VoxelModel, l: &Layout) {
    m.block([l.hx0, l.hy1 - 1, l.hz0], [l.hx1, l.hy1, l.hz1], HAIR);
    m.block([l.hx0, l.eye_y, l.hz0], [l.hx1, l.hy1, l.hz0], HAIR);
    m.block([l.hx0, l.eye_y, l.hz0], [l.hx0, l.hy1, l.hz1], HAIR);
    m.block([l.hx1, l.eye_y, l.hz0], [l.hx1, l.hy1, l.hz1], HAIR);
}

/// Head: skin block, eyes, and the hair style baked in.
fn build_head(p: &CharacterPalette, l: &Layout, hair: HairStyle) -> VoxelModel {
    let mut m = VoxelModel::framed(
        [l.hx0, l.neck_y - 2, l.hz0 - 1],
        [l.hx1 + 1, l.neck_y + (l.hy1 - l.hy0) + 2, l.hz1 + 1],
        [0.0, l.neck_y as f32, 0.0],
    );
    add_palette(&mut m, p);
    m.block([l.hx0, l.hy0, l.hz0], [l.hx1, l.hy1, l.hz1], SKIN);
    // Eyes on the face (front).
    for x in [-2, 2] {
        m.set(x, l.eye_y, l.hz1, EYE);
    }
    match hair {
        HairStyle::Short => short_cap(&mut m, l),
        HairStyle::CapCut => {
            m.block([l.hx0, l.hy1, l.hz0], [l.hx1, l.hy1, l.hz1], HAIR);
        }
        HairStyle::Bun => {
            // Short cap plus a knot at the back of the head.
            short_cap(&mut m, l);
            m.block(
                [-1, l.eye_y - 1, l.hz0 - 1],
                [1, l.eye_y + 2, l.hz0 - 1],
                HAIR,
            );
        }
        HairStyle::Long => {
            // Cap plus back and sides falling to the shoulders.
            let shoulder_y = l.neck_y - 2;
            m.block([l.hx0, l.hy1, l.hz0], [l.hx1, l.hy1, l.hz1], HAIR);
            m.block([l.hx0, shoulder_y, l.hz0], [l.hx1, l.hy1, l.hz0], HAIR);
            m.block([l.hx0, shoulder_y, l.hz0], [l.hx0, l.hy1, l.hz1], HAIR);
            m.block([l.hx1, shoulder_y, l.hz0], [l.hx1, l.hy1, l.hz1], HAIR);
        }
    }
    m
}

/// One arm: shirt sleeve on top, skin below; hinged at the shoulder.
/// `side` is +1 (right) or −1 (left).
fn build_arm(p: &CharacterPalette, l: &Layout, side: i32) -> VoxelModel {
    let (x0, x1) = if side > 0 {
        (l.ax0, l.ax1)
    } else {
        (-l.ax1 - 1, -l.ax0 - 1)
    };
    let hinge_x = side as f32 * l.shoulder_x;
    let mut m = VoxelModel::framed(
        [x0, l.ay0, l.lz0],
        [x1 + 1, l.ay1 + 1, l.lz1 + 1],
        [hinge_x, l.shoulder_y as f32, 0.0],
    );
    add_palette(&mut m, p);
    // Sleeve covers the top ~35% of the arm; the rest is bare skin (hand).
    let sleeve = ((l.shoulder_y - l.ay0) as f32 * 0.35).round() as i32;
    m.fill([x0, l.ay1 + 1 - sleeve, l.lz0], [l.t, sleeve, l.t], SHIRT);
    m.fill(
        [x0, l.ay0, l.lz0],
        [l.t, l.ay1 + 1 - sleeve - l.ay0, l.t],
        SKIN,
    );
    m
}

/// One leg: boot at the bottom, trouser above; hinged at the hip.
fn build_leg(p: &CharacterPalette, l: &Layout, side: i32) -> VoxelModel {
    let (x0, x1) = if side > 0 {
        (l.lx0, l.lx1)
    } else {
        (-l.lx1 - 1, -l.lx0 - 1)
    };
    let hinge_x = side as f32 * l.leg_x;
    let mut m = VoxelModel::framed(
        [x0, 0, l.lz0],
        [x1 + 1, l.hip_y, l.lz1 + 1],
        [hinge_x, l.hip_y as f32, 0.0],
    );
    add_palette(&mut m, p);
    let boot_h = 6.min(l.hip_y / 4);
    m.fill([x0, 0, l.lz0], [l.t, boot_h, l.t], BOOTS);
    m.fill([x0, boot_h, l.lz0], [l.t, l.hip_y - boot_h, l.t], TROUSERS);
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

    #[test]
    fn average_body_matches_the_contract() {
        let body = BodyParams::average();
        let l = layout(&body);
        // 67 voxels tall: hip 30, neck 57, head top 66 (+1 cell = 67).
        assert_eq!(l.hip_y, 30);
        assert_eq!(l.neck_y, 57);
        assert_eq!(l.hy1 + 1, 67);
        // Torso cross-section ≈ 12 × 7 (CHARACTERS.md says ≈ 12×8).
        assert_eq!(l.tx1 - l.tx0 + 1, 12);
        assert_eq!(l.tz1 - l.tz0 + 1, 7);
        // Limbs are 4×4 columns.
        assert_eq!(l.t, 4);
        assert_eq!(l.ax1 - l.ax0 + 1, 4);
        assert_eq!(l.lx1 - l.lx0 + 1, 4);
    }

    #[test]
    fn parts_are_filled_and_hinged_at_the_rig() {
        let def = def();
        let parts = build_parts(&def);
        let l = layout(&def.body);
        for model in parts.parts() {
            assert!(model.filled_count() > 0, "empty part");
        }
        // `pivot` is stored grid-local (hinge − frame min), so applying a
        // part matrix maps hinge-relative mesh coords straight onto the body.
        assert_eq!(parts.torso.pivot, [(-l.tx0) as f32, 0.0, (-l.tz0) as f32]);
        assert_eq!(parts.head.pivot, [(-l.hx0) as f32, 2.0, (1 - l.hz0) as f32]);
        assert_eq!(
            parts.arm_r.pivot,
            [
                l.shoulder_x - l.ax0 as f32,
                (l.shoulder_y - l.ay0) as f32,
                (-l.lz0) as f32
            ]
        );
        assert_eq!(
            parts.arm_l.pivot,
            [
                (l.ax1 + 1) as f32 - l.shoulder_x,
                (l.shoulder_y - l.ay0) as f32,
                (-l.lz0) as f32
            ]
        );
        assert_eq!(
            parts.leg_r.pivot,
            [l.leg_x - l.lx0 as f32, l.hip_y as f32, (-l.lz0) as f32]
        );
        assert_eq!(
            parts.leg_l.pivot,
            [
                (l.lx1 + 1) as f32 - l.leg_x,
                l.hip_y as f32,
                (-l.lz0) as f32
            ]
        );
    }

    #[test]
    fn rig_anchors_sit_on_their_parts() {
        let def = def();
        let parts = build_parts(&def);
        let rig = CharacterRig::from_def(&def);
        // Each anchor is inside (or on the edge of) its part's frame bounds.
        let inside = |m: &VoxelModel, p: [f32; 3]| {
            let (lo, hi) = m.frame_bounds().expect("filled");
            (0..3).all(|i| p[i] >= lo[i] as f32 - 1.0 && p[i] <= hi[i] as f32 + 1.0)
        };
        assert!(inside(
            &parts.arm_r,
            [rig.shoulder_r.x, rig.shoulder_r.y, 0.0]
        ));
        assert!(inside(
            &parts.arm_l,
            [rig.shoulder_l.x, rig.shoulder_l.y, 0.0]
        ));
        assert!(inside(&parts.leg_r, [rig.hip_r.x, rig.hip_r.y, 0.0]));
        assert!(inside(&parts.leg_l, [rig.hip_l.x, rig.hip_l.y, 0.0]));
        assert!(inside(&parts.torso, [rig.hip.x, rig.hip.y, 0.0]));
        assert!(inside(&parts.head, [rig.neck.x, rig.neck.y, 0.0]));
    }

    #[test]
    fn hair_styles_change_the_head() {
        // Hair is painted flush onto the scalp, so styles differ in which
        // cells carry the HAIR material, not in total cell count.
        let base = def();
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
}
