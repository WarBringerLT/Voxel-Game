//! Player characters (see `docs/gameplay/CHARACTERS.md`).
//!
//! Parametric voxel farmer bodies on a walk-cycle rig, drawn by an instanced
//! raster pass that mirrors [`voxel_vehicle`]'s vehicle drawer: same march
//! depth test, same `SceneLighting`, one consistent golden-hour look.
//!
//! ```
//! use voxel_character::{CharacterCatalog, CharacterPose, CharacterRig, build_parts};
//! let def = CharacterCatalog::def(1).expect("default character");
//! let rig = CharacterRig::from_def(&def);
//! let parts = build_parts(&def);
//! let mats = CharacterPose::default().part_matrices(&rig);
//! assert_eq!(mats.len(), 10);
//! ```

#![forbid(unsafe_code)]

mod character;
mod characters;
mod draw;
mod humanoid;
mod pose;
mod preview;
mod rig;

pub use character::{
    AccessoryDef, BodyParams, CharacterDef, CharacterPalette, HairStyle, RES, Sex, Socket,
};
pub use characters::CharacterCatalog;
pub use draw::{
    CharacterDrawer, CharacterInstance, CharacterMeshId, CharacterMeshes, MAX_CHARACTER_INSTANCES,
    character_instances,
};
pub use humanoid::{CharacterParts, build_parts};
pub use pose::{CharacterPose, PART_COUNT, PartKind};
pub use preview::{CharacterPreview, Entry};
pub use rig::CharacterRig;
