//! Chicken coop: a raised 6×8 ft coop on four legs with a gable roof,
//! a door at deck level and a ramp down to the ground, facing +Z.
//!
//! Scale: one cell = one inch. Footprint 72×96 (6×8 ft); floor deck
//! y 24..30 on four 8×8 WoodLog legs; BarnPlank walls y 30..72; gable
//! roof (RoofSlate) ridge 96 (8 ft) with the ridge running along Z;
//! WoodLog door on the +Z gable at deck level; stepped WoodLog ramp
//! from the ground up to the door.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Roof height above cell `x`: ridge 96 at `x = 0`, eave 78 at the
/// wall line `|x| = 36`.
fn roof_h(x: i32) -> i32 {
    96 - ((x as f32 + 0.5).abs() as i32) / 2
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-44, 0, -56], [44, 100, 96], [0.0; 3]);
    standard_palette(&mut m);

    let plank = Block::BarnPlank.mat();
    let wood = Block::WoodLog.mat();
    let slate = Block::RoofSlate.mat();
    let glass = Block::WindowGlass.mat();

    // Four 8×8 legs, ground to the deck underside (y 24).
    for x0 in [-36, 28] {
        for z0 in [-48, 40] {
            m.block([x0, 0, z0], [x0 + 7, 23, z0 + 7], wood);
        }
    }

    // Floor deck y 24..30.
    m.fill([-36, 24, -48], [72, 6, 96], plank);

    // Walls: two-cell-thick ring, y 30..72.
    for y in 30..72 {
        for z in -48..48 {
            for x in -36..36 {
                if !(-34..34).contains(&x) || !(-46..46).contains(&z) {
                    m.set(x, y, z, plank);
                }
            }
        }
    }

    // Gable triangles on the ±Z wall layers, above the eave line.
    for z in [-48, -47, 46, 47] {
        for x in -36..36 {
            for y in 72..roof_h(x) {
                m.set(x, y, z, plank);
            }
        }
    }

    // Door on the +Z gable at deck level.
    for y in 30..58 {
        for x in -8..8 {
            m.set(x, y, 46, wood);
            m.set(x, y, 47, wood);
        }
    }
    // Tiny window on the +Z gable above the door.
    for y in 62..70 {
        for x in [-4, -3, -2, -1, 0, 1, 2, 3] {
            m.set(x, y, 46, glass);
            m.set(x, y, 47, glass);
        }
    }

    // Roof: four-cell slate slab following the pitch, overhanging eight
    // cells on every side.
    for x in -44..44 {
        let h = roof_h(x);
        for z in -56..56 {
            for y in h..h + 4 {
                m.set(x, y, z, slate);
            }
        }
    }

    // Ramp: a solid stepped wedge from the ground (z 88..96) up to the
    // door (z 48..56, deck level). Each step is 8 in deep and drops
    // 5 in; solid to y = 0 so every step is grounded.
    for k in 0..6 {
        m.fill([-12, 0, 48 + 8 * k], [24, 30 - 5 * k, 8], wood);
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
        assert_eq!(m.frame_bounds(), Some(([-44, 0, -56], [44, 100, 96])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn legs_deck_door_and_ramp() {
        let m = build();
        // Leg on the ground.
        assert_eq!(m.at(-32, 2, -44), Block::WoodLog.mat());
        // Deck and hollow interior above it.
        assert_eq!(m.at(0, 26, 0), Block::BarnPlank.mat());
        assert_eq!(m.at(0, 40, 0), 0);
        // Door on the +Z gable at deck level.
        assert_eq!(m.at(0, 40, 47), Block::WoodLog.mat());
        // Roof ridge is slate.
        assert_eq!(m.at(0, 97, 0), Block::RoofSlate.mat());
        // Ramp: lowest step touches the ground, top step meets the deck.
        assert_eq!(m.at(0, 1, 92), Block::WoodLog.mat());
        assert_eq!(m.at(0, 28, 52), Block::WoodLog.mat());
    }
}
