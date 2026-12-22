//! Log pile: a 6 ft firewood stack, 72 in long × 48 in deep × 32 in tall.
//!
//! Nine WoodLog cylinders lie along X (radius 6, length 72), stacked in a
//! pyramid: four on the ground, three in the middle, two on top. The log
//! ends face ±Z, so the front and back views show log-end circles; the
//! west and east views show the full log lengths. Symmetric about x = 0.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-36, 0, -24], [36, 32, 24], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();

    // Pyramid: four bottom logs (centres y = 6, z = -18 / -6 / 6 / 18),
    // three middle (y = 16), two top (y = 26). Rows are spaced 10 apart
    // with the upper row nested 6 in sideways, so each log rests on the
    // row below through face-connected cells — nothing floats. Cylinder
    // centres use half-cell offsets so the stack sits symmetrically on
    // the ground.
    for z in [-18.0, -6.0, 6.0, 18.0] {
        m.cylinder_x(-36, 36, 6.0, z, 6.0, wood);
    }
    for z in [-12.0, 0.0, 12.0] {
        m.cylinder_x(-36, 36, 16.0, z, 6.0, wood);
    }
    for z in [-6.0, 6.0] {
        m.cylinder_x(-36, 36, 26.0, z, 6.0, wood);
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
        assert_eq!(m.frame_bounds(), Some(([-36, 0, -24], [36, 32, 24])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn nine_logs_stacked_four_three_two() {
        let m = build();
        // Bottom row: four logs touch the ground.
        for z in [-18, -6, 6, 18] {
            assert_eq!(m.at(0, 0, z), Block::WoodLog.mat(), "bottom log at z {z}");
        }
        // Middle and top rows exist above the bottom row.
        assert_eq!(m.at(0, 16, -12), Block::WoodLog.mat());
        assert_eq!(m.at(0, 16, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 16, 12), Block::WoodLog.mat());
        assert_eq!(m.at(0, 26, -6), Block::WoodLog.mat());
        assert_eq!(m.at(0, 26, 6), Block::WoodLog.mat());
        // Nothing floats above the top row.
        assert_eq!(m.at(0, 32, 0), 0);
        // Log ends show as circles: the pile is 48 deep at the ground.
        assert_eq!(m.at(0, 0, -19), Block::WoodLog.mat());
        assert_eq!(m.at(0, 0, 19), Block::WoodLog.mat());
    }
}
