//! Instanced field-work cubes, depth-tested against the march.

use voxel_engine::app::RenderTarget;

use crate::camera::CameraSnapshot;
use crate::renderer::MARCH_DEPTH_FORMAT;

const SHADER: &str = include_str!("shaders/work.wgsl");

/// Live particle cap (matches the field pool).
pub const LIVE_CAP: usize = 2048;
/// Spawn cap per frame.
pub const SPAWN_CAP: usize = 128;

/// One cube the pass draws.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WorkParticle {
    /// xyz centre, w half-size.
    pub pos: [f32; 4],
    pub color: [f32; 4],
}

/// Alias kept for the pool side of the game.
pub type WorkPool = ();

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct WorkUniforms {
    cam_pos: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    cam_forward: [f32; 4],
    params: [f32; 4],
}

pub(crate) struct WorkPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    instances: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl WorkPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_work"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_work_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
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
            label: Some("voxel_work_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_work_pipe"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: MARCH_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_work_u"),
            size: std::mem::size_of::<WorkUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_work_instances"),
            size: (LIVE_CAP * std::mem::size_of::<WorkParticle>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = make_bind(device, &layout, &uniforms, &instances);
        Self {
            pipeline,
            layout,
            uniforms,
            instances,
            bind,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        target: &mut RenderTarget<'_>,
        camera: CameraSnapshot,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        _size: (u32, u32),
        fov_y: f32,
        particles: &[WorkParticle],
    ) {
        let n = particles.len().min(LIVE_CAP);
        if n == 0 {
            return;
        }
        let forward = camera.forward();
        let right = camera.right();
        let up = camera.up();
        let uniforms = WorkUniforms {
            cam_pos: [camera.eye[0], camera.eye[1], camera.eye[2], 0.0],
            cam_right: [right.x, right.y, right.z, 0.0],
            cam_up: [up.x, up.y, up.z, 0.0],
            cam_forward: [forward.x, forward.y, forward.z, 0.0],
            params: [
                (fov_y * 0.5).tan(),
                1.0,
                crate::renderer::MARCH_DEPTH_NEAR,
                0.0,
            ],
        };
        // Aspect is filled by the caller through params.y. The overlay passes
        // the scene size; recompute here from the colour view is not available,
        // so the draw path sets aspect from the target.
        let mut uniforms = uniforms;
        uniforms.params[1] = target.width as f32 / target.height.max(1) as f32;
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        target
            .queue
            .write_buffer(&self.instances, 0, bytemuck::cast_slice(&particles[..n]));
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_work"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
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
        pass.draw(0..6, 0..n as u32);
        let _ = &self.layout;
    }
}

fn make_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    instances: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_work_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: instances.as_entire_binding(),
            },
        ],
    })
}
