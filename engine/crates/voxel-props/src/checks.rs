//! Generic quality checks every structure's tests reuse.
//!
//! These catch the authoring mistakes that are invisible in code but obvious
//! in a render: floating roofs, detached blades, stray cubes, lopsided
//! buildings, palettes with unknown materials.

use voxel_model::VoxelModel;

use crate::blocks::Block;

/// Every filled cell must be reachable from the model's lowest layer
/// through 6-neighbours: no floating parts, nothing detached.
///
/// Seeds are the filled cells at the lowest `y` of the model's bounds —
/// structures are authored with `y = 0` at ground level, so this is the
/// ground-contact layer. Also asserts the bounds start at `y = 0`.
pub fn assert_grounded(model: &VoxelModel) {
    let Some((min, max)) = model.frame_bounds() else {
        panic!("model is empty");
    };
    assert_eq!(min[1], 0, "model must start at y = 0 (ground level)");
    let [w, h, d] = model.size;
    let mut seen = vec![false; (w * h * d) as usize];
    let mut queue: Vec<(i32, i32, i32)> = Vec::new();
    for z in min[2]..max[2] {
        for x in min[0]..max[0] {
            if model.at(x, min[1], z) != 0 {
                queue.push((x, min[1], z));
            }
        }
    }
    assert!(!queue.is_empty(), "model has no ground-contact cells");
    let index =
        |x: i32, y: i32, z: i32| (((z - min[2]) * h + (y - min[1])) * w + (x - min[0])) as usize;
    let mut filled = 0usize;
    while let Some((x, y, z)) = queue.pop() {
        let i = index(x, y, z);
        if seen[i] {
            continue;
        }
        seen[i] = true;
        filled += 1;
        for (dx, dy, dz) in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ] {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if nx < min[0]
                || nx >= max[0]
                || ny < min[1]
                || ny >= max[1]
                || nz < min[2]
                || nz >= max[2]
            {
                continue;
            }
            if model.at(nx, ny, nz) != 0 && !seen[index(nx, ny, nz)] {
                queue.push((nx, ny, nz));
            }
        }
    }
    let total = model.filled_count();
    assert_eq!(
        filled, total,
        "{filled} of {total} filled cells connect to the ground; the rest float"
    );
}

/// Mirror symmetry about the frame's `x = 0` plane (cell `x` ↔ `−1 − x`).
/// Most structures are authored symmetrically; asymmetric ones opt out.
pub fn assert_symmetric_x(model: &VoxelModel) {
    let Some((min, max)) = model.frame_bounds() else {
        panic!("model is empty");
    };
    for z in min[2]..max[2] {
        for y in min[1]..max[1] {
            for x in min[0]..max[0] {
                let a = model.at(x, y, z);
                let b = model.at(-1 - x, y, z);
                assert_eq!(
                    a, b,
                    "asymmetric at ({x}, {y}, {z}): mat {a} vs mirrored {b}"
                );
            }
        }
    }
}

/// Every material index used by the model resolves to a known block.
pub fn assert_valid_palette(model: &VoxelModel) {
    let Some((min, max)) = model.frame_bounds() else {
        panic!("model is empty");
    };
    for z in min[2]..max[2] {
        for y in min[1]..max[1] {
            for x in min[0]..max[0] {
                let mat = model.at(x, y, z);
                if mat != 0 {
                    // Panics with a clear message on an unknown mat.
                    let _ = Block::from_mat(mat);
                }
            }
        }
    }
}
