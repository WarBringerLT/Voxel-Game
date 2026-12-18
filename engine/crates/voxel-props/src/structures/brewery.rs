//! Brewery: a 30×40 ft brick hall with a slate gable roof, a tall brick
//! chimney and barrels by the door, facing +Z.
//!
//! Scale: one cell = one inch. Footprint 360×480 (30×40 ft), walls 200 tall
//! (eave), ridge 320 (26.7 ft) with the ridge running along X so the long
//! +Z side carries the door and windows. The chimney stands on the ground
//! at the east side (asymmetric — no `assert_symmetric_x` here).
//!
//! Roof pattern as in the outhouse: gable triangles fill the ±X wall layers
//! below the slab; the six-cell RoofSlate slab sits on top, overhanging six
//! cells on every side.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Wall top (eave line), inches.
const EAVE: i32 = 200;
/// Roof height above cell `z`: ridge 320 at `z = 0`, eave from |z| ≥ 120.
fn roof_h(z: i32) -> i32 {
    (320 - z.abs()).max(EAVE)
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-196, 0, -256], [216, 488, 282], [0.0; 3]);
    standard_palette(&mut m);

    let brick = Block::BrickRed.mat();
    let slate = Block::RoofSlate.mat();
    let wood = Block::WoodLog.mat();
    let glass = Block::WindowGlass.mat();

    // Walls: two-cell-thick ring, 200 tall, hollow inside.
    for y in 0..EAVE {
        for z in -240..240 {
            for x in -180..180 {
                if !(-178..178).contains(&x) || !(-238..238).contains(&z) {
                    m.set(x, y, z, brick);
                }
            }
        }
    }

    // WoodLog trim band at the eave line.
    for z in -240..240 {
        for x in -180..180 {
            if !(-178..178).contains(&x) || !(-238..238).contains(&z) {
                m.set(x, EAVE - 8, z, wood);
            }
        }
    }

    // Double door + frame on the +Z wall.
    for y in 0..144 {
        for x in -48..48 {
            m.set(x, y, 238, wood);
            m.set(x, y, 239, wood);
        }
    }
    for y in 0..148 {
        for x in [-52, -51, -50, -49, 48, 49, 50, 51] {
            m.set(x, y, 238, wood);
            m.set(x, y, 239, wood);
        }
    }
    for y in 144..148 {
        for x in -52..52 {
            m.set(x, y, 238, wood);
            m.set(x, y, 239, wood);
        }
    }

    // Windows: two on the +Z face flanking the door, two per side wall.
    for y in 80..128 {
        for x in [
            -140, -139, -138, -137, -136, -135, -134, -133, -132, -131, -130, -129, -128, -127,
            -126, -125, -124, -123, -122, -121, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109,
            110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125, 126,
            127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138, 139,
        ] {
            m.set(x, y, 238, glass);
            m.set(x, y, 239, glass);
        }
        for z in [
            -160, -159, -158, -157, -156, -155, -154, -153, -152, -151, -150, -149, -148, -147,
            -146, -145, -144, -143, -142, -141, 120, 121, 122, 123, 124, 125, 126, 127, 128, 129,
            130, 131, 132, 133, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145, 146,
            147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158, 159,
        ] {
            m.set(-180, y, z, glass);
            m.set(-179, y, z, glass);
            m.set(178, y, z, glass);
            m.set(179, y, z, glass);
        }
    }

    // Gable ends: triangular brick faces above the walls on the ±X wall
    // layers (the ridge runs along X, so the gables face east/west).
    for x in [-180, -179, 178, 179] {
        for z in -240..240 {
            for y in EAVE..roof_h(z) {
                m.set(x, y, z, brick);
            }
        }
    }

    // Roof: six-cell slab following the pitch, overhanging six cells.
    for z in -248..248 {
        let h = roof_h(z);
        for x in -188..188 {
            for y in h..h + 6 {
                m.set(x, y, z, slate);
            }
        }
    }

    // Chimney: brick stack on the ground at the east side, wider cap.
    for y in 0..480 {
        for z in -72..-48 {
            for x in 180..204 {
                m.set(x, y, z, brick);
            }
        }
    }
    for y in 470..480 {
        for z in -76..-44 {
            for x in 176..208 {
                m.set(x, y, z, brick);
            }
        }
    }

    // Barrels by the door.
    m.cylinder_y(0, 30, -100.0, 258.0, 16.0, wood);
    m.cylinder_y(0, 30, -60.0, 258.0, 16.0, wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-188, 0, -248], [208, 480, 274])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        // Asymmetric by design: chimney on the east side, barrels by the
        // door — no assert_symmetric_x here.
    }

    #[test]
    fn door_chimney_and_barrels() {
        let m = build();
        // Double door fills the +Z wall opening.
        assert_eq!(m.at(0, 2, 239), Block::WoodLog.mat());
        // Brick walls and slate roof.
        assert_eq!(m.at(-179, 2, 0), Block::BrickRed.mat());
        assert_eq!(m.at(0, 322, 0), Block::RoofSlate.mat());
        // Chimney stands on the ground at the east side.
        assert_eq!(m.at(190, 2, -60), Block::BrickRed.mat());
        assert_eq!(m.at(190, 478, -60), Block::BrickRed.mat());
        // Barrels beside the door.
        assert_eq!(m.at(-100, 10, 258), Block::WoodLog.mat());
        // Interior is hollow.
        assert_eq!(m.at(0, 2, 0), 0);
    }
}
