//! Trough: an open feeding box, 6×2 ft, with a solid bottom and
//! two-cell-thick walls.
//!
//! Scale: one cell = one inch. Footprint 72×24 (6×2 ft), 24 in tall;
//! WoodLog walls, hollow interior, solid bottom at y 0..2.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-38, 0, -14], [38, 26, 14], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();

    // Solid bottom, y 0..2.
    m.fill([-36, 0, -12], [72, 2, 24], wood);

    // Walls: two-cell-thick ring, y 2..24, hollow interior.
    for y in 2..24 {
        for z in -12..12 {
            for x in -36..36 {
                if !(-34..34).contains(&x) || !(-10..10).contains(&z) {
                    m.set(x, y, z, wood);
                }
            }
        }
    }

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-36, 0, -12], [36, 24, 12])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn hollow_box() {
        let m = build();
        // Solid bottom.
        assert_eq!(m.at(0, 1, 0), Block::WoodLog.mat());
        // Wall and hollow interior.
        assert_eq!(m.at(-35, 10, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 10, 0), 0);
        // Open top.
        assert_eq!(m.at(0, 24, 0), 0);
    }
}
