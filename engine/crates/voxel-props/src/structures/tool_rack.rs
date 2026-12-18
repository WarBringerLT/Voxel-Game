//! Tool rack: a 6 ft post-and-bar garden rack holding three tools.
//!
//! Two 8×8 in WoodLog posts at x = ±30 rise to y = 72 (6 ft), braced by
//! two crossbars at y = 40 and y = 64 spanning between them. Three tool
//! silhouettes hang from the bars, heads down (the pose convention): a
//! shovel, a rake and a pitchfork, each hooked over the lower bar so its
//! shaft passes through the bar cells and its head hangs below.
//!
//! Footprint ≈ 68 × 16 in, height 72 in = 6 ft. The posts and bars are
//! symmetric about x = 0, but the three tool silhouettes are not (a
//! shovel is not a pitchfork), so the model as a whole is asymmetric.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-34, 0, -8], [34, 72, 8], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let metal = Block::MetalGray.mat();

    // Posts: 8×8 in at x = ±30, up to y = 72.
    m.fill([-34, 0, -4], [8, 72, 8], wood);
    m.fill([26, 0, -4], [8, 72, 8], wood);

    // Crossbars at y = 40 and y = 64, spanning post to post.
    for y in [40, 64] {
        m.fill([-30, y, -2], [60, 4, 4], wood);
    }

    // Shovel at x = -16: shaft through the lower bar, blade at the bottom.
    m.fill([-18, 4, -1], [4, 58, 2], wood); // shaft y 4..62
    m.fill([-22, 0, -1], [12, 4, 2], metal); // blade y 0..4
    m.fill([-20, 4, -1], [8, 4, 2], metal); // socket y 4..8

    // Rake at x = 0: shaft through both bars, tine bar at the bottom.
    m.fill([-2, 8, -1], [4, 60, 2], wood); // shaft y 8..68
    m.fill([-12, 4, -1], [24, 4, 2], metal); // head bar y 4..8
    for x in [-10, -4, 3, 9] {
        m.fill([x, 0, 0], [1, 4, 1], metal); // tines y 0..4
    }

    // Pitchfork at x = +16: shaft through the lower bar, tines at the
    // bottom.
    m.fill([14, 4, -1], [4, 58, 2], wood); // shaft y 4..62
    m.fill([10, 8, -1], [12, 4, 2], metal); // head bar y 8..12
    for x in [11, 15, 19] {
        m.fill([x, 0, 0], [1, 8, 1], metal); // tines y 0..8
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
        assert_eq!(m.frame_bounds(), Some(([-34, 0, -4], [34, 72, 4])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        // NOTE: no assert_symmetric_x — the posts and bars are symmetric,
        // but the shovel and pitchfork silhouettes are not mirror images.
    }

    #[test]
    fn three_tools_hang_from_the_bars_heads_down() {
        let m = build();
        // Posts and bars are wood.
        assert_eq!(m.at(-30, 60, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 42, 0), Block::WoodLog.mat());
        // Every tool head touches the ground.
        assert_eq!(m.at(-16, 0, 0), Block::MetalGray.mat()); // shovel blade
        assert_eq!(m.at(-10, 0, 0), Block::MetalGray.mat()); // rake tine
        assert_eq!(m.at(11, 0, 0), Block::MetalGray.mat()); // fork tine
        // Shafts pass through the lower bar (bar cells at y 40..43 are
        // wood; the shafts are wood too, so check they exist above it).
        assert_eq!(m.at(-16, 50, 0), Block::WoodLog.mat());
        assert_eq!(m.at(0, 50, 0), Block::WoodLog.mat());
        assert_eq!(m.at(16, 50, 0), Block::WoodLog.mat());
        // Tines hang below their head bar (bar is y 8..11, tines y 0..7).
        assert_eq!(m.at(11, 6, 0), Block::MetalGray.mat());
        assert_eq!(m.at(12, 6, 0), 0);
    }
}
