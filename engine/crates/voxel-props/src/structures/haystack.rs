//! Haystack: a 10 ft dia stack tapering to a rounded top, with ripe
//! hay patches and a pole at the apex.
//!
//! Scale: one cell = one inch. Base 120×120 (10 ft dia), eight 12-in
//! bands stepping the radius from 60 down to 18 (y 0..96, 8 ft), a
//! small cap to y 103; CropHay body with CropHayRipe streaks on the
//! +Z face; a WoodLog pole pokes out of the apex.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Stack radius in the 12-in band containing `y`.
fn band_r(y: i32) -> i32 {
    60 - 6 * (y / 12)
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-62, 0, -62], [62, 108, 62], [0.0; 3]);
    standard_palette(&mut m);

    let hay = Block::CropHay.mat();
    let ripe = Block::CropHayRipe.mat();
    let wood = Block::WoodLog.mat();

    // Stepped stack: the radius shrinks 6 in every 12 in of height.
    for y in (0..96).step_by(12) {
        let r = band_r(y);
        m.cylinder_y(y, y + 12, 0.0, 0.0, r as f32, hay);
    }
    // Rounded cap.
    m.cylinder_y(96, 100, 0.0, 0.0, 10.0, hay);
    m.cylinder_y(100, 103, 0.0, 0.0, 5.0, hay);

    // Ripe streaks: deterministic vertical bands on the +Z face,
    // following the taper. Symmetric under x ↔ −1−x.
    for y in (12..84).step_by(24) {
        let r = band_r(y);
        for x in -r..r {
            let c = (x as f32 + 0.5).abs() as i32;
            let z_surf = (((r * r - c * c) as f32).sqrt() - 0.5) as i32;
            if z_surf >= 0 && c.rem_euclid(16) < 8 {
                m.set(x, y, z_surf, ripe);
            }
        }
    }

    // Pole at the apex.
    m.block([-1, 100, -1], [0, 107, 0], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-60, 0, -60], [60, 108, 60])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn taper_patches_and_pole() {
        let m = build();
        // Hay body at the base.
        assert_eq!(m.at(0, 2, 0), Block::CropHay.mat());
        // Taper: empty well off-axis near the top, hay on the axis.
        assert_eq!(m.at(55, 90, 0), 0);
        assert_eq!(m.at(10, 90, 0), Block::CropHay.mat());
        // Ripe streak on the +Z face (y 12 band, radius 54).
        assert_eq!(m.at(0, 12, 53), Block::CropHayRipe.mat());
        // Pole at the apex.
        assert_eq!(m.at(0, 106, 0), Block::WoodLog.mat());
    }
}
