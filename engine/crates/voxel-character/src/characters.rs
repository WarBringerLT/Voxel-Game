//! The eight starter farmers (see `docs/gameplay/CHARACTERS.md`).
//!
//! Golden-hour saturation: warm skin tones, earth/denim/plaid clothing, no
//! desaturated mud (ART_DIRECTION.md). Id 1 (Cody) is the default.

use crate::character::{BodyParams, CharacterDef, CharacterPalette, HairStyle, Sex};

/// All eight starters, in id order. `static` (not `const`) so
/// [`CharacterCatalog::def`] can hand out `'static` references.
static ALL: [CharacterDef; 8] = [
    farmer(
        1,
        "Cody",
        Sex::Male,
        BodyParams {
            height: 67.0,
            shoulder_width: 12.0,
            hip_width: 10.0,
            build: 0.5,
            leg_length: 30.0,
            arm_length: 26.0,
            head_size: 11.0,
        },
        CharacterPalette {
            skin: [232, 180, 134],
            hair: [74, 48, 30],
            shirt: [110, 122, 62],
            trousers: [92, 70, 48],
            boots: [58, 42, 30],
            belt: [50, 36, 24],
            plaid: true,
        },
        HairStyle::Short,
    ),
    farmer(
        2,
        "Earl",
        Sex::Male,
        BodyParams {
            height: 69.0,
            shoulder_width: 14.0,
            hip_width: 11.0,
            build: 0.75,
            leg_length: 31.0,
            arm_length: 27.0,
            head_size: 11.0,
        },
        CharacterPalette {
            skin: [126, 84, 54],
            hair: [158, 150, 138],
            shirt: [198, 148, 58],
            trousers: [58, 74, 96],
            boots: [48, 36, 28],
            belt: [44, 32, 22],
            plaid: true,
        },
        HairStyle::Short,
    ),
    farmer(
        3,
        "Hank",
        Sex::Male,
        BodyParams {
            height: 70.0,
            shoulder_width: 12.0,
            hip_width: 9.0,
            build: 0.3,
            leg_length: 31.0,
            arm_length: 27.0,
            head_size: 11.0,
        },
        CharacterPalette {
            skin: [240, 202, 170],
            hair: [168, 86, 42],
            shirt: [122, 140, 96],
            trousers: [104, 82, 56],
            boots: [62, 46, 32],
            belt: [52, 38, 26],
            plaid: false,
        },
        HairStyle::CapCut,
    ),
    farmer(
        4,
        "Otis",
        Sex::Male,
        BodyParams {
            height: 66.0,
            shoulder_width: 12.0,
            hip_width: 10.0,
            build: 0.55,
            leg_length: 29.0,
            arm_length: 26.0,
            head_size: 11.0,
        },
        CharacterPalette {
            skin: [198, 150, 102],
            hair: [38, 30, 26],
            shirt: [172, 74, 52],
            trousers: [84, 88, 60],
            boots: [56, 42, 30],
            belt: [48, 34, 24],
            plaid: true,
        },
        HairStyle::Short,
    ),
    farmer(
        5,
        "Daisy",
        Sex::Female,
        BodyParams {
            height: 65.0,
            shoulder_width: 10.0,
            hip_width: 11.0,
            build: 0.45,
            leg_length: 29.0,
            arm_length: 25.0,
            head_size: 10.0,
        },
        CharacterPalette {
            skin: [242, 198, 162],
            hair: [214, 168, 84],
            shirt: [226, 186, 96],
            trousers: [70, 92, 124],
            boots: [64, 48, 34],
            belt: [54, 40, 26],
            plaid: false,
        },
        HairStyle::Bun,
    ),
    farmer(
        6,
        "June",
        Sex::Female,
        BodyParams {
            height: 64.0,
            shoulder_width: 10.0,
            hip_width: 11.0,
            build: 0.5,
            leg_length: 28.0,
            arm_length: 25.0,
            head_size: 10.0,
        },
        CharacterPalette {
            skin: [112, 74, 48],
            hair: [30, 24, 22],
            shirt: [198, 74, 58],
            trousers: [56, 70, 92],
            boots: [50, 38, 28],
            belt: [46, 34, 24],
            plaid: false,
        },
        HairStyle::Long,
    ),
    farmer(
        7,
        "Marla",
        Sex::Female,
        BodyParams {
            height: 67.0,
            shoulder_width: 11.0,
            hip_width: 12.0,
            build: 0.55,
            leg_length: 30.0,
            arm_length: 26.0,
            head_size: 10.0,
        },
        CharacterPalette {
            skin: [216, 160, 112],
            hair: [148, 76, 42],
            shirt: [196, 110, 56],
            trousers: [96, 74, 50],
            boots: [60, 44, 30],
            belt: [52, 38, 26],
            plaid: true,
        },
        HairStyle::Bun,
    ),
    farmer(
        8,
        "Sadie",
        Sex::Female,
        BodyParams {
            height: 66.0,
            shoulder_width: 10.0,
            hip_width: 11.0,
            build: 0.4,
            leg_length: 29.0,
            arm_length: 25.0,
            head_size: 10.0,
        },
        CharacterPalette {
            skin: [186, 132, 86],
            hair: [96, 62, 38],
            shirt: [126, 148, 168],
            trousers: [92, 90, 62],
            boots: [58, 44, 32],
            belt: [50, 36, 24],
            plaid: false,
        },
        HairStyle::Long,
    ),
];

/// One catalog entry; accessories ship empty until the accessory system.
const fn farmer(
    id: u8,
    name: &'static str,
    sex: Sex,
    body: BodyParams,
    palette: CharacterPalette,
    hair: HairStyle,
) -> CharacterDef {
    CharacterDef {
        id,
        name,
        sex,
        body,
        palette,
        hair,
        accessories: Vec::new(),
    }
}

/// The selectable-character catalog.
pub struct CharacterCatalog;

impl CharacterCatalog {
    /// All eight starters, in id order (id 1 is the default).
    pub fn all() -> &'static [CharacterDef; 8] {
        &ALL
    }

    /// The character with this id, or `None`. Id 1 is the default.
    pub fn def(id: u8) -> Option<&'static CharacterDef> {
        ALL.iter().find(|d| d.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::humanoid::build_parts;
    use voxel_vehicle::build_mesh;

    #[test]
    fn ids_are_unique_and_the_default_is_male() {
        let all = CharacterCatalog::all();
        let mut ids: Vec<u8> = all.iter().map(|d| d.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 8, "duplicate ids");
        assert_eq!(ids, (1..=8).collect::<Vec<u8>>());
        assert_eq!(CharacterCatalog::def(1).expect("default").name, "Cody");
        assert_eq!(CharacterCatalog::def(1).expect("default").sex, Sex::Male);
        assert!(CharacterCatalog::def(9).is_none());
    }

    #[test]
    fn heights_and_proportions_stay_in_range() {
        for d in CharacterCatalog::all() {
            assert!(
                (64.0..=70.0).contains(&d.body.height),
                "{} height {}",
                d.name,
                d.body.height
            );
            assert!(
                (0.0..=1.0).contains(&d.body.build),
                "{} build {}",
                d.name,
                d.body.build
            );
            match d.sex {
                Sex::Male => assert!(
                    d.body.shoulder_width > d.body.hip_width,
                    "{} shoulders",
                    d.name
                ),
                Sex::Female => assert!(
                    d.body.shoulder_width < d.body.hip_width,
                    "{} shoulders",
                    d.name
                ),
            }
        }
    }

    #[test]
    fn every_farmer_meshes_and_sits_on_the_ground() {
        for d in CharacterCatalog::all() {
            let parts = build_parts(d);
            for (i, model) in parts.parts().into_iter().enumerate() {
                assert!(model.filled_count() > 0, "{} part {i} empty", d.name);
                let mesh = build_mesh(model);
                assert!(mesh.opaque_indices > 0, "{} part {i} no faces", d.name);
            }
            // Feet on the ground: the shin mesh's lowest vertex is at y ≈ 0
            // (shin meshes are hinge-relative at the knee and authored at
            // RES cells per inch, so shift by the knee height — half the leg
            // length — in cells).
            let mesh = build_mesh(&parts.leg_r_shin);
            let lowest = mesh
                .vertices
                .iter()
                .map(|v| v.pos[1])
                .fold(f32::MAX, f32::min);
            assert!(
                (lowest + (d.body.leg_length / 2.0) * crate::character::RES).abs() < 1.0,
                "{} lowest {}",
                d.name,
                lowest
            );
        }
    }
}
