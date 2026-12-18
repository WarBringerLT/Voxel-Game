//! Silo: a 12 ft dia concrete tower with metal band rings, a stepped
//! metal dome and a grate door at the base, facing +Z.
//!
//! Scale: one cell = one inch. Body radius 72 (12 ft dia), y 0..480
//! (40 ft) as a five-cell shell; MetalGray bands every 96 in; stepped
//! dome to y 516; SiloGrate door patch 24×36 in at the base on +Z.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-74, 0, -74], [74, 516, 74], [0.0; 3]);
    standard_palette(&mut m);

    let concrete = Block::ConcreteSilo.mat();
    let metal = Block::MetalGray.mat();
    let grate = Block::SiloGrate.mat();

    // Body: five-cell shell, y 0..480.
    m.fill_where([-72, 0, -72], [72, 480, 72], concrete, |x, _, z| {
        let r2 = x * x + z * z;
        (67.0 * 67.0..=72.0 * 72.0).contains(&r2)
    });

    // Metal band rings, two cells tall, every 96 in.
    for y in [96, 192, 288, 384] {
        m.cylinder_y(y, y + 2, 0.0, 0.0, 74.0, metal);
    }

    // Stepped metal dome.
    m.cylinder_y(480, 492, 0.0, 0.0, 70.0, metal);
    m.cylinder_y(492, 504, 0.0, 0.0, 50.0, metal);
    m.cylinder_y(504, 516, 0.0, 0.0, 26.0, metal);

    // Grate door: recolor the outermost shell cell on +Z, 24 wide × 36
    // tall, following the curve.
    for x in -12..12 {
        let z_surf = ((72.0 * 72.0 - (x as f32 + 0.5) * (x as f32 + 0.5)).sqrt() - 0.5) as i32;
        for y in 0..36 {
            m.set(x, y, z_surf, grate);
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
        assert_eq!(m.frame_bounds(), Some(([-74, 0, -74], [74, 516, 74])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn shell_bands_dome_and_door() {
        let m = build();
        // Concrete shell (above the door patch) and hollow interior.
        assert_eq!(m.at(0, 40, 71), Block::ConcreteSilo.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // Metal band ring.
        assert_eq!(m.at(0, 97, 73), Block::MetalGray.mat());
        // Stepped dome.
        assert_eq!(m.at(0, 485, 0), Block::MetalGray.mat());
        // Grate door on the +Z base.
        assert_eq!(m.at(0, 10, 71), Block::SiloGrate.mat());
    }
}
