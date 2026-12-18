//! Market stall: a 12×8 ft striped awning over a produce counter, facing +Z.
//!
//! Footprint 144×96 in (12×8 ft). Four 8×8 in WoodLog posts carry the
//! awning to y 96 (8 ft); the awning slab is y 96..104 with BarnRed and
//! PaintWhite stripes alternating every 12 in along X. A WoodLog counter
//! slab (y 36..42) runs across the +Z side on legs, with small boxes of
//! PumpkinOrange, CropCarrot and FlowerRed produce on top (two mirrored
//! pairs plus a centred box). Symmetric about x = 0; grounded through the
//! four posts.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-76, 0, -52], [76, 108, 52], [0.0; 3]);
    standard_palette(&mut m);

    let wood = Block::WoodLog.mat();
    let red = Block::BarnRed.mat();
    let white = Block::PaintWhite.mat();

    // Four corner posts, 8×8 in, y 0..96.
    for x0 in [-72, 64] {
        for z0 in [-48, 40] {
            m.fill([x0, 0, z0], [8, 96, 8], wood);
        }
    }

    // Awning slab, y 96..104: BarnRed/PaintWhite stripes alternating every
    // 12 in along X, spanning the full footprint plus a 4-cell overhang.
    // Stripes are centred on the mirror plane (x ↔ −1−x) by shifting the
    // phase 6 cells, so the pattern is symmetric.
    for x in -76i32..76 {
        let stripe = if ((x + 6).div_euclid(12) & 1) == 0 {
            red
        } else {
            white
        };
        m.fill([x, 96, -52], [1, 8, 104], stripe);
    }

    // Counter: WoodLog slab across the +Z side, y 36..42, on three legs.
    // Leg positions are mirror-symmetric about x = 0 (cell x ↔ −1−x):
    // −60..−53 ↔ 52..59, and the centre leg −4..3 is self-symmetric.
    m.fill([-64, 36, 32], [128, 6, 16], wood);
    for x0 in [-60, -4, 52] {
        m.fill([x0, 0, 36], [8, 36, 8], wood);
    }

    // Produce boxes on the counter: 12×12 in, 8 in tall. Two mirrored
    // pairs plus one box centred on the mirror plane (x −6..5), so the
    // layout is symmetric about x = 0.
    m.fill([-56, 42, 34], [12, 8, 12], Block::PumpkinOrange.mat());
    m.fill([44, 42, 34], [12, 8, 12], Block::PumpkinOrange.mat());
    m.fill([-28, 42, 34], [12, 8, 12], Block::CropCarrot.mat());
    m.fill([16, 42, 34], [12, 8, 12], Block::CropCarrot.mat());
    m.fill([-6, 42, 34], [12, 8, 12], Block::FlowerRed.mat());

    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks;

    #[test]
    fn bounds_and_shared_checks() {
        let m = build();
        assert_eq!(m.frame_bounds(), Some(([-76, 0, -52], [76, 104, 52])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn posts_counter_and_stripe_alternation() {
        let m = build();
        // Corner posts reach the awning.
        assert_eq!(m.at(-68, 40, -44), Block::WoodLog.mat());
        assert_eq!(m.at(68, 40, 44), Block::WoodLog.mat());
        // Counter slab and a leg.
        assert_eq!(m.at(0, 38, 40), Block::WoodLog.mat());
        assert_eq!(m.at(-56, 10, 40), Block::WoodLog.mat());
        // Produce boxes on the counter: mirrored pairs + centred box.
        assert_eq!(m.at(-50, 45, 40), Block::PumpkinOrange.mat());
        assert_eq!(m.at(50, 45, 40), Block::PumpkinOrange.mat());
        assert_eq!(m.at(-22, 45, 40), Block::CropCarrot.mat());
        assert_eq!(m.at(22, 45, 40), Block::CropCarrot.mat());
        assert_eq!(m.at(0, 45, 40), Block::FlowerRed.mat());
        // Awning stripes alternate every 12 in along X.
        assert_eq!(m.at(0, 100, 0), Block::BarnRed.mat());
        assert_eq!(m.at(12, 100, 0), Block::PaintWhite.mat());
        assert_eq!(m.at(24, 100, 0), Block::BarnRed.mat());
        assert_eq!(m.at(-12, 100, 0), Block::PaintWhite.mat());
    }
}
