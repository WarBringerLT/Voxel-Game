// Field-work cubes. One instance per live particle, drawn after the march
// and depth-tested against the march depth (reverse-Z, Greater).

struct U {
    cam_pos: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_forward: vec4<f32>,
    // x tan(fov/2), y aspect, z near, w unused
    params: vec4<f32>,
}

struct Particle {
    pos: vec4<f32>,
    color: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let p = particles[ii];
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi] * p.pos.w;
    let world = p.pos.xyz + u.cam_right.xyz * c.x + u.cam_up.xyz * c.y;
    let rel = world - u.cam_pos.xyz;
    let view_x = dot(rel, u.cam_right.xyz);
    let view_y = dot(rel, u.cam_up.xyz);
    let view_z = dot(rel, u.cam_forward.xyz);
    let tan_half = u.params.x;
    let aspect = u.params.y;
    // Reverse-Z perspective. Near plane matches the march (small).
    let near = u.params.z;
    var out: VsOut;
    if (view_z <= near) {
        out.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
        out.color = p.color.xyz;
        return out;
    }
    // Same reverse-Z clip as precip.wgsl: w = view depth, z = near.
    out.clip = vec4<f32>(view_x / (tan_half * aspect), view_y / tan_half, near, view_z);
    out.color = p.color.xyz;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
