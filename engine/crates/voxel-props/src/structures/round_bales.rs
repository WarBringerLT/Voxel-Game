//! Round bales: three hay bales lying on their sides — two on the
//! ground, one resting on top between them.
//!
//! Scale: one cell = one inch. Each bale is a cylinder along X, radius
//! 30 (5 ft), length 72 (6 ft). The two ground bales sit at z = ±32;
//! the top bale rests in the valley between them at y ≈ 52.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-38, 0, -64], [38, 84, 64], [0.0; 3]);
    standard_palette(&mut m);

    let bale = Block::CropHayRipe.mat();

    // Two ground bales, axis along X, centres z = ±32, y = 30.
    m.cylinder_x(-36, 36, 30.0, -32.0, 30.0, bale);
    m.cylinder_x(-36, 36, 30.0, 32.0, 30.0, bale);

    // Top bale resting in the valley: centre y 52 so it overlaps both
    // ground bales (centre distance ≈ 28.3 < 60).
    m.cylinder_x(-36, 36, 52.0, 0.0, 30.0, bale);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-36, 0, -62], [36, 82, 62])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn three_bales_resting() {
        let m = build();
        // Ground bale centres.
        assert_eq!(m.at(0, 30, -32), Block::CropHayRipe.mat());
        assert_eq!(m.at(0, 30, 32), Block::CropHayRipe.mat());
        // Top bale in the valley.
        assert_eq!(m.at(0, 52, 0), Block::CropHayRipe.mat());
        // Bales touch the ground.
        assert_eq!(m.at(0, 1, -32), Block::CropHayRipe.mat());
        // Nothing floats above the top bale.
        assert_eq!(m.at(0, 83, 0), 0);
    }
}
