//! CPU reference marcher — fixture rays, step budgets, skip A/B tests.

use voxel_blocks::{AIR, BlockId};
use voxel_bricks::{BRICK_SIZE, BrickMap, BrickPos, VoxelPos};

use crate::camera::CameraSnapshot;
use crate::skip::{BrickLocalAabb, ColumnSkipGrid, SkipFlags};
use crate::upload::ResidentBricks;

/// ENGINE.md hit result (subset used by tests).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceHit {
    pub voxel: VoxelPos,
    pub normal: [i32; 3],
    pub distance: f32,
    pub block_id: BlockId,
}

/// Step counters for WP-E07 baselines vs skips.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TraceStats {
    pub brick_steps: u32,
    pub voxel_steps: u32,
}

impl TraceStats {
    pub fn total(self) -> u32 {
        self.brick_steps.saturating_add(self.voxel_steps)
    }
}

/// Trace result plus instrumentation.
#[derive(Debug, Clone, Copy)]
pub struct TraceResult {
    pub hit: Option<TraceHit>,
    pub stats: TraceStats,
}

/// Maximum ray steps (walkable slice; full budget in PERFORMANCE.md).
pub const MAX_TRACE_STEPS: u32 = 512;

/// Options for the CPU brick DDA (mirrors GPU skip flags).
#[derive(Debug, Clone, Copy)]
pub struct TraceOptions {
    pub max_steps: u32,
    pub skips: SkipFlags,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::ALL,
        }
    }
}

impl TraceOptions {
    pub fn baseline() -> Self {
        Self {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::BASELINE,
        }
    }

    pub fn with_skips() -> Self {
        Self::default()
    }
}

/// Traces through a [`BrickMap`] on the CPU (authoritative reference).
pub fn trace_brick_map(map: &BrickMap, origin: [f32; 3], dir: [f32; 3]) -> Option<TraceHit> {
    trace_brick_map_stats(map, origin, dir, TraceOptions::with_skips()).hit
}

/// Same as [`trace_brick_map`] with step stats and skip flags.
pub fn trace_brick_map_stats(
    map: &BrickMap,
    origin: [f32; 3],
    dir: [f32; 3],
    options: TraceOptions,
) -> TraceResult {
    let grid = ColumnSkipGrid::from_bricks(map.iter_bricks().map(|(p, b)| (p, b.mask())));
    trace_with_lookup(
        origin,
        dir,
        options,
        &grid,
        |bp| {
            let brick = map.brick(bp)?;
            Some((BrickLocalAabb::from_mask(brick.mask()), brick))
        },
        |brick, index| {
            if brick.mask().get(index) {
                let id = brick.get(index);
                if id != AIR { Some(id) } else { None }
            } else {
                None
            }
        },
    )
}

/// Same traversal against the GPU resident mirror (upload agreement).
pub fn trace_resident(
    resident: &ResidentBricks,
    origin: [f32; 3],
    dir: [f32; 3],
) -> Option<TraceHit> {
    trace_resident_stats(resident, origin, dir, TraceOptions::with_skips()).hit
}

pub fn trace_resident_stats(
    resident: &ResidentBricks,
    origin: [f32; 3],
    dir: [f32; 3],
    options: TraceOptions,
) -> TraceResult {
    let grid = resident.column_grid();
    trace_with_lookup(
        origin,
        dir,
        options,
        grid,
        |bp| {
            let record = resident.record_at(bp)?;
            Some((BrickLocalAabb::from_mask(&record.mask), record))
        },
        |record, index| {
            if record.mask.get(index) {
                let id = record.cells[index];
                if id != AIR { Some(id) } else { None }
            } else {
                None
            }
        },
    )
}

fn trace_with_lookup<B, FBrick, FCell>(
    origin: [f32; 3],
    dir: [f32; 3],
    options: TraceOptions,
    grid: &ColumnSkipGrid,
    mut lookup_brick: FBrick,
    cell_id: FCell,
) -> TraceResult
where
    FBrick: FnMut(BrickPos) -> Option<(BrickLocalAabb, B)>,
    FCell: Fn(&B, usize) -> Option<BlockId>,
{
    let dir = normalize(dir);
    let mut stats = TraceStats::default();
    let mut t = 0.0f32;
    let mut last_normal = [0i32; 3];

    // Height-map skip: jump onto the column max plane when starting above terrain.
    if options.skips.height {
        if let Some(t_jump) = height_entry_t(origin, dir, grid) {
            t = t_jump;
        }
    }

    let mut pos = [
        origin[0] + dir[0] * t,
        origin[1] + dir[1] * t,
        origin[2] + dir[2] * t,
    ];
    let mut brick = [
        floor_div(pos[0], BRICK_SIZE as f32),
        floor_div(pos[1], BRICK_SIZE as f32),
        floor_div(pos[2], BRICK_SIZE as f32),
    ];
    let step = [
        if dir[0] > 0.0 { 1 } else { -1 },
        if dir[1] > 0.0 { 1 } else { -1 },
        if dir[2] > 0.0 { 1 } else { -1 },
    ];
    let mut t_max = [
        t_max_brick(pos[0], dir[0], brick[0]),
        t_max_brick(pos[1], dir[1], brick[1]),
        t_max_brick(pos[2], dir[2], brick[2]),
    ];
    let t_delta = [
        t_delta_brick(dir[0]),
        t_delta_brick(dir[1]),
        t_delta_brick(dir[2]),
    ];

    for _ in 0..options.max_steps {
        stats.brick_steps += 1;

        if options.skips.height {
            if let Some(new_t) = height_skip_at_brick(origin, dir, t, brick, grid) {
                if new_t > t + 1e-4 {
                    t = new_t;
                    pos = [
                        origin[0] + dir[0] * t,
                        origin[1] + dir[1] * t,
                        origin[2] + dir[2] * t,
                    ];
                    brick = [
                        floor_div(pos[0], BRICK_SIZE as f32),
                        floor_div(pos[1], BRICK_SIZE as f32),
                        floor_div(pos[2], BRICK_SIZE as f32),
                    ];
                    t_max = [
                        t_max_brick(pos[0], dir[0], brick[0]),
                        t_max_brick(pos[1], dir[1], brick[1]),
                        t_max_brick(pos[2], dir[2], brick[2]),
                    ];
                    continue;
                }
            }
        }

        let bp = BrickPos::new(brick[0], brick[1], brick[2]);
        let maybe = lookup_brick(bp);
        if let Some((aabb, payload)) = maybe {
            let t_enter = t;
            let mut start_t = t_enter;
            if options.skips.canopy && !aabb.is_empty() {
                match ray_brick_aabb_entry(origin, dir, bp, aabb, t_enter) {
                    AabbHit::Miss => {
                        // Empty local volume along this ray — advance brick.
                    }
                    AabbHit::Enter(t_aabb) => {
                        start_t = t_aabb.max(t_enter);
                        if let Some(hit) = march_brick_cells(
                            origin,
                            dir,
                            bp,
                            start_t,
                            &payload,
                            &cell_id,
                            &mut stats,
                            &mut last_normal,
                        ) {
                            return TraceResult {
                                hit: Some(hit),
                                stats,
                            };
                        }
                    }
                }
            } else if !options.skips.empty_brick || !aabb.is_empty() {
                // Empty-brick skip off: still try; on: only enter non-empty AABBs.
                // With empty_brick on and empty AABB, treat as page miss.
                if !(options.skips.empty_brick && aabb.is_empty()) {
                    if let Some(hit) = march_brick_cells(
                        origin,
                        dir,
                        bp,
                        start_t,
                        &payload,
                        &cell_id,
                        &mut stats,
                        &mut last_normal,
                    ) {
                        return TraceResult {
                            hit: Some(hit),
                            stats,
                        };
                    }
                }
            }
        } else if !options.skips.empty_brick {
            // No resident brick: without empty skip we still burn a brick step
            // (already counted) and advance — same as with skip for sparse maps.
        }

        let axis = smallest_axis(t_max);
        last_normal = match axis {
            0 => [-step[0], 0, 0],
            1 => [0, -step[1], 0],
            _ => [0, 0, -step[2]],
        };
        t = t_max[axis as usize];
        brick[axis as usize] += step[axis as usize];
        t_max[axis as usize] += t_delta[axis as usize];
        if !t.is_finite() || t > 8192.0 {
            break;
        }
    }

    TraceResult { hit: None, stats }
}

enum AabbHit {
    Miss,
    Enter(f32),
}

#[allow(clippy::too_many_arguments)]
fn march_brick_cells<B, FCell>(
    origin: [f32; 3],
    dir: [f32; 3],
    bp: BrickPos,
    start_t: f32,
    payload: &B,
    cell_id: &FCell,
    stats: &mut TraceStats,
    last_normal: &mut [i32; 3],
) -> Option<TraceHit>
where
    FCell: Fn(&B, usize) -> Option<BlockId>,
{
    let mut t = start_t.max(0.0);
    let pos = [
        origin[0] + dir[0] * t,
        origin[1] + dir[1] * t,
        origin[2] + dir[2] * t,
    ];
    let mut voxel = [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ];
    // Nudge into brick if we sit exactly on a face.
    let base = [bp.x * BRICK_SIZE, bp.y * BRICK_SIZE, bp.z * BRICK_SIZE];
    for i in 0..3 {
        if voxel[i] < base[i] {
            voxel[i] = base[i];
        }
        if voxel[i] > base[i] + BRICK_SIZE - 1 {
            voxel[i] = base[i] + BRICK_SIZE - 1;
        }
    }
    let step = [
        if dir[0] > 0.0 { 1 } else { -1 },
        if dir[1] > 0.0 { 1 } else { -1 },
        if dir[2] > 0.0 { 1 } else { -1 },
    ];
    let mut t_max = [
        t_max_voxel(pos[0], dir[0], voxel[0]),
        t_max_voxel(pos[1], dir[1], voxel[1]),
        t_max_voxel(pos[2], dir[2], voxel[2]),
    ];
    let t_delta = [
        t_delta_voxel(dir[0]),
        t_delta_voxel(dir[1]),
        t_delta_voxel(dir[2]),
    ];

    for _ in 0..64 {
        stats.voxel_steps += 1;
        let local = [voxel[0] - base[0], voxel[1] - base[1], voxel[2] - base[2]];
        if !(0..BRICK_SIZE).contains(&local[0])
            || !(0..BRICK_SIZE).contains(&local[1])
            || !(0..BRICK_SIZE).contains(&local[2])
        {
            break;
        }
        let index = (local[0] + local[2] * 8 + local[1] * 64) as usize;
        if let Some(id) = cell_id(payload, index) {
            return Some(TraceHit {
                voxel: VoxelPos::new(voxel[0], voxel[1], voxel[2]),
                normal: *last_normal,
                distance: t,
                block_id: id,
            });
        }
        let axis = smallest_axis(t_max);
        *last_normal = match axis {
            0 => [-step[0], 0, 0],
            1 => [0, -step[1], 0],
            _ => [0, 0, -step[2]],
        };
        voxel[axis as usize] += step[axis as usize];
        t = t_max[axis as usize];
        t_max[axis as usize] += t_delta[axis as usize];
    }
    None
}

fn height_entry_t(origin: [f32; 3], dir: [f32; 3], grid: &ColumnSkipGrid) -> Option<f32> {
    if dir[1].abs() < 1e-8 {
        return None;
    }
    let bx = floor_div(origin[0], BRICK_SIZE as f32);
    let bz = floor_div(origin[2], BRICK_SIZE as f32);
    let col = grid.column(bx, bz);
    if col.is_empty() {
        return None;
    }
    let top = col.max_solid_y as f32 + 1.0;
    if origin[1] <= top {
        return None;
    }
    // Only jump when the ray heads toward/across the height plane.
    if dir[1] >= 0.0 {
        return None;
    }
    let t = (top - origin[1]) / dir[1];
    if t > 0.0 && t.is_finite() {
        Some(t)
    } else {
        None
    }
}

fn height_skip_at_brick(
    origin: [f32; 3],
    dir: [f32; 3],
    t: f32,
    brick: [i32; 3],
    grid: &ColumnSkipGrid,
) -> Option<f32> {
    let col = grid.column(brick[0], brick[2]);
    if col.is_empty() {
        return None;
    }
    let max_by = floor_div_i(col.max_solid_y, BRICK_SIZE);
    if brick[1] <= max_by {
        return None;
    }
    if dir[1] >= 0.0 {
        // Above terrain and going up — nothing to hit in this column.
        return None;
    }
    let top = col.max_solid_y as f32 + 1.0;
    let t_plane = (top - origin[1]) / dir[1];
    if t_plane > t && t_plane.is_finite() {
        Some(t_plane)
    } else {
        None
    }
}

fn ray_brick_aabb_entry(
    origin: [f32; 3],
    dir: [f32; 3],
    bp: BrickPos,
    aabb: BrickLocalAabb,
    t_min: f32,
) -> AabbHit {
    if aabb.is_empty() {
        return AabbHit::Miss;
    }
    let bmin = [
        (bp.x * BRICK_SIZE + aabb.min[0] as i32) as f32,
        (bp.y * BRICK_SIZE + aabb.min[1] as i32) as f32,
        (bp.z * BRICK_SIZE + aabb.min[2] as i32) as f32,
    ];
    let bmax = [
        (bp.x * BRICK_SIZE + aabb.max[0] as i32 + 1) as f32,
        (bp.y * BRICK_SIZE + aabb.max[1] as i32 + 1) as f32,
        (bp.z * BRICK_SIZE + aabb.max[2] as i32 + 1) as f32,
    ];
    let mut t0 = t_min;
    let mut t1 = f32::INFINITY;
    for i in 0..3 {
        if dir[i].abs() < 1e-8 {
            if origin[i] < bmin[i] || origin[i] > bmax[i] {
                return AabbHit::Miss;
            }
            continue;
        }
        let inv = 1.0 / dir[i];
        let mut a = (bmin[i] - origin[i]) * inv;
        let mut b = (bmax[i] - origin[i]) * inv;
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return AabbHit::Miss;
        }
    }
    if t1 < t_min {
        return AabbHit::Miss;
    }
    AabbHit::Enter(t0.max(t_min))
}

fn floor_div(v: f32, size: f32) -> i32 {
    (v / size).floor() as i32
}

fn floor_div_i(v: i32, size: i32) -> i32 {
    if v >= 0 {
        v / size
    } else {
        (v - (size - 1)) / size
    }
}

fn t_max_brick(origin: f32, dir: f32, brick: i32) -> f32 {
    if dir.abs() < 1e-8 {
        return f32::INFINITY;
    }
    let next = if dir > 0.0 {
        (brick as f32 + 1.0) * BRICK_SIZE as f32
    } else {
        brick as f32 * BRICK_SIZE as f32
    };
    (next - origin) / dir
}

fn t_delta_brick(dir: f32) -> f32 {
    if dir.abs() < 1e-8 {
        f32::INFINITY
    } else {
        (BRICK_SIZE as f32 / dir).abs()
    }
}

fn t_max_voxel(origin: f32, dir: f32, voxel: i32) -> f32 {
    if dir.abs() < 1e-8 {
        return f32::INFINITY;
    }
    let next = if dir > 0.0 {
        voxel as f32 + 1.0
    } else {
        voxel as f32
    };
    (next - origin) / dir
}

fn t_delta_voxel(dir: f32) -> f32 {
    if dir.abs() < 1e-8 {
        f32::INFINITY
    } else {
        (1.0 / dir).abs()
    }
}

fn smallest_axis(t: [f32; 3]) -> i32 {
    if t[0] < t[1] {
        if t[0] < t[2] { 0 } else { 2 }
    } else if t[1] < t[2] {
        1
    } else {
        2
    }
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

    #[test]
    fn skips_reduce_steps_vs_baseline_above_flat_ground() {
        let mut map = BrickMap::new();
        // Wide flat ground with lots of empty air above — height skip should win.
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [128, 4, 128]),
            2,
        )
        .unwrap();
        // Sparse "canopy" pillar so canopy AABB also matters on a side ray.
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(60, 20, 60), [4, 8, 4]),
            5,
        )
        .unwrap();

        let origin = [64.0, 80.0, 64.0];
        let dir = [0.05, -1.0, 0.02];

        let baseline = trace_brick_map_stats(&map, origin, dir, TraceOptions::baseline());
        let skipped = trace_brick_map_stats(&map, origin, dir, TraceOptions::with_skips());

        assert!(baseline.hit.is_some(), "baseline must hit ground");
        assert!(skipped.hit.is_some(), "skipped must hit ground");
        assert_eq!(
            baseline.hit.unwrap().block_id,
            skipped.hit.unwrap().block_id
        );
        assert!(
            skipped.stats.total() < baseline.stats.total(),
            "skips should reduce steps: baseline={} skipped={}",
            baseline.stats.total(),
            skipped.stats.total()
        );
        // Documented measurement for WP-E07 done-when.
        eprintln!(
            "WP-E07 step reduction: baseline {} → skips {} (brick {}/{}, voxel {}/{})",
            baseline.stats.total(),
            skipped.stats.total(),
            baseline.stats.brick_steps,
            skipped.stats.brick_steps,
            baseline.stats.voxel_steps,
            skipped.stats.voxel_steps
        );
    }

    /// Walkable spawn eye is ~64 cubes above flat y=0 (1.6 m at 1").
    /// A ~25° downward look stays inside the ±192 playfield.
    #[test]
    fn steep_down_from_player_eye_height_hits_ground() {
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(-192, -8, -192), [384, 9, 384]),
            2,
        )
        .unwrap();
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(-192, 0, -192), [384, 1, 384]),
            3,
        )
        .unwrap();

        let eye = [0.0, 63.992_126, -20.0];
        let cam = CameraSnapshot::new(eye, 0.0, -0.45);
        let dir = cam.forward().to_array();

        let baseline = trace_brick_map_stats(&map, eye, dir, TraceOptions::baseline());
        let skipped = trace_brick_map_stats(&map, eye, dir, TraceOptions::with_skips());
        assert!(baseline.hit.is_some(), "baseline must hit flat ground");
        assert!(
            skipped.hit.is_some(),
            "height skip must not miss steep ground rays from player eye height"
        );
    }

    /// Past the north playfield edge (old demo W overshoot), looking +Z → miss.
    #[test]
    fn past_north_edge_forward_ray_misses() {
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(-192, -8, -192), [384, 9, 384]),
            2,
        )
        .unwrap();
        let eye = [0.0, 63.992_126, 246.0];
        let cam = CameraSnapshot::new(eye, 0.0, -0.45);
        let hit = trace_brick_map(&map, eye, cam.forward().to_array());
        assert!(hit.is_none(), "looking north past map edge should miss");
    }
}
