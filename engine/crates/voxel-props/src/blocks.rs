//! The block palette prop models may use.
//!
//! One enum variant per non-air row of [`voxel_blocks::BLOCKS_TOML`], in
//! table order (variant `Dirt` = block id 1, …). A prop model's palette is
//! built from [`Block::ALL`] in that order, so a block's material index is
//! always `index + 1` (palette slot 0 stays empty). Stamping resolves a
//! material index back to a block id through [`Block::from_mat`].
//!
//! Adding a block to `assets/blocks.toml`? Add the variant here in the same
//! position — `tests` fail if the enum and the table drift apart.

use voxel_blocks::BlockTable;
use voxel_model::{Mat, Material};

/// Every non-air block, in `blocks.toml` id order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Block {
    Dirt,
    GrassTop,
    Scrub,
    WoodLog,
    Leaves,
    Stone,
    Gravel,
    Sand,
    Bedrock,
    BarnPlank,
    MetalGray,
    CropWheatYoung,
    CropWheatRipe,
    SoilTilled,
    MarkerYellow,
    DirtTrack,
    HouseCream,
    RoofTileRed,
    TractorRed,
    CropGold,
    FlowerRed,
    FlowerBlue,
    PumpkinOrange,
    VineGreen,
    BirchBark,
    FenceWood,
    Asphalt,
    ConcreteSilo,
    MetalStore,
    SoilPloughed,
    SoilHarrowed,
    SoilMud,
    CropCarrotLeaf,
    CropCarrot,
    CropPotatoLeaf,
    CropPotato,
    CropHay,
    CropHayRipe,
    CropCane,
    CropCaneRipe,
    CropSunflowerStem,
    CropSunflowerHead,
    BushLeaf,
    SiloGrate,
    SoilSown,
    SoilSeedRow,
    SoilFertilized,
    FertilizerGranule,
    FlowerYellow,
    FlowerWhite,
    CropSunflowerCenter,
    FieldResidue,
    CropCaneLeaf,
    CropCaneJoint,
    BarnRed,
    PaintWhite,
    RoofSlate,
    RoofZinc,
    BrickRed,
    WindowGlass,
    WoodLight,
    StrawBale,
}

impl Block {
    /// Every block in table order.
    pub const ALL: [Block; 62] = [
        Block::Dirt,
        Block::GrassTop,
        Block::Scrub,
        Block::WoodLog,
        Block::Leaves,
        Block::Stone,
        Block::Gravel,
        Block::Sand,
        Block::Bedrock,
        Block::BarnPlank,
        Block::MetalGray,
        Block::CropWheatYoung,
        Block::CropWheatRipe,
        Block::SoilTilled,
        Block::MarkerYellow,
        Block::DirtTrack,
        Block::HouseCream,
        Block::RoofTileRed,
        Block::TractorRed,
        Block::CropGold,
        Block::FlowerRed,
        Block::FlowerBlue,
        Block::PumpkinOrange,
        Block::VineGreen,
        Block::BirchBark,
        Block::FenceWood,
        Block::Asphalt,
        Block::ConcreteSilo,
        Block::MetalStore,
        Block::SoilPloughed,
        Block::SoilHarrowed,
        Block::SoilMud,
        Block::CropCarrotLeaf,
        Block::CropCarrot,
        Block::CropPotatoLeaf,
        Block::CropPotato,
        Block::CropHay,
        Block::CropHayRipe,
        Block::CropCane,
        Block::CropCaneRipe,
        Block::CropSunflowerStem,
        Block::CropSunflowerHead,
        Block::BushLeaf,
        Block::SiloGrate,
        Block::SoilSown,
        Block::SoilSeedRow,
        Block::SoilFertilized,
        Block::FertilizerGranule,
        Block::FlowerYellow,
        Block::FlowerWhite,
        Block::CropSunflowerCenter,
        Block::FieldResidue,
        Block::CropCaneLeaf,
        Block::CropCaneJoint,
        Block::BarnRed,
        Block::PaintWhite,
        Block::RoofSlate,
        Block::RoofZinc,
        Block::BrickRed,
        Block::WindowGlass,
        Block::WoodLight,
        Block::StrawBale,
    ];

    /// Position in [`Block::ALL`]; the `blocks.toml` id is `index + 1`.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The `blocks.toml` name (`"wood_log"`, …).
    pub fn name(self) -> String {
        BlockTable::builtin()
            .get(self.id())
            .expect("block id in table")
            .name
            .clone()
    }

    /// The stable `blocks.toml` id.
    pub fn id(self) -> voxel_blocks::BlockId {
        (self.index() + 1) as voxel_blocks::BlockId
    }

    /// Opaque material with the block's `base_color`.
    pub fn material(self) -> Material {
        let block = BlockTable::builtin()
            .get(self.id())
            .expect("block id in table");
        let [r, g, b, _] = block.base_color.to_array();
        Material::opaque([r, g, b])
    }

    /// Material index to use in a prop model palette built by
    /// [`crate::palette`].
    pub const fn mat(self) -> Mat {
        (self.index() + 1) as Mat
    }

    /// The block a material index refers to. Panics on a mat outside
    /// `1..=Block::ALL.len()` (a programming error, never data).
    pub fn from_mat(mat: Mat) -> Block {
        Block::ALL
            .get(mat as usize - 1)
            .copied()
            .expect("material index outside the block palette")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_order_matches_blocks_toml() {
        let table = BlockTable::builtin();
        for block in Block::ALL {
            let row = table.get(block.id()).expect("id in table");
            assert_eq!(row.name, block.name(), "{block:?}");
        }
        // Ids are dense 1..=62 and air is 0.
        assert_eq!(Block::ALL.len(), 62);
        assert_eq!(Block::Dirt.id(), 1);
        assert_eq!(Block::StrawBale.id(), 62);
    }

    #[test]
    fn mat_round_trips() {
        for block in Block::ALL {
            assert_eq!(Block::from_mat(block.mat()), block);
        }
    }
}
