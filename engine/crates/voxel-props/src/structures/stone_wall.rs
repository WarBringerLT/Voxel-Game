//! Stone wall: an 8 ft (96 in) dry-stone segment, 24 in thick, ~3 ft tall.
//!
//! A solid stone mass (z ∈ [−12, 12)) with deterministic gravel patches
//! and an irregular top: column heights run 30–37 in in a bump pattern
//! mirrored about x = 0, so two stamps 96 in apart join seamlessly.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Column height at `x`, inches: 30–37 with two overlapping bump periods.
fn col_h(x: i32) -> i32 {
    30 + 3 * (x / 9).rem_euclid(2) + 2 * (x / 14).rem_euclid(3)
}

/// Deterministic gravel patch at `(x, y)`: every third stone course gets a
/// gravel band wherever the coarse pattern hits.
fn is_gravel(x: i32, y: i32) -> bool {
    (y / 6).rem_euclid(3) == 1 && ((x / 4).rem_euclid(5) + (y / 6).rem_euclid(2)) % 3 == 0
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -12], [48, 37, 12], [0.0; 3]);
    standard_palette(&mut m);

    let stone = Block::Stone.mat();
    let gravel = Block::Gravel.mat();

    // Solid to y = 0; the top follows `col_h`, with gravel patches.
    for x in -48..0 {
        let h = col_h(x);
        for z in -12..12 {
            for y in 0..h {
                let mat = if is_gravel(x, y) { gravel } else { stone };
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
        assert_eq!(m.frame_bounds(), Some(([-48, 0, -12], [48, 37, 12])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn solid_to_ground_with_gravel_and_irregular_top() {
        let m = build();
        // Solid down to the ground across the whole run and thickness.
        for x in [-47, -20, -1, 1, 20, 47] {
            assert_ne!(m.at(x, 0, 0), 0, "wall must reach y = 0 at x = {x}");
            assert_ne!(m.at(x, 0, -11), 0);
            assert_ne!(m.at(x, 0, 11), 0);
        }
        // Tallest column (x = −15 and its mirror) reaches y = 36.
        assert_ne!(m.at(-15, 36, 0), 0);
        assert_eq!(m.at(-15, 37, 0), 0);
        // Shorter column (x = −1) stops lower.
        assert_ne!(m.at(-1, 29, 0), 0);
        assert_eq!(m.at(-1, 30, 0), 0);
        // Gravel patches exist somewhere above the base.
        let mut gravel_cells = 0;
        for y in 0..37 {
            for x in -48..0 {
                if m.at(x, y, 0) == Block::Gravel.mat() {
                    gravel_cells += 1;
                }
            }
        }
        assert!(gravel_cells > 0, "expected gravel patches");
        // Stone dominates.
        assert_eq!(m.at(-20, 1, 0), Block::Stone.mat());
    }
}
