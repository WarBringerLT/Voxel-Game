//! The final fullscreen pass: scaling, anti-aliasing and effects.

use glam::Vec3;
use voxel_engine::app::RenderTarget;

use crate::fx::VisualFx;

const SHADER: &str = include_str!("shaders/post.wgsl");

/// Must match `Post` in `post.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PostUniforms {
    src: [f32; 4],
    grade: [f32; 4],
    fx: [f32; 4],
    sun: [f32; 4],
    ray_color: [f32; 4],
}

pub(crate) struct PostPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
}

pub(crate) struct PostFrame<'a> {
    pub scene: &'a wgpu::TextureView,
    pub depth: &'a wgpu::TextureView,
    pub size: (u32, u32),
    pub fx: &'a VisualFx,
    pub render_scale: f32,
    /// `scene` is the TAAU history: output size, display-space colour,
    /// already anti-aliased (no FXAA; a light sharpen).
    pub taau: bool,
    pub sun_uv: [f32; 2],
    pub sun_strength: f32,
    pub sun_color: Vec3,
    pub aspect: f32,
    pub encode_srgb: bool,
}

fn uniforms(frame: &PostFrame<'_>) -> PostUniforms {
    let fx = if frame.fx.post {
        *frame.fx
    } else {
        VisualFx::OFF
    };
    // An upscaled picture gets some sharpening even with effects off.
    let upscale = if frame.taau {
        // The resolve is a touch soft; less so than a bilinear upscale.
        ((1.0 - frame.render_scale) * 1.0).clamp(0.15, 0.5)
    } else {
        ((1.0 - frame.render_scale) * 1.6).clamp(0.0, 0.6)
    };
    let strength = fx.ray_strength.clamp(0.0, 1.0) * frame.sun_strength;
    // The key light's hue, lifted so the shafts stay warm and bright.
    let peak = frame.sun_color.max_element().max(0.001);
    let tint = (frame.sun_color / peak).lerp(Vec3::ONE, 0.25);
    PostUniforms {
        src: [
            1.0 / frame.size.0.max(1) as f32,
            1.0 / frame.size.1.max(1) as f32,
            fx.sharpness.clamp(0.0, 1.0).max(upscale),
            if fx.fxaa && !frame.taau { 1.0 } else { 0.0 },
        ],
        grade: [
            fx.warmth.clamp(0.0, 1.0),
            fx.saturation.clamp(0.0, 2.0),
            fx.contrast.clamp(0.5, 1.5),
            fx.vignette.clamp(0.0, 1.0),
        ],
        fx: [
            fx.bloom.clamp(0.0, 1.0),
            if fx.ray_samples > 0 { strength } else { 0.0 },
            fx.ray_samples.min(64) as f32,
            if frame.encode_srgb { 0.0 } else { 1.0 },
        ],
        sun: [
            frame.sun_uv[0],
            frame.sun_uv[1],
            frame.aspect,
            if frame.taau { 1.0 } else { 0.0 },
        ],
        ray_color: [tint.x, tint.y, tint.z, 0.0],
    }
}

impl PostPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_post"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_post_bgl"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_post_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_post"),
            layout: Some(&pl),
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
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("voxel_post_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_post_uniforms"),
            size: std::mem::size_of::<PostUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            uniforms,
        }
    }

    pub fn draw(&self, target: &mut RenderTarget<'_>, frame: PostFrame<'_>) {
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms(&frame)));
        let bind = target.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel_post_bg"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(frame.scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(frame.depth),
                },
            ],
        });
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shaders_validate() {
        for (name, source) in [
            ("post", super::SHADER),
            ("march", include_str!("shaders/march.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }
}
