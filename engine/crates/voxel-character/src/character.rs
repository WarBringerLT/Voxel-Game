//! Character data types: one [`CharacterDef`] per selectable farmer.
//!
//! Character space: `x` right, `y` up, `z` forward, pivot at the feet.
//! One world cube = one inch; a player is ≈ 67 voxels tall (1.7 m, WP-P00).
//! Bodies are sculpted on a sub-voxel grid of [`RES`] cells per inch (world
//! size unchanged — the scale is baked into the part matrices); see
//! [`crate::humanoid`].

use voxel_vehicle::VoxelModel;

/// Proportions grouping (drives catalog layout and default body shape).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sex {
    Male,
    Female,
}

/// Hair baked into the head model by [`crate::humanoid::build_parts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HairStyle {
    /// Full cap of hair over the crown and back of the head.
    Short,
    /// Buzz cut: a thin layer on top only.
    CapCut,
    /// Short cap plus a bun at the back of the head.
    Bun,
    /// Long hair down the back and sides to the shoulders.
    Long,
}

/// Where an accessory attaches (rig-space anchors, see [`crate::CharacterRig`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Socket {
    HeadTop,
    Feet,
    Back,
    HandL,
    HandR,
}

/// An accessory to draw on a character (empty until the accessory system
/// ships; the straw hat validates the system first).
#[derive(Debug, Clone)]
pub struct AccessoryDef {
    pub model: VoxelModel,
    pub socket: Socket,
}

/// Body proportions in voxels. `height` is the full standing height;
/// `leg_length` is the hip height; `build` runs 0 (slim) .. 1 (sturdy) and
/// thickens the torso depth and limbs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyParams {
    pub height: f32,
    pub shoulder_width: f32,
    pub hip_width: f32,
    pub build: f32,
    pub leg_length: f32,
    pub arm_length: f32,
    pub head_size: f32,
}

impl BodyParams {
    /// A 67-voxel (1.7 m) adult of average build.
    pub const fn average() -> Self {
        Self {
            height: 67.0,
            shoulder_width: 12.0,
            hip_width: 10.0,
            build: 0.5,
            leg_length: 30.0,
            arm_length: 26.0,
            head_size: 11.0,
        }
    }

    /// Torso depth in voxels (cross-section is ≈ shoulder_width × this).
    pub fn torso_depth(&self) -> f32 {
        7.0 + 2.5 * self.build.clamp(0.0, 1.0)
    }

    /// Limb thickness in voxels (arms and legs share it).
    pub fn limb_thickness(&self) -> f32 {
        4.0 + 2.5 * self.build.clamp(0.0, 1.0)
    }
}

/// Sub-voxel resolution: model cells per world voxel (inch).
///
/// Bodies are sculpted on this finer grid (1 cell = `1 / RES` inch) so limbs
/// read as tubes and heads as rounded volumes instead of rectangular blocks.
/// [`crate::CharacterPose::part_matrices`] bakes `scale(1 / RES)` into every
/// part matrix, so the world-space size is unchanged: a farmer is still ≈ 67
/// world voxels (1.7 m) tall whatever `RES` is.
pub const RES: f32 = 2.0;

/// sRGB colours for one character (opaque surfaces only).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterPalette {
    pub skin: [u8; 3],
    pub hair: [u8; 3],
    pub shirt: [u8; 3],
    pub trousers: [u8; 3],
    pub boots: [u8; 3],
    pub belt: [u8; 3],
    /// Weave a darker plaid pattern into the shirt (golden-hour saturation).
    pub plaid: bool,
}

/// One selectable character. Adding a character = one catalog entry, no new
/// code (see `docs/gameplay/CHARACTERS.md`).
#[derive(Debug, Clone)]
pub struct CharacterDef {
    /// 1..=8; **1 is the default**.
    pub id: u8,
    pub name: &'static str,
    pub sex: Sex,
    pub body: BodyParams,
    pub palette: CharacterPalette,
    pub hair: HairStyle,
    pub accessories: Vec<AccessoryDef>,
}
