//! Two-story house: a 28×36 ft cream house with a red-tile gable roof, two
//! rows of windows and a slate porch awning, facing +Z.
//!
//! Footprint 336×432 in (28×36 ft), walls 240 tall (20 ft eave), ridge 312
//! (26 ft) — a 3/7 pitch with a 6-cell overhang. The ridge runs along Z, so
//! the gable triangles face ±Z and the door side shows the classic triangle.
//! Symmetric about x = 0: the x < 0 half is authored, then
//! [`VoxelModel::mirror_frame_x`] fills the other side.
//!
//! Roof pattern (same as the outhouse): the gable triangle fills the wall
//! layers *below* the roof slab; the 5-cell slab sits *on top* of it — never
//! overwrite the slab with wall material.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Wall top (eave line), inches.
const EAVE: i32 = 240;
/// Ridge height at `x = 0`, inches.
const RIDGE: i32 = 312;
/// Roof height above cell `x`: 3/7 pitch from the ridge down to the eave at
/// the wall edge (`|x| = 168`), continuing gently to the overhang edge.
fn roof_h(x: i32) -> i32 {
    RIDGE - (x.abs() * 3) / 7
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-174, 0, -222], [174, 320, 236], [0.0; 3]);
    standard_palette(&mut m);

    let cream = Block::HouseCream.mat();
    let tile = Block::RoofTileRed.mat();
    let slate = Block::RoofSlate.mat();
    let white = Block::PaintWhite.mat();
    let wood = Block::WoodLog.mat();
    let glass = Block::WindowGlass.mat();

    // Walls: two-cell-thick ring, 240 tall, hollow inside. Only the x < 0
    // half is authored; the mirror fills the east side.
    for y in 0..EAVE {
        for z in -216..216 {
            for x in -168..0 {
                if x < -166 || !(-214..214).contains(&z) {
                    m.set(x, y, z, cream);
                }
            }
        }
    }

    // PaintWhite corner trim: 2×2 posts replacing the wall corners.
    m.fill([-168, 0, -216], [2, EAVE, 2], white);
    m.fill([-168, 0, 214], [2, EAVE, 2], white);

    // Gable ends: triangular wall faces above the walls, in the ±Z wall
    // layers (the ridge runs along Z, so the gable faces the door).
    for z in [-216, -215, 214, 215] {
        for x in -168..0 {
            for y in EAVE..roof_h(x) {
                m.set(x, y, z, cream);
            }
        }
    }

    // Roof: five-cell slab following the pitch, overhanging six cells on
    // every side. Sits on top of the gable triangles, never inside them.
    for x in -174..0 {
        let h = roof_h(x);
        for z in -222..222 {
            for y in h..h + 5 {
                m.set(x, y, z, tile);
            }
        }
    }

    // Door: flush WoodLog panel centred on the +Z wall.
    for y in 0..84 {
        for x in -12..0 {
            m.set(x, y, 214, wood);
            m.set(x, y, 215, wood);
        }
    }

    // Porch: four WoodLog posts (the x < 0 pair is mirrored east) under a
    // low RoofSlate awning.
    for z in 222..230 {
        for x in -56..-48 {
            for y in 0..96 {
                m.set(x, y, z, wood);
            }
        }
        for x in -128..-120 {
            for y in 0..96 {
                m.set(x, y, z, wood);
            }
        }
    }
    for z in 216..232 {
        for x in -132..0 {
            for y in 96..102 {
                m.set(x, y, z, slate);
            }
        }
    }

    // Two rows of front windows (lower y 60..96, upper y 150..186), flush
    // glass in the wall layers; the mirror duplicates them east.
    for y0 in [60, 150] {
        for y in y0..y0 + 36 {
            for x0 in [-52, -132] {
                for x in x0..x0 + 24 {
                    m.set(x, y, 214, glass);
                    m.set(x, y, 215, glass);
                }
            }
        }
    }

    // Side windows: one pair per storey on each side wall.
    for y0 in [60, 150] {
        for y in y0..y0 + 36 {
            for z0 in [-112, -12, 88] {
                for z in z0..z0 + 24 {
                    m.set(-168, y, z, glass);
                    m.set(-167, y, z, glass);
                }
            }
        }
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
        assert_eq!(m.frame_bounds(), Some(([-174, 0, -222], [174, 317, 232])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn door_porch_and_two_window_rows() {
        let m = build();
        // Door panel fills the +Z wall opening, centred.
        assert_eq!(m.at(0, 2, 215), Block::WoodLog.mat());
        // Porch post and slate awning in front of the +Z wall.
        assert_eq!(m.at(-52, 40, 226), Block::WoodLog.mat());
        assert_eq!(m.at(0, 98, 224), Block::RoofSlate.mat());
        // Lower and upper window rows on the front.
        assert_eq!(m.at(-40, 70, 215), Block::WindowGlass.mat());
        assert_eq!(m.at(-40, 160, 215), Block::WindowGlass.mat());
        // Side window glass.
        assert_eq!(m.at(-168, 70, 0), Block::WindowGlass.mat());
        // PaintWhite corner trim.
        assert_eq!(m.at(-167, 2, -215), Block::PaintWhite.mat());
        // Walls are cream, interior hollow.
        assert_eq!(m.at(-167, 2, 0), Block::HouseCream.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // Gable face above the eave is cream; roof slab is tile on top.
        assert_eq!(m.at(0, 260, 215), Block::HouseCream.mat());
        assert_eq!(m.at(0, 314, 0), Block::RoofTileRed.mat());
    }
}
