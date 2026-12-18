//! Cart: a two-wheel handcart running along X, with a plank bed, low
//! side rails, a metal axle, spoked wheels and two shafts out the +X
//! end.
//!
//! Scale: one cell = one inch. Bed 96×48 (8×4 ft) at y 30..36; axle
//! along Z at y 24; wheels radius 24 (4 ft) at z = ±27 so their
//! bottoms touch the ground; WoodLog shafts extend +X from the bed.
//! Asymmetric (shafts on one end only).

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-50, 0, -32], [82, 50, 32], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let light = Block::WoodLight.mat();
    let metal = Block::MetalGray.mat();

    // Bed: 96×48 plank slab, y 30..36.
    m.fill([-48, 30, -24], [96, 6, 48], wood);
    // Low side rails along the ±Z edges.
    m.fill([-48, 36, -24], [96, 6, 2], wood);
    m.fill([-48, 36, 22], [96, 6, 2], wood);

    // Axle along Z at y 24, plus a post tying it up to the bed.
    m.cylinder_z(-30, 30, 0.0, 24.0, 3.0, metal);
    m.block([-2, 24, -2], [1, 30, 1], wood);

    // Wheels: WoodLight discs, WoodLog spokes, MetalGray rim rings.
    for (z0, z1, z_ring) in [(24, 30, 29), (-30, -24, -30)] {
        m.cylinder_z(z0, z1, 0.0, 24.0, 24.0, light);
        // Spokes: horizontal and vertical crossbars through the hub.
        m.block([-22, 22, z0], [22, 26, z1 - 1], wood);
        m.block([-2, 2, z0], [2, 46, z1 - 1], wood);
        // Rim ring on the outer face.
        m.fill_where([-25, 0, z_ring], [25, 49, z_ring + 1], metal, |x, y, _| {
            let r2 = x * x + (y - 24.0) * (y - 24.0);
            (20.0 * 20.0..=24.0 * 24.0).contains(&r2)
        });
    }

    // Shafts out the +X end of the bed.
    m.block([40, 30, -14], [79, 33, -11], wood);
    m.block([40, 30, 11], [79, 33, 14], wood);

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-48, 0, -30], [80, 48, 30])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        // Asymmetric by design: the shafts run out of the +X end only.
    }

    #[test]
    fn bed_axle_wheels_and_shafts() {
        let m = build();
        // Bed and side rail.
        assert_eq!(m.at(0, 32, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 38, -23), Block::WoodLog.mat());
        // Axle and the post tying it to the bed.
        assert_eq!(m.at(0, 24, 10), Block::MetalGray.mat());
        assert_eq!(m.at(0, 28, 0), Block::WoodLog.mat());
        // Wheel: light disc off-spoke, WoodLog spoke, MetalGray rim.
        assert_eq!(m.at(10, 30, 27), Block::WoodLight.mat());
        assert_eq!(m.at(0, 30, 27), Block::WoodLog.mat());
        assert_eq!(m.at(0, 47, 29), Block::MetalGray.mat());
        // Wheel bottom touches the ground.
        assert_eq!(m.at(0, 1, 27), Block::WoodLight.mat());
        // Shaft out the +X end.
        assert_eq!(m.at(60, 31, -12), Block::WoodLog.mat());
    }
}
