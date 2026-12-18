//! Windmill (big): a Dutch stone tower with a wooden cap and four static
//! lattice blades in a cross on the +Z face.
//!
//! Scale: one cell = one inch. Tower base 192 in wide (16 ft) tapering to
//! 120 in, body y 0..360 (30 ft), cap to y 410, blade tips at ~y 620
//! (52 ft overall). Blades are static in stage 1; the hub→cap→tower chain
//! keeps them grounded.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Tower half-width at height `y`: 96 at the base, 60 at the top.
fn tower_hw(y: i32) -> i32 {
    96 - y / 10
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-632, 0, -96], [632, 632, 96], [0.0; 3]);
    standard_palette(&mut m);

    let stone = Block::Stone.mat();
    let wood = Block::WoodLog.mat();
    let light = Block::WoodLight.mat();

    // Tower: two-cell-thick ring, tapering with height.
    for y in 0..360 {
        let hw = tower_hw(y);
        for z in -hw..hw {
            for x in -hw..hw {
                if x < -hw + 2 || x >= hw - 2 || z < -hw + 2 || z >= hw - 2 {
                    m.set(x, y, z, stone);
                }
            }
        }
    }

    // Cap: stepped wooden cone over the tower top.
    for y in (360..410).step_by(5) {
        let r = 70 - (y - 360);
        m.cylinder_y(y, y + 5, 0.0, 0.0, r as f32, wood);
    }

    // Hub: wooden drum on the tower's +Z face at blade height.
    m.cylinder_z(56, 70, 0.0, 340.0, 16.0, wood);

    // Blades: four arms in the X-Y plane just in front of the tower, each
    // a WoodLight spar with WoodLog lattice crossbars.
    let z0 = 64;
    let z1 = 70;
    // Up and down spars.
    m.fill([-3, 340, z0], [6, 280, z1 - z0], light);
    m.fill([-3, 60, z0], [6, 280, z1 - z0], light);
    // Left and right spars, running from the hub out to the tips. They
    // start at x = ±3 (just clear of the vertical spars, x −3..2) so the
    // whole cross is one connected piece; the 617-cell spans are exact
    // mirror pairs (x 3..619 ↔ −620..−4).
    m.fill([-620, 337, z0], [617, 6, z1 - z0], light);
    m.fill([3, 337, z0], [617, 6, z1 - z0], light);
    // Lattice crossbars every 24 in along each spar (kept inside the
    // blade tips so nothing is clipped by the frame).
    for y in (364..616).step_by(24) {
        m.fill([-10, y, z0], [20, 4, z1 - z0], wood);
        m.fill([-10, y - 24, z0], [20, 4, z1 - z0], wood);
    }
    for x in (364..616).step_by(24) {
        m.fill([x, 333, z0], [4, 14, z1 - z0], wood);
        m.fill([-x - 4, 333, z0], [4, 14, z1 - z0], wood);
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
        // Blade tips set the x/y reach; the 192-in tower base sets the z
        // reach.
        assert_eq!(m.frame_bounds(), Some(([-620, 0, -96], [620, 620, 96])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn blade_cross_and_tower() {
        let m = build();
        // Blade tips on the cross.
        assert_eq!(m.at(0, 618, 66), Block::WoodLight.mat());
        assert_eq!(m.at(0, 62, 66), Block::WoodLight.mat());
        assert_eq!(m.at(618, 340, 66), Block::WoodLight.mat());
        assert_eq!(m.at(-618, 340, 66), Block::WoodLight.mat());
        // Hub drum: at z 58 it sits inside the tower's hollow (the wall
        // is at z 60..61) and clear of the blade spars (z 64..69).
        assert_eq!(m.at(0, 340, 58), Block::WoodLog.mat());
        // Stone tower wall on the ground (the −Z wall of the ring).
        assert_eq!(m.at(0, 2, -95), Block::Stone.mat());
    }
}
