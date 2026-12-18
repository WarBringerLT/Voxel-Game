//! Windmill (small): a farm windpump — tapered plank tower with a metal
//! fan and a tail vane, facing +Z.
//!
//! Scale: one cell = one inch. Tower base 96 in dia (8 ft), y 0..260
//! (21.7 ft); fan hub at y 250 with eight thin MetalGray blades of radius
//! ~90 in; WoodLight tail vane on the −Z side. Overall ~28 ft.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Tower half-width at height `y`: 48 at the base, 22 at the top.
fn tower_hw(y: i32) -> i32 {
    48 - y / 10
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-96, 0, -66], [96, 346, 54], [0.0; 3]);
    standard_palette(&mut m);

    let plank = Block::BarnPlank.mat();
    let metal = Block::MetalGray.mat();
    let light = Block::WoodLight.mat();

    // Tower: two-cell-thick ring, tapering with height.
    for y in 0..260 {
        let hw = tower_hw(y);
        for z in -hw..hw {
            for x in -hw..hw {
                if x < -hw + 2 || x >= hw - 2 || z < -hw + 2 || z >= hw - 2 {
                    m.set(x, y, z, plank);
                }
            }
        }
    }

    // Fan hub on the tower's +Z face.
    m.cylinder_z(18, 30, 0.0, 250.0, 12.0, metal);

    // Eight thin blades in the X-Y plane: four straight boxes braced by a
    // diamond frame joining the blade tips. The frame is stepped 2×2 box
    // chains (step 1, so consecutive boxes share a face) drawn as exact
    // mirror pairs — x ↔ −1−x maps [88−k, 89−k] to [−90+k, −89+k].
    // `line()` would floor-round each diagonal asymmetrically at its tip.
    let z0 = 24;
    let z1 = 26;
    m.fill([-2, 250, z0], [4, 90, z1 - z0], metal);
    m.fill([-2, 160, z0], [4, 90, z1 - z0], metal);
    m.fill([-90, 248, z0], [90, 4, z1 - z0], metal);
    m.fill([0, 248, z0], [90, 4, z1 - z0], metal);
    for k in 0..89i32 {
        // Right↔up and right↔down braces, and their left-side mirrors.
        m.fill([88 - k, 250 + k, z0], [2, 2, z1 - z0], metal);
        m.fill([88 - k, 248 - k, z0], [2, 2, z1 - z0], metal);
        m.fill([-90 + k, 250 + k, z0], [2, 2, z1 - z0], metal);
        m.fill([-90 + k, 248 - k, z0], [2, 2, z1 - z0], metal);
    }

    // Tail: boom from the tower's −Z face out to a vane. A plain box
    // (not `line`) so the 2-cell width sits centred on the mirror plane:
    // x −1..0 maps to itself under x ↔ −1−x.
    m.fill([-1, 249, -44], [2, 2, 22], light);
    m.fill([-1, 240, -60], [2, 20, 16], light);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        // The tower base (96 in dia) is the widest +Z reach; the tail vane
        // is the −Z reach.
        assert_eq!(m.frame_bounds(), Some(([-90, 0, -60], [90, 340, 48])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn fan_and_vane() {
        let m = build();
        // Straight blade tips.
        assert_eq!(m.at(0, 338, 25), Block::MetalGray.mat());
        assert_eq!(m.at(0, 162, 25), Block::MetalGray.mat());
        assert_eq!(m.at(88, 250, 25), Block::MetalGray.mat());
        // Hub on the tower face.
        assert_eq!(m.at(0, 250, 24), Block::MetalGray.mat());
        // Tail vane behind.
        assert_eq!(m.at(0, 250, -58), Block::WoodLight.mat());
    }
}
