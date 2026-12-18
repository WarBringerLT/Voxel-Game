//! Axe: a 4.5 ft felling axe planted in the ground, head down.
//!
//! Pose convention: working head DOWN — the MetalGray head is wedged at
//! the bottom with its cutting edge on the ground, and the WoodLog haft
//! runs vertically up to y = 54. Total height 54 in = 4.5 ft.
//!
//! The head is a wedge 24 wide × 18 tall × 8 thick. The cutting edge is
//! on ONE side (−Z): the thickness steps 8 → 6 → 2 going down, so the
//! bottom 4 in are a 2-cell edge offset to the −Z face. Because the edge
//! is offset to one side the model is deliberately NOT symmetric about
//! x = 0 in material, though every x range is centred.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-12, 0, -4], [12, 54, 4], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let metal = Block::MetalGray.mat();

    // Head: full 24 × 8 section at the top, stepping in toward the edge.
    m.fill([-12, 10, -4], [24, 8, 8], metal); // y 10..18, 8 thick
    m.fill([-12, 4, -4], [24, 6, 6], metal); // y 4..10, 6 thick
    m.fill([-12, 0, -4], [24, 4, 2], metal); // y 0..4, 2-cell edge at −Z

    // Haft: 6×6 shaft rising from inside the head to y = 54.
    m.fill([-3, 14, -3], [6, 40, 6], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-12, 0, -4], [12, 54, 4])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        // NOTE: no assert_symmetric_x — the cutting edge is offset to the
        // −Z side on purpose (an axe head is not left/right symmetric).
    }

    #[test]
    fn head_is_at_the_bottom_with_a_one_sided_edge() {
        let m = build();
        // The 2-cell edge touches the ground on the −Z side.
        assert_eq!(m.at(0, 0, -3), Block::MetalGray.mat());
        // Nothing at ground level on the +Z side (the wedge tapers away).
        assert_eq!(m.at(0, 0, 3), 0);
        // Full 8-thick section higher up.
        assert_eq!(m.at(0, 14, 3), Block::MetalGray.mat());
        // Haft is wood well above the head.
        assert_eq!(m.at(0, 40, 0), Block::WoodLog.mat());
    }
}
