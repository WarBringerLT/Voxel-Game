//! Tool shed: a 12×16 ft log shed with a zinc gable roof, a plank door
//! on the +Z gable end and a small window on each side wall.
//!
//! Scale: one cell = one inch. Footprint 144×192 (12×16 ft), walls 96
//! tall (eave), ridge 120 (10 ft) with the ridge running along Z so the
//! door sits under the gable. RoofZinc slab overhangs 8 cells.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Roof height above cell `x`: ridge 120 at `x = 0`, eave 96 at the
/// wall line `|x| = 72`.
fn roof_h(x: i32) -> i32 {
    120 - ((x as f32 + 0.5).abs() as i32) / 3
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-80, 0, -104], [80, 126, 104], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let plank = Block::BarnPlank.mat();
    let zinc = Block::RoofZinc.mat();
    let glass = Block::WindowGlass.mat();

    // Walls: two-cell-thick ring, 96 tall, hollow inside.
    for y in 0..96 {
        for z in -96..96 {
            for x in -72..72 {
                if !(-70..70).contains(&x) || !(-94..94).contains(&z) {
                    m.set(x, y, z, wood);
                }
            }
        }
    }

    // Gable triangles on the ±Z wall layers, above the eave line.
    for z in [-96, -95, 94, 95] {
        for x in -72..72 {
            for y in 96..roof_h(x) {
                m.set(x, y, z, wood);
            }
        }
    }

    // Plank door with a light frame on the +Z gable.
    for y in 0..72 {
        for x in -18..18 {
            m.set(x, y, 94, plank);
            m.set(x, y, 95, plank);
        }
    }
    for y in 0..76 {
        for x in [-21, -20, -19, 18, 19, 20] {
            m.set(x, y, 94, Block::WoodLight.mat());
            m.set(x, y, 95, Block::WoodLight.mat());
        }
    }
    for x in -21..21 {
        m.set(x, 72, 94, Block::WoodLight.mat());
        m.set(x, 73, 95, Block::WoodLight.mat());
    }

    // Small windows on the side walls.
    for y in 48..72 {
        for z in [-12, -11, -10, -9, 8, 9, 10, 11] {
            m.set(-72, y, z, glass);
            m.set(-71, y, z, glass);
            m.set(70, y, z, glass);
            m.set(71, y, z, glass);
        }
    }

    // Roof: six-cell zinc slab following the pitch, overhanging eight
    // cells on every side. Sits on top of the gable triangles.
    for x in -80..80 {
        let h = roof_h(x);
        for z in -104..104 {
            for y in h..h + 6 {
                m.set(x, y, z, zinc);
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
        assert_eq!(m.frame_bounds(), Some(([-80, 0, -104], [80, 126, 104])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn door_windows_and_roof() {
        let m = build();
        // Log walls, hollow interior.
        assert_eq!(m.at(-71, 2, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // Plank door on the +Z gable.
        assert_eq!(m.at(0, 2, 95), Block::BarnPlank.mat());
        // Light door frame.
        assert_eq!(m.at(-20, 2, 95), Block::WoodLight.mat());
        // Side-wall window.
        assert_eq!(m.at(-72, 60, -10), Block::WindowGlass.mat());
        // Zinc roof at the ridge.
        assert_eq!(m.at(0, 122, 0), Block::RoofZinc.mat());
    }
}
