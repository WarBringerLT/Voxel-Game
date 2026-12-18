//! Rake: a 5.5 ft garden rake stuck in the ground, tines down.
//!
//! Pose convention: working head DOWN — six MetalGray tines touch y = 0,
//! a 36-wide head bar sits just above them, and the WoodLog handle runs
//! vertically up to y = 66. Total height 66 in = 5.5 ft.
//!
//! The head bar is 36 wide × 4 tall × 4 thick; the tines are 1-cell
//! columns, 8 in long, spaced 6 in apart. Symmetric about x = 0 (the
//! left tine pair is authored and mirrored).

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-18, 0, -3], [18, 66, 3], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let metal = Block::MetalGray.mat();

    // Tines: three 1-cell columns on the left half, 8 in long, then
    // mirrored to the right half (six tines, 6 in apart).
    for x in [-16, -10, -4] {
        m.fill([x, 0, 0], [1, 8, 1], metal);
    }
    m.mirror_frame_x();

    // Head bar: 36 wide × 4 tall × 4 thick, sitting on the tine tops.
    m.fill([-18, 8, -2], [36, 4, 4], metal);

    // Handle: 6×6 shaft standing on the bar, up to y = 66.
    m.fill([-3, 12, -3], [6, 54, 6], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-18, 0, -3], [18, 66, 3])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn six_tines_touch_the_ground_under_the_bar() {
        let m = build();
        // Exactly six metal cells at mid-tine height (y = 4).
        let tines = (-18..18)
            .filter(|x| m.at(*x, 4, 0) == Block::MetalGray.mat())
            .count();
        assert_eq!(tines, 6);
        // Tines reach the ground; the bar sits above them.
        assert_eq!(m.at(-16, 0, 0), Block::MetalGray.mat());
        assert_eq!(m.at(15, 0, 0), Block::MetalGray.mat());
        assert_eq!(m.at(-16, 10, 0), Block::MetalGray.mat());
        // Handle is wood above the bar.
        assert_eq!(m.at(0, 40, 0), Block::WoodLog.mat());
    }
}
