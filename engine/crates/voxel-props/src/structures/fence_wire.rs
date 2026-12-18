//! Wire fence: an 8 ft (96 in) segment, 4 ft (48 in) tall.
//!
//! Two 6×6 in metal posts at the ends carry three 1-cell-thick metal wire
//! lines at y 14, 28 and 42, spanning the full 96 in and attached to the
//! posts. The end posts reach x = ±48, so consecutive stamps tile with no
//! gap.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Wire heights, inches.
const WIRE_YS: [i32; 3] = [14, 28, 42];

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-48, 0, -3], [48, 48, 3], [0.0; 3]);
    standard_palette(&mut m);

    let metal = Block::MetalGray.mat();

    // End posts: 6×6 in, 48 tall (left half authored, mirrored).
    m.fill([-48, 0, -3], [6, 48, 6], metal);

    // Three wires spanning the full 96 in, one cell thick, centred in the
    // posts so they attach on both sides.
    for y in WIRE_YS {
        m.fill([-48, y, 0], [96, 1, 1], metal);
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
        assert_eq!(m.frame_bounds(), Some(([-48, 0, -3], [48, 48, 3])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn posts_at_ends_and_three_wires_span_full_length() {
        let m = build();
        // 6×6 posts at both ends.
        assert_eq!(m.at(-45, 2, 0), Block::MetalGray.mat());
        assert_eq!(m.at(45, 2, 0), Block::MetalGray.mat());
        assert_eq!(m.at(-45, 47, 0), Block::MetalGray.mat());
        // Exactly three wire rows at mid-span (x = −20, z = 0).
        let rows: Vec<i32> = (0..48).filter(|y| m.at(-20, *y, 0) != 0).collect();
        assert_eq!(rows, vec![14, 28, 42]);
        // Wires span the full length (checked just inside each post).
        assert_eq!(m.at(-39, 14, 0), Block::MetalGray.mat());
        assert_eq!(m.at(39, 28, 0), Block::MetalGray.mat());
        assert_eq!(m.at(39, 42, 0), Block::MetalGray.mat());
        // Nothing between the wires.
        assert_eq!(m.at(-20, 20, 0), 0);
        assert_eq!(m.at(-20, 35, 0), 0);
    }
}
