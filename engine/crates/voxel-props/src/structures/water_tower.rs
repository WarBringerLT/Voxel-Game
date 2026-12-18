//! Water tower: four timber legs carrying a plank tank under a conical
//! slate roof, with a metal spout running out to +Z and down.
//!
//! Scale: one cell = one inch. Legs 12×12 in at ±60 in from the centre,
//! ground to y 260; tank (16 ft dia) y 260..380 with a solid bottom disc
//! and a four-cell shell; conical RoofSlate roof to y 430; MetalGray
//! spout from the tank bottom out to +Z then down. Overall ~36 ft.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-104, 0, -104], [104, 430, 134], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let plank = Block::BarnPlank.mat();
    let slate = Block::RoofSlate.mat();
    let metal = Block::MetalGray.mat();

    // Four 12×12 legs at ±60 in, ground to y 260.
    for x0 in [-66, 54] {
        for z0 in [-66, 54] {
            m.block([x0, 0, z0], [x0 + 11, 259, z0 + 11], wood);
        }
    }

    // Brace ring connecting the legs at y 128..132.
    m.fill([-66, 128, -66], [132, 4, 12], wood);
    m.fill([-66, 128, 54], [132, 4, 12], wood);
    m.fill([-66, 128, -66], [12, 4, 132], wood);
    m.fill([54, 128, -66], [12, 4, 132], wood);

    // Tank: solid bottom disc (the legs land on it) plus a four-cell
    // shell above, y 260..380.
    m.cylinder_y(260, 268, 0.0, 0.0, 96.0, plank);
    m.fill_where([-96, 268, -96], [96, 380, 96], plank, |x, _, z| {
        let r2 = x * x + z * z;
        (91.0 * 91.0..=96.0 * 96.0).contains(&r2)
    });

    // Conical slate roof: five stepped bands, overhanging the tank.
    for (y0, y1, r) in [
        (380, 390, 104.0),
        (390, 400, 84.0),
        (400, 410, 60.0),
        (410, 420, 36.0),
        (420, 430, 14.0),
    ] {
        m.cylinder_y(y0, y1, 0.0, 0.0, r, slate);
    }

    // Spout: horizontal pipe out of the tank's +Z wall, then a vertical
    // drop to y 200.
    m.cylinder_z(90, 132, 0.0, 272.0, 4.0, metal);
    m.cylinder_y(200, 276, 0.0, 130.0, 4.0, metal);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-104, 0, -104], [104, 430, 134])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn legs_tank_roof_and_spout() {
        let m = build();
        // Leg on the ground.
        assert_eq!(m.at(-60, 2, -60), Block::WoodLog.mat());
        // Tank shell and hollow interior.
        assert_eq!(m.at(0, 300, 95), Block::BarnPlank.mat());
        assert_eq!(m.at(0, 300, 0), 0);
        // Solid bottom disc the legs land on.
        assert_eq!(m.at(-60, 264, -60), Block::BarnPlank.mat());
        // Slate roof cone.
        assert_eq!(m.at(0, 385, 0), Block::RoofSlate.mat());
        // Spout: horizontal run and vertical drop.
        assert_eq!(m.at(0, 272, 120), Block::MetalGray.mat());
        assert_eq!(m.at(0, 220, 130), Block::MetalGray.mat());
    }
}
