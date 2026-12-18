//! Outhouse: a 4×4 ft plank hut with a slate gable roof, facing +Z.
//!
//! Reference structure — copy this file's shape for new structures:
//! `build() -> VoxelModel`, palette from [`crate::standard_palette`],
//! walls/roof/door as small loops, and tests that run the shared checks.
//!
//! Scale: one cell = one inch, so real feet are ×12. Footprint 48×48
//! (4 ft), walls 84 tall (7 ft), ridge 114 (9.5 ft), 45° pitch with a
//! 6-cell overhang. The ridge runs along Z, so the gable triangles face
//! ±Z and the door side shows the classic triangle. The door is a flush
//! plank panel, 24 wide × 66 tall (2 ft × 5.5 ft).
//!
//! Roof pattern (same as the farmstead `Roof` in voxel-walkable-map):
//! the gable triangle fills the wall layers *below* the roof slab, and
//! the 6-cell slab sits *on top* of it — never overwrite the slab.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Wall top (eave line), inches.
const EAVE: i32 = 84;
/// Roof height above cell `x`: 45° pitch, ridge 114 at `x = 0`, eave at
/// the overhang edge. `d` is the distance from the ridge plane.
fn roof_h(x: i32) -> i32 {
    (114 - ((x as f32 + 0.5).abs() as i32)).max(EAVE)
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-32, 0, -32], [32, 124, 32], [0.0; 3]);
    standard_palette(&mut m);

    let plank = Block::BarnPlank.mat();
    let slate = Block::RoofSlate.mat();
    let door_mat = Block::WoodLog.mat();

    // Walls: two-cell-thick ring, 84 tall, hollow inside.
    for y in 0..EAVE {
        for z in -24..24 {
            for x in -24..24 {
                if !(-22..22).contains(&x) || !(-22..22).contains(&z) {
                    m.set(x, y, z, plank);
                }
            }
        }
    }

    // Door: flush panel in the +Z wall opening.
    for y in 0..66 {
        for x in -12..12 {
            m.set(x, y, 22, door_mat);
            m.set(x, y, 23, door_mat);
        }
    }

    // Gable ends: triangular wall faces above the walls, in the ±Z wall
    // layers (the ridge runs along Z, so the gable faces the door).
    for z in [-24, -23, 22, 23] {
        for x in -24..24 {
            for y in EAVE..roof_h(x) {
                m.set(x, y, z, plank);
            }
        }
    }

    // Roof: six-cell slab following the pitch, overhanging six cells on
    // every side. Sits on top of the gable triangles, never inside them.
    for x in -30..30 {
        let h = roof_h(x);
        for z in -30..30 {
            for y in h..h + 6 {
                m.set(x, y, z, slate);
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
        assert_eq!(m.frame_bounds(), Some(([-30, 0, -30], [30, 120, 30])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn door_faces_north_and_interior_is_hollow() {
        let m = build();
        // Door panel fills the +Z wall opening.
        assert_eq!(m.at(0, 2, 23), Block::WoodLog.mat());
        // Walls are plank.
        assert_eq!(m.at(-23, 2, 0), Block::BarnPlank.mat());
        // Interior is hollow.
        assert_eq!(m.at(0, 2, 0), 0);
        // Roof slab is slate above the ridge; the gable face is plank.
        assert_eq!(m.at(0, 116, 0), Block::RoofSlate.mat());
        assert_eq!(m.at(0, 90, 23), Block::BarnPlank.mat());
        // Overhang corner stays roof (slab starts at roof_h(-29) = 86).
        assert_eq!(m.at(-29, 86, -29), Block::RoofSlate.mat());
    }
}
