//! wgpu overlay pass: semi-transparent panel + bitmap text into any colour target.

use crate::font::{self, ATLAS_H, ATLAS_W, CELL_H, CELL_W};
use crate::panel::PanelModel;

// Room for the F3 timing table (about 90 columns by 70 rows).
const MAX_GLYPHS: u64 = 8192;
const MAX_VERTS: u64 = MAX_GLYPHS * 6;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Vertex {
    // xy in pixels (top-left origin), zw = uv in atlas.
    pos_uv: [f32; 4],
    // rgba 0..1
    color: [f32; 4],
}

fn as_bytes<T: Copy>(t: &[T]) -> &[u8] {
    // SAFETY: T is Copy (plain floats); used only for wgpu write_buffer.
    unsafe { std::slice::from_raw_parts(t.as_ptr() as *const u8, std::mem::size_of_val(t)) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct FrameUniforms {
    // screen width, height, pad, pad
    screen: [f32; 4],
}

/// One coloured line for [`PanelRenderer::encode_text_block`] (menus / HUD).
#[derive(Debug, Clone)]
pub struct TextLine {
    pub text: String,
    /// RGBA 0..1.
    pub color: [f32; 4],
}

impl TextLine {
    pub fn new(text: impl Into<String>, color: [f32; 4]) -> Self {
        Self {
            text: text.into(),
            color,
        }
    }
}

/// Layout for a multi-line text block drawn with the shared bitmap font.
#[derive(Debug, Clone)]
pub struct TextBlock {
    pub lines: Vec<TextLine>,
    /// Glyph scale in whole pixels (2 = readable at 1080p).
    pub scale: u32,
    /// Extra padding inside an optional panel background.
    pub pad: u32,
    /// Top-left origin in physical pixels. When [`Self::centered`] is true,
    /// this is ignored and the block is centred on the target.
    pub origin: (u32, u32),
    pub centered: bool,
    /// Optional semi-transparent panel behind the text.
    pub panel_bg: Option<[f32; 4]>,
    /// Multiplies glyph size. `1.0` is the historical bitmap scale.
    pub glyph_mul: f32,
    /// Optional 2 px frame around the panel.
    pub panel_border: Option<[f32; 4]>,
}

impl Default for TextBlock {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            scale: 2,
            pad: 16,
            origin: (12, 12),
            centered: false,
            panel_bg: Some([0.05, 0.06, 0.08, 0.72]),
            glyph_mul: 1.0,
            panel_border: None,
        }
    }
}

pub struct PanelRenderer {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertex_buf: wgpu::Buffer,
    atlas_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
}

impl PanelRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("perf_hud_font_atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_W,
                height: ATLAS_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let pixels = font::atlas_r8();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &atlas,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_W),
                rows_per_image: Some(ATLAS_H),
            },
            wgpu::Extent3d {
                width: ATLAS_W,
                height: ATLAS_H,
                depth_or_array_layers: 1,
            },
        );
        let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("perf_hud_sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("perf_hud_uniforms"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("perf_hud_vertices"),
            size: MAX_VERTS * std::mem::size_of::<Vertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("perf_hud_bgl"),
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
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("perf_hud_bg"),
            layout: &bind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("perf_hud_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("perf_hud_pll"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("perf_hud_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 16,
                            shader_location: 1,
                        },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniforms,
            bind_group,
            vertex_buf,
            atlas_view,
            sampler,
            format,
        }
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Lowest pixel row [`Self::encode`] covers for `model`.
    pub fn panel_bottom(model: &PanelModel) -> u32 {
        let lines = model.lines().len() as u32;
        if lines == 0 {
            return 0;
        }
        // Origin 14, padding 12, scale 2 at 0.8, 2 px border.
        let line_h = (CELL_H as f32 * 2.0 * 0.8 + 2.0).round() as u32;
        14 + 2 * 12 + lines * line_h + 2
    }

    /// Records the overlay into `view` with `LoadOp::Load` (composites on top).
    /// Returns the number of vertices written (0 if disabled / empty).
    pub fn encode(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        model: &PanelModel,
    ) -> u32 {
        let lines = model.lines();
        if lines.is_empty() {
            return 0;
        }
        let text_color = [0.93, 0.91, 0.82, 1.0];
        let block = TextBlock {
            lines: lines
                .into_iter()
                .map(|text| TextLine::new(text, text_color))
                .collect(),
            // ~20% smaller than the first-pass scale-2 panel.
            scale: 2,
            pad: 12,
            origin: (14, 14),
            centered: false,
            panel_bg: Some([0.07, 0.05, 0.03, 0.82]),
            glyph_mul: 0.8,
            panel_border: Some([0.78, 0.58, 0.28, 0.92]),
        };
        self.encode_text_block(queue, encoder, view, target_size, &block)
    }

    /// Draws an arbitrary multi-line text block with the shared 5×7 atlas.
    ///
    /// Used by the perf HUD and by WP-U01 menus so Stage 1 keeps one text
    /// stack. Composites with `LoadOp::Load`.
    pub fn encode_text_block(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        block: &TextBlock,
    ) -> u32 {
        if block.lines.is_empty() {
            return 0;
        }

        let (tw, th) = target_size;
        if tw == 0 || th == 0 {
            return 0;
        }

        let scale = block.scale.max(1);
        let mul = if block.glyph_mul > 0.1 {
            block.glyph_mul
        } else {
            1.0
        };
        let pad = block.pad;
        let line_h = ((CELL_H as f32 * scale as f32 * mul) + 2.0).round() as u32;
        let char_w = ((CELL_W as f32 * scale as f32 * mul).round() as u32).max(1);
        let max_cols = block
            .lines
            .iter()
            .map(|l| l.text.chars().count())
            .max()
            .unwrap_or(0) as u32;
        let panel_w = pad * 2 + max_cols * char_w;
        let panel_h = pad * 2 + block.lines.len() as u32 * line_h;
        let (origin_x, origin_y) = if block.centered {
            (
                tw.saturating_sub(panel_w) / 2,
                th.saturating_sub(panel_h) / 2,
            )
        } else {
            block.origin
        };

        let mut verts: Vec<Vertex> =
            Vec::with_capacity((max_cols as usize + 1) * block.lines.len() * 6);

        if let Some(border) = block.panel_border {
            push_solid_quad(
                &mut verts,
                origin_x.saturating_sub(2) as f32,
                origin_y.saturating_sub(2) as f32,
                panel_w as f32 + 4.0,
                panel_h as f32 + 4.0,
                border,
            );
        }
        if let Some(bg) = block.panel_bg {
            push_solid_quad(
                &mut verts,
                origin_x as f32,
                origin_y as f32,
                panel_w as f32,
                panel_h as f32,
                bg,
            );
            push_solid_quad(
                &mut verts,
                origin_x as f32,
                origin_y as f32,
                4.0,
                panel_h as f32,
                [0.86, 0.64, 0.28, 0.95],
            );
        }

        for (row, line) in block.lines.iter().enumerate() {
            let mut x = origin_x + pad;
            let y = origin_y + pad + row as u32 * line_h;
            for ch in line.text.chars() {
                let gi = font::glyph_index(ch) as u32;
                push_glyph_quad(
                    &mut verts,
                    x as f32,
                    y as f32,
                    CELL_W as f32 * scale as f32 * mul,
                    CELL_H as f32 * scale as f32 * mul,
                    gi,
                    line.color,
                );
                x += char_w;
                if verts.len() as u64 >= MAX_VERTS {
                    break;
                }
            }
        }

        let count = verts.len() as u32;
        if count == 0 {
            return 0;
        }

        queue.write_buffer(
            &self.uniforms,
            0,
            as_bytes(&[FrameUniforms {
                screen: [tw as f32, th as f32, 0.0, 0.0],
            }]),
        );
        queue.write_buffer(&self.vertex_buf, 0, as_bytes(&verts));

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui_text"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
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
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buf.slice(..));
            pass.draw(0..count, 0..1);
        }
        // Silence dead-field warnings for retained GPU resources.
        let _ = (&self.atlas_view, &self.sampler);
        count
    }

    /// Pixel height of one text line at `scale` (matches [`encode_text_block`]).
    pub fn line_height(scale: u32) -> u32 {
        CELL_H * scale.max(1) + 2
    }

    /// Pixel width of one glyph cell at `scale`.
    pub fn char_width(scale: u32) -> u32 {
        CELL_W * scale.max(1)
    }
}

fn push_solid_quad(out: &mut Vec<Vertex>, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
    // Negative U marks a solid (no atlas) quad in the fragment shader.
    let u = -1.0_f32;
    let x1 = x + w;
    let y1 = y + h;
    let quad = [
        Vertex {
            pos_uv: [x, y, u, u],
            color,
        },
        Vertex {
            pos_uv: [x1, y, u, u],
            color,
        },
        Vertex {
            pos_uv: [x, y1, u, u],
            color,
        },
        Vertex {
            pos_uv: [x1, y, u, u],
            color,
        },
        Vertex {
            pos_uv: [x1, y1, u, u],
            color,
        },
        Vertex {
            pos_uv: [x, y1, u, u],
            color,
        },
    ];
    out.extend_from_slice(&quad);
}

fn push_glyph_quad(
    out: &mut Vec<Vertex>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    glyph_index: u32,
    color: [f32; 4],
) {
    let u0 = (glyph_index * CELL_W) as f32 / ATLAS_W as f32;
    let u1 = (glyph_index * CELL_W + CELL_W) as f32 / ATLAS_W as f32;
    let v0 = 0.0;
    let v1 = 1.0;
    let x1 = x + w;
    let y1 = y + h;
    let quad = [
        Vertex {
            pos_uv: [x, y, u0, v0],
            color,
        },
        Vertex {
            pos_uv: [x1, y, u1, v0],
            color,
        },
        Vertex {
            pos_uv: [x, y1, u0, v1],
            color,
        },
        Vertex {
            pos_uv: [x1, y, u1, v0],
            color,
        },
        Vertex {
            pos_uv: [x1, y1, u1, v1],
            color,
        },
        Vertex {
            pos_uv: [x, y1, u0, v1],
            color,
        },
    ];
    out.extend_from_slice(&quad);
}

const SHADER: &str = r#"
struct Uniforms {
    screen: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VsIn {
    @location(0) pos_uv: vec4<f32>,
    @location(1) color: vec4<f32>,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var output: VsOut;
    let tw = max(uniforms.screen.x, 1.0);
    let th = max(uniforms.screen.y, 1.0);
    let x = (v.pos_uv.x / tw) * 2.0 - 1.0;
    let y = 1.0 - (v.pos_uv.y / th) * 2.0;
    output.clip_pos = vec4(x, y, 0.0, 1.0);
    output.uv = v.pos_uv.zw;
    output.color = v.color;
    return output;
}

@fragment
fn fs_main(v: VsOut) -> @location(0) vec4<f32> {
    if v.uv.x < 0.0 {
        return v.color;
    }
    let coverage = textureSample(atlas, atlas_sampler, v.uv).r;
    return vec4(v.color.rgb, v.color.a * coverage);
}
"#;

#[cfg(test)]
mod shader_parse_test {
    #[test]
    fn shader_parses() {
        match naga::front::wgsl::parse_str(super::SHADER) {
            Ok(_) => {}
            Err(e) => panic!("WGSL parse failed:\n{e}"),
        }
    }
}
