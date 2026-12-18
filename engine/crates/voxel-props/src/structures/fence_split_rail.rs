//! Split-rail fence: a rustic 8 ft (96 in) segment, 4 ft (48 in) tall.
//!
//! Three wood-log posts (both ends + centre) carry three fence-wood rails
//! (4 in thick in Z, 4 in tall). Each rail steps down one cell every
//! 12 in from the centre post toward the end posts — a slightly slanted,
//! hand-built look — and the steps keep every rail 6-connected. The rails
//! span the full 96 in and the end posts reach x = ±48, so consecutive
//! stamps tile with no gap.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Rail bottom heights at the centre post, inches.
const RAIL_BASES: [i32; 3] = [16, 28, 40];

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -4], [48, 48, 4], [0.0; 3]);
    standard_palette(&mut m);

    let post = Block::WoodLog.mat();
    let rail = Block::FenceWood.mat();

    // Three rails spanning the full 96 in. Each column of a rail sits one
    // cell lower per 12 in travelled away from the centre post (max step
    // 3), so the rails slant gently down toward the end posts.
    for base in RAIL_BASES {
        for x in -48..0 {
            let step = ((-4 - x) / 12).min(3);
            m.fill([x, base - step, -2], [1, 4, 4], rail);
        }
    }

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
    fn posts_at_ends_and_centre_rails_step_toward_ends() {
        let m = build();
        // Posts at both ends and the centre.
        assert_eq!(m.at(-44, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(44, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 2, 0), Block::WoodLog.mat());
        // Bottom rail: base 16 at the centre, stepping down toward the ends.
        assert_eq!(m.at(-10, 16, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-20, 15, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-30, 14, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-40, 13, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-20, 14, 0), 0); // stepped down, not flat
        // Three distinct rails near the centre post.
        assert_eq!(m.at(-10, 28, 0), Block::FenceWood.mat());
        assert_eq!(m.at(-10, 40, 0), Block::FenceWood.mat());
        // Rails span the full length (mirrored half).
        assert_eq!(m.at(10, 16, 0), Block::FenceWood.mat());
        assert_eq!(m.at(20, 15, 0), Block::FenceWood.mat());
    }
}
