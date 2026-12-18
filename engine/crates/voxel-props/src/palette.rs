//! The standard prop palette.
//!
//! Prop models reference blocks by material index: [`Block::mat`] is
//! `index + 1`, so palette slot 0 must stay empty. [`standard_palette`]
//! installs exactly that layout — one opaque material per block in
//! [`Block::ALL`] order — so every structure can use the same indices.

use voxel_model::{Material, VoxelModel};

use crate::blocks::Block;

/// Installs the standard prop palette: slot 0 empty, then one material per
/// block in [`Block::ALL`] order. Call this right after creating a model.
pub fn standard_palette(model: &mut VoxelModel) {
    model.palette.clear();
    model.palette.push(Material::opaque([0, 0, 0]));
    for block in Block::ALL {
        model.palette.push(block.material());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_slots_match_block_mats() {
        let mut model = VoxelModel::new([1, 1, 1], [0.0; 3]);
        standard_palette(&mut model);
        assert_eq!(model.palette.len(), Block::ALL.len() + 1);
        for block in Block::ALL {
            let mat = block.mat() as usize;
            let expected = block.material().color;
            assert_eq!(model.palette[mat].color, expected, "{block:?}");
        }
    }
}
