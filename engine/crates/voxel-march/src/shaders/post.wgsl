// Final pass over the marched scene (terrain, vehicles, particles): upscale or
// downsample, FXAA, adaptive sharpen, sun rays, bloom, colour grade, vignette.
// All colour maths runs on display (sRGB-encoded) values. The HUD and menus
// are drawn later, so none of this touches them.

struct Post {
    /// xy source texel size, z sharpen 0..1, w 1 = FXAA.
    src: vec4<f32>,
    /// x warmth, y saturation, z contrast, w vignette.
    grade: vec4<f32>,
    /// x bloom, y sun-ray strength (already faded by the sun), z ray samples,
    /// w 1 = the target is sRGB (samples and output are linear).
    fx: vec4<f32>,
    /// xy sun position in UV (may be off screen), z aspect, w 1 = the
    /// source is already display-space (TAAU history: no decode on fetch).
    sun: vec4<f32>,
    /// rgb ray tint (display space).
    ray_color: vec4<f32>,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> u: Post;
@group(0) @binding(3) var depth: texture_depth_2d;

struct V {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> V {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: V;
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    o.uv = vec2<f32>(p[i].x * 0.5 + 0.5, 0.5 - p[i].y * 0.5);
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn fetch(uv: vec2<f32>) -> vec3<f32> {
    let c = textureSampleLevel(src, samp, uv, 0.0).rgb;
    if (u.fx.w > 0.5 && u.sun.w < 0.5) {
        return to_srgb(c);
    }
    return c;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

/// Compact FXAA: blur along the local edge direction only.
fn fxaa(uv: vec2<f32>, m: vec3<f32>) -> vec3<f32> {
    let t = u.src.xy;
    let lnw = luma(fetch(uv + vec2<f32>(-t.x, -t.y)));
    let lne = luma(fetch(uv + vec2<f32>(t.x, -t.y)));
    let lsw = luma(fetch(uv + vec2<f32>(-t.x, t.y)));
    let lse = luma(fetch(uv + vec2<f32>(t.x, t.y)));
    let lm = luma(m);
    let lmin = min(lm, min(min(lnw, lne), min(lsw, lse)));
    let lmax = max(lm, max(max(lnw, lne), max(lsw, lse)));
    if (lmax - lmin < max(0.04, lmax * 0.125)) {
        return m;
    }
    var dir = vec2<f32>((lsw + lse) - (lnw + lne), (lnw + lsw) - (lne + lse));
    let reduce = max((lnw + lne + lsw + lse) * 0.03125, 0.0078125);
    let rcp = 1.0 / (min(abs(dir.x), abs(dir.y)) + reduce);
    dir = clamp(dir * rcp, vec2<f32>(-6.0), vec2<f32>(6.0)) * t;
    let a = 0.5 * (fetch(uv - dir / 6.0) + fetch(uv + dir / 6.0));
    let b = a * 0.5 + 0.25 * (fetch(uv - dir * 0.5) + fetch(uv + dir * 0.5));
    let lb = luma(b);
    if (lb < lmin || lb > lmax) {
        return a;
    }
    return b;
}

fn noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

/// Light scattered toward the eye: march from this pixel toward the sun and
/// count bright open sky. Geometry and dark cloud block it, which cuts the
/// shafts.
fn sun_rays(uv: vec2<f32>, pixel: vec2<f32>) -> f32 {
    let count = i32(u.fx.z);
    if (u.fx.y <= 0.0 || count <= 0) {
        return 0.0;
    }
    let dims = vec2<f32>(textureDimensions(depth));
    let aspect = vec2<f32>(u.sun.z, 1.0);
    let step = (u.sun.xy - uv) / f32(count);
    var p = uv + step * noise(pixel);
    var weight = 1.0;
    var total = 0.0;
    var norm = 0.0;
    for (var i = 0; i < count; i++) {
        if (all(p >= vec2<f32>(0.0)) && all(p < vec2<f32>(1.0))) {
            // Reverse-Z: 0 is the sky (nothing was hit).
            if (textureLoad(depth, vec2<i32>(p * dims), 0) <= 0.0) {
                let near_sun = exp(-length((p - u.sun.xy) * aspect) * 4.0);
                total += smoothstep(0.45, 0.95, luma(fetch(p))) * near_sun * weight;
            }
        }
        norm += weight;
        weight *= 0.97;
        p += step;
    }
    return total / max(norm, 0.001);
}

/// Soft glow around bright surfaces (golden-angle spiral, one pass).
fn bloom(uv: vec2<f32>, pixel: vec2<f32>) -> vec3<f32> {
    if (u.fx.x <= 0.0) {
        return vec3<f32>(0.0);
    }
    let dims = vec2<f32>(textureDimensions(src));
    let radius = dims.y * 0.022;
    let turn = noise(pixel.yx) * 6.2831853;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 16; i++) {
        let f = (f32(i) + 0.5) / 16.0;
        let a = turn + f32(i) * 2.3999632;
        let off = vec2<f32>(cos(a), sin(a)) * sqrt(f) * radius * u.src.xy;
        let c = fetch(uv + off);
        sum += c * max(luma(c) - 0.72, 0.0) * (1.0 - f * 0.6);
    }
    return sum / 16.0;
}

fn grade(c_in: vec3<f32>, uv: vec2<f32>) -> vec3<f32> {
    var c = c_in;
    // Warmth: golden midtones and highlights, neutral black.
    c *= mix(vec3<f32>(1.0), vec3<f32>(1.09, 1.01, 0.84), u.grade.x);
    c += vec3<f32>(0.018, 0.006, -0.008) * u.grade.x * smoothstep(0.0, 0.6, luma(c));
    // Vibrance: dull colours gain more than already vivid ones.
    let l = luma(c);
    let chroma = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
    let boost = 1.0 + (u.grade.y - 1.0) * (1.35 - clamp(chroma, 0.0, 1.0));
    c = clamp(vec3<f32>(l) + (c - vec3<f32>(l)) * boost, vec3<f32>(0.0), vec3<f32>(1.0));
    // Contrast: a soft S-curve above 1, a flat blend toward grey below.
    let k = u.grade.z - 1.0;
    if (k >= 0.0) {
        c = mix(c, c * c * (vec3<f32>(3.0) - 2.0 * c), min(k * 2.0, 1.0));
    } else {
        c = mix(vec3<f32>(0.5), c, u.grade.z);
    }
    // Vignette: warm-dark corners.
    let d = (uv - vec2<f32>(0.5)) * vec2<f32>(u.sun.z, 1.0);
    let r = length(d) / length(vec2<f32>(u.sun.z, 1.0) * 0.5);
    let v = u.grade.w * smoothstep(0.35, 1.05, r);
    return c * (vec3<f32>(1.0) - v * vec3<f32>(0.50, 0.56, 0.66));
}

@fragment
fn fs_main(in: V) -> @location(0) vec4<f32> {
    let m = fetch(in.uv);
    var c = m;
    if (u.src.w > 0.5) {
        c = fxaa(in.uv, m);
    }
    if (u.src.z > 0.0) {
        // Adaptive sharpen: clamped to the neighbourhood so edges never ring.
        let t = u.src.xy;
        let n = fetch(in.uv + vec2<f32>(0.0, -t.y));
        let s = fetch(in.uv + vec2<f32>(0.0, t.y));
        let w = fetch(in.uv + vec2<f32>(-t.x, 0.0));
        let e = fetch(in.uv + vec2<f32>(t.x, 0.0));
        let lo = min(m, min(min(n, s), min(w, e)));
        let hi = max(m, max(max(n, s), max(w, e)));
        c = clamp(c + (m - (n + s + w + e) * 0.25) * u.src.z, lo, hi);
    }
    c += bloom(in.uv, in.pos.xy) * u.fx.x * 1.6;
    let rays = clamp(sun_rays(in.uv, in.pos.xy) * u.fx.y * 1.8, 0.0, 1.0);
    // Screen blend: rays brighten without clipping the sky to white.
    c = vec3<f32>(1.0) - (vec3<f32>(1.0) - clamp(c, vec3<f32>(0.0), vec3<f32>(1.0))) * (vec3<f32>(1.0) - u.ray_color.rgb * rays);
    c = grade(c, in.uv);
    c = clamp(c + vec3<f32>((noise(in.pos.xy) - 0.5) / 255.0), vec3<f32>(0.0), vec3<f32>(1.0));
    if (u.fx.w > 0.5) {
        c = to_linear(c);
    }
    return vec4<f32>(c, 1.0);
}
