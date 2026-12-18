//! Gate: an 8 ft (96 in) segment, 4 ft (48 in) tall.
//!
//! Two 12×12 in wood-log posts at the ends carry a fence-wood gate panel
//! hanging between them: side stiles, a bottom rail at y 6..12, a top rail
//! at y 40..46 and a diagonal brace rising from each bottom corner to the
//! top centre (a mirrored ∧-brace — a single hinge-to-latch diagonal
//! could not be mirror-symmetric). The panel is 72 in wide × 40 in tall
//! (the posts eat the last 6 in of each end of a nominal 80-in opening)
//! and touches both posts, so it stays grounded. The end posts reach
//! x = ±48, so consecutive stamps tile with no gap.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -6], [48, 48, 6], [0.0; 3]);
    standard_palette(&mut m);

    let post = Block::WoodLog.mat();
    let frame = Block::FenceWood.mat();

    // Posts: 12×12 in, 48 tall (left post authored, mirrored).
    m.fill([-48, 0, -6], [12, 48, 12], post);

    // Gate panel between the posts, 4 in thick in Z.
    // Side stiles (left authored, mirrored) and top/bottom rails.
    m.fill([-36, 6, -2], [4, 40, 4], frame);
    m.fill([-36, 6, -2], [72, 6, 4], frame);
    m.fill([-36, 40, -2], [72, 6, 4], frame);

    // Diagonal brace from each bottom corner (x ±35, y 9) up to the top
    // centre (x 0, y 38): three cells tall, stepping up one cell per
    // column so it stays 6-connected. The mirror completes the ∧.
    for x in -35..0 {
        let yc = 9 + (x + 35) * 30 / 35;
        m.fill([x, yc - 1, -2], [1, 3, 4], frame);
    }

    m.mirror_frame_x();
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-48, 0, -6], [48, 48, 6])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn posts_carry_a_braced_panel_touching_both_posts() {
        let m = build();
        // 12×12 posts at both ends, 48 tall.
        assert_eq!(m.at(-42, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(42, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(-42, 47, 0), Block::WoodLog.mat());
        // Panel touches both posts (stiles adjacent to the posts; the
        // mirrored right post covers x 36..47, the right stile x 32..35).
        assert_eq!(m.at(-36, 25, 0), Block::FenceWood.mat());
        assert_eq!(m.at(35, 25, 0), Block::FenceWood.mat());
        // Top and bottom rails span the panel.
        assert_eq!(m.at(-20, 43, 0), Block::FenceWood.mat());
        assert_eq!(m.at(20, 43, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-20, 9, 0), Block::FenceWood.mat());
        assert_eq!(m.at(20, 9, 0), Block::FenceWood.mat());
        // Diagonal brace: low at both corners, peak at the top centre.
        assert_eq!(m.at(-34, 9, 0), Block::FenceWood.mat());
        assert_eq!(m.at(34, 9, 0), Block::FenceWood.mat());
        assert_eq!(m.at(0, 38, 0), Block::FenceWood.mat());
        // Open panel between the rails away from the brace.
        assert_eq!(m.at(-20, 35, 0), 0);
        assert_eq!(m.at(20, 30, 0), 0);
    }
}
