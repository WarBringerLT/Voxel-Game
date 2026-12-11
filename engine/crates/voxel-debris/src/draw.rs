//! Instanced cube draw path after the E06 marcher.

use glam::Mat4;
use voxel_blocks::BlockTable;
use voxel_engine::app::RenderTarget;

use crate::snapshot::DebrisInstance;

const SHADER: &str = include_str!("shaders/debris.wgsl");
const MAX_INSTANCES: u64 = 4096;
const UNIFORM_SIZE: u64 = 80; // mat4 + vec4

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    sun_dir: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuInstance {
    pos: [f32; 4],
    color: [f32; 4],
}

/// Draws leave-world debris as instanced unit cubes into an existing colour target.
pub struct DebrisDrawer {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    instance_buf: wgpu::Buffer,
    colors: [[f32; 4]; 256],
    capacity: u64,
    bind_layout: wgpu::BindGroupLayout,
    depth: wgpu::Texture,
    depth_view: wgpu::TextureView,
    depth_size: (u32, u32),
}

impl DebrisDrawer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, blocks: &BlockTable) -> Self {
        let mut colors = [[1.0, 0.0, 1.0, 1.0]; 256];
        colors[0] = [0.0, 0.0, 0.0, 0.0];
        for block in blocks.blocks() {
            if (block.id as usize) < 256 {
                let c = block.base_color;
                colors[block.id as usize] = [
                    srgb_to_linear(c.r),
                    srgb_to_linear(c.g),
                    srgb_to_linear(c.b),
                    1.0,
                ];
            }
        }

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_debris_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_debris_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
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
            label: Some("voxel_debris_pll"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_debris_pipeline"),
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
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_debris_uniforms"),
            size: UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let capacity = MAX_INSTANCES;
        let instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_debris_instances"),
            size: capacity * std::mem::size_of::<GpuInstance>() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = make_bind_group(device, &bind_layout, &uniforms, &instance_buf);
        let (depth, depth_view) = make_depth(device, 1, 1);

        Self {
            pipeline,
            bind_group,
            uniforms,
            instance_buf,
            colors,
            capacity,
            bind_layout,
            depth,
            depth_view,
            depth_size: (1, 1),
        }
    }

    /// Recreate the debris-local depth buffer when the surface size changes.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if self.depth_size == (width, height) {
            return;
        }
        let (depth, view) = make_depth(device, width, height);
        self.depth = depth;
        self.depth_view = view;
        self.depth_size = (width, height);
    }

    /// Uploads instances and draws them. No-op when `instances` is empty.
    ///
    /// Depth is debris-local (cleared each call). World occlusion against the
    /// marcher is Stage 1 deferred (no shared depth from E06).
    pub fn draw(
        &mut self,
        target: &mut RenderTarget<'_>,
        view_proj: Mat4,
        instances: &[DebrisInstance],
    ) {
        if instances.is_empty() {
            return;
        }
        self.resize(target.device, target.width, target.height);

        let count = instances.len().min(self.capacity as usize);

        let mut gpu = Vec::with_capacity(count);
        for inst in instances.iter().take(count) {
            let tint = self
                .colors
                .get(inst.block_id as usize)
                .copied()
                .unwrap_or([1.0, 0.0, 1.0, 1.0]);
            gpu.push(GpuInstance {
                pos: [inst.pos[0], inst.pos[1], inst.pos[2], 0.0],
                color: tint,
            });
        }

        let need = count as u64;
        if need > self.capacity {
            self.capacity = need.next_power_of_two().max(64);
            self.instance_buf = target.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxel_debris_instances"),
                size: self.capacity * std::mem::size_of::<GpuInstance>() as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.bind_group = make_bind_group(
                target.device,
                &self.bind_layout,
                &self.uniforms,
                &self.instance_buf,
            );
        }

        let sun = glam::Vec3::new(0.35, 0.85, 0.25).normalize();
        let uniforms = FrameUniforms {
            view_proj: mat4_to_cols(view_proj),
            sun_dir: [sun.x, sun.y, sun.z, 0.0],
        };
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        target
            .queue
            .write_buffer(&self.instance_buf, 0, bytemuck::cast_slice(&gpu));

        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_debris"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..36, 0..count as u32);
    }
}

fn make_depth(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("voxel_debris_depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    (depth, view)
}

fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    instances: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_debris_bg"),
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

fn mat4_to_cols(m: Mat4) -> [[f32; 4]; 4] {
    m.to_cols_array_2d()
}

fn srgb_to_linear(c: u8) -> f32 {
    let x = c as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
