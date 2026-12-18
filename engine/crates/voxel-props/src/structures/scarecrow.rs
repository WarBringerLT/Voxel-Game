//! Scarecrow: a post with crossbar arms, a straw head and a red shirt.
//!
//! Scale: one cell = one inch. WoodLog post 8×8 in, y 0..72; crossbar
//! arms at y 54..60, 60 in wide; StrawBale head 18×18×18 at y 60..78;
//! BarnRed shirt on the post y 30..54; StrawBale hand tufts at the arm
//! ends. Grounded via the post.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-32, 0, -10], [32, 80, 10], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let straw = Block::StrawBale.mat();
    let red = Block::BarnRed.mat();

    // Post: 8×8 in, ground to y 72.
    m.block([-4, 0, -4], [3, 71, 3], wood);

    // Shirt: BarnRed sleeve band on the post, y 30..54.
    m.block([-5, 30, -5], [4, 53, 4], red);

    // Crossbar arms at y 54..60, 60 in wide.
    m.block([-30, 54, -2], [29, 59, 1], wood);

    // Head: StrawBale cube 18×18×18 above the post top.
    m.block([-9, 60, -9], [8, 77, 8], straw);

    // Hand tufts at the arm ends (mirrored: x ↔ −1−x maps [−31,−26] to
    // [25,30]).
    m.block([-31, 48, -3], [-26, 53, 2], straw);
    m.block([25, 48, -3], [30, 53, 2], straw);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-31, 0, -9], [31, 78, 9])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn post_shirt_arms_and_head() {
        let m = build();
        // Post on the ground.
        assert_eq!(m.at(0, 2, 0), Block::WoodLog.mat());
        // Shirt band.
        assert_eq!(m.at(0, 40, 0), Block::BarnRed.mat());
        // Crossbar arm.
        assert_eq!(m.at(-20, 56, 0), Block::WoodLog.mat());
        // Straw head.
        assert_eq!(m.at(0, 70, 0), Block::StrawBale.mat());
        // Hand tuft hangs below the arm end.
        assert_eq!(m.at(-28, 50, 0), Block::StrawBale.mat());
    }
}
