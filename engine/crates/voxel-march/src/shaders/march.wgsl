const BRICK_SIZE: f32 = 8.0;
const PAGE_TABLE_SIZE: u32 = 32768u;
const MAX_STEPS: u32 = 512u;
const MAX_BRICK_SLOTS: u32 = 16384u;
const CELLS_WORDS_PER_BRICK: u32 = 256u;

// Layout must match Rust `FrameUniforms` (vec4-backed fields, 208 bytes).
// Primary rays use camera basis (not inv_view_proj) so NDC Y maps to look
// elevation without depending on mat4 uniform multiply conventions.
struct FrameUniforms {
    cam_forward: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_zenith: vec4<f32>,
    fog_color: vec4<f32>,
    tan_half_fov_y: f32,
    aspect: f32,
    fog_start: f32,
    fog_end: f32,
    brick_count: u32,
    max_steps: u32,
    /// 0 = shaded, 1 = ray-step heatmap
    debug_mode: u32,
    /// bit0 empty-brick, bit1 height, bit2 canopy (AABB)
    skip_flags: u32,
    height_origin_bx: i32,
    height_origin_bz: i32,
    height_size_x: u32,
    height_size_z: u32,
    /// Promote to 2× when ray t ≥ enter; 0 disables LOD (WP-E08).
    lod_enter: f32,
    /// Demote to 1× when ray t < exit (`exit < enter`).
    lod_exit: f32,
    /// 0 = Cascades (default), 1 = Ray taps stub, 2 = Off (WP-E10 / SETTINGS)
    shadow_technique: u32,
    /// 0 = Off, 1 = Low, 2 = Medium, 3 = High
    shadow_quality: u32,
    _pad_end: vec4<u32>,
}

struct BrickHeader {
    pos: vec4<i32>,
    mask0: vec4<u32>,
    mask1: vec4<u32>,
    mask2: vec4<u32>,
    mask3: vec4<u32>,
    aabb_min: vec4<u32>,
    aabb_max: vec4<u32>,
}

struct TraceOut {
    hit: vec4<f32>,
    steps: u32,
    /// Hit distance along the primary ray (cube units); unused on miss.
    t: f32,
}

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<storage, read> page_table: array<u32>;
@group(0) @binding(2) var<storage, read> brick_headers: array<BrickHeader>;
@group(0) @binding(3) var<storage, read> brick_cells: array<u32>;
@group(0) @binding(4) var<storage, read> block_colors: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> column_skips: array<i32>;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let pos = positions[vid];
    var out: VertexOut;
    out.clip = vec4<f32>(pos, 0.0, 1.0);
    out.uv = pos * 0.5 + vec2<f32>(0.5, 0.5);
    return out;
}

/// Must match `mix3_page` in `voxel-upload` (CPU page-table insert).
fn mix3(x: i32, y: i32, z: i32) -> u32 {
    var h = u32(x) * 0x9E3779B9u;
    h = (h ^ u32(y)) * 0xC2B2AE3Du;
    h = (h ^ u32(z)) * 0x165667B1u;
    return h ^ (h >> 16u);
}

fn brick_slot(bp: vec3<i32>) -> i32 {
    let key = mix3(bp.x, bp.y, bp.z) & (PAGE_TABLE_SIZE - 1u);
    var probe = key;
    for (var i = 0u; i < 32u; i++) {
        let entry = page_table[probe];
        if (entry == 0u) {
            return -1;
        }
        let slot = i32(entry - 1u);
        let hdr = brick_headers[slot];
        if (hdr.pos.x == bp.x && hdr.pos.y == bp.y && hdr.pos.z == bp.z) {
            return slot;
        }
        probe = (probe + 1u) & (PAGE_TABLE_SIZE - 1u);
    }
    return -1;
}

fn mask_word(hdr: BrickHeader, word: u32) -> u32 {
    if (word < 4u) {
        return hdr.mask0[word];
    }
    if (word < 8u) {
        return hdr.mask1[word - 4u];
    }
    if (word < 12u) {
        return hdr.mask2[word - 8u];
    }
    return hdr.mask3[word - 12u];
}

fn mask_get(hdr: BrickHeader, index: u32) -> bool {
    let word = index >> 5u;
    let bit = index & 31u;
    let w = mask_word(hdr, word);
    return ((w >> bit) & 1u) == 1u;
}

fn cell_id(slot: i32, index: u32) -> u32 {
    let base = u32(slot) * CELLS_WORDS_PER_BRICK + (index >> 1u);
    let packed = brick_cells[base];
    if ((index & 1u) == 0u) {
        return packed & 0xFFFFu;
    }
    return packed >> 16u;
}

fn floor_brick(p: vec3<f32>) -> vec3<i32> {
    return vec3<i32>(i32(floor(p.x / BRICK_SIZE)), i32(floor(p.y / BRICK_SIZE)), i32(floor(p.z / BRICK_SIZE)));
}

fn dir_sign(d: vec3<f32>) -> vec3<i32> {
    return vec3<i32>(
        select(-1, 1, d.x > 0.0),
        select(-1, 1, d.y > 0.0),
        select(-1, 1, d.z > 0.0),
    );
}

fn t_max_brick(origin: f32, dir: f32, brick: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    let brick_f = f32(brick);
    let next = select(brick_f * BRICK_SIZE, (brick_f + 1.0) * BRICK_SIZE, dir > 0.0);
    return (next - origin) / dir;
}

fn t_delta_brick(dir: f32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    return abs(BRICK_SIZE / dir);
}

fn t_max_voxel_scaled(origin: f32, dir: f32, voxel: i32, scale: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    let vf = f32(voxel);
    let next = select(vf, vf + f32(scale), dir > 0.0);
    return (next - origin) / dir;
}

fn t_delta_voxel_scaled(dir: f32, scale: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    return abs(f32(scale) / dir);
}

fn snap_voxel(v: i32, scale: i32) -> i32 {
    // Floor-divide toward −∞ for negative world cubes.
    if (v >= 0) {
        return (v / scale) * scale;
    }
    return ((v - scale + 1) / scale) * scale;
}

fn select_lod(prev: i32, distance: f32) -> i32 {
    if (frame.lod_enter <= 0.0) {
        return 1;
    }
    let d = max(distance, 0.0);
    let enter2 = frame.lod_enter * 2.0;
    let exit2 = frame.lod_exit * 2.0;
    // Ring 0 (1×) → ring 1 (2×) → ring 2 (4×) with hysteresis.
    if (prev == 1 && d >= frame.lod_enter) {
        return select(4, 2, d >= enter2);
    }
    if (prev == 2) {
        if (d >= enter2) {
            return 4;
        }
        if (d < frame.lod_exit) {
            return 1;
        }
        return 2;
    }
    if (prev == 4) {
        if (d < exit2) {
            return select(1, 2, d < frame.lod_exit);
        }
        return 4;
    }
    return prev;
}

fn sample_virtual_cell(slot: i32, hdr: BrickHeader, base: vec3<i32>, voxel: vec3<i32>, scale: i32) -> vec4<f32> {
    // Prefer the highest solid fine cell so LOD 2× surfaces keep grass_top (not dirt below).
    var best = vec4<f32>(0.0, 0.0, 0.0, -1.0);
    var best_y = -2147483648;
    for (var dy = 0; dy < scale; dy++) {
        for (var dz = 0; dz < scale; dz++) {
            for (var dx = 0; dx < scale; dx++) {
                let fine = voxel + vec3<i32>(dx, dy, dz);
                let local = fine - base;
                if (local.x < 0 || local.y < 0 || local.z < 0 || local.x >= 8 || local.y >= 8 || local.z >= 8) {
                    continue;
                }
                let index = u32(local.x) + u32(local.z) * 8u + u32(local.y) * 64u;
                if (mask_get(hdr, index)) {
                    let bid = cell_id(slot, index);
                    if (bid != 0u && fine.y >= best_y) {
                        best_y = fine.y;
                        best = vec4<f32>(f32(fine.x), f32(fine.y), f32(fine.z), f32(bid));
                    }
                }
            }
        }
    }
    return best;
}

fn smallest_axis(t: vec3<f32>) -> i32 {
    if (t.x < t.y) {
        if (t.x < t.z) {
            return 0;
        }
        return 2;
    }
    if (t.y < t.z) {
        return 1;
    }
    return 2;
}

fn skip_empty() -> bool {
    return (frame.skip_flags & 1u) != 0u;
}

fn skip_height() -> bool {
    return (frame.skip_flags & 2u) != 0u;
}

fn skip_canopy() -> bool {
    return (frame.skip_flags & 4u) != 0u;
}

fn column_at(bx: i32, bz: i32) -> vec2<i32> {
    let ix = bx - frame.height_origin_bx;
    let iz = bz - frame.height_origin_bz;
    if (ix < 0 || iz < 0 || u32(ix) >= frame.height_size_x || u32(iz) >= frame.height_size_z) {
        return vec2<i32>(2147483647, -2147483648);
    }
    let idx = (u32(iz) * frame.height_size_x + u32(ix)) * 2u;
    return vec2<i32>(column_skips[idx], column_skips[idx + 1u]);
}

fn aabb_empty(hdr: BrickHeader) -> bool {
    return hdr.aabb_max.x < hdr.aabb_min.x
        || hdr.aabb_max.y < hdr.aabb_min.y
        || hdr.aabb_max.z < hdr.aabb_min.z;
}

fn slab_axis(o: f32, d: f32, mn: f32, mx: f32, t0: ptr<function, f32>, t1: ptr<function, f32>) -> bool {
    if (abs(d) < 1e-8) {
        return o >= mn && o <= mx;
    }
    let inv = 1.0 / d;
    var a = (mn - o) * inv;
    var b = (mx - o) * inv;
    if (a > b) {
        let tmp = a;
        a = b;
        b = tmp;
    }
    *t0 = max(*t0, a);
    *t1 = min(*t1, b);
    return *t0 <= *t1;
}

fn ray_aabb_enter(
    origin: vec3<f32>,
    dir: vec3<f32>,
    bmin: vec3<f32>,
    bmax: vec3<f32>,
    t_min: f32,
) -> f32 {
    var t0 = t_min;
    var t1 = 1e30;
    if (!slab_axis(origin.x, dir.x, bmin.x, bmax.x, &t0, &t1)) {
        return -1.0;
    }
    if (!slab_axis(origin.y, dir.y, bmin.y, bmax.y, &t0, &t1)) {
        return -1.0;
    }
    if (!slab_axis(origin.z, dir.z, bmin.z, bmax.z, &t0, &t1)) {
        return -1.0;
    }
    if (t1 < t_min) {
        return -1.0;
    }
    return max(t0, t_min);
}

/// Returns hit as (normal.xyz, block_id) in `.hit` and distance in `.t`. Miss ⇒ `.hit.w < 0`.
fn march_brick(
    origin: vec3<f32>,
    dir: vec3<f32>,
    slot: i32,
    hdr: BrickHeader,
    start_t: f32,
    scale: i32,
    steps: ptr<function, u32>,
) -> TraceOut {
    var t = max(start_t, 0.0);
    var pos = origin + dir * t;
    var voxel = vec3<i32>(
        snap_voxel(i32(floor(pos.x)), scale),
        snap_voxel(i32(floor(pos.y)), scale),
        snap_voxel(i32(floor(pos.z)), scale),
    );
    let bp = hdr.pos.xyz;
    let base = bp * i32(BRICK_SIZE);
    let max_corner = i32(BRICK_SIZE) - scale;
    voxel = clamp(voxel, base, base + vec3<i32>(max_corner, max_corner, max_corner));
    let step = dir_sign(dir) * scale;
    var t_max = vec3<f32>(
        t_max_voxel_scaled(pos.x, dir.x, voxel.x, scale),
        t_max_voxel_scaled(pos.y, dir.y, voxel.y, scale),
        t_max_voxel_scaled(pos.z, dir.z, voxel.z, scale),
    );
    let t_delta = vec3<f32>(
        t_delta_voxel_scaled(dir.x, scale),
        t_delta_voxel_scaled(dir.y, scale),
        t_delta_voxel_scaled(dir.z, scale),
    );

    let max_iters = 64u / max(u32(scale), 1u);
    for (var i = 0u; i < max_iters; i++) {
        *steps = *steps + 1u;
        let local = voxel - base;
        if (local.x < 0 || local.y < 0 || local.z < 0
            || local.x + scale > i32(BRICK_SIZE)
            || local.y + scale > i32(BRICK_SIZE)
            || local.z + scale > i32(BRICK_SIZE)) {
            break;
        }
        let sample = sample_virtual_cell(slot, hdr, base, voxel, scale);
        if (sample.w >= 0.0) {
            let axis = smallest_axis(t_max);
            var normal = vec3<i32>(0, 0, 0);
            if (axis == 0) {
                normal.x = -clamp(step.x, -1, 1);
            } else if (axis == 1) {
                normal.y = -clamp(step.y, -1, 1);
            } else {
                normal.z = -clamp(step.z, -1, 1);
            }
            return TraceOut(
                vec4<f32>(f32(normal.x), f32(normal.y), f32(normal.z), sample.w),
                *steps,
                t,
            );
        }
        let axis = smallest_axis(t_max);
        if (axis == 0) {
            voxel.x += step.x;
            t = t_max.x;
            t_max.x += t_delta.x;
        } else if (axis == 1) {
            voxel.y += step.y;
            t = t_max.y;
            t_max.y += t_delta.y;
        } else {
            voxel.z += step.z;
            t = t_max.z;
            t_max.z += t_delta.z;
        }
    }
    return TraceOut(vec4<f32>(0.0, 0.0, 0.0, -1.0), *steps, t);
}

fn reinit_brick_dda(
    origin: vec3<f32>,
    dir: vec3<f32>,
    t: f32,
) -> vec3<i32> {
    let pos = origin + dir * t;
    return floor_brick(pos);
}

fn column_in_grid(bx: i32, bz: i32) -> bool {
    let ix = bx - frame.height_origin_bx;
    let iz = bz - frame.height_origin_bz;
    return ix >= 0 && iz >= 0 && u32(ix) < frame.height_size_x && u32(iz) < frame.height_size_z;
}

fn column_above_terrain(brick: vec3<i32>, col: vec2<i32>) -> bool {
    // Empty column (min > max) or brick Y above column max solid brick.
    if (col.x > col.y) {
        return true;
    }
    let max_by = i32(floor(f32(col.y) / BRICK_SIZE));
    return brick.y > max_by;
}

fn ray_may_enter_height_grid_xz(origin: vec3<f32>, dir: vec3<f32>, t: f32) -> bool {
    let xmin = f32(frame.height_origin_bx) * BRICK_SIZE;
    let xmax = f32(frame.height_origin_bx + i32(frame.height_size_x)) * BRICK_SIZE;
    let zmin = f32(frame.height_origin_bz) * BRICK_SIZE;
    let zmax = f32(frame.height_origin_bz + i32(frame.height_size_z)) * BRICK_SIZE;
    let ox = origin.x + dir.x * t;
    let oz = origin.z + dir.z * t;
    var t0 = 0.0;
    var t1 = 1e30;
    // X slab
    if (abs(dir.x) < 1e-8) {
        if (ox < xmin || ox > xmax) {
            return false;
        }
    } else {
        let inv = 1.0 / dir.x;
        var a = (xmin - ox) * inv;
        var b = (xmax - ox) * inv;
        if (a > b) {
            let tmp = a;
            a = b;
            b = tmp;
        }
        t0 = max(t0, a);
        t1 = min(t1, b);
        if (t0 > t1) {
            return false;
        }
    }
    // Z slab
    if (abs(dir.z) < 1e-8) {
        if (oz < zmin || oz > zmax) {
            return false;
        }
    } else {
        let inv = 1.0 / dir.z;
        var a = (zmin - oz) * inv;
        var b = (zmax - oz) * inv;
        if (a > b) {
            let tmp = a;
            a = b;
            b = tmp;
        }
        t0 = max(t0, a);
        t1 = min(t1, b);
        if (t0 > t1) {
            return false;
        }
    }
    return t1 >= 0.0;
}

fn trace_world(origin: vec3<f32>, dir: vec3<f32>) -> TraceOut {
    var steps = 0u;
    var t = 0.0;
    var lod_scale = 1;

    // Downward entry: jump onto the height plane when starting in open air.
    if (skip_height() && dir.y < -1e-8) {
        let bp0 = floor_brick(origin);
        let col0 = column_at(bp0.x, bp0.z);
        if (col0.x <= col0.y) {
            let top = f32(col0.y) + 1.0;
            if (origin.y > top) {
                let t_plane = (top - origin.y) / dir.y;
                if (t_plane > 0.0) {
                    t = t_plane;
                }
            }
        }
    }

    var brick = reinit_brick_dda(origin, dir, t);
    let step = dir_sign(dir);
    var pos = origin + dir * t;
    var t_max = vec3<f32>(
        t_max_brick(pos.x, dir.x, brick.x),
        t_max_brick(pos.y, dir.y, brick.y),
        t_max_brick(pos.z, dir.z, brick.z),
    );
    let t_delta = vec3<f32>(t_delta_brick(dir.x), t_delta_brick(dir.y), t_delta_brick(dir.z));

    for (var s = 0u; s < MAX_STEPS; s++) {
        if (s >= frame.max_steps) {
            break;
        }
        steps = steps + 1u;
        lod_scale = select_lod(lod_scale, t);

        // Height-map air jumps: above column max (or empty) → no empty-Y crawl.
        // Looking down jumps onto the plane; sky/level advances XZ only (video height map).
        if (skip_height()) {
            if (!column_in_grid(brick.x, brick.z)) {
                if (!ray_may_enter_height_grid_xz(origin, dir, t)) {
                    return TraceOut(vec4<f32>(0.0, 0.0, 0.0, -1.0), steps, t);
                }
                // May re-enter the map XZ — XZ-skip without Y crawl.
                let axis_xz = select(2, 0, t_max.x < t_max.z);
                let t_face = select(t_max.z, t_max.x, axis_xz == 0);
                if (t_face >= 1e29) {
                    return TraceOut(vec4<f32>(0.0, 0.0, 0.0, -1.0), steps, t);
                }
                if (axis_xz == 0) {
                    brick.x += step.x;
                    t = t_max.x;
                    t_max.x += t_delta.x;
                } else {
                    brick.z += step.z;
                    t = t_max.z;
                    t_max.z += t_delta.z;
                }
                lod_scale = select_lod(lod_scale, t);
                pos = origin + dir * t;
                brick.y = i32(floor(pos.y / BRICK_SIZE));
                t_max.y = t_max_brick(pos.y, dir.y, brick.y);
                if (t > 8192.0) {
                    break;
                }
                continue;
            }
            let col = column_at(brick.x, brick.z);
            if (column_above_terrain(brick, col)) {
                var handled = false;
                if (col.x <= col.y && dir.y < -1e-8) {
                    let top = f32(col.y) + 1.0;
                    let t_plane = (top - origin.y) / dir.y;
                    if (t_plane > t + 1e-4) {
                        t = t_plane;
                        lod_scale = select_lod(lod_scale, t);
                        brick = reinit_brick_dda(origin, dir, t);
                        pos = origin + dir * t;
                        t_max = vec3<f32>(
                            t_max_brick(pos.x, dir.x, brick.x),
                            t_max_brick(pos.y, dir.y, brick.y),
                            t_max_brick(pos.z, dir.z, brick.z),
                        );
                        handled = true;
                    }
                }
                if (!handled) {
                    // XZ macro skip — pure vertical sky misses immediately.
                    let axis_xz = select(2, 0, t_max.x < t_max.z);
                    let t_face = select(t_max.z, t_max.x, axis_xz == 0);
                    if (t_face >= 1e29) {
                        return TraceOut(vec4<f32>(0.0, 0.0, 0.0, -1.0), steps, t);
                    }
                    if (axis_xz == 0) {
                        brick.x += step.x;
                        t = t_max.x;
                        t_max.x += t_delta.x;
                    } else {
                        brick.z += step.z;
                        t = t_max.z;
                        t_max.z += t_delta.z;
                    }
                    lod_scale = select_lod(lod_scale, t);
                    pos = origin + dir * t;
                    brick.y = i32(floor(pos.y / BRICK_SIZE));
                    t_max.y = t_max_brick(pos.y, dir.y, brick.y);
                    if (t > 8192.0) {
                        break;
                    }
                    continue;
                }
                continue;
            }
        }

        let slot = brick_slot(brick);
        if (slot >= 0) {
            let hdr = brick_headers[slot];
            var enter = true;
            var start_t = t;
            if (skip_empty() && aabb_empty(hdr)) {
                enter = false;
            } else if (skip_canopy() && !aabb_empty(hdr)) {
                let bmin = vec3<f32>(
                    f32(hdr.pos.x * i32(BRICK_SIZE) + i32(hdr.aabb_min.x)),
                    f32(hdr.pos.y * i32(BRICK_SIZE) + i32(hdr.aabb_min.y)),
                    f32(hdr.pos.z * i32(BRICK_SIZE) + i32(hdr.aabb_min.z)),
                );
                let bmax = vec3<f32>(
                    f32(hdr.pos.x * i32(BRICK_SIZE) + i32(hdr.aabb_max.x) + 1),
                    f32(hdr.pos.y * i32(BRICK_SIZE) + i32(hdr.aabb_max.y) + 1),
                    f32(hdr.pos.z * i32(BRICK_SIZE) + i32(hdr.aabb_max.z) + 1),
                );
                let t_aabb = ray_aabb_enter(origin, dir, bmin, bmax, t);
                if (t_aabb < 0.0) {
                    enter = false;
                } else {
                    start_t = t_aabb;
                    lod_scale = select_lod(lod_scale, start_t);
                }
            }
            if (enter) {
                let hit = march_brick(origin, dir, slot, hdr, start_t, lod_scale, &steps);
                if (hit.hit.w >= 0.0) {
                    return hit;
                }
            }
        }

        let axis = smallest_axis(t_max);
        if (axis == 0) {
            brick.x += step.x;
            t = t_max.x;
            t_max.x += t_delta.x;
        } else if (axis == 1) {
            brick.y += step.y;
            t = t_max.y;
            t_max.y += t_delta.y;
        } else {
            brick.z += step.z;
            t = t_max.z;
            t_max.z += t_delta.z;
        }
        if (t > 8192.0) {
            break;
        }
    }
    return TraceOut(vec4<f32>(0.0, 0.0, 0.0, -1.0), steps, t);
}

/// Cascaded heightfield / brick-mip sun visibility (WP-E10).
/// Near / mid / far use 1 / 8 / 16 cube strides (brick-mip). Not cube DDA rays.
fn cascade_lit(pos: vec3<f32>, sun: vec3<f32>) -> f32 {
    let technique = frame.shadow_technique;
    // Ray taps = selectable stub (lit) until a later package budgets taps.
    if (technique == 2u || technique == 1u || frame.shadow_quality == 0u) {
        return 1.0;
    }
    let dist = length(pos - frame.camera_pos.xyz);
    var stride: f32;
    var max_taps: u32;
    if (dist < 64.0) {
        stride = 1.0;
        max_taps = 24u;
    } else if (dist < 192.0) {
        stride = BRICK_SIZE;
        max_taps = 20u;
    } else {
        stride = BRICK_SIZE * 2.0;
        max_taps = 16u;
    }
    if (frame.shadow_quality == 1u) {
        max_taps = max_taps / 2u;
    } else if (frame.shadow_quality == 3u) {
        max_taps = max_taps + max_taps / 2u;
    }

    var p = pos + sun * 0.35;
    for (var i = 0u; i < max_taps; i++) {
        // Above-max samples use column height only (no cube DDA through grass).
        p = p + sun * stride;
        if (p.y > 4096.0) {
            break;
        }
        let bx = i32(floor(p.x / BRICK_SIZE));
        let bz = i32(floor(p.z / BRICK_SIZE));
        let col = column_at(bx, bz);
        // Occlude only when the sample is at/below column max solid/grass height.
        if (col.x <= col.y && f32(col.y) + 0.05 > p.y) {
            return 0.32;
        }
    }
    return 1.0;
}

fn shade(hit: vec4<f32>, pos: vec3<f32>, dist: f32) -> vec3<f32> {
    let bid = u32(hit.w);
    let albedo = block_colors[bid].rgb;
    let raw_n = normalize(hit.xyz);
    // Flat cube tops must read continuous (only sides reveal hills/holes/cliffs).
    // Distance flatten still kills far grazing sparkle on leftover side hits.
    let top_w = smoothstep(0.15, 0.85, max(raw_n.y, 0.0));
    let dist_w = smoothstep(36.0, 180.0, dist);
    let flatten = max(top_w, dist_w);
    var n = normalize(mix(raw_n, vec3<f32>(0.0, 1.0, 0.0), flatten));
    let sun = normalize(frame.sun_dir.xyz);
    let lambert = max(dot(n, sun), 0.0);
    let ambient = mix(0.20, 0.34, flatten);
    let diffuse = mix(0.80, 0.38, flatten);
    let lit = cascade_lit(pos, sun);
    // Soft contact darkening on exposed sides (cliffs / holes); tops stay even.
    let side = 1.0 - top_w;
    let ao = 1.0 - 0.22 * side;
    // Grazing edge fade: reduces inch-cube outlines when looking across flats.
    let view = normalize(frame.camera_pos.xyz - pos);
    let graze = 1.0 - smoothstep(0.02, 0.22, abs(dot(raw_n, view)));
    let edge_fade = 1.0 - 0.12 * graze * (0.35 + 0.65 * flatten);
    return albedo * (ambient + diffuse * lambert * lit) * ao * edge_fade;
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let t = clamp(dir.y * 0.5 + 0.5, 0.0, 1.0);
    return mix(frame.sky_horizon.xyz, frame.sky_zenith.xyz, t);
}

fn heatmap_color(steps: u32) -> vec3<f32> {
    let t = clamp(f32(steps) / max(f32(frame.max_steps), 1.0), 0.0, 1.0);
    // cool (few) → hot (many)
    if (t < 0.25) {
        let u = t / 0.25;
        return mix(vec3<f32>(0.05, 0.1, 0.45), vec3<f32>(0.1, 0.55, 0.85), u);
    }
    if (t < 0.5) {
        let u = (t - 0.25) / 0.25;
        return mix(vec3<f32>(0.1, 0.55, 0.85), vec3<f32>(0.2, 0.85, 0.25), u);
    }
    if (t < 0.75) {
        let u = (t - 0.5) / 0.25;
        return mix(vec3<f32>(0.2, 0.85, 0.25), vec3<f32>(0.95, 0.85, 0.15), u);
    }
    let u = (t - 0.75) / 0.25;
    return mix(vec3<f32>(0.95, 0.85, 0.15), vec3<f32>(0.95, 0.15, 0.08), u);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // UV from clip xy (`uv = pos * 0.5 + 0.5`) with wgpu Y-up → NDC `uv*2-1`
    // (no extra Y flip). +ndc.y aims along cam_up (sky when pitch ≈ 0).
    let ndc = in.uv * 2.0 - 1.0;
    let half_v = frame.tan_half_fov_y;
    let half_h = half_v * frame.aspect;
    let dir = normalize(
        frame.cam_forward.xyz
            + frame.cam_right.xyz * (ndc.x * half_h)
            + frame.cam_up.xyz * (ndc.y * half_v)
    );
    let origin = frame.camera_pos.xyz;

    let traced = trace_world(origin, dir);
    var color: vec3<f32>;
    if (frame.debug_mode == 1u) {
        color = heatmap_color(traced.steps);
    } else if (traced.hit.w < 0.0) {
        // Sky only — never fog with far-plane length (that painted solid beige).
        color = sky_color(dir);
    } else {
        let hit_pos = origin + dir * traced.t;
        color = shade(traced.hit, hit_pos, traced.t);
        // Hit-distance haze (ENGINE Stage 1 minimum). Uses traced.t only — not far-plane.
        let fog_t = smoothstep(frame.fog_start, frame.fog_end, traced.t);
        color = mix(color, frame.fog_color.xyz, fog_t);
    }
    return vec4<f32>(color, 1.0);
}
