// Cheap screen-space lens post-processing for the voxel march.
//
// Two passes, both fullscreen triangles, both sharing one uniform layout:
//   - god rays: radial blur from the sun's screen position at quarter
//     resolution. Every tap is thresholded against `RAYS_THRESHOLD`, so only
//     bright pixels (the sun disk, its glow) contribute — the threshold acts
//     as a stand-in for occlusion. The result is a small additive buffer.
//   - composite: samples the scene texture, adds the ray buffer, then applies
//     the lens grade (contrast / saturation / unsharp) and the vignette.
//     This pass also does the bilinear upscale when `render_scale < 1`, so it
//     replaces the plain upscaler pass whenever any effect is enabled.
//
// Colour space: the scene texture is the surface format. When it is an sRGB
// format the hardware decodes on sample and encodes on write, so everything
// here works in linear. On the non-sRGB fallback (`encode_srgb`, `texel.z`)
// the march stores sRGB-encoded values in a plain texture, so `sample_scene`
// decodes them and the composite re-encodes on the way out.

struct PostfxUniforms {
    // xy: unused
    // z:  lens strength 0..1 (contrast / saturation / sharpen amounts)
    // w:  vignette strength 0..1
    grade: vec4<f32>,
    // xy: sun position in this pass's UV space (v=0 at the top of the screen;
    //     the CPU flips y when projecting, since the march's uv has v=1 up top)
    // z:  rays strength 0..1; w: unused
    rays: vec4<f32>,
    // xy: 1.0 / scene texture size
    // z:  1.0 when the scene texture is a non-sRGB format (stores
    //     sRGB-encoded values: decode on sample, encode on write)
    // w:  unused
    texel: vec4<f32>,
    // xy: ray step scale (fraction of the distance to the sun per tap)
    // z:  base sharpen amount (the upscaler's), so an upscaled image keeps
    //     its edge definition even with Lens FX off
    // w:  unused
    params: vec4<f32>,
};

// Luminance above which a tap contributes to the rays (acts as a stand-in for
// occlusion), and the softness of that cutoff.
const RAYS_THRESHOLD = 0.55;
const RAYS_SOFTNESS = 0.35;

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var rays_tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var<uniform> u: PostfxUniforms;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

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
    // Flip v so uv.y = 0 is the top of the screen, matching the march pass.
    out.uv = vec2<f32>(pos.x * 0.5 + 0.5, 0.5 - pos.y * 0.5);
    return out;
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn sample_scene(uv: vec2<f32>) -> vec3<f32> {
    var c = textureSampleLevel(scene_tex, samp, uv, 0.0).rgb;
    // Non-sRGB fallback: the march stored sRGB-encoded values, decode them.
    if (u.texel.z > 0.5) {
        c = srgb_to_linear(c);
    }
    return c;
}

// ---- God rays (quarter-res target) ----

@fragment
fn rays_fs(in: VertexOut) -> @location(0) vec4<f32> {
    let strength = u.rays.z;
    if (strength <= 0.0) {
        return vec4<f32>(0.0);
    }
    // The sun sits outside the viewport (or behind the camera): nothing to
    // smear, and the CPU fades `strength` to 0 in that case anyway.
    let sun_uv = u.rays.xy;
    let delta = sun_uv - in.uv;
    var acc = vec3<f32>(0.0);
    var w = 1.0;
    let step_uv = delta * u.params.x / 24.0;
    var p = in.uv;
    for (var i = 0; i < 24; i = i + 1) {
        p = p + step_uv;
        let c = sample_scene(clamp(p, vec2<f32>(0.0), vec2<f32>(1.0)));
        let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        // Thresholded tap: only pixels brighter than the cutoff bleed into
        // the rays, which keeps terrain and sky haze out of the smear.
        acc += c * smoothstep(RAYS_THRESHOLD, RAYS_THRESHOLD + RAYS_SOFTNESS, lum) * w;
        w *= 0.96;
    }
    return vec4<f32>(acc * strength * 0.02, 1.0);
}

// ---- Composite (target-resolution pass) ----

@fragment
fn composite_fs(in: VertexOut) -> @location(0) vec4<f32> {
    var c = sample_scene(in.uv);

    // Additive god rays. The ray buffer is linear (it was thresholded and
    // accumulated from linear samples), so add it before grading.
    c += textureSampleLevel(rays_tex, samp, in.uv, 0.0).rgb;

    let lens = u.grade.z;
    if (lens > 0.0) {
        // Contrast around mid-grey.
        c = mix(vec3<f32>(0.5), c, 1.0 + 0.25 * lens);
        // Saturation around luminance.
        let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        c = mix(vec3<f32>(lum), c, 1.0 + 0.20 * lens);
    }

    // Unsharp mask against a 4-tap blur (cheap sharpen). `params.z` carries
    // the upscaler's amount so an upscaled image keeps its edge definition
    // even with Lens FX off; the lens grade adds more on top.
    let sharp = max(lens * 0.6, u.params.z);
    if (sharp > 0.0) {
        let t = u.texel.xy;
        let blur = (sample_scene(in.uv + vec2<f32>(t.x, 0.0))
            + sample_scene(in.uv - vec2<f32>(t.x, 0.0))
            + sample_scene(in.uv + vec2<f32>(0.0, t.y))
            + sample_scene(in.uv - vec2<f32>(0.0, t.y))) * 0.25;
        c += (c - blur) * sharp;
    }

    let vig = u.grade.w;
    if (vig > 0.0) {
        let d = length(in.uv - vec2<f32>(0.5)) * 1.41421356;
        c *= 1.0 - vig * 0.40 * smoothstep(0.55, 1.05, d);
    }

    // Non-sRGB fallback: encode the linear result back on the way out.
    if (u.texel.z > 0.5) {
        c = linear_to_srgb(c);
    }
    return vec4<f32>(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}