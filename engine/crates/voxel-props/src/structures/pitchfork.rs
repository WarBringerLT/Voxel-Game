//! Pitchfork: a 5.5 ft spading fork stuck in the ground, tines down.
//!
//! Pose convention: working head DOWN — four MetalGray tines touch y = 0,
//! a 24-wide head bar sits just above them, and the WoodLog handle runs
//! vertically up to y = 66. Total height 66 in = 5.5 ft.
//!
//! The head bar is 24 wide × 4 tall × 4 thick; the tines are 1-cell
//! columns, 12 in long. Symmetric about x = 0 (left tines authored, then
//! mirrored).

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-12, 0, -2], [12, 66, 2], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let metal = Block::MetalGray.mat();

    // Tines: two 1-cell columns on the left half, 12 in long, mirrored to
    // the right half (four tines, 6 in apart).
    for x in [-9, -3] {
        m.fill([x, 0, 0], [1, 12, 1], metal);
    }
    m.mirror_frame_x();

    // Head bar: 24 wide × 4 tall × 4 thick, sitting on the tine tops.
    m.fill([-12, 12, -2], [24, 4, 4], metal);

    // Handle: 4×4 shaft standing on the bar, up to y = 66.
    m.fill([-2, 16, -2], [4, 50, 4], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-12, 0, -2], [12, 66, 2])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn four_tines_touch_the_ground_under_the_bar() {
        let m = build();
        // Exactly four metal cells at mid-tine height (y = 6).
        let tines = (-12..12)
            .filter(|x| m.at(*x, 6, 0) == Block::MetalGray.mat())
            .count();
        assert_eq!(tines, 4);
        // Tines reach the ground; the bar sits above them.
        assert_eq!(m.at(-9, 0, 0), Block::MetalGray.mat());
        assert_eq!(m.at(8, 0, 0), Block::MetalGray.mat());
        assert_eq!(m.at(-9, 14, 0), Block::MetalGray.mat());
        // Handle is wood above the bar.
        assert_eq!(m.at(0, 40, 0), Block::WoodLog.mat());
    }
}
