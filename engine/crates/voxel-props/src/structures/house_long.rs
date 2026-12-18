//! Long house: a 48×24 ft cream house with a red-tile gable roof whose ridge
//! runs along X (the long axis), facing +Z.
//!
//! Footprint 576×288 in (48×24 ft), walls 180 tall (15 ft eave), ridge 240
//! (20 ft) — a 1/2 pitch with a 6-cell overhang. The ridge runs along X, so
//! the gable triangles face ±X and the door side shows a long low slope.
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
const EAVE: i32 = 180;
/// Ridge height at `z = 0`, inches.
const RIDGE: i32 = 240;
/// Roof height above cell `z`: 1/2 pitch from the ridge down to the eave at
/// the wall edge (`|z| = 120`), continuing gently to the overhang edge.
fn roof_h(z: i32) -> i32 {
    RIDGE - z.abs() / 2
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-294, 0, -150], [294, 246, 150], [0.0; 3]);
    standard_palette(&mut m);

    let cream = Block::HouseCream.mat();
    let tile = Block::RoofTileRed.mat();
    let white = Block::PaintWhite.mat();
    let wood = Block::WoodLog.mat();
    let glass = Block::WindowGlass.mat();

    // Walls: two-cell-thick ring, 180 tall, hollow inside. Only the x < 0
    // half is authored; the mirror fills the east side.
    for y in 0..EAVE {
        for z in -120..120 {
            for x in -288..0 {
                if x < -286 || !(-118..118).contains(&z) {
                    m.set(x, y, z, cream);
                }
            }
        }
    }

    // PaintWhite corner trim: 2×2 posts replacing the wall corners.
    m.fill([-288, 0, -120], [2, EAVE, 2], white);
    m.fill([-288, 0, 118], [2, EAVE, 2], white);

    // Gable ends: triangular wall faces above the walls, in the ±X wall
    // layers (the ridge runs along X, so the gables face east/west).
    for x in [-288, -287] {
        for z in -120..120 {
            for y in EAVE..roof_h(z) {
                m.set(x, y, z, cream);
            }
        }
    }

    // Roof: five-cell slab following the pitch, overhanging six cells on
    // every side. Sits on top of the gable triangles, never inside them.
    for x in -294..0 {
        for z in -126..126 {
            let h = roof_h(z);
            for y in h..h + 5 {
                m.set(x, y, z, tile);
            }
        }
    }

    // Door: flush WoodLog panel centred on the +Z wall, PaintWhite trim one
    // cell proud (jamb posts and lintel).
    for y in 0..84 {
        for x in -12..0 {
            m.set(x, y, 118, wood);
            m.set(x, y, 119, wood);
        }
    }
    for y in 0..88 {
        for x in -16..-12 {
            m.set(x, y, 120, white);
        }
    }
    for y in 84..88 {
        for x in -16..0 {
            m.set(x, y, 120, white);
        }
    }

    // Three front windows evenly spaced along X (centres −144, 0, +144),
    // above the door line; flush glass with a PaintWhite frame one cell
    // proud. The mirror duplicates the −144 window east.
    for xc in [-144, 0] {
        for y in 100..136 {
            for x in xc - 12..xc + 12 {
                m.set(x, y, 118, glass);
                m.set(x, y, 119, glass);
            }
        }
        for y in 96..140 {
            for x in xc - 16..xc + 16 {
                let in_glass = ((xc - 12)..(xc + 12)).contains(&x) && (100..136).contains(&y);
                if !in_glass {
                    m.set(x, y, 120, white);
                }
            }
        }
    }

    // Side windows (gable ends) and back windows: flush glass only.
    for z0 in [-72, 48] {
        for y in 60..96 {
            for z in z0..z0 + 24 {
                m.set(-288, y, z, glass);
                m.set(-287, y, z, glass);
            }
        }
    }
    for x0 in [-108, -24] {
        for y in 60..96 {
            for x in x0..x0 + 24 {
                m.set(x, y, -120, glass);
                m.set(x, y, -119, glass);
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
        assert_eq!(m.frame_bounds(), Some(([-294, 0, -126], [294, 245, 126])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn door_and_three_front_windows() {
        let m = build();
        // Door panel fills the +Z wall opening, centred.
        assert_eq!(m.at(0, 2, 119), Block::WoodLog.mat());
        // PaintWhite trim proud of the wall at the door jamb and lintel.
        assert_eq!(m.at(-14, 40, 120), Block::PaintWhite.mat());
        // Three front windows: two authored, one mirrored; the centre one
        // sits above the door.
        assert_eq!(m.at(-144, 110, 119), Block::WindowGlass.mat());
        assert_eq!(m.at(0, 110, 119), Block::WindowGlass.mat());
        assert_eq!(m.at(144, 110, 119), Block::WindowGlass.mat());
        assert_eq!(m.at(-144, 98, 120), Block::PaintWhite.mat());
        // Side and back windows.
        assert_eq!(m.at(-288, 70, -60), Block::WindowGlass.mat());
        assert_eq!(m.at(-96, 70, -120), Block::WindowGlass.mat());
        // PaintWhite corner trim.
        assert_eq!(m.at(-287, 2, -119), Block::PaintWhite.mat());
        // Walls are cream, interior hollow.
        assert_eq!(m.at(-287, 2, 0), Block::HouseCream.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // Gable face above the eave is cream; roof slab is tile on top.
        assert_eq!(m.at(-287, 200, 0), Block::HouseCream.mat());
        assert_eq!(m.at(0, 242, 0), Block::RoofTileRed.mat());
    }
}
