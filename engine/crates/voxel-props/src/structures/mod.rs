//! One module per structure.
//!
//! Every module exposes `pub fn build() -> VoxelModel` and is registered in
//! [`crate::REGISTRY`]. Conventions (see `AUTHORING.md` and the crate docs):
//! one inch cube per cell, +X east / +Y up / +Z north, frame origin at the
//! ground centre of the footprint, buildings face +Z, palette from
//! [`crate::standard_palette`], tests run [`crate::checks`].

pub mod axe;
pub mod barn;
pub mod brewery;
pub mod cart;
pub mod chicken_coop;
pub mod fence_picket;
pub mod fence_post_rail;
pub mod fence_split_rail;
pub mod fence_wire;
pub mod field_shed;
pub mod gate;
pub mod haystack;
pub mod hedge;
pub mod hoe;
pub mod house_cottage;
pub mod house_long;
pub mod house_two_story;
pub mod lamp_post;
pub mod log_pile;
pub mod market_stall;
pub mod outhouse;
pub mod pitchfork;
pub mod rake;
pub mod round_bales;
pub mod scarecrow;
pub mod shovel;
pub mod silo;
pub mod stone_wall;
pub mod tool_rack;
pub mod tool_shed;
pub mod trough;
pub mod water_tower;
pub mod well;
pub mod windmill_big;
pub mod windmill_small;
