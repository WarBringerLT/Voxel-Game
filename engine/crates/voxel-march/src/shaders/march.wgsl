const BRICK_SIZE: f32 = 8.0;
const PAGE_TABLE_SIZE: u32 = 16384u;
const MAX_STEPS: u32 = 512u;
const MAX_BRICK_SLOTS: u32 = 8192u;
const CELLS_WORDS_PER_BRICK: u32 = 256u;

struct FrameUniforms {
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec3<f32>,
    _pad0: f32,
    sun_dir: vec3<f32>,
    _pad1: f32,
    sky_horizon: vec3<f32>,
    sky_zenith: vec3<f32>,
    fog_color: vec3<f32>,
    fog_start: f32,
    fog_end: f32,
    brick_count: u32,
    max_steps: u32,
    _pad2: u32,
    _pad3: u32,
}

struct BrickHeader {
    pos: vec4<i32>,
    mask0: vec4<u32>,
    mask1: vec4<u32>,
    mask2: vec4<u32>,
    mask3: vec4<u32>,
}

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<storage, read> page_table: array<u32>;
@group(0) @binding(2) var<storage, read> brick_headers: array<BrickHeader>;
@group(0) @binding(3) var<storage, read> brick_cells: array<u32>;
@group(0) @binding(4) var<storage, read> block_colors: array<vec4<f32>>;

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

fn t_max_voxel(origin: f32, dir: f32, voxel: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    let vf = f32(voxel);
    let next = select(vf, vf + 1.0, dir > 0.0);
    return (next - origin) / dir;
}

fn t_delta_voxel(dir: f32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    return abs(1.0 / dir);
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

fn march_brick(
    origin: vec3<f32>,
    dir: vec3<f32>,
    slot: i32,
    hdr: BrickHeader,
    start_t: f32,
) -> vec4<f32> {
    let pos = origin + dir * start_t;
    var voxel = vec3<i32>(i32(floor(pos.x)), i32(floor(pos.y)), i32(floor(pos.z)));
    let step = dir_sign(dir);
    var t_max = vec3<f32>(
        t_max_voxel(pos.x, dir.x, voxel.x),
        t_max_voxel(pos.y, dir.y, voxel.y),
        t_max_voxel(pos.z, dir.z, voxel.z),
    );
    let t_delta = vec3<f32>(t_delta_voxel(dir.x), t_delta_voxel(dir.y), t_delta_voxel(dir.z));
  let bp = hdr.pos.xyz;

    for (var i = 0u; i < 64u; i++) {
        let local = voxel - bp * i32(BRICK_SIZE);
        if (local.x < 0 || local.y < 0 || local.z < 0 || local.x >= 8 || local.y >= 8 || local.z >= 8) {
            break;
        }
        let index = u32(local.x) + u32(local.z) * 8u + u32(local.y) * 64u;
        if (mask_get(hdr, index)) {
            let bid = cell_id(slot, index);
            if (bid != 0u) {
                let axis = smallest_axis(t_max);
                var normal = vec3<i32>(0, 0, 0);
                if (axis == 0) {
                    normal.x = -step.x;
                } else if (axis == 1) {
                    normal.y = -step.y;
                } else {
                    normal.z = -step.z;
                }
                return vec4<f32>(f32(normal.x), f32(normal.y), f32(normal.z), f32(bid));
            }
        }
        let axis = smallest_axis(t_max);
        if (axis == 0) {
            voxel.x += step.x;
        } else if (axis == 1) {
            voxel.y += step.y;
        } else {
            voxel.z += step.z;
        }
        if (axis == 0) {
            t_max.x += t_delta.x;
        } else if (axis == 1) {
            t_max.y += t_delta.y;
        } else {
            t_max.z += t_delta.z;
        }
    }
    return vec4<f32>(0.0, 0.0, 0.0, -1.0);
}

fn trace_world(origin: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    var brick = floor_brick(origin);
    let step = dir_sign(dir);
    var t_max = vec3<f32>(
        t_max_brick(origin.x, dir.x, brick.x),
        t_max_brick(origin.y, dir.y, brick.y),
        t_max_brick(origin.z, dir.z, brick.z),
    );
    let t_delta = vec3<f32>(t_delta_brick(dir.x), t_delta_brick(dir.y), t_delta_brick(dir.z));

    for (var s = 0u; s < MAX_STEPS; s++) {
        if (s >= frame.max_steps) {
            break;
        }
        let slot = brick_slot(vec3<i32>(brick));
        if (slot >= 0) {
            let hdr = brick_headers[slot];
            let hit = march_brick(origin, dir, slot, hdr, 0.0);
            if (hit.w >= 0.0) {
                return hit;
            }
        }
        let axis = smallest_axis(t_max);
        if (axis == 0) {
            brick.x += step.x;
            t_max.x += t_delta.x;
        } else if (axis == 1) {
            brick.y += step.y;
            t_max.y += t_delta.y;
        } else {
            brick.z += step.z;
            t_max.z += t_delta.z;
        }
    }
    return vec4<f32>(0.0, 0.0, 0.0, -1.0);
}

fn shade(hit: vec4<f32>) -> vec3<f32> {
    let bid = u32(hit.w);
    let albedo = block_colors[bid].rgb;
    let n = normalize(hit.xyz);
    let sun = normalize(frame.sun_dir);
    let lambert = max(dot(n, sun), 0.0);
    let ambient = 0.25;
    return albedo * (ambient + 0.75 * lambert);
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let t = clamp(dir.y * 0.5 + 0.5, 0.0, 1.0);
    return mix(frame.sky_horizon, frame.sky_zenith, t);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let near = frame.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
    let far = frame.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    let p0 = near.xyz / near.w;
    let p1 = far.xyz / far.w;
    let dir = normalize(p1 - p0);
    let origin = frame.camera_pos;

    let hit = trace_world(origin, dir);
    var color: vec3<f32>;
    if (hit.w < 0.0) {
        color = sky_color(dir);
    } else {
        color = shade(hit);
    }
    let dist = length(p1 - origin);
    let fog = clamp((dist - frame.fog_start) / (frame.fog_end - frame.fog_start), 0.0, 1.0);
    color = mix(color, frame.fog_color, fog);
    return vec4<f32>(color, 1.0);
}