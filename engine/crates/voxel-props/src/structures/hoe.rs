//! Hoe: a 5.5 ft grub hoe stuck in the ground, blade down.
//!
//! Pose convention: working head DOWN — the MetalGray blade is at the
//! bottom touching y = 0, set back 2 cells from the shaft (a grub-hoe
//! neck angles it under the handle), and the WoodLog handle runs
//! vertically up to y = 66. Total height 66 in = 5.5 ft.
//!
//! The blade is a flat slab 20 wide × 4 thick × 12 tall; a MetalGray
//! socket wraps the shaft where the neck meets it. Symmetric about x = 0.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-10, 0, -4], [10, 66, 4], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let metal = Block::MetalGray.mat();

    // Blade: flat slab 20 wide × 12 tall × 4 thick on the ground, set
    // back 2 cells from the shaft (neck side at z = -2).
    m.fill([-10, 0, -3], [20, 12, 4], metal);

    // Neck: steps from the shaft back to the blade top.
    m.fill([-2, 12, -2], [4, 4, 3], metal); // y 12..16, z -2..1
    m.fill([-2, 16, -1], [4, 4, 2], metal); // y 16..20, z -1..1

    // Socket: collar around the shaft above the neck.
    m.fill([-4, 20, -4], [8, 6, 8], metal);

    // Handle: 6×6 shaft from the socket up to y = 66.
    m.fill([-3, 24, -3], [6, 42, 6], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-10, 0, -4], [10, 66, 4])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn blade_is_at_the_bottom_set_back_from_the_shaft() {
        let m = build();
        // Blade touches the ground, 20 wide.
        assert_eq!(m.at(0, 0, -1), Block::MetalGray.mat());
        assert_eq!(m.at(-9, 0, -1), Block::MetalGray.mat());
        // Set back: no blade directly under the shaft centre line.
        assert_eq!(m.at(0, 0, 2), 0);
        // Neck connects blade to shaft.
        assert_eq!(m.at(0, 14, 0), Block::MetalGray.mat());
        // Socket and wood handle above.
        assert_eq!(m.at(0, 22, 0), Block::MetalGray.mat());
        assert_eq!(m.at(0, 40, 0), Block::WoodLog.mat());
    }
}
