//! Barn: a 40×60 ft red barn with a gable roof, facing +Z.
//!
//! Footprint 480×720 in (40 ft × 60 ft), walls 271 tall (eave ≈ 23 ft,
//! matching the game farmstead barn), ridge 384 (32 ft) with a 6-cell
//! RoofTileRed slab overhanging 12 cells on every side. The ridge runs
//! along Z, so the gable triangles face ±Z and the door side shows the
//! classic triangle.
//!
//! The +Z gable carries a 120×160 (10 ft × 13 ft) WoodLog double door
//! with a WoodLight centre seam and PaintWhite trim around the doorway,
//! plus a small framed hayloft door at y 200. PaintWhite barge boards
//! edge the gable rakes; WindowGlass windows line the side walls.
//!
//! Symmetric about x = 0: authored on the x < 0 half, then mirrored.
//!
//! Roof pattern (same as the farmstead `Roof` in voxel-walkable-map):
//! the gable triangle fills the wall layers *below* the roof slab, and
//! the slab sits *on top of it* — never overwrite the slab.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Wall top (eave line), inches — matches the game farmstead barn.
const EAVE: i32 = 271;
/// Ridge height above cell `x`: linear pitch from the eave at the
/// overhang edge to the ridge at `x = 0`. `d` is the distance from the
/// ridge plane; the formula is symmetric under `x ↔ −1 − x`.
const RIDGE: i32 = 384;
const RISE: i32 = RIDGE - EAVE;
const HALF_SPAN: i32 = 240 + 12; // wall half-span + overhang
fn roof_h(x: i32) -> i32 {
    let d = ((2 * x + 1).abs()) / 2;
    EAVE + RISE * (HALF_SPAN - d).max(0) / HALF_SPAN
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-252, 0, -372], [252, 392, 372], [0.0; 3]);
    standard_palette(&mut m);

    let red = Block::BarnRed.mat();
    let white = Block::PaintWhite.mat();
    let wood = Block::WoodLog.mat();
    let light = Block::WoodLight.mat();
    let glass = Block::WindowGlass.mat();
    let roof = Block::RoofTileRed.mat();

    // Walls: two-cell-thick BarnRed ring, hollow inside, 271 tall.
    m.fill([-240, 0, -360], [480, EAVE, 2], red); // south
    m.fill([-240, 0, 358], [480, EAVE, 2], red); // north (door side)
    m.fill([-240, 0, -358], [2, EAVE, 716], red); // west
    m.fill([238, 0, -358], [2, EAVE, 716], red); // east

    // Big double doors on the +Z gable: 120 wide × 160 tall, flush in
    // the wall, with a lighter-wood seam between the two leaves.
    m.fill([-60, 0, 358], [60, 160, 2], wood);
    m.fill([-1, 0, 358], [1, 160, 2], light);

    // PaintWhite trim around the doorway: jambs and lintel.
    m.fill([-72, 0, 358], [12, 172, 2], white);
    m.fill([-60, 160, 358], [60, 12, 2], white);

    // Small hayloft door above the main doors, framed in white.
    m.fill([-24, 194, 358], [24, 56, 2], white);
    m.fill([-18, 200, 358], [18, 44, 2], wood);

    // Windows on the side walls: white frame, glass pane, flush.
    for zc in [-270, -90, 90, 270] {
        m.fill([-240, 144, zc - 18], [2, 48, 36], white);
        m.fill([-240, 150, zc - 12], [2, 36, 24], glass);
    }

    // Gable triangles: fill the wall layers above the eave, up to the
    // roof pitch. PaintWhite barge boards edge the sloping rakes.
    for z in [-360, 358] {
        for x in -240..0 {
            let h = roof_h(x);
            for y in EAVE..h {
                m.set(x, y, z, red);
                m.set(x, y, z + 1, red);
            }
            for y in (h - 3).max(EAVE)..h {
                m.set(x, y, z, white);
                m.set(x, y, z + 1, white);
            }
        }
    }

    // Roof: six-cell RoofTileRed slab following the pitch, overhanging
    // twelve cells on every side. Sits on top of the gable triangles.
    for x in -252..0 {
        let h = roof_h(x);
        for z in -372..372 {
            for y in h..h + 6 {
                m.set(x, y, z, roof);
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
        // Roof overhang reaches ±252 / ±372; slab top is ridge + 6.
        assert_eq!(m.frame_bounds(), Some(([-252, 0, -372], [252, 390, 372])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn double_doors_hayloft_and_roof_read_correctly() {
        let m = build();
        // Double doors fill the +Z wall opening; lighter seam between leaves.
        assert_eq!(m.at(-2, 2, 359), Block::WoodLog.mat());
        assert_eq!(m.at(0, 2, 359), Block::WoodLight.mat());
        // White trim frames the doorway.
        assert_eq!(m.at(-66, 2, 359), Block::PaintWhite.mat());
        assert_eq!(m.at(0, 166, 359), Block::PaintWhite.mat());
        // Hayloft door above the main doors.
        assert_eq!(m.at(0, 220, 359), Block::WoodLog.mat());
        // Gable face is red below the rake; the rake edge is white.
        assert_eq!(m.at(0, 300, 359), Block::BarnRed.mat());
        assert_eq!(m.at(0, 383, 359), Block::PaintWhite.mat());
        // Roof slab is tile red above the ridge.
        assert_eq!(m.at(0, 385, 0), Block::RoofTileRed.mat());
        // Side-wall window is glass in a white frame.
        assert_eq!(m.at(-239, 168, 90), Block::WindowGlass.mat());
        assert_eq!(m.at(-239, 146, 90), Block::PaintWhite.mat());
        // Overhang corner stays roof (slab starts at roof_h(-251) = 271).
        assert_eq!(m.at(-251, 272, -371), Block::RoofTileRed.mat());
    }
}
