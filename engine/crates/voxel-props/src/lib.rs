//! Voxel structures and props for Voxel-Game.
//!
//! Every structure (windmill, brewery, house, fence, tool, …) is authored
//! as a [`voxel_model::VoxelModel`] in `structures/`, registered in
//! [`model_names`], and baked into the brick world by [`stamp`] so
//! collision, LOD, shadows and streaming work for free.
//!
//! # Authoring conventions
//!
//! - One inch cube per cell; **+X east, +Y up, +Z north**; left-handed.
//! - The model's frame origin `(0, 0, 0)` is the **ground centre of the
//!   footprint**: structures are centred on `x = 0` / `z = 0` and start at
//!   `y = 0`. Buildings face +Z (door on the +Z side).
//! - Palette: [`crate::standard_palette`] installs one material per block
//!   in [`Block::ALL`] order; use [`Block::mat`] to reference a block.
//! - Tests: every structure runs [`checks::assert_grounded`],
//!   [`checks::assert_valid_palette`], and (where sensible)
//!   [`checks::assert_symmetric_x`].
//! - QA: `cargo run -p voxel-props --bin props-preview -- <name>` renders
//!   a six-view PNG contact sheet (no GPU needed).

pub mod blocks;
pub mod checks;
pub mod palette;
pub mod preview;
pub mod stamp;
pub mod structures;
pub mod transforms;

pub use blocks::Block;
pub use palette::standard_palette;

use voxel_model::VoxelModel;

/// Every registered structure name, alphabetical.
pub fn model_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = REGISTRY.iter().map(|(name, _)| *name).collect();
    names.sort_unstable();
    names
}

/// Builds a registered structure by name. Panics on an unknown name.
pub fn build(name: &str) -> VoxelModel {
    let builder = REGISTRY
        .iter()
        .find(|(registered, _)| *registered == name)
        .map(|(_, builder)| *builder)
        .unwrap_or_else(|| {
            panic!(
                "unknown structure {name:?}; registered: {:?}",
                model_names()
            )
        });
    builder()
}

type Builder = fn() -> VoxelModel;

/// name → builder. One entry per module in `structures/`.
const REGISTRY: &[(&str, Builder)] = &[
    ("axe", structures::axe::build),
    ("barn", structures::barn::build),
    ("brewery", structures::brewery::build),
    ("cart", structures::cart::build),
    ("chicken_coop", structures::chicken_coop::build),
    ("fence_picket", structures::fence_picket::build),
    ("fence_post_rail", structures::fence_post_rail::build),
    ("fence_split_rail", structures::fence_split_rail::build),
    ("fence_wire", structures::fence_wire::build),
    ("field_shed", structures::field_shed::build),
    ("gate", structures::gate::build),
    ("hedge", structures::hedge::build),
    ("hoe", structures::hoe::build),
    ("house_cottage", structures::house_cottage::build),
    ("house_long", structures::house_long::build),
    ("house_two_story", structures::house_two_story::build),
    ("haystack", structures::haystack::build),
    ("lamp_post", structures::lamp_post::build),
    ("log_pile", structures::log_pile::build),
    ("market_stall", structures::market_stall::build),
    ("outhouse", structures::outhouse::build),
    ("pitchfork", structures::pitchfork::build),
    ("rake", structures::rake::build),
    ("round_bales", structures::round_bales::build),
    ("scarecrow", structures::scarecrow::build),
    ("shovel", structures::shovel::build),
    ("silo", structures::silo::build),
    ("stone_wall", structures::stone_wall::build),
    ("tool_rack", structures::tool_rack::build),
    ("tool_shed", structures::tool_shed::build),
    ("trough", structures::trough::build),
    ("water_tower", structures::water_tower::build),
    ("well", structures::well::build),
    ("windmill_big", structures::windmill_big::build),
    ("windmill_small", structures::windmill_small::build),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_model_passes_the_basic_checks() {
        for name in model_names() {
            let model = build(name);
            checks::assert_grounded(&model);
            checks::assert_valid_palette(&model);
        }
    }

    /// Diagnostic: prints each model's tight frame size and filled-cell count
    /// (run with `cargo test -p voxel-props --lib -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn diagnostic_model_sizes() {
        for name in model_names() {
            let m = build(name);
            let (lo, hi) = m.frame_bounds().unwrap();
            println!(
                "{name:16} {}x{}x{}  origin {:?}  cells {}",
                hi[0] - lo[0],
                hi[1] - lo[1],
                hi[2] - lo[2],
                lo,
                m.filled_count()
            );
        }
    }

    #[test]
    fn unknown_name_panics_with_the_registry() {
        let err = std::panic::catch_unwind(|| build("nope")).unwrap_err();
        let msg = err
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_else(|| String::from("<no message>"));
        assert!(
            msg.contains("outhouse"),
            "message lists the registry: {msg}"
        );
    }
}
