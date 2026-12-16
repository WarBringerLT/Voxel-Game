// Falling rain / snow around the camera: one instanced quad per particle,
// drawn after the march (and vehicles) with the march's reverse-Z depth so
// terrain and buildings hide them. Particles live in a box of side
// `params.z` centred on the eye; positions are world-fixed (wrapped into the
// box), so walking does not drag the rain along. A particle below the top
// of its brick column (under a roof or a tree crown) is dropped.
// Projection mirrors the march camera exactly (see vehicle.wgsl).

struct Precip {
    /// xyz eye (cubes), w tan(half fov y).
    eye: vec4<f32>,
    /// xyz camera right, w aspect.
    right: vec4<f32>,
    /// xyz camera up, w radians per pixel.
    up: vec4<f32>,
    /// xyz camera forward, w 1 = encode sRGB in shader.
    forward: vec4<f32>,
    /// x rain instances, y snow instances, z box side (cubes), w seconds (wraps).
    params: vec4<f32>,
    /// xyz rain drift offset (cubes, wrapped), w streak length (cubes).
    rain_offset: vec4<f32>,
    /// xyz snow drift offset (cubes, wrapped), w flake size (cubes).
    snow_offset: vec4<f32>,
    /// xyz unit fall direction of rain, w exposure.
    rain_dir: vec4<f32>,
    /// rgb linear rain colour, w opacity.
    rain_color: vec4<f32>,
    /// rgb linear snow colour, w opacity.
    snow_color: vec4<f32>,
    /// Column grid: origin bx, origin bz, size x, size z.
    grid: vec4<i32>,
}

@group(0) @binding(0) var<uniform> u: Precip;
@group(0) @binding(1) var<storage, read> column_skips: array<i32>;

const DEPTH_NEAR: f32 = 1.0;
const BRICK: f32 = 8.0;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    /// xy quad coordinates (-1..1 across, 0..1 along a streak), z alpha,
    /// w 1 = rain.
    @location(0) uv: vec4<f32>,
}

fn hash_u(x: u32) -> u32 {
    var h = x * 0x9E3779B9u;
    h = (h ^ (h >> 16u)) * 0x85EBCA6Bu;
    h = (h ^ (h >> 13u)) * 0xC2B2AE35u;
    return h ^ (h >> 16u);
}

fn hash3(i: u32, salt: u32) -> vec3<f32> {
    let a = hash_u(i ^ salt);
    let b = hash_u(a + 0x68E31DA4u);
    let c = hash_u(b + 0xB5297A4Du);
    return vec3<f32>(f32(a & 0xFFFFFFu), f32(b & 0xFFFFFFu), f32(c & 0xFFFFFFu)) / 16777216.0;
}

/// Euclidean `v mod n` as an index (`n > 0`).
fn wrap_index(v: i32, n: i32) -> u32 {
    let m = v % n;
    return u32(select(m, m + n, m < 0));
}

fn wrap(x: vec3<f32>, b: f32) -> vec3<f32> {
    return x - b * floor(x / b);
}

/// Top solid cube Y + 1 of the brick column under `p` (very low when empty
/// or outside the resident grid).
fn column_top(p: vec3<f32>) -> f32 {
    let bx = i32(floor(p.x / BRICK));
    let bz = i32(floor(p.z / BRICK));
    let ix = bx - u.grid.x;
    let iz = bz - u.grid.y;
    if (ix < 0 || iz < 0 || ix >= u.grid.z || iz >= u.grid.w) {
        return -1.0e9;
    }
    // Toroidal grid: physical slot is the column mod the window size.
    let px = wrap_index(bx, u.grid.z);
    let pz = wrap_index(bz, u.grid.w);
    let idx = (pz * u32(u.grid.z) + px) * 2u;
    let mx = column_skips[idx + 1u];
    if (mx < -1000000) {
        return -1.0e9;
    }
    return f32(mx) + 1.0;
}

fn corner(vi: u32) -> vec2<f32> {
    switch (vi) {
        case 0u: { return vec2<f32>(-1.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        case 3u: { return vec2<f32>(-1.0, 0.0); }
        case 4u: { return vec2<f32>(1.0, 1.0); }
        default: { return vec2<f32>(-1.0, 1.0); }
    }
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    var out: VsOut;
    let rain_n = u32(u.params.x);
    let is_rain = ii < rain_n;
    let idx = select(ii - rain_n, ii, is_rain);
    let h = hash3(idx, select(0x51ED27u, 0xA341316Cu, is_rain));
    let side_len = u.params.z;
    let off = select(u.snow_offset.xyz, u.rain_offset.xyz, is_rain);
    let base = u.eye.xyz - vec3<f32>(side_len * 0.5);
    var p = base + wrap(h * side_len + off - base, side_len);
    if (!is_rain) {
        // Flakes flutter as they fall.
        let ph = h.x * 6.2831853 + u.params.w * (0.7 + 0.8 * h.y);
        p.x += sin(ph) * 4.0;
        p.z += cos(ph * 0.73 + h.z * 6.2831853) * 4.0;
    }
    let rel = p - u.eye.xyz;
    let dist = length(rel);
    // Fade out toward the box edge and right at the lens.
    var alpha = (1.0 - smoothstep(0.32 * side_len, 0.48 * side_len, dist))
        * smoothstep(30.0, 90.0, dist);
    // Under a roof / tree crown: no rain.
    if (p.y < column_top(p)) {
        alpha = 0.0;
    }
    let c = corner(vi % 6u);
    let px = max(dist * u.up.w, 1.0e-3);
    var world = p;
    if (is_rain) {
        let axis = u.rain_dir.xyz;
        let view = rel / max(dist, 1.0e-3);
        var across = cross(axis, view);
        let al = length(across);
        across = select(u.right.xyz, across / al, al > 1.0e-4);
        // Real drops are far thinner than a pixel: keep ≥ 1 px, fade instead.
        let width = max(0.2, px * 1.0);
        alpha *= clamp(0.45 / px, 0.5, 1.0) * u.rain_color.w;
        world = p + across * (c.x * width * 0.5) - axis * (c.y * u.rain_offset.w);
    } else {
        let size = max(u.snow_offset.w, px * 1.6);
        alpha *= clamp(u.snow_offset.w / px, 0.3, 1.0) * u.snow_color.w;
        world = p + u.right.xyz * (c.x * size * 0.5) + u.up.xyz * ((c.y * 2.0 - 1.0) * size * 0.5);
    }
    let r = world - u.eye.xyz;
    let vx = dot(r, u.right.xyz);
    let vy = dot(r, u.up.xyz);
    let vz = dot(r, u.forward.xyz);
    out.clip = vec4<f32>(vx / (u.eye.w * u.right.w), vy / u.eye.w, DEPTH_NEAR, vz);
    if (alpha <= 0.002) {
        // Degenerate and clipped.
        out.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
    }
    out.uv = vec4<f32>(c.x, c.y, alpha, select(0.0, 1.0, is_rain));
    return out;
}

fn tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = x * (2.51 * x + 0.03);
    let b = x * (2.43 * x + 0.59) + 0.14;
    return clamp(a / b, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var a = in.uv.z;
    var col: vec3<f32>;
    if (in.uv.w > 0.5) {
        // Streak: soft across, brightest at the head, tapering tail.
        a *= (1.0 - abs(in.uv.x)) * (1.0 - in.uv.y * 0.75) * smoothstep(0.0, 0.12, in.uv.y);
        col = u.rain_color.rgb;
    } else {
        let q = vec2<f32>(in.uv.x, in.uv.y * 2.0 - 1.0);
        a *= 1.0 - smoothstep(0.35, 1.0, length(q));
        col = u.snow_color.rgb;
    }
    if (a <= 0.003) {
        discard;
    }
    var c = tonemap(col * u.rain_dir.w);
    if (u.forward.w > 0.5) {
        c = linear_to_srgb(c);
    }
    return vec4<f32>(c, clamp(a, 0.0, 1.0));
}
