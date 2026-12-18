//! Well: a 6×6 ft square stone well with a timber gable roof and a
//! bucket hanging from a crossbar, facing +Z.
//!
//! Scale: one cell = one inch. Footprint 72×72 (6 ft), stone ring 36 tall
//! (3 ft) with a 48×48 (4 ft) hollow interior, four 6×6 WoodLog corner
//! posts to y 108, gable roof (RoofSlate slab, ridge along X) with the
//! ridge at 132 (11 ft). A WoodLog crossbar runs along X at y 96 between
//! the gable ends, and a bucket box hangs from it on a short hanger.

use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::palette::standard_palette;

/// Top of the stone ring / bottom of the corner posts.
const RING_TOP: i32 = 36;
/// Top of the corner posts and the base line of the gable ends.
const POST_TOP: i32 = 108;
/// Roof height above cell `z`: ridge 132 at `z = 0`, eaves 108 at the
/// post line `|z| = 36` (2/3 pitch). `d` is the distance from the ridge.
fn roof_h(z: i32) -> i32 {
    132 - ((z as f32 + 0.5).abs() as i32 * 2) / 3
}

pub fn build() -> VoxelModel {
    let mut m = VoxelModel::framed([-42, 0, -42], [42, 140, 42], [0.0; 3]);
    standard_palette(&mut m);

    let stone = Block::Stone.mat();
    let wood = Block::WoodLog.mat();
    let slate = Block::RoofSlate.mat();

    // Stone ring: 72×72 outer, 48×48 hollow interior, 36 tall.
    for y in 0..RING_TOP {
        for z in -36..36 {
            for x in -36..36 {
                if !(-24..24).contains(&x) || !(-24..24).contains(&z) {
                    m.set(x, y, z, stone);
                }
            }
        }
    }

    // Four 6×6 corner posts, ring top to y 108.
    for x0 in [-36, 30] {
        for z0 in [-36, 30] {
            m.block([x0, RING_TOP, z0], [x0 + 5, POST_TOP - 1, z0 + 5], wood);
        }
    }

    // Gable ends: wedges at the ±X post layers, base y 96 (below the
    // crossbar) up to the roof slab. The ridge runs along X, so these
    // face east/west; they also carry the crossbar.
    for x in -36..36 {
        if (-30..30).contains(&x) {
            continue; // only the ±X post layers carry the gable ends
        }
        for z in -36..36 {
            for y in 96..roof_h(z) {
                m.set(x, y, z, wood);
            }
        }
    }

    // Crossbar along X at y 96, spanning between the gable ends.
    m.cylinder_x(-36, 36, 96.5, 0.5, 4.0, wood);

    // Bucket: 16×16×16 box hanging from the crossbar on a 2×2 hanger.
    m.block([-8, 60, -8], [7, 75, 7], wood);
    m.block([-1, 76, -1], [0, 91, 0], wood);

    // Roof: four-cell slate slab following the pitch, overhanging four
    // cells on every side. Sits on top of the gable wedges.
    for z in -40..40 {
        let h = roof_h(z);
        for x in -40..40 {
            for y in h..h + 4 {
                m.set(x, y, z, slate);
            }
        }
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
        assert_eq!(m.frame_bounds(), Some(([-40, 0, -40], [40, 136, 40])));
        checks::assert_grounded(&m);
        checks::assert_valid_palette(&m);
        // Symmetric about x = 0 (posts, gable ends and roof are mirrored).
        checks::assert_symmetric_x(&m);
    }

    #[test]
    fn bucket_hangs_from_the_crossbar() {
        let m = build();
        // Stone ring wall and hollow interior.
        assert_eq!(m.at(0, 2, 35), Block::Stone.mat());
        assert_eq!(m.at(0, 2, 0), 0);
        // Corner post.
        assert_eq!(m.at(-33, 60, -33), Block::WoodLog.mat());
        // Crossbar between the gable ends.
        assert_eq!(m.at(0, 96, 0), Block::WoodLog.mat());
        // Hanger connects the bucket to the crossbar.
        assert_eq!(m.at(0, 84, 0), Block::WoodLog.mat());
        // Bucket box hangs below.
        assert_eq!(m.at(0, 68, 0), Block::WoodLog.mat());
        // Ridge slab is slate; gable end is wood.
        assert_eq!(m.at(0, 132, 0), Block::RoofSlate.mat());
        assert_eq!(m.at(-33, 110, 0), Block::WoodLog.mat());
    }
}
