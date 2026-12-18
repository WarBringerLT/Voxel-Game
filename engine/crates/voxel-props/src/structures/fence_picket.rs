//! Picket fence: an 8 ft (96 in) segment, 4 ft (48 in) tall.
//!
//! Two 8×8 in wood-log end posts carry ten fence-wood pickets (4 in wide,
//! every 8 in along X, 42 in tall) whose top 6 in step in to a narrow
//! point, plus two horizontal rails (4 in tall) behind the pickets at
//! y 8..12 and 28..32. The rails span the full 96 in and the end posts
//! reach x = ±48, so consecutive stamps tile with no gap.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Picket height, inches.
const PICKET_H: i32 = 42;
/// Height at which the picket top starts tapering to a point.
const TAPER_Y: i32 = PICKET_H - 6;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -4], [48, 48, 4], [0.0; 3]);
    standard_palette(&mut m);

    let post = Block::WoodLog.mat();
    let wood = Block::FenceWood.mat();

    // Two horizontal rails behind the pickets, spanning the full 96 in.
    m.fill([-48, 8, -3], [96, 4, 2], wood);
    m.fill([-48, 28, -3], [96, 4, 2], wood);

    // End posts: 8×8 in, 48 tall (left half authored, mirrored).
    m.fill([-48, 0, -4], [8, 48, 8], post);

    // Pickets: 4 in wide, every 8 in, centres −36 … −4 on the authored
    // half (the mirror adds 4 … 36). Shafts run to y 36; the top 6 in
    // step in to a 2-in-wide point.
    for c in (-36..0).step_by(8) {
        m.fill([c - 2, 0, -1], [4, TAPER_Y, 2], wood);
        m.fill([c - 1, TAPER_Y, -1], [2, 6, 2], wood);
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
        assert_eq!(m.frame_bounds(), Some(([-48, 0, -4], [48, 48, 4])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn posts_at_ends_pickets_taper_and_rails_span() {
        let m = build();
        // End posts.
        assert_eq!(m.at(-44, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(44, 2, 0), Block::WoodLog.mat());
        // Picket shafts at 42 in tall, centres −36 … 36 every 8 in.
        assert_eq!(m.at(-36, 10, 0), Block::FenceWood.mat());
        assert_eq!(m.at(36, 10, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-4, 10, 0), Block::FenceWood.mat());
        assert_eq!(m.at(4, 10, 0), Block::FenceWood.mat());
        // Taper: the top 6 in are 2 in wide (centred), not 4.
        assert_eq!(m.at(-36, 38, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-38, 38, 0), 0);
        assert_eq!(m.at(-36, 41, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-36, 42, 0), 0);
        // Rails behind the pickets, spanning the full length.
        assert_eq!(m.at(-20, 9, -2), Block::FenceWood.mat());
        assert_eq!(m.at(20, 9, -2), Block::FenceWood.mat());
        assert_eq!(m.at(-20, 29, -2), Block::FenceWood.mat());
        assert_eq!(m.at(39, 9, -2), Block::FenceWood.mat());
    }
}
