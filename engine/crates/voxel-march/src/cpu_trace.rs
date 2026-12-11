//! CPU reference marcher — fixture rays for GPU agreement tests.

use voxel_blocks::{AIR, BlockId};
use voxel_bricks::{BrickMap, VoxelPos};

use crate::camera::CameraSnapshot;
use crate::upload::ResidentBricks;

/// ENGINE.md hit result (subset used by tests).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceHit {
    pub voxel: VoxelPos,
    pub normal: [i32; 3],
    pub distance: f32,
    pub block_id: BlockId,
}

/// Maximum ray steps (walkable slice; full budget in PERFORMANCE.md).
pub const MAX_TRACE_STEPS: u32 = 512;

/// Traces through a [`BrickMap`] on the CPU (authoritative reference).
pub fn trace_brick_map(map: &BrickMap, origin: [f32; 3], dir: [f32; 3]) -> Option<TraceHit> {
    trace_cells(map, origin, dir)
}

/// Same traversal against the GPU resident mirror (upload agreement).
pub fn trace_resident(
    resident: &ResidentBricks,
    origin: [f32; 3],
    dir: [f32; 3],
) -> Option<TraceHit> {
    let dir = normalize(dir);
    let mut t = 0.0f32;
    for _ in 0..MAX_TRACE_STEPS {
        let p = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        let voxel = VoxelPos::from_world(p);
        if let Some(id) = resident.cell_at_voxel(voxel) {
            if id != AIR {
                return Some(TraceHit {
                    voxel,
                    normal: [0, 1, 0],
                    distance: t,
                    block_id: id,
                });
            }
        }
        let next = next_voxel_boundary_t(p, dir);
        if !next.is_finite() || next < 1e-6 {
            t += 0.05;
        } else {
            t += next + 1e-4;
        }
        if t > 4096.0 {
            break;
        }
    }
    None
}

fn trace_cells(map: &BrickMap, origin: [f32; 3], dir: [f32; 3]) -> Option<TraceHit> {
    let dir = normalize(dir);
    let mut t = 0.0f32;
    let mut last_normal = [0i32; 3];

    for _ in 0..MAX_TRACE_STEPS {
        let p = [
            origin[0] + dir[0] * t,
            origin[1] + dir[1] * t,
            origin[2] + dir[2] * t,
        ];
        let voxel = VoxelPos::from_world(p);
        if let Some(id) = cell_id(map, voxel) {
            if id != AIR {
                return Some(TraceHit {
                    voxel,
                    normal: last_normal,
                    distance: t,
                    block_id: id,
                });
            }
        }
        let (dt, axis, sign) = next_voxel_boundary(p, dir);
        last_normal = match axis {
            0 => [-sign, 0, 0],
            1 => [0, -sign, 0],
            _ => [0, 0, -sign],
        };
        if dt < 1e-6 {
            t += 0.05;
        } else {
            t += dt + 1e-4;
        }
        if t > 4096.0 {
            break;
        }
    }
    None
}

fn cell_id(map: &BrickMap, voxel: VoxelPos) -> Option<BlockId> {
    let brick = map.brick(voxel.brick())?;
    if brick.mask().get(voxel.index_in_brick()) {
        Some(brick.get(voxel.index_in_brick()))
    } else {
        None
    }
}

fn next_voxel_boundary(p: [f32; 3], dir: [f32; 3]) -> (f32, i32, i32) {
    let mut best = f32::INFINITY;
    let mut axis = 0i32;
    let mut sign = 1i32;
    for (i, (&o, &d)) in p.iter().zip(dir.iter()).enumerate() {
        if d.abs() < 1e-8 {
            continue;
        }
        let s = if d > 0.0 { 1 } else { -1 };
        let voxel = o.floor() as i32;
        let next = if d > 0.0 {
            voxel as f32 + 1.0
        } else {
            voxel as f32
        };
        let dt = (next - o) / d;
        if dt < best {
            best = dt;
            axis = i as i32;
            sign = s;
        }
    }
    (best, axis, sign)
}

fn next_voxel_boundary_t(p: [f32; 3], dir: [f32; 3]) -> f32 {
    next_voxel_boundary(p, dir).0
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Returns the centre-screen ray hit against `map`, if any.
pub fn trace_camera_center(
    map: &BrickMap,
    camera: CameraSnapshot,
    _aspect: f32,
) -> Option<TraceHit> {
    let forward = camera.forward().to_array();
    trace_brick_map(map, camera.eye, forward)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_bricks::VoxelBox;

    #[test]
    fn hits_a_slab_along_forward_ray() {
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [32, 4, 32]),
            2,
        )
        .unwrap();
        let cam = CameraSnapshot::new([16.0, 12.0, -20.0], 0.0, -0.2);
        let hit = trace_camera_center(&map, cam, 16.0 / 9.0).expect("hit ground");
        assert_eq!(hit.block_id, 2);
        assert!(hit.voxel.y < 4);
    }
}
