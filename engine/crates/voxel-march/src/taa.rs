//! Temporal upscaling (TAAU): the march traces jittered primary rays at
//! `render_scale`, and `shaders/taa.wgsl` resolves them into an output-size
//! RGBA16F history (reprojected with the hit distance and the previous
//! camera, clipped to the neighbourhood, rejected on disocclusion). The post
//! pass then reads the history instead of the scene (no FXAA; sharpen kept).
//!
//! Anything drawn into the scene after the march (vehicles, characters,
//! field-work particles, rain / snow) differs from the march's own copy of
//! its colour, so those pixels take no history and leave none behind.

use glam::Vec3;
use voxel_engine::app::RenderTarget;

use crate::camera::CameraSnapshot;

const SHADER: &str = include_str!("shaders/taa.wgsl");

/// History colour format.
pub(crate) const HISTORY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// An eye moving more than this between frames (cubes, ~6.5 m) is a cut
/// or a teleport: the history is dropped.
pub(crate) const CUT_DISTANCE: f32 = 256.0;

/// Must match `Taa` in `taa.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TaaUniforms {
    cur_fwd: [f32; 4],
    cur_right: [f32; 4],
    cur_up: [f32; 4],
    cur_pos: [f32; 4],
    prev_fwd: [f32; 4],
    prev_right: [f32; 4],
    prev_up: [f32; 4],
    prev_pos: [f32; 4],
    view: [f32; 4],
    jitter: [f32; 4],
    sizes: [f32; 4],
    flags: [f32; 4],
}

/// Radical inverse of `index` in `base` (Halton sequence, 0..1).
pub(crate) fn halton(mut index: u32, base: u32) -> f32 {
    let mut f = 1.0;
    let mut r = 0.0;
    while index > 0 {
        f /= base as f32;
        r += f * (index % base) as f32;
        index /= base;
    }
    r
}

/// Jitter phases for a render scale: more when each output pixel sees
/// fewer samples per frame (8 / scale², 8..32).
pub(crate) fn jitter_phases(render_scale: f32) -> u32 {
    let s = render_scale.clamp(0.25, 2.0);
    ((8.0 / (s * s)).ceil() as u32).clamp(8, 32)
}

/// Sub-pixel offset (render pixels, each axis in -0.5..0.5) of frame `n`.
pub(crate) fn jitter(n: u64, phases: u32) -> [f32; 2] {
    let i = (n % u64::from(phases.max(1))) as u32 + 1;
    [halton(i, 2) - 0.5, halton(i, 3) - 0.5]
}

/// What the history was made with; a change drops it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct TaaKey {
    pub output: (u32, u32),
    pub render: (u32, u32),
    pub fov_y: f32,
    pub aspect: f32,
}

/// One frame's camera and setup for the resolve.
#[derive(Clone, Copy)]
pub(crate) struct TaaFrame {
    pub camera: CameraSnapshot,
    pub key: TaaKey,
    pub jitter: [f32; 2],
}

struct History {
    _textures: [wgpu::Texture; 2],
    views: [wgpu::TextureView; 2],
    /// The march's own colour (render size, scene format).
    _copy: wgpu::Texture,
    copy_view: wgpu::TextureView,
    output: (u32, u32),
    render: (u32, u32),
}

pub(crate) struct TaaPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    history: Option<History>,
    /// History slot holding the newest resolve (the next one writes the other).
    latest: std::cell::Cell<usize>,
    /// The last frame's history was resolved (present ran).
    resolved: std::cell::Cell<bool>,
    prev: Option<TaaFrame>,
    frame_index: u64,
}

impl TaaPass {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_taa"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_taa_bgl"),
            entries: &[
                tex(0, wgpu::TextureSampleType::Float { filterable: false }),
                tex(1, wgpu::TextureSampleType::Float { filterable: false }),
                tex(2, wgpu::TextureSampleType::Depth),
                tex(3, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_taa_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_taa"),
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
                    format: HISTORY_FORMAT,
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
            label: Some("voxel_taa_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_taa_uniforms"),
            size: std::mem::size_of::<TaaUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            uniforms,
            history: None,
            latest: std::cell::Cell::new(0),
            resolved: std::cell::Cell::new(false),
            prev: None,
            frame_index: 0,
        }
    }

    /// Drops the history (TAAU turned off; the next frame starts fresh).
    pub(crate) fn reset(&mut self) {
        self.prev = None;
        self.history = None;
    }

    /// Jitter for the coming frame (render pixels).
    pub(crate) fn next_jitter(&mut self, render_scale: f32) -> [f32; 2] {
        self.frame_index = self.frame_index.wrapping_add(1);
        jitter(self.frame_index, jitter_phases(render_scale))
    }

    /// The march's own colour target (written beside the scene).
    pub(crate) fn copy_view(&self) -> Option<&wgpu::TextureView> {
        self.history.as_ref().map(|h| &h.copy_view)
    }

    /// Output-size history the post pass reads after [`Self::resolve`].
    pub(crate) fn output_view(&self) -> Option<&wgpu::TextureView> {
        self.history.as_ref().map(|h| &h.views[self.latest.get()])
    }

    /// Sizes the targets and writes this frame's uniforms. Call once per
    /// frame from the march draw, before [`Self::resolve`].
    pub(crate) fn begin_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene_format: wgpu::TextureFormat,
        frame: TaaFrame,
    ) {
        let key = frame.key;
        let fresh = !self
            .history
            .as_ref()
            .is_some_and(|h| h.output == key.output && h.render == key.render);
        if fresh {
            self.history = Some(make_history(device, scene_format, key.output, key.render));
        }
        let prev = self.prev.filter(|p| {
            !fresh
                && self.resolved.get()
                && p.key == key
                && (Vec3::from(p.camera.eye) - Vec3::from(frame.camera.eye)).length()
                    <= CUT_DISTANCE
        });
        self.resolved.set(false);
        let cam = frame.camera;
        let prev_cam = prev.map_or(cam, |p| p.camera);
        let v = |v: Vec3| [v.x, v.y, v.z, 0.0];
        let uniforms = TaaUniforms {
            cur_fwd: v(cam.forward()),
            cur_right: v(cam.right()),
            cur_up: v(cam.up()),
            cur_pos: v(cam.eye_vec3()),
            prev_fwd: v(prev_cam.forward()),
            prev_right: v(prev_cam.right()),
            prev_up: v(prev_cam.up()),
            prev_pos: v(prev_cam.eye_vec3()),
            view: [
                (key.fov_y * 0.5).tan(),
                key.aspect,
                crate::renderer::MARCH_DEPTH_NEAR,
                0.0,
            ],
            jitter: [frame.jitter[0], frame.jitter[1], 0.0, 0.0],
            sizes: [
                key.render.0 as f32,
                key.render.1 as f32,
                key.output.0 as f32,
                key.output.1 as f32,
            ],
            flags: [
                if prev.is_none() { 1.0 } else { 0.0 },
                if scene_format.remove_srgb_suffix() != scene_format {
                    1.0
                } else {
                    0.0
                },
                0.0,
                0.0,
            ],
        };
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.prev = Some(frame);
    }

    /// Resolves the scene into this frame's history slot.
    pub(crate) fn resolve(
        &self,
        target: &mut RenderTarget<'_>,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        let Some(h) = &self.history else {
            return;
        };
        let read = self.latest.get();
        let write = read ^ 1;
        let bind = target.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel_taa_bg"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&h.copy_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&h.views[read]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: self.uniforms.as_entire_binding(),
                },
            ],
        });
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_taa"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &h.views[write],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        // The post pass (and the next frame) read what was just written.
        self.latest.set(write);
        self.resolved.set(true);
    }
}

fn make_history(
    device: &wgpu::Device,
    scene_format: wgpu::TextureFormat,
    output: (u32, u32),
    render: (u32, u32),
) -> History {
    let texture = |label, size: (u32, u32), format| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    };
    let textures = [
        texture("voxel_taa_history", output, HISTORY_FORMAT),
        texture("voxel_taa_history", output, HISTORY_FORMAT),
    ];
    let views = [
        textures[0].create_view(&Default::default()),
        textures[1].create_view(&Default::default()),
    ];
    let copy = texture("voxel_taa_march_copy", render, scene_format);
    let copy_view = copy.create_view(&Default::default());
    History {
        _textures: textures,
        views,
        _copy: copy,
        copy_view,
        output,
        render,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halton_points_spread() {
        assert_eq!(halton(1, 2), 0.5);
        assert_eq!(halton(2, 2), 0.25);
        assert!((halton(1, 3) - 1.0 / 3.0).abs() < 1e-6);
        for n in 0..64 {
            let j = jitter(n, 16);
            assert!(j.iter().all(|v| (-0.5..0.5).contains(v)), "{j:?}");
        }
        // The phases repeat.
        assert_eq!(jitter(3, 8), jitter(11, 8));
        assert_eq!(jitter_phases(1.0), 8);
        assert_eq!(jitter_phases(0.67), 18);
        assert_eq!(jitter_phases(0.5), 32);
    }

    #[test]
    fn uniforms_match_wgsl() {
        assert_eq!(std::mem::size_of::<TaaUniforms>(), 192);
        let module = naga::front::wgsl::parse_str(SHADER)
            .unwrap_or_else(|e| panic!("taa: {}", e.emit_to_string(SHADER)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("taa: {e:?}"));
    }
}
