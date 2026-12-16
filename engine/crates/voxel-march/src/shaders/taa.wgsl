// Temporal upscaling resolve: jittered render-resolution scene → output
// resolution history (RGBA16F: display-space colour, a = hit distance from
// the eye, negative where the pixel was drawn over the march, e.g. by a
// vehicle or particles: such history is never reused).
//
// Per output pixel: a Gaussian of the 3×3 nearest jittered scene samples is
// this frame's estimate; the history is reprojected with the closest depth
// of those samples and the previous camera, rejected when off screen, when
// its stored distance disagrees, or when it was drawn over, then clipped to
// the YCoCg variance box of the neighbourhood and blended.

struct Taa {
    cur_fwd: vec4<f32>,
    cur_right: vec4<f32>,
    cur_up: vec4<f32>,
    cur_pos: vec4<f32>,
    prev_fwd: vec4<f32>,
    prev_right: vec4<f32>,
    prev_up: vec4<f32>,
    prev_pos: vec4<f32>,
    /// x tan(fov_y / 2), y aspect, z depth near plane (cubes), w unused.
    view: vec4<f32>,
    /// xy jitter of this frame's samples (render pixels, y down).
    jitter: vec4<f32>,
    /// xy render size, zw output size (pixels).
    sizes: vec4<f32>,
    /// x 1 = no usable history, y 1 = scene samples are linear (sRGB
    /// target) and need encoding, zw unused.
    flags: vec4<f32>,
}

@group(0) @binding(0) var scene: texture_2d<f32>;
/// The march's own colour (before vehicles / particles were drawn over it).
@group(0) @binding(1) var march_only: texture_2d<f32>;
@group(0) @binding(2) var depth: texture_depth_2d;
@group(0) @binding(3) var history: texture_2d<f32>;
@group(0) @binding(4) var samp: sampler;
@group(0) @binding(5) var<uniform> u: Taa;

/// Distance stored for sky / backdrop-less pixels (fits f16).
const SKY_DIST: f32 = 60000.0;

struct V {
    @builtin(position) pos: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> V {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: V;
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn display(c: vec3<f32>) -> vec3<f32> {
    if (u.flags.y > 0.5) {
        return to_srgb(c);
    }
    return c;
}

fn rgb_to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.25 * c.r + 0.5 * c.g + 0.25 * c.b,
        0.5 * c.r - 0.5 * c.b,
        -0.25 * c.r + 0.5 * c.g - 0.25 * c.b,
    );
}

fn ycocg_to_rgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

/// Unit view ray through output pixel `q` (y down) for a camera basis.
fn ray_dir(q: vec2<f32>, fwd: vec3<f32>, right: vec3<f32>, up: vec3<f32>) -> vec3<f32> {
    let ndc = vec2<f32>(q.x / u.sizes.z * 2.0 - 1.0, 1.0 - q.y / u.sizes.w * 2.0);
    let half_v = u.view.x;
    let half_h = half_v * u.view.y;
    return normalize(fwd + right * (ndc.x * half_h) + up * (ndc.y * half_v));
}

/// Catmull-Rom history in five bilinear taps (keeps it sharp over frames).
fn history_cr(uv: vec2<f32>) -> vec3<f32> {
    let size = u.sizes.zw;
    let pos = uv * size;
    let c = floor(pos - 0.5) + 0.5;
    let f = pos - c;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let t0 = (c - 1.0) / size;
    let t3 = (c + 2.0) / size;
    let t12 = (c + w2 / w12) / size;
    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    var w = w12.x * w0.y;
    sum += textureSampleLevel(history, samp, vec2<f32>(t12.x, t0.y), 0.0).rgb * w;
    wsum += w;
    w = w0.x * w12.y;
    sum += textureSampleLevel(history, samp, vec2<f32>(t0.x, t12.y), 0.0).rgb * w;
    wsum += w;
    w = w12.x * w12.y;
    sum += textureSampleLevel(history, samp, t12, 0.0).rgb * w;
    wsum += w;
    w = w3.x * w12.y;
    sum += textureSampleLevel(history, samp, vec2<f32>(t3.x, t12.y), 0.0).rgb * w;
    wsum += w;
    w = w12.x * w3.y;
    sum += textureSampleLevel(history, samp, vec2<f32>(t12.x, t3.y), 0.0).rgb * w;
    wsum += w;
    return max(sum / max(wsum, 1e-4), vec3<f32>(0.0));
}

@fragment
fn fs_main(in: V) -> @location(0) vec4<f32> {
    let q = in.pos.xy;
    let rsize = u.sizes.xy;
    let rmax = vec2<i32>(rsize) - vec2<i32>(1);
    // Output pixel centre in render pixels; sample (i, j) sits at
    // (i, j) + 0.5 + jitter.
    let pr = q / u.sizes.zw * rsize;
    let base = vec2<i32>(round(pr - 0.5 - u.jitter.xy));

    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    var wmax = 0.0;
    var m1 = vec3<f32>(0.0);
    var m2 = vec3<f32>(0.0);
    var lo = vec3<f32>(1e9);
    var hi = vec3<f32>(-1e9);
    var closest = 0.0;
    var reactive = false;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let p = clamp(base + vec2<i32>(dx, dy), vec2<i32>(0), rmax);
            let raw = textureLoad(scene, p, 0).rgb;
            let c = rgb_to_ycocg(display(raw));
            // Distance in output pixels: a sharp kernel; the history
            // supplies the rest of the coverage.
            let d = (vec2<f32>(p) + 0.5 + u.jitter.xy - pr) * u.sizes.zw / rsize;
            let w = exp(-2.0 * dot(d, d));
            sum += c * w;
            wsum += w;
            wmax = max(wmax, w);
            m1 += c;
            m2 += c * c;
            lo = min(lo, c);
            hi = max(hi, c);
            closest = max(closest, textureLoad(depth, p, 0));
            // Drawn over the march (vehicle, character, particles): this
            // pixel moves on its own, so no history.
            let own = textureLoad(march_only, p, 0).rgb;
            // Any of the 3×3: a render pixel of dilation round the object.
            if (any(abs(own - raw) > vec3<f32>(0.25 / 255.0))) {
                reactive = true;
            }
        }
    }
    let cur = sum / max(wsum, 1e-6);

    // World point of this output pixel (reverse-Z: 0 = sky / nothing hit).
    let cur_pos = u.cur_pos.xyz;
    let dir = ray_dir(q, u.cur_fwd.xyz, u.cur_right.xyz, u.cur_up.xyz);
    let sky = closest <= 0.0;
    var dist = SKY_DIST;
    var rel = dir;
    if (!sky) {
        let view_z = u.view.z / closest;
        let t = view_z / max(dot(dir, u.cur_fwd.xyz), 1e-4);
        dist = min(t, SKY_DIST * 0.5);
        rel = cur_pos + dir * t - u.prev_pos.xyz;
    }

    var alpha = 1.0;
    var hist = cur;
    if (u.flags.x < 0.5 && !reactive) {
        let pz = dot(rel, u.prev_fwd.xyz);
        if (pz > 1e-4) {
            let half_v = u.view.x;
            let half_h = half_v * u.view.y;
            let ndc = vec2<f32>(
                dot(rel, u.prev_right.xyz) / (pz * half_h),
                dot(rel, u.prev_up.xyz) / (pz * half_v),
            );
            let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
            if (all(uv > vec2<f32>(0.0)) && all(uv < vec2<f32>(1.0))) {
                let texel = clamp(vec2<i32>(uv * u.sizes.zw), vec2<i32>(0), vec2<i32>(u.sizes.zw) - vec2<i32>(1));
                let stored = textureLoad(history, texel, 0).a;
                var ok = stored >= 0.0;
                if (sky) {
                    ok = ok && stored >= SKY_DIST * 0.75;
                } else {
                    let expect = length(rel);
                    ok = ok && abs(stored - expect) <= expect * 0.05 + 4.0;
                }
                if (ok) {
                    // Variance clip in YCoCg, inside the neighbourhood box.
                    let mean = m1 / 9.0;
                    let sigma = sqrt(max(m2 / 9.0 - mean * mean, vec3<f32>(0.0)));
                    let bmin = max(mean - 1.25 * sigma, lo);
                    let bmax = min(mean + 1.25 * sigma, hi);
                    let h = rgb_to_ycocg(history_cr(uv));
                    let centre = (bmin + bmax) * 0.5;
                    let ext = max((bmax - bmin) * 0.5, vec3<f32>(1e-5));
                    let off = h - centre;
                    let k = max(max(abs(off.x) / ext.x, abs(off.y) / ext.y), max(abs(off.z) / ext.z, 1.0));
                    hist = centre + off / k;
                    // Near samples count more; ~10 frames of history.
                    alpha = 0.035 + 0.1 * wmax;
                }
            }
        }
    }
    let out = ycocg_to_rgb(mix(hist, cur, alpha));
    return vec4<f32>(max(out, vec3<f32>(0.0)), select(dist, -dist, reactive));
}
