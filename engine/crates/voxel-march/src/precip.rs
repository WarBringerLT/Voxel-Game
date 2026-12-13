//! Falling rain and snow (`shaders/precip.wgsl`): one instanced quad per
//! particle in a box around the camera, drawn after the march and the
//! vehicles against the march depth. No vertex buffers: positions come from
//! a hash of the instance index plus a wrapped drift offset, so the cost is
//! the instance count (scaled by intensity) and nothing else.

use glam::Vec3;
use voxel_engine::app::RenderTarget;

use crate::camera::CameraSnapshot;
use crate::renderer::{MARCH_DEPTH_FORMAT, SceneLighting, SceneWeather};

const SHADER: &str = include_str!("shaders/precip.wgsl");

/// Rain streaks at intensity 1.
pub const MAX_RAIN_PARTICLES: u32 = 20_000;
/// Snow flakes at intensity 1.
pub const MAX_SNOW_PARTICLES: u32 = 14_000;
/// Side of the particle box around the eye (cubes; ≈ 20 m). Particles fade
/// out from ~0.32 to ~0.48 of this from the eye (and within ~2 m of it).
pub const PRECIP_BOX: f32 = 800.0;
/// Cubes per meter (1 cube = 1 inch).
const CUBES_PER_M: f32 = 1.0 / 0.0254;
/// Rain fall speed (m/s).
const RAIN_FALL_MPS: f32 = 8.5;
/// Snow fall speed (m/s).
const SNOW_FALL_MPS: f32 = 1.1;
/// Flake size (cubes).
const FLAKE_SIZE: f32 = 0.7;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PrecipUniforms {
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    params: [f32; 4],
    rain_offset: [f32; 4],
    snow_offset: [f32; 4],
    rain_dir: [f32; 4],
    rain_color: [f32; 4],
    snow_color: [f32; 4],
    grid: [i32; 4],
}

/// Per-frame inputs besides the camera.
pub(crate) struct PrecipFrame<'a> {
    pub color: &'a wgpu::TextureView,
    pub depth: &'a wgpu::TextureView,
    pub size: (u32, u32),
    pub fov_y: f32,
    pub lighting: &'a SceneLighting,
    pub weather: &'a SceneWeather,
    /// Column grid origin / size (bricks): `[origin_bx, origin_bz, size_x, size_z]`.
    pub grid: [i32; 4],
    /// Real seconds (animation clock).
    pub seconds: f64,
    pub encode_srgb: bool,
}

pub(crate) struct PrecipPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

/// Instances to draw for a weather state: `(rain, snow)`.
pub fn particle_counts(weather: &SceneWeather) -> (u32, u32) {
    let n = |x: f32, max: u32| (x.clamp(0.0, 1.0) * max as f32).round() as u32;
    (
        n(weather.rain, MAX_RAIN_PARTICLES),
        n(weather.snow, MAX_SNOW_PARTICLES),
    )
}

impl PrecipPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, columns: &wgpu::Buffer) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_precip_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_precip_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_precip_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_precip"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: MARCH_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                // Reverse-Z: nearer is larger.
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_precip_uniforms"),
            size: std::mem::size_of::<PrecipUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = make_bind(device, &layout, &uniforms, columns);
        Self {
            pipeline,
            layout,
            uniforms,
            bind,
        }
    }

    /// The column buffer was reallocated.
    pub fn rebind(&mut self, device: &wgpu::Device, columns: &wgpu::Buffer) {
        self.bind = make_bind(device, &self.layout, &self.uniforms, columns);
    }

    pub fn draw(&self, target: &mut RenderTarget<'_>, camera: CameraSnapshot, f: PrecipFrame<'_>) {
        let (rain_n, snow_n) = particle_counts(f.weather);
        if rain_n + snow_n == 0 {
            return;
        }
        let w = f.weather;
        let wind = Vec3::new(w.wind[0], 0.0, w.wind[1]) * CUBES_PER_M;
        let rain_v = wind + Vec3::new(0.0, -RAIN_FALL_MPS * CUBES_PER_M, 0.0);
        let snow_v = wind * 0.6 + Vec3::new(0.0, -SNOW_FALL_MPS * CUBES_PER_M, 0.0);
        let wrap = |v: Vec3| -> [f32; 3] {
            let b = PRECIP_BOX as f64;
            [
                (v.x as f64 * f.seconds).rem_euclid(b) as f32,
                (v.y as f64 * f.seconds).rem_euclid(b) as f32,
                (v.z as f64 * f.seconds).rem_euclid(b) as f32,
            ]
        };
        let (ro, so) = (wrap(rain_v), wrap(snow_v));
        let streak = (rain_v.length() * 0.07).clamp(12.0, 48.0);
        let l = f.lighting;
        let rain_rgb = l.ambient_sky * 0.6 + l.sky_horizon * 0.55 + l.sun_color * 0.04;
        let snow_rgb = l.ambient_sky * 1.1 + l.sun_color * 0.3 + l.ambient_ground * 0.2;
        let dir = rain_v.normalize_or(Vec3::NEG_Y);
        let (fw, r, u) = (camera.forward(), camera.right(), camera.up());
        let aspect = f.size.0 as f32 / f.size.1.max(1) as f32;
        let tan_half = (f.fov_y * 0.5).tan();
        let uniforms = PrecipUniforms {
            eye: [camera.eye[0], camera.eye[1], camera.eye[2], tan_half],
            right: [r.x, r.y, r.z, aspect],
            up: [u.x, u.y, u.z, 2.0 * tan_half / f.size.1.max(1) as f32],
            forward: [fw.x, fw.y, fw.z, if f.encode_srgb { 1.0 } else { 0.0 }],
            params: [
                rain_n as f32,
                snow_n as f32,
                PRECIP_BOX,
                (f.seconds % 3600.0) as f32,
            ],
            rain_offset: [ro[0], ro[1], ro[2], streak],
            snow_offset: [so[0], so[1], so[2], FLAKE_SIZE],
            rain_dir: [dir.x, dir.y, dir.z, l.exposure],
            rain_color: [
                rain_rgb.x,
                rain_rgb.y,
                rain_rgb.z,
                0.45 * (0.7 + 0.3 * w.rain.clamp(0.0, 1.0)),
            ],
            snow_color: [snow_rgb.x, snow_rgb.y, snow_rgb.z, 0.85],
            grid: f.grid,
        };
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_precip"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: f.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..6, 0..rain_n + snow_n);
    }
}

fn make_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    columns: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_precip_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: columns.as_entire_binding(),
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(name: &str, source: &str) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }

    #[test]
    fn shaders_parse_and_validate() {
        validate("precip.wgsl", SHADER);
        validate("march.wgsl", include_str!("shaders/march.wgsl"));
        validate("postfx.wgsl", include_str!("shaders/postfx.wgsl"));
    }

    #[test]
    fn uniforms_are_vec4_aligned() {
        assert_eq!(std::mem::size_of::<PrecipUniforms>(), 11 * 16);
    }

    #[test]
    fn counts_follow_intensity() {
        let mut w = SceneWeather::default();
        assert_eq!(particle_counts(&w), (0, 0));
        w.rain = 0.5;
        w.snow = 2.0;
        assert_eq!(
            particle_counts(&w),
            (MAX_RAIN_PARTICLES / 2, MAX_SNOW_PARTICLES)
        );
    }
}
