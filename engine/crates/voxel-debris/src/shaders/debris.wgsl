// Instanced unit cubes for leave-world debris (WP-E09). Drawn after the
// primary marcher with LoadOp::Load. Stage 1: no shared world depth buffer,
// so cubes composite in front of the ray-marched scene.

struct FrameUniforms {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
}

struct Instance {
    // xyz = cube centre (voxel units), w unused
    pos: vec4<f32>,
    // rgb = linear-ish tint from block table, a unused
    color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<storage, read> instances: array<Instance>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

// 36 vertices: 6 faces × 2 tris. Local cube is [-0.5, 0.5]^3.
const CORNERS: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>(-0.5, -0.5, -0.5),
    vec3<f32>( 0.5, -0.5, -0.5),
    vec3<f32>( 0.5,  0.5, -0.5),
    vec3<f32>(-0.5,  0.5, -0.5),
    vec3<f32>(-0.5, -0.5,  0.5),
    vec3<f32>( 0.5, -0.5,  0.5),
    vec3<f32>( 0.5,  0.5,  0.5),
    vec3<f32>(-0.5,  0.5,  0.5),
);

const INDICES: array<u32, 36> = array<u32, 36>(
    0u, 1u, 2u, 0u, 2u, 3u, // -Z
    5u, 4u, 7u, 5u, 7u, 6u, // +Z
    4u, 0u, 3u, 4u, 3u, 7u, // -X
    1u, 5u, 6u, 1u, 6u, 2u, // +X
    3u, 2u, 6u, 3u, 6u, 7u, // +Y
    4u, 5u, 1u, 4u, 1u, 0u, // -Y
);

const NORMALS: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(0.0, 0.0, -1.0),
    vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(-1.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, -1.0, 0.0),
);

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    let corner = CORNERS[INDICES[vid]];
    let face = vid / 6u;
    let world = instances[iid].pos.xyz + corner;
    var out: VsOut;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.color = instances[iid].color.xyz;
    out.normal = NORMALS[face];
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let sun = normalize(frame.sun_dir.xyz);
    let ndotl = max(dot(n, sun), 0.0);
    let lit = in.color * (0.35 + 0.65 * ndotl);
    return vec4<f32>(lit, 1.0);
}
