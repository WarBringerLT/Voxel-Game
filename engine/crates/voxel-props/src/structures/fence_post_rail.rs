//! Post-and-rail fence: an 8 ft (96 in) segment, 4 ft (48 in) tall.
//!
//! Three 8×8 in wood-log posts (both ends + centre) carry two horizontal
//! fence-wood rails (4 in thick in Z, 6 in tall) at y 20..26 and 38..44.
//! The rails span the full 96 in and the end posts reach the segment ends
//! (x = ±48), so consecutive stamps 96 in apart tile with no gap.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -4], [48, 48, 4], [0.0; 3]);
    standard_palette(&mut m);

    let post = Block::WoodLog.mat();
    let rail = Block::FenceWood.mat();

    // Two rails spanning the full 96 in (authored on the left half; the
    // mirror completes the right half).
    m.fill([-48, 20, -2], [96, 6, 4], rail);
    m.fill([-48, 38, -2], [96, 6, 4], rail);

    // Posts: 8×8 in, 48 tall — left end post and the left half of the
    // centre post. Drawn after the rails so the posts read solid.
    m.fill([-48, 0, -4], [8, 48, 8], post);
    m.fill([-4, 0, -4], [4, 48, 8], post);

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
    fn posts_at_ends_and_centre_rails_span_full_length() {
        let m = build();
        // Posts at both ends and the centre, 48 in tall.
        assert_eq!(m.at(-44, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(44, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(-44, 47, 0), Block::WoodLog.mat());
        // Rails span the full length (checked just inside each post; the
        // mirrored right post covers x 40..47, so the rail shows at x ≤ 39).
        assert_eq!(m.at(-40, 22, 0), Block::FenceWood.mat());
        assert_eq!(m.at(39, 22, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-20, 40, 0), Block::FenceWood.mat());
        assert_eq!(m.at(20, 40, 0), Block::FenceWood.mat());
        // Nothing between the rails at mid-height.
        assert_eq!(m.at(-20, 32, 0), 0);
    }
}
