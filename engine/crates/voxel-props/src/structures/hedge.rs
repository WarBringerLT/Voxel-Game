//! Hedge: an 8 ft (96 in) bushy barrier, ~3 ft tall.
//!
//! A solid leaf mass 30 in deep (z ∈ [−15, 15)) with a slightly irregular
//! top: column heights run 30–42 in (≈3 ft ±6 in) in a deterministic bump
//! pattern (mirrored about x = 0), so two stamps 96 in apart join
//! seamlessly. Scrub forms the shaded base, Leaves the body and BushLeaf
//! the speckled crown.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Column height at `x`, inches: 31–39 with two overlapping bump periods.
fn col_h(x: i32) -> i32 {
    31 + 3 * (x / 7).rem_euclid(3) + 2 * (x / 13).rem_euclid(2)
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -15], [48, 40, 15], [0.0; 3]);
    standard_palette(&mut m);

    let leaves = Block::Leaves.mat();
    let bush = Block::BushLeaf.mat();
    let scrub = Block::Scrub.mat();

    // Solid to y = 0; the top follows `col_h` with a scrub base and
    // bushleaf speckles in the crown.
    for x in -48..0 {
        let h = col_h(x);
        for z in -15..15 {
            for y in 0..h {
                let mat = if y < 3 {
                    scrub
                } else if (x / 5).rem_euclid(4) == 0 && (y / 7).rem_euclid(3) == 1 {
                    bush
                } else {
                    leaves
                };
                m.set(x, y, z, mat);
            }
        }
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
        assert_eq!(m.frame_bounds(), Some(([-48, 0, -15], [48, 39, 15])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn solid_to_ground_with_irregular_top() {
        let m = build();
        // Solid down to the ground across the whole run.
        for x in [-47, -20, -1, 1, 20, 47] {
            assert_ne!(m.at(x, 0, 0), 0, "hedge must reach y = 0 at x = {x}");
            assert_ne!(m.at(x, 0, -14), 0);
            assert_ne!(m.at(x, 0, 14), 0);
        }
        // Tallest column (x = −13 and its mirror) reaches y = 38.
        assert_ne!(m.at(-13, 38, 0), 0);
        assert_eq!(m.at(-13, 39, 0), 0);
        // Shorter column (x = −1) stops lower.
        assert_ne!(m.at(-1, 30, 0), 0);
        assert_eq!(m.at(-1, 31, 0), 0);
        // Material mix: scrub base, leaves body.
        assert_eq!(m.at(-20, 1, 0), Block::Scrub.mat());
        assert_eq!(m.at(-20, 20, 0), Block::Leaves.mat());
    }
}
