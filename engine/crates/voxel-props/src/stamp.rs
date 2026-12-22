//! Bakes prop models into the brick world.
//!
//! The map generator places a structure by calling [`stamp`] with the world
//! voxel the model's frame origin lands on. Structures are authored with
//! `y = 0` at ground level and centred on `x = 0` / `z = 0`, so `at` is the
//! ground-centre of the footprint. Baked bricks get collision, LOD, shadows
//! and streaming for free — see `docs/architecture/REPO_LAYOUT.md`.

use voxel_bricks::{BrickMap, VoxelPos};
use voxel_model::VoxelModel;

use crate::blocks::Block;
use crate::transforms::rotate_point;

/// Writes every filled cell of `model` into `world`, returning how many
/// voxels were written.
///
/// `at` receives the model's frame origin `(0, 0, 0)`. Cells outside the
/// model's tight bounds are never touched.
pub fn stamp(world: &mut BrickMap, model: &VoxelModel, at: VoxelPos) -> u64 {
    let Some((min, max)) = model.frame_bounds() else {
        return 0;
    };
    let mut written = 0u64;
    for z in min[2]..max[2] {
        for y in min[1]..max[1] {
            for x in min[0]..max[0] {
                let mat = model.at(x, y, z);
                if mat != 0 {
                    world.set(
                        VoxelPos::new(at.x + x, at.y + y, at.z + z),
                        Block::from_mat(mat).id(),
                    );
                    written += 1;
                }
            }
        }
    }
    written
}

/// The footprint the structure will occupy once stamped at `at`:
/// `(min, max)` world voxels, `max` exclusive.
pub fn stamped_bounds(model: &VoxelModel, at: VoxelPos) -> ([i32; 3], [i32; 3]) {
    let Some((min, max)) = model.frame_bounds() else {
        return ([at.x, at.y, at.z], [at.x, at.y, at.z]);
    };
    (
        [at.x + min[0], at.y + min[1], at.z + min[2]],
        [at.x + max[0], at.y + max[1], at.z + max[2]],
    )
}

/// Writes every filled cell of `model` rotated `turns` quarter turns about
/// +Y into `world`, returning how many voxels were written.
///
/// Same placement convention as [`stamp`] (`at` receives the frame origin),
/// but the rotation is applied while baking instead of materialising a
/// rotated copy of the model — which keeps large structures (a `windmill_big`
/// frame is ~150 M cells) cheap to place in any orientation.
pub fn stamp_rotated(world: &mut BrickMap, model: &VoxelModel, at: VoxelPos, turns: u8) -> u64 {
    stamp_rotated_with(model, at, turns, |pos, id| {
        world.set(pos, id);
    })
}

/// Visits every filled cell after rotation. The caller chooses how to write
/// each block (for example, through a region clip).
pub fn stamp_rotated_with(
    model: &VoxelModel,
    at: VoxelPos,
    turns: u8,
    mut write: impl FnMut(VoxelPos, voxel_bricks::BlockId),
) -> u64 {
    let Some((min, max)) = model.frame_bounds() else {
        return 0;
    };
    let mut written = 0u64;
    for z in min[2]..max[2] {
        for y in min[1]..max[1] {
            for x in min[0]..max[0] {
                let mat = model.at(x, y, z);
                if mat != 0 {
                    let (rx, ry, rz) = rotate_point(x, y, z, turns);
                    write(
                        VoxelPos::new(at.x + rx, at.y + ry, at.z + rz),
                        Block::from_mat(mat).id(),
                    );
                    written += 1;
                }
            }
        }
    }
    written
}

/// The footprint `stamp_rotated` will occupy: `(min, max)` world voxels,
/// `max` exclusive.
pub fn stamped_bounds_rotated(model: &VoxelModel, at: VoxelPos, turns: u8) -> ([i32; 3], [i32; 3]) {
    let Some((min, max)) = model.frame_bounds() else {
        return ([at.x, at.y, at.z], [at.x, at.y, at.z]);
    };
    // Rotate the inclusive content box's corners: an axis-aligned rotation
    // maps a box onto the box spanned by its rotated corners.
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for x in [min[0], max[0] - 1] {
        for y in [min[1], max[1] - 1] {
            for z in [min[2], max[2] - 1] {
                let (rx, ry, rz) = rotate_point(x, y, z, turns);
                for (a, v) in [rx, ry, rz].into_iter().enumerate() {
                    lo[a] = lo[a].min(v);
                    hi[a] = hi[a].max(v);
                }
            }
        }
    }
    (
        [at.x + lo[0], at.y + lo[1], at.z + lo[2]],
        [at.x + hi[0] + 1, at.y + hi[1] + 1, at.z + hi[2] + 1],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_bricks::AIR;

    #[test]
    fn stamp_writes_every_filled_cell() {
        let mut model = VoxelModel::framed([-1, 0, -1], [2, 3, 1], [0.0; 3]);
        crate::standard_palette(&mut model);
        model.fill([-1, 0, -1], [2, 1, 1], Block::WoodLog.mat());
        model.set(1, 2, 0, Block::WoodLog.mat());

        let mut world = BrickMap::new();
        let written = stamp(&mut world, &model, VoxelPos::new(100, 64, -50));
        assert_eq!(written, 3);
        assert_eq!(world.get(VoxelPos::new(99, 64, -51)), Block::WoodLog.id());
        assert_eq!(world.get(VoxelPos::new(100, 64, -51)), Block::WoodLog.id());
        assert_eq!(world.get(VoxelPos::new(101, 64, -51)), AIR);
        assert_eq!(world.get(VoxelPos::new(101, 66, -50)), Block::WoodLog.id());
        // Nothing outside the bounds.
        assert_eq!(world.get(VoxelPos::new(99, 63, -51)), AIR);

        let (min, max) = stamped_bounds(&model, VoxelPos::new(100, 64, -50));
        assert_eq!(min, [99, 64, -51]);
        assert_eq!(max, [102, 67, -49]);
    }

    #[test]
    fn stamp_rotated_writes_the_rotated_cells() {
        let mut model = VoxelModel::framed([-1, 0, -1], [2, 3, 1], [0.0; 3]);
        crate::standard_palette(&mut model);
        model.fill([-1, 0, -1], [2, 1, 1], Block::WoodLog.mat());
        model.set(1, 2, 0, Block::WoodLog.mat());

        let mut world = BrickMap::new();
        // One quarter turn: (x, y, z) → (z, y, −x).
        let written = stamp_rotated(&mut world, &model, VoxelPos::new(0, 0, 0), 1);
        assert_eq!(written, 3);
        // The floor cell (-1,0,-1) → (-1,0,1); (0,0,-1) → (-1,0,0).
        assert_eq!(world.get(VoxelPos::new(-1, 0, 1)), Block::WoodLog.id());
        assert_eq!(world.get(VoxelPos::new(-1, 0, 0)), Block::WoodLog.id());
        // The tower cell (1,2,0) → (0,2,-1).
        assert_eq!(world.get(VoxelPos::new(0, 2, -1)), Block::WoodLog.id());
        // Nothing at the unrotated positions.
        assert_eq!(world.get(VoxelPos::new(1, 2, 0)), AIR);

        let (min, max) = stamped_bounds_rotated(&model, VoxelPos::new(0, 0, 0), 1);
        // Rotated content cells (-1,0,1), (-1,0,0), (0,2,-1): tight box
        // x ∈ [-1,0], y ∈ [0,2], z ∈ [-1,1], max exclusive.
        assert_eq!(min, [-1, 0, -1]);
        assert_eq!(max, [1, 3, 2]);
    }
}
