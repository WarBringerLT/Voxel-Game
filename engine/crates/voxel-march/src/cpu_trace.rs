//! CPU reference marcher — fixture rays, step budgets, skip A/B tests.

use voxel_blocks::{AIR, BlockId};
use voxel_bricks::{BRICK_SIZE, BrickMap, BrickPos, VoxelPos};

use crate::camera::CameraSnapshot;
use crate::lod::{self, LodConfig, LodScale};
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

/// Options for the CPU brick DDA (mirrors GPU skip flags + LOD).
#[derive(Debug, Clone, Copy)]
pub struct TraceOptions {
    pub max_steps: u32,
    pub skips: SkipFlags,
    pub lod: LodConfig,
    /// T3.1 mirror of the shader's coarse-band step budget: outer iterations
    /// counted from the first `LodScale >= Coarse2` step, `0` = unlimited
    /// (default; every existing trace keeps full-budget semantics). The GPU
    /// primary rays pass `FAR_STEP_BUDGET` (128); shadow rays and the CPU
    /// reference defaults stay at 0.
    pub far_step_budget: u32,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::ALL,
            lod: LodConfig::default(),
            far_step_budget: 0,
        }
    }
}

impl TraceOptions {
    pub fn baseline() -> Self {
        Self {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::BASELINE,
            lod: LodConfig::OFF,
            far_step_budget: 0,
        }
    }

    pub fn with_skips() -> Self {
        Self {
            lod: LodConfig::OFF,
            ..Self::default()
        }
    }

    /// Skips on + LOD ring 1 (WP-E08 default path).
    pub fn with_lod(lod: LodConfig) -> Self {
        Self {
            lod,
            ..Self::default()
        }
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
                let id = u16::from(record.cells.as_ref()?[index]);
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
    let mut lod_scale = LodScale::Fine;

    // Height-map skip happens inside the loop: a plane jump is only legal
    // while the ray is still over the column that owns the plane.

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
        t_max_brick(origin[0], dir[0], brick[0]),
        t_max_brick(origin[1], dir[1], brick[1]),
        t_max_brick(origin[2], dir[2], brick[2]),
    ];
    let t_delta = [
        t_delta_brick(dir[0]),
        t_delta_brick(dir[1]),
        t_delta_brick(dir[2]),
    ];

    // T3.1: outer step at which the coarse band (ring ≥ 1) was first
    // entered; `None` until then. The band budget counts from here.
    let mut coarse_s: Option<u32> = None;

    for s in 0..options.max_steps {
        stats.brick_steps += 1;
        lod_scale = lod::select_lod(lod_scale, t, options.lod);

        if options.far_step_budget > 0 {
            if coarse_s.is_none() && lod_scale.as_i32() >= 2 {
                coarse_s = Some(s);
            }
            if let Some(cs) = coarse_s {
                if s >= cs + options.far_step_budget {
                    break;
                }
            }
        }

        if options.skips.height {
            let t_exit_xz = t_max[0].min(t_max[2]);
            match height_air_action(origin, dir, t, t_exit_xz, brick, grid) {
                HeightAirAction::None => {}
                HeightAirAction::Miss => {
                    return TraceResult { hit: None, stats };
                }
                HeightAirAction::Jump(new_t) | HeightAirAction::EnterGrid(new_t) => {
                    t = new_t;
                    lod_scale = lod::select_lod(lod_scale, t, options.lod);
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
                        t_max_brick(origin[0], dir[0], brick[0]),
                        t_max_brick(origin[1], dir[1], brick[1]),
                        t_max_brick(origin[2], dir[2], brick[2]),
                    ];
                    continue;
                }
                HeightAirAction::SkipXz => {
                    // Above terrain / empty column: do not crawl empty Y bricks.
                    let axis = if t_max[0] < t_max[2] { 0 } else { 2 };
                    if !t_max[axis].is_finite() || t_max[axis] >= 1e29 {
                        return TraceResult { hit: None, stats };
                    }
                    last_normal = match axis {
                        0 => [-step[0], 0, 0],
                        _ => [0, 0, -step[2]],
                    };
                    t = t_max[axis];
                    brick[axis] += step[axis];
                    t_max[axis] += t_delta[axis];
                    lod_scale = lod::select_lod(lod_scale, t, options.lod);
                    pos = [
                        origin[0] + dir[0] * t,
                        origin[1] + dir[1] * t,
                        origin[2] + dir[2] * t,
                    ];
                    // Keep brick.y / t_max.y in sync with the ray (Y moved with t).
                    brick[1] = floor_div(pos[1], BRICK_SIZE as f32);
                    t_max[1] = t_max_brick(origin[1], dir[1], brick[1]);
                    if !t.is_finite() || t > 8192.0 {
                        break;
                    }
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
                        lod_scale = lod::select_lod(lod_scale, start_t, options.lod);
                        if let Some(hit) = march_brick_cells(
                            origin,
                            dir,
                            bp,
                            start_t,
                            lod_scale,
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
                        lod_scale,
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
    scale: LodScale,
    payload: &B,
    cell_id: &FCell,
    stats: &mut TraceStats,
    last_normal: &mut [i32; 3],
) -> Option<TraceHit>
where
    FCell: Fn(&B, usize) -> Option<BlockId>,
{
    let scale_i = scale.as_i32();
    let mut t = start_t.max(0.0);
    let pos = [
        origin[0] + dir[0] * t,
        origin[1] + dir[1] * t,
        origin[2] + dir[2] * t,
    ];
    let mut voxel = [
        lod::snap_voxel(pos[0].floor() as i32, scale_i),
        lod::snap_voxel(pos[1].floor() as i32, scale_i),
        lod::snap_voxel(pos[2].floor() as i32, scale_i),
    ];
    // Nudge into brick if we sit exactly on a face.
    let base = [bp.x * BRICK_SIZE, bp.y * BRICK_SIZE, bp.z * BRICK_SIZE];
    let max_corner = BRICK_SIZE - scale_i;
    for i in 0..3 {
        if voxel[i] < base[i] {
            voxel[i] = base[i];
        }
        if voxel[i] > base[i] + max_corner {
            voxel[i] = base[i] + max_corner;
        }
    }
    let step = [
        if dir[0] > 0.0 { scale_i } else { -scale_i },
        if dir[1] > 0.0 { scale_i } else { -scale_i },
        if dir[2] > 0.0 { scale_i } else { -scale_i },
    ];
    let mut t_max = [
        t_max_voxel_scaled(origin[0], dir[0], voxel[0], scale_i),
        t_max_voxel_scaled(origin[1], dir[1], voxel[1], scale_i),
        t_max_voxel_scaled(origin[2], dir[2], voxel[2], scale_i),
    ];
    let t_delta = [
        t_delta_voxel_scaled(dir[0], scale_i),
        t_delta_voxel_scaled(dir[1], scale_i),
        t_delta_voxel_scaled(dir[2], scale_i),
    ];

    let max_iters = 64u32 / scale.as_u32().max(1);
    for _ in 0..max_iters {
        stats.voxel_steps += 1;
        let local = [voxel[0] - base[0], voxel[1] - base[1], voxel[2] - base[2]];
        if local[0] < 0
            || local[1] < 0
            || local[2] < 0
            || local[0] + scale_i > BRICK_SIZE
            || local[1] + scale_i > BRICK_SIZE
            || local[2] + scale_i > BRICK_SIZE
        {
            break;
        }
        if let Some((id, hit_voxel)) = sample_virtual_cell(payload, cell_id, base, voxel, scale_i) {
            return Some(TraceHit {
                voxel: VoxelPos::new(hit_voxel[0], hit_voxel[1], hit_voxel[2]),
                normal: *last_normal,
                distance: t,
                block_id: id,
            });
        }
        let axis = smallest_axis(t_max);
        *last_normal = match axis {
            0 => [-step[0].signum(), 0, 0],
            1 => [0, -step[1].signum(), 0],
            _ => [0, 0, -step[2].signum()],
        };
        voxel[axis as usize] += step[axis as usize];
        t = t_max[axis as usize];
        t_max[axis as usize] += t_delta[axis as usize];
    }
    None
}

fn sample_virtual_cell<B, FCell>(
    payload: &B,
    cell_id: &FCell,
    base: [i32; 3],
    voxel: [i32; 3],
    scale: i32,
) -> Option<(BlockId, [i32; 3])>
where
    FCell: Fn(&B, usize) -> Option<BlockId>,
{
    // Match WGSL: highest solid fine cell wins (surface-biased LOD colour).
    let mut best: Option<(BlockId, [i32; 3])> = None;
    for dy in 0..scale {
        for dz in 0..scale {
            for dx in 0..scale {
                let fine = [voxel[0] + dx, voxel[1] + dy, voxel[2] + dz];
                let local = [fine[0] - base[0], fine[1] - base[1], fine[2] - base[2]];
                if !(0..BRICK_SIZE).contains(&local[0])
                    || !(0..BRICK_SIZE).contains(&local[1])
                    || !(0..BRICK_SIZE).contains(&local[2])
                {
                    continue;
                }
                let index = (local[0] + local[2] * 8 + local[1] * 64) as usize;
                if let Some(id) = cell_id(payload, index) {
                    let replace = best.is_none_or(|(_, pos)| fine[1] >= pos[1]);
                    if replace {
                        best = Some((id, fine));
                    }
                }
            }
        }
    }
    best
}

fn t_max_voxel_scaled(origin: f32, dir: f32, voxel: i32, scale: i32) -> f32 {
    if dir.abs() < 1e-8 {
        return f32::INFINITY;
    }
    let vf = voxel as f32;
    let next = if dir > 0.0 { vf + scale as f32 } else { vf };
    (next - origin) / dir
}

fn t_delta_voxel_scaled(dir: f32, scale: i32) -> f32 {
    if dir.abs() < 1e-8 {
        return f32::INFINITY;
    }
    (scale as f32 / dir).abs()
}

/// Height-map air actions (video: jump empty space above column max).
enum HeightAirAction {
    None,
    /// Pure +Y (or no XZ motion) above terrain → sky miss.
    Miss,
    /// Jump down onto `max_solid_y + 1` (only when that happens before the
    /// ray leaves the current brick column in XZ).
    Jump(f32),
    /// Outside the resident pad: jump absolute `t` to the height-grid XZ entry.
    EnterGrid(f32),
    /// Above max / empty column: advance only in XZ (no empty-Y crawl).
    SkipXz,
}

fn height_grid_xz_bounds(grid: &ColumnSkipGrid) -> (f32, f32, f32, f32) {
    let xmin = grid.origin_bx as f32 * BRICK_SIZE as f32;
    let xmax = (grid.origin_bx + grid.size_x as i32) as f32 * BRICK_SIZE as f32;
    let zmin = grid.origin_bz as f32 * BRICK_SIZE as f32;
    let zmax = (grid.origin_bz + grid.size_z as i32) as f32 * BRICK_SIZE as f32;
    (xmin, xmax, zmin, zmax)
}

/// Relative `[t_enter, t_exit]` along the ray from the current point to the
/// height-grid XZ slab. Miss ⇒ `enter > exit`.
fn height_grid_xz_interval(
    origin: [f32; 3],
    dir: [f32; 3],
    t: f32,
    grid: &ColumnSkipGrid,
) -> (f32, f32) {
    let (xmin, xmax, zmin, zmax) = height_grid_xz_bounds(grid);
    let ox = origin[0] + dir[0] * t;
    let oz = origin[2] + dir[2] * t;
    let mut t0 = 0.0f32;
    let mut t1 = f32::INFINITY;
    for (o, d, mn, mx) in [(ox, dir[0], xmin, xmax), (oz, dir[2], zmin, zmax)] {
        if d.abs() < 1e-8 {
            if o < mn || o > mx {
                return (1.0, 0.0);
            }
            continue;
        }
        let inv = 1.0 / d;
        let mut a = (mn - o) * inv;
        let mut b = (mx - o) * inv;
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return (1.0, 0.0);
        }
    }
    (t0, t1)
}

fn height_air_action(
    origin: [f32; 3],
    dir: [f32; 3],
    t: f32,
    t_exit_xz: f32,
    brick: [i32; 3],
    grid: &ColumnSkipGrid,
) -> HeightAirAction {
    let ix = brick[0] - grid.origin_bx;
    let iz = brick[2] - grid.origin_bz;
    let outside = ix < 0 || iz < 0 || ix as u32 >= grid.size_x || iz as u32 >= grid.size_z;
    if outside {
        let (enter, exit) = height_grid_xz_interval(origin, dir, t, grid);
        if exit < 0.0 || enter > exit {
            return HeightAirAction::Miss;
        }
        if enter > 1e-3 {
            return HeightAirAction::EnterGrid(t + enter + 1e-3);
        }
        return HeightAirAction::SkipXz;
    }
    let col = grid.column(brick[0], brick[2]);
    let above = if col.is_empty() {
        true
    } else {
        let max_by = floor_div_i(col.max_solid_y, BRICK_SIZE);
        brick[1] > max_by
    };
    if !above {
        return HeightAirAction::None;
    }
    if !col.is_empty() && dir[1] < -1e-8 {
        let top = col.max_solid_y as f32 + 1.0;
        let t_plane = (top - origin[1]) / dir[1];
        // The plane belongs to *this* column. If the ray leaves the column
        // first, jumping would tunnel through taller neighbours (hills).
        if t_plane > t + 1e-4 && t_plane.is_finite() && t_plane < t_exit_xz {
            // Just below the plane (a top on a brick boundary would otherwise
            // re-init into the empty brick above and skip the column).
            return HeightAirAction::Jump(t_plane + 1e-3);
        }
    }
    // Sky / empty / level air: skip whole empty vertical stacks via XZ faces.
    HeightAirAction::SkipXz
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

    #[test]
    fn lod_near_is_fine_far_is_coarse_and_cuts_voxel_steps() {
        let lod = LodConfig {
            enabled: true,
            ring1_enter: 32.0,
            ring1_exit: 24.0,
        }
        .validated()
        .unwrap();

        // Canopy would AABB-jump to the solid; keep empty-brick only so LOD owns step cut.
        let fine_opts = TraceOptions {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::BASELINE,
            lod: LodConfig::OFF,
            far_step_budget: 0,
        };
        let lod_opts = TraceOptions {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::BASELINE,
            lod,
            far_step_budget: 0,
        };

        // Near map: solid face close so t ≪ enter → same voxel steps with/without LOD.
        let mut near_map = BrickMap::new();
        near_map.set(VoxelPos::new(3, 3, 0), 2);
        let near = trace_brick_map_stats(&near_map, [3.5, 3.5, -4.0], [0.0, 0.0, 1.0], lod_opts);
        let near_off =
            trace_brick_map_stats(&near_map, [3.5, 3.5, -4.0], [0.0, 0.0, 1.0], fine_opts);
        assert!(near.hit.is_some() && near_off.hit.is_some());
        assert_eq!(near.stats.voxel_steps, near_off.stats.voxel_steps);

        // Far map: solid at the back of a brick past enter; cube DDA walks empty locals.
        let mut far_map = BrickMap::new();
        far_map.set(VoxelPos::new(3, 3, 64 + 7), 2);
        let far_origin = [3.5, 3.5, 0.5];
        let far_dir = [0.0, 0.0, 1.0];
        let fine_only = trace_brick_map_stats(&far_map, far_origin, far_dir, fine_opts);
        let with_lod = trace_brick_map_stats(&far_map, far_origin, far_dir, lod_opts);
        assert!(fine_only.hit.is_some() && with_lod.hit.is_some());
        assert_eq!(
            fine_only.hit.unwrap().block_id,
            with_lod.hit.unwrap().block_id
        );
        assert!(
            with_lod.stats.voxel_steps < fine_only.stats.voxel_steps,
            "2× LOD should cut voxel steps: fine={} lod={}",
            fine_only.stats.voxel_steps,
            with_lod.stats.voxel_steps
        );
        eprintln!(
            "WP-E08 LOD voxel steps: fine {} → lod {} (enter={})",
            fine_only.stats.voxel_steps, with_lod.stats.voxel_steps, lod.ring1_enter
        );
    }

    /// T3.1 mirror: the coarse-band budget truncates far rays a full
    /// 512-step trace would reach, while near rays (which never enter the
    /// coarse band) keep the full budget.
    #[test]
    fn far_step_budget_truncates_coarse_band_rays_only() {
        let lod = LodConfig {
            enabled: true,
            ring1_enter: 32.0,
            ring1_exit: 24.0,
        }
        .validated()
        .unwrap();
        let opts = |budget: u32| TraceOptions {
            max_steps: MAX_TRACE_STEPS,
            skips: SkipFlags::BASELINE,
            lod,
            far_step_budget: budget,
        };

        // Wide flat slab: a shallow far ray needs ~29 brick steps to land
        // (ground top y=1, entered at t≈230 ⇒ x≈230, inside the slab).
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::from_min_size(VoxelPos::new(-192, -8, -192), [512, 9, 384]),
            2,
        )
        .unwrap();
        let origin = [0.5, 12.5, 0.5];
        let dir = [1.0, -0.05, 0.0];

        let unlimited = trace_brick_map_stats(&map, origin, dir, opts(0));
        assert!(unlimited.hit.is_some(), "unlimited ray must reach the slab");

        // Coarse entry at t≥32 (step ≈4); 16 budgeted steps truncate near
        // t≈160, well before the slab at t≈230.
        let budgeted = trace_brick_map_stats(&map, origin, dir, opts(16));
        assert!(
            budgeted.hit.is_none(),
            "16-step coarse budget must truncate before the slab"
        );
        assert!(
            budgeted.stats.brick_steps < unlimited.stats.brick_steps,
            "budget must cut work: budgeted={} unlimited={}",
            budgeted.stats.brick_steps,
            unlimited.stats.brick_steps
        );
        eprintln!(
            "T3.1 CPU budget: unlimited {} steps (hit) → budgeted {} steps (miss)",
            unlimited.stats.brick_steps, budgeted.stats.brick_steps
        );

        // Near ray (t≈4 ≪ ring1_enter): never enters the coarse band, so the
        // budget must not change the outcome.
        let mut near_map = BrickMap::new();
        near_map.set(VoxelPos::new(3, 3, 0), 2);
        let near_dir = [0.0, 0.0, 1.0];
        let near_unlimited = trace_brick_map_stats(&near_map, [3.5, 3.5, -4.0], near_dir, opts(0));
        let near_budgeted = trace_brick_map_stats(&near_map, [3.5, 3.5, -4.0], near_dir, opts(16));
        assert!(
            near_unlimited.hit.is_some() && near_budgeted.hit.is_some(),
            "near-band rays keep the full budget"
        );
    }

    #[test]
    fn lod_hysteresis_band_does_not_flip_scale_each_step() {
        let cfg = LodConfig {
            enabled: true,
            ring1_enter: 40.0,
            ring1_exit: 30.0,
        };
        let mut scale = LodScale::Fine;
        // Walk a ray-distance sequence that crosses into the band then oscillates.
        let samples = [10.0, 35.0, 39.0, 40.0, 36.0, 32.0, 31.0, 29.0, 35.0];
        let mut scales = Vec::new();
        for d in samples {
            scale = lod::select_lod(scale, d, cfg);
            scales.push(scale);
        }
        assert_eq!(
            scales,
            [
                LodScale::Fine,
                LodScale::Fine,
                LodScale::Fine,
                LodScale::Coarse2, // promote at enter
                LodScale::Coarse2,
                LodScale::Coarse2,
                LodScale::Coarse2,
                LodScale::Fine, // demote below exit
                LodScale::Fine, // band while fine stays fine
            ]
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

    fn flat_grass_pad() -> BrickMap {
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
        map
    }

    /// Looking straight up from player eye must not burn ~max_steps empty Y bricks.
    #[test]
    fn skyward_ray_above_grass_skips_empty_y_stacks() {
        let map = flat_grass_pad();
        let eye = [0.0, 63.992_126, -20.0];
        let dir = [0.0, 1.0, 0.0];
        let baseline = trace_brick_map_stats(&map, eye, dir, TraceOptions::baseline());
        let skipped = trace_brick_map_stats(&map, eye, dir, TraceOptions::with_skips());
        assert!(baseline.hit.is_none() && skipped.hit.is_none());
        assert!(
            skipped.stats.brick_steps <= 4,
            "pure +Y sky should miss in a few height skips, got {}",
            skipped.stats.brick_steps
        );
        assert!(
            skipped.stats.total() < baseline.stats.total(),
            "height XZ/sky skip must beat baseline: baseline={} skipped={}",
            baseline.stats.total(),
            skipped.stats.total()
        );
        eprintln!(
            "sky +Y steps: baseline {} → skips {} (brick {}/{})",
            baseline.stats.total(),
            skipped.stats.total(),
            baseline.stats.brick_steps,
            skipped.stats.brick_steps
        );
    }

    /// Pitch-up ray: height XZ skip beats baseline Y-crawl through empty air.
    #[test]
    fn pitch_up_above_grass_cheaper_with_height_xz_skip() {
        let map = flat_grass_pad();
        let eye = [0.0, 63.992_126, -20.0];
        let dir = CameraSnapshot::new(eye, 0.0, 0.55).forward().to_array();
        let baseline = trace_brick_map_stats(&map, eye, dir, TraceOptions::baseline());
        let skipped = trace_brick_map_stats(&map, eye, dir, TraceOptions::with_skips());
        assert!(baseline.hit.is_none() && skipped.hit.is_none());
        assert!(
            skipped.stats.brick_steps < baseline.stats.brick_steps,
            "XZ height skip should cut brick steps: baseline={} skipped={}",
            baseline.stats.brick_steps,
            skipped.stats.brick_steps
        );
        assert!(
            skipped.stats.brick_steps < 80,
            "pitch-up miss should stay well under max_steps, got {}",
            skipped.stats.brick_steps
        );
        eprintln!(
            "pitch-up steps: baseline {} → skips {} (brick {}/{})",
            baseline.stats.total(),
            skipped.stats.total(),
            baseline.stats.brick_steps,
            skipped.stats.brick_steps
        );
    }

    /// Off-map air should jump to the height-grid entry, not crawl empty bricks.
    #[test]
    fn off_map_ray_jumps_to_height_grid_entry() {
        let map = flat_grass_pad();
        // Start well south of the pad, aimed down onto its centre grass.
        let eye = [0.0f32, 20.0, -400.0];
        let target = [0.0f32, 1.0, 0.0];
        let mut dir = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        dir = [dir[0] / len, dir[1] / len, dir[2] / len];
        let baseline = trace_brick_map_stats(&map, eye, dir, TraceOptions::baseline());
        let skipped = trace_brick_map_stats(&map, eye, dir, TraceOptions::with_skips());
        assert!(skipped.hit.is_some(), "should reach the grass pad");
        assert!(
            skipped.stats.brick_steps < baseline.stats.brick_steps,
            "off-map approach must beat baseline crawl: baseline={} skipped={}",
            baseline.stats.brick_steps,
            skipped.stats.brick_steps
        );
        assert!(
            skipped.stats.brick_steps < 64,
            "off-map approach must jump to the pad, got {} brick steps",
            skipped.stats.brick_steps
        );
        eprintln!(
            "off-map approach: baseline {} → skips {} (hit)",
            baseline.stats.brick_steps, skipped.stats.brick_steps
        );
    }

    /// Pitch-up ray must stay in the same order as steep look-down (sky must not dominate).
    #[test]
    fn sky_look_not_much_costlier_than_ground_look() {
        let map = flat_grass_pad();
        let eye = [0.0, 63.992_126, -20.0];
        let down = CameraSnapshot::new(eye, 0.0, -0.55).forward().to_array();
        let up = CameraSnapshot::new(eye, 0.0, 0.55).forward().to_array();
        let opts = TraceOptions::with_skips();
        let ground = trace_brick_map_stats(&map, eye, down, opts);
        let sky = trace_brick_map_stats(&map, eye, up, opts);
        assert!(ground.hit.is_some(), "pitch down hits grass");
        assert!(sky.hit.is_none(), "pitch up is sky");
        assert!(
            sky.stats.total() <= 64,
            "sky steps {} should stay modest with height XZ skips",
            sky.stats.total()
        );
        assert!(
            sky.stats.total() as f32 <= (ground.stats.total() as f32) * 20.0 + 16.0,
            "sky steps {} should not dwarf ground steps {}",
            sky.stats.total(),
            ground.stats.total()
        );
        eprintln!(
            "ground vs sky steps: ground {} sky {}",
            ground.stats.total(),
            sky.stats.total()
        );
    }
}
