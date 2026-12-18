//! Coordinate transforms for prop models.
//!
//! [`VoxelModel`] has no rotate API (only [`mirror_frame_x`]), so placing a
//! structure that must face a different direction rotates it here. A quarter
//! turn about +Y maps `(x, y, z) → (z, y, −x)`; with the authoring default of
//! a building facing +Z, `rot = 0` faces +Z, `1` faces +X, `2` faces −Z and
//! `3` faces −X.
//!
//! [`stamp_rotated`](crate::stamp::stamp_rotated) applies the same rotation
//! while baking a model into the world, which avoids materialising a rotated
//! copy of (sometimes very large) structures. [`rotate_quarter`] is the
//! standalone primitive for callers that need the rotated [`VoxelModel`]
//! itself (hand items, previews).

use voxel_model::VoxelModel;

/// Rotates one authoring-frame point `turns` quarter turns about +Y.
///
/// `turns` is reduced modulo 4, so any `u8` is accepted.
pub(crate) fn rotate_point(x: i32, y: i32, z: i32, turns: u8) -> (i32, i32, i32) {
    let mut p = [x, y, z];
    for _ in 0..(turns % 4) {
        let q = [p[2], p[1], -p[0]];
        p = q;
    }
    (p[0], p[1], p[2])
}

/// Returns `model` rotated `turns` quarter turns about +Y as a fresh model.
///
/// The ground-centre convention is preserved: `y = 0` stays at ground level
/// and the footprint stays centred on the frame origin (a quarter turn about
/// +Y fixes the origin, and the authoring frames are centred on it). The new
/// frame is the tight bounds of the rotated content and the palette is
/// copied.
pub fn rotate_quarter(model: &VoxelModel, turns: u8) -> VoxelModel {
    let turns = turns % 4;
    let (lo, hi) = model.frame_bounds().unwrap_or(([0; 3], [0; 3]));
    // An axis-aligned rotation maps a box onto the box spanned by its
    // rotated corners, so the eight corners give the exact new bounds.
    let mut nlo = [i32::MAX; 3];
    let mut nhi = [i32::MIN; 3];
    for x in [lo[0], hi[0] - 1] {
        for y in [lo[1], hi[1] - 1] {
            for z in [lo[2], hi[2] - 1] {
                let (rx, ry, rz) = rotate_point(x, y, z, turns);
                for (a, v) in [rx, ry, rz].into_iter().enumerate() {
                    nlo[a] = nlo[a].min(v);
                    nhi[a] = nhi[a].max(v);
                }
            }
        }
    }
    let mut out = VoxelModel::framed(nlo, [nhi[0] + 1, nhi[1] + 1, nhi[2] + 1], [0.0; 3]);
    out.palette = model.palette.clone();
    for z in lo[2]..hi[2] {
        for y in lo[1]..hi[1] {
            for x in lo[0]..hi[0] {
                let mat = model.at(x, y, z);
                if mat != 0 {
                    let (rx, ry, rz) = rotate_point(x, y, z, turns);
                    out.set(rx, ry, rz, mat);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, standard_palette};

    /// A one-cell-wide marker at +Z (the "door") on a 3×3×3 pad, so the
    /// quarter-turn direction is unambiguous.
    fn marker() -> VoxelModel {
        let mut m = VoxelModel::framed([-1, 0, -1], [2, 1, 2], [0.0; 3]);
        standard_palette(&mut m);
        m.set(0, 0, 1, Block::BarnPlank.mat()); // door at +Z
        m
    }

    #[test]
    fn zero_turns_is_the_identity() {
        let m = marker();
        let r = rotate_quarter(&m, 0);
        assert_eq!(r.at(0, 0, 1), m.at(0, 0, 1));
        assert_eq!(r.frame_bounds(), m.frame_bounds());
    }

    #[test]
    fn four_turns_is_the_identity() {
        let m = marker();
        let r = rotate_quarter(&m, 4);
        assert_eq!(r.frame_bounds(), m.frame_bounds());
        for z in -1..2 {
            for y in 0..1 {
                for x in -1..2 {
                    assert_eq!(r.at(x, y, z), m.at(x, y, z), "cell {x},{y},{z}");
                }
            }
        }
    }

    #[test]
    fn one_turn_moves_the_door_from_plus_z_to_plus_x() {
        let m = marker();
        let r = rotate_quarter(&m, 1);
        // (0,0,1) → (1,0,0): the door now faces +X.
        assert_eq!(r.at(1, 0, 0), Block::BarnPlank.mat());
        assert_eq!(r.at(0, 0, 1), 0);
    }

    #[test]
    fn turns_are_taken_modulo_four() {
        let m = marker();
        let a = rotate_quarter(&m, 1);
        let b = rotate_quarter(&m, 5);
        assert_eq!(a.frame_bounds(), b.frame_bounds());
        assert_eq!(a.at(1, 0, 0), b.at(1, 0, 0));
    }

    #[test]
    fn rotation_preserves_the_cell_count() {
        let m = crate::build("outhouse");
        let count = |model: &VoxelModel| {
            let (lo, hi) = model.frame_bounds().unwrap();
            let mut n = 0;
            for z in lo[2]..hi[2] {
                for y in lo[1]..hi[1] {
                    for x in lo[0]..hi[0] {
                        if model.at(x, y, z) != 0 {
                            n += 1;
                        }
                    }
                }
            }
            n
        };
        let before = count(&m);
        for turns in 0..4u8 {
            assert_eq!(count(&rotate_quarter(&m, turns)), before, "turns {turns}");
        }
    }
}
