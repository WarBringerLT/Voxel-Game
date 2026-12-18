//! Cottage: a 24×28 ft cream house with a red-tile gable roof, facing +Z.
//!
//! Footprint 288×336 in (24×28 ft), walls 168 tall (14 ft eave), ridge 216
//! (18 ft) — a gentle 1/3 pitch with a 6-cell overhang. The ridge runs along
//! Z, so the gable triangles face ±Z and the door side shows the classic
//! triangle. Symmetric about x = 0: the x < 0 half is authored, then
//! [`VoxelModel::mirror_frame_x`] fills the other side.
//!
//! Roof pattern (same as the outhouse): the gable triangle fills the wall
//! layers *below* the roof slab; the 5-cell slab sits *on top* of it — never
//! overwrite the slab with wall material.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Wall top (eave line), inches.
const EAVE: i32 = 168;
/// Ridge height at `x = 0`, inches.
const RIDGE: i32 = 216;
/// Roof height above cell `x`: 1/3 pitch from the ridge down to the eave at
/// the wall edge (`|x| = 144`), continuing gently to the overhang edge.
fn roof_h(x: i32) -> i32 {
    RIDGE - x.abs() / 3
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-150, 0, -174], [150, 258, 174], [0.0; 3]);
    standard_palette(&mut m);

    let cream = Block::HouseCream.mat();
    let tile = Block::RoofTileRed.mat();
    let white = Block::PaintWhite.mat();
    let wood = Block::WoodLog.mat();
    let glass = Block::WindowGlass.mat();
    let brick = Block::BrickRed.mat();

    // Walls: two-cell-thick ring, 168 tall, hollow inside. Only the x < 0
    // half is authored; the mirror fills the east side.
    for y in 0..EAVE {
        for z in -168..168 {
            for x in -144..0 {
                if x < -142 || !(-166..166).contains(&z) {
                    m.set(x, y, z, cream);
                }
            }
        }
    }

    // Gable ends: triangular wall faces above the walls, in the ±Z wall
    // layers (the ridge runs along Z, so the gable faces the door).
    for z in [-168, -167, 166, 167] {
        for x in -144..0 {
            for y in EAVE..roof_h(x) {
                m.set(x, y, z, cream);
            }
        }
    }

    // Roof: five-cell slab following the pitch, overhanging six cells on
    // every side. Sits on top of the gable triangles, never inside them.
    for x in -150..0 {
        let h = roof_h(x);
        for z in -174..174 {
            for y in h..h + 5 {
                m.set(x, y, z, tile);
            }
        }
    }

    // Door: flush WoodLog panel centred on the +Z wall, PaintWhite trim one
    // cell proud (jamb posts and lintel).
    for y in 0..84 {
        for x in -12..0 {
            m.set(x, y, 166, wood);
            m.set(x, y, 167, wood);
        }
    }
    for y in 0..88 {
        for x in -16..-12 {
            m.set(x, y, 168, white);
        }
    }
    for y in 84..88 {
        for x in -16..0 {
            m.set(x, y, 168, white);
        }
    }

    // Front window flanking the door (mirrored to the other side):
    // WindowGlass in the wall layers, PaintWhite frame one cell proud.
    for y in 60..96 {
        for x in -72..-48 {
            m.set(x, y, 166, glass);
            m.set(x, y, 167, glass);
        }
    }
    for y in 56..100 {
        for x in -76..-44 {
            let in_glass = (-72..-48).contains(&x) && (60..96).contains(&y);
            if !in_glass {
                m.set(x, y, 168, white);
            }
        }
    }

    // Side windows (one per side wall), flush glass in the wall layers.
    for y in 60..96 {
        for z in -12..12 {
            m.set(-144, y, z, glass);
            m.set(-143, y, z, glass);
        }
    }

    // Chimney: BrickRed stack straddling the ridge (mirrored half), rising
    // above the roof with a wider cap. Grounded through the roof and walls.
    for y in 210..252 {
        for z in 24..48 {
            for x in -6..0 {
                m.set(x, y, z, brick);
            }
        }
    }
    for y in 252..258 {
        for z in 20..52 {
            for x in -10..0 {
                m.set(x, y, z, brick);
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
        assert_eq!(m.frame_bounds(), Some(([-150, 0, -174], [150, 258, 174])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn door_windows_and_chimney() {
        let m = build();
        // Door panel fills the +Z wall opening, centred.
        assert_eq!(m.at(0, 2, 167), Block::WoodLog.mat());
        assert_eq!(m.at(-11, 80, 166), Block::WoodLog.mat());
        // PaintWhite trim proud of the wall at the door jamb and lintel.
        assert_eq!(m.at(-14, 40, 168), Block::PaintWhite.mat());
        assert_eq!(m.at(0, 86, 168), Block::PaintWhite.mat());
        // Front window: glass in the wall, white frame proud.
        assert_eq!(m.at(-60, 70, 167), Block::WindowGlass.mat());
        assert_eq!(m.at(-60, 58, 168), Block::PaintWhite.mat());
        // Side window glass.
        assert_eq!(m.at(-144, 70, 0), Block::WindowGlass.mat());
        // Walls are cream, interior hollow.
        assert_eq!(m.at(-143, 2, 0), Block::HouseCream.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // Gable face above the eave is cream; roof slab is tile on top.
        assert_eq!(m.at(0, 200, 167), Block::HouseCream.mat());
        assert_eq!(m.at(0, 218, 0), Block::RoofTileRed.mat());
        // Chimney stack and cap above the ridge.
        assert_eq!(m.at(-3, 240, 30), Block::BrickRed.mat());
        assert_eq!(m.at(-8, 254, 30), Block::BrickRed.mat());
    }
}
