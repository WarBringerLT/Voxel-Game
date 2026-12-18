//! Field shed: a 20×30 ft plank shed with a zinc gable roof and a wide
//! sliding door on the +Z gable end.
//!
//! Scale: one cell = one inch. Footprint 240×360 (20×30 ft), walls 120
//! tall (eave), ridge 168 (14 ft) with the ridge running along Z so the
//! door sits under the gable. RoofZinc slab overhangs 8 cells; a
//! MetalGray track runs above the WoodLog sliding-door panel.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Roof height above cell `x`: ridge 168 at `x = 0`, eave 120 at the
/// wall line `|x| = 120`.
fn roof_h(x: i32) -> i32 {
    168 - (((x as f32 + 0.5).abs() as i32) * 2) / 5
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-128, 0, -188], [128, 174, 188], [0.0; 3]);
    standard_palette(&mut m);

    let plank = Block::BarnPlank.mat();
    let wood = Block::WoodLog.mat();
    let zinc = Block::RoofZinc.mat();
    let metal = Block::MetalGray.mat();
    let glass = Block::WindowGlass.mat();

    // Walls: two-cell-thick ring, 120 tall, hollow inside.
    for y in 0..120 {
        for z in -180..180 {
            for x in -120..120 {
                if !(-118..118).contains(&x) || !(-178..178).contains(&z) {
                    m.set(x, y, z, plank);
                }
            }
        }
    }

    // Gable triangles on the ±Z wall layers, above the eave line.
    for z in [-180, -179, 178, 179] {
        for x in -120..120 {
            for y in 120..roof_h(x) {
                m.set(x, y, z, plank);
            }
        }
    }

    // Wide sliding-door panel on the +Z gable.
    for y in 0..96 {
        for x in -60..60 {
            m.set(x, y, 178, wood);
            m.set(x, y, 179, wood);
        }
    }
    // MetalGray track above the panel, one cell proud of the wall.
    for y in 100..104 {
        for x in -72..72 {
            m.set(x, y, 180, metal);
        }
    }

    // Small window in the +Z gable above the door.
    for y in 128..144 {
        for x in -8..8 {
            m.set(x, y, 178, glass);
            m.set(x, y, 179, glass);
        }
    }

    // Roof: six-cell zinc slab following the pitch, overhanging eight
    // cells on every side. Sits on top of the gable triangles.
    for x in -128..128 {
        let h = roof_h(x);
        for z in -188..188 {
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
        assert_eq!(m.frame_bounds(), Some(([-128, 0, -188], [128, 174, 188])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn sliding_door_track_and_roof() {
        let m = build();
        // Plank walls, hollow interior.
        assert_eq!(m.at(-119, 2, 0), Block::BarnPlank.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // WoodLog sliding-door panel on the +Z gable.
        assert_eq!(m.at(0, 2, 179), Block::WoodLog.mat());
        // MetalGray track above the panel.
        assert_eq!(m.at(0, 102, 180), Block::MetalGray.mat());
        // Zinc roof at the ridge.
        assert_eq!(m.at(0, 170, 0), Block::RoofZinc.mat());
        // Window in the gable.
        assert_eq!(m.at(0, 130, 179), Block::WindowGlass.mat());
    }
}
