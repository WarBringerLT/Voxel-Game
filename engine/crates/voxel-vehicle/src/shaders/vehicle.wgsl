// Vehicle raster pass after the voxel marcher. Projection mirrors the
// march camera exactly (same basis, same reverse-Z `near / view_z` depth),
// so vehicles depth-test against marched voxels without a second ray march.

struct Frame {
    eye: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    forward: vec4<f32>,
    /// x tan(half fov y), y aspect, z near, w 1 = encode sRGB in shader.
    proj: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_sky: vec4<f32>,
    ambient_ground: vec4<f32>,
    fog_color: vec4<f32>,
    /// x fog start, y fog end, z exposure.
    misc: vec4<f32>,
}

struct Instance {
    model: mat4x4<f32>,
    /// x: lamps on (1) / off (0), y: beacon phase 0..1.
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var<uniform> inst: Instance;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: f32,
    @location(2) color_ao: vec4<f32>,
    @location(3) material: vec2<f32>,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color_ao: vec4<f32>,
    @location(3) material: vec2<f32>,
}

fn face_normal(i: u32) -> vec3<f32> {
    switch (i) {
        case 0u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 1u: { return vec3<f32>(-1.0, 0.0, 0.0); }
        case 2u: { return vec3<f32>(0.0, 1.0, 0.0); }
        case 3u: { return vec3<f32>(0.0, -1.0, 0.0); }
        case 4u: { return vec3<f32>(0.0, 0.0, 1.0); }
        default: { return vec3<f32>(0.0, 0.0, -1.0); }
    }
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    let world = (inst.model * vec4<f32>(v.pos, 1.0)).xyz;
    let rel = world - frame.eye.xyz;
    let vx = dot(rel, frame.right.xyz);
    let vy = dot(rel, frame.up.xyz);
    let vz = dot(rel, frame.forward.xyz);
    var out: VsOut;
    out.clip = vec4<f32>(
        vx / (frame.proj.x * frame.proj.y),
        vy / frame.proj.x,
        frame.proj.z,
        vz,
    );
    out.world = world;
    out.normal = normalize((inst.model * vec4<f32>(face_normal(u32(v.normal + 0.5)), 0.0)).xyz);
    out.color_ao = v.color_ao;
    out.material = v.material;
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

fn grade(c: vec3<f32>) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return max(mix(vec3<f32>(luma), c, 0.9), vec3<f32>(0.0)) * frame.misc.z;
}

fn shade(in: VsOut) -> vec4<f32> {
    if (in.material.x > 2.5) {
        // Contact shadow: soft rounded rectangle, darker toward the middle.
        let q = abs(in.color_ao.xy);
        let edge = max(q.x, q.y * 0.85);
        let a = 0.42 * (1.0 - smoothstep(0.55, 1.0, edge));
        return vec4<f32>(0.0, 0.0, 0.0, a);
    }
    let n = normalize(in.normal);
    let sun = normalize(frame.sun_dir.xyz);
    let albedo = in.color_ao.rgb;
    let ao = in.color_ao.a;
    let kind = in.material.x;
    let gloss = in.material.y;
    let view = normalize(frame.eye.xyz - in.world);
    let ndl = max(dot(n, sun), 0.0);
    let amb = mix(frame.ambient_ground.xyz, frame.ambient_sky.xyz, n.y * 0.5 + 0.5) * ao;
    var c = albedo * (frame.sun_color.xyz * ndl * mix(0.8, 1.0, ao) + amb);
    // Small Blinn highlight on paint / chrome / glass.
    let h = normalize(sun + view);
    let spec = pow(max(dot(n, h), 0.0), mix(16.0, 96.0, gloss)) * gloss * 0.6;
    c += frame.sun_color.xyz * spec * ndl;
    var alpha = 1.0;
    if (kind > 1.5) {
        // Lamp: lit lamps glow, unlit ones are dark glass.
        let on = inst.params.x;
        // Amber beacon pulses with the phase.
        let is_amber = albedo.r > 0.8 && albedo.g > 0.2 && albedo.g < 0.5 && albedo.b < 0.1;
        var glow = on;
        if (is_amber) {
            glow = on * (0.35 + 0.65 * max(sin(inst.params.y * 6.2831853), 0.0));
        }
        c = albedo * (0.25 + amb) + albedo * glow * 2.2;
    } else if (kind > 0.5) {
        // Glass: sky reflection by Fresnel, mostly see-through.
        // Two-sided: seen from inside the cab the face points away from the eye.
        let fres = pow(1.0 - abs(dot(n, view)), 3.0);
        let sky = mix(frame.fog_color.xyz, frame.ambient_sky.xyz * 1.6, clamp(reflect(-view, n).y, 0.0, 1.0));
        c = mix(albedo * amb * 0.6, sky, 0.35 + 0.5 * fres) + frame.sun_color.xyz * spec;
        alpha = 0.16 + 0.45 * fres;
    }
    // Same aerial haze as the march.
    let t = length(frame.eye.xyz - in.world);
    let span = max(frame.misc.y - frame.misc.x, 1.0);
    let f = clamp(1.0 - exp(-3.0 * max(t - frame.misc.x, 0.0) / span), 0.0, 1.0);
    c = mix(c, frame.fog_color.xyz, f);
    c = tonemap(grade(c));
    if (frame.proj.w > 0.5) {
        c = linear_to_srgb(c);
    }
    return vec4<f32>(c, alpha);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return shade(in);
}
