//! Menu / pause / settings drawing: cover-scaled photo, notice board, TTF text.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use jpeg_decoder::Decoder;

const SANS: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Regular.ttf");
const SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/LiberationSans-Bold.ttf");
const MENU_JPG: &[u8] = include_bytes!("../../assets/ui/main_menu.jpg");

const ATLAS: u32 = 1024;
const MAX_VERTS: usize = 120_000;

#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    pos_uv: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameUniforms {
    screen: [f32; 4],
}

#[derive(Clone, Copy)]
struct Glyph {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    w: f32,
    h: f32,
    xmin: f32,
    ymin: f32,
    advance: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Face {
    Sans,
    Bold,
}

/// Cover-crop UVs so a photo fills the window without stretching.
pub fn cover_uv(src_w: f32, src_h: f32, dst_w: f32, dst_h: f32) -> [f32; 4] {
    let src_a = (src_w / src_h.max(1.0)).max(0.01);
    let dst_a = (dst_w / dst_h.max(1.0)).max(0.01);
    if src_a > dst_a {
        let visible = dst_a / src_a;
        let margin = (1.0 - visible) * 0.5;
        [margin, 0.0, 1.0 - margin, 1.0]
    } else {
        let visible = src_a / dst_a;
        let margin = (1.0 - visible) * 0.5;
        [0.0, margin, 1.0, 1.0 - margin]
    }
}

pub struct UiDraw {
    pipeline: wgpu::RenderPipeline,
    image_pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    vertex_buf: wgpu::Buffer,
    image_vertex_buf: wgpu::Buffer,
    atlas_bind: wgpu::BindGroup,
    image_bind: wgpu::BindGroup,
    atlas_tex: wgpu::Texture,
    clip_vertex_buf: wgpu::Buffer,
    sans: Font,
    bold: Font,
    glyphs: HashMap<(Face, u32, char), Glyph>,
    atlas_pixels: Vec<u8>,
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
    atlas_dirty: bool,
    bg_w: u32,
    bg_h: u32,
    verts: Vec<Vertex>,
    image_verts: Vec<Vertex>,
    /// Vertices drawn into the scissored pass (see [`Self::begin_clip`]).
    clip_verts: Vec<Vertex>,
    /// Alpha multiplier for what is drawn next (fades).
    opacity: f32,
    /// The `--ui-screen` demo was painted this frame.
    demo_drawn: bool,
    /// While set, draws go to `clip_verts` instead of `verts`.
    clip: Option<(f32, f32, f32, f32)>,
    /// Scissor regions of the clip pass, each with the index of the first
    /// `clip_verts` entry it owns; cleared by the next [`Self::begin`].
    scissors: Vec<((f32, f32, f32, f32), usize)>,
}

impl UiDraw {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let sans = Font::from_bytes(SANS, FontSettings::default()).expect("Liberation Sans");
        let bold =
            Font::from_bytes(SANS_BOLD, FontSettings::default()).expect("Liberation Sans Bold");
        let (bg_w, bg_h, bg_rgba) = decode_menu_jpeg();

        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_font_atlas"),
            size: wgpu::Extent3d {
                width: ATLAS,
                height: ATLAS,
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
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bg_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_menu_bg"),
            size: wgpu::Extent3d {
                width: bg_w,
                height: bg_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &bg_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bg_rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bg_w * 4),
                rows_per_image: Some(bg_h),
            },
            wgpu::Extent3d {
                width: bg_w,
                height: bg_h,
                depth_or_array_layers: 1,
            },
        );
        let bg_view = bg_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let sampler_near = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let sampler_photo = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_uniforms"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_vertices"),
            size: (MAX_VERTS * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let image_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_image_vertices"),
            size: (MAX_VERTS * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let clip_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_clip_vertices"),
            size: (MAX_VERTS * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui_atlas_bgl"),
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
        let atlas_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_atlas_bg"),
            layout: &atlas_layout,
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
                    resource: wgpu::BindingResource::Sampler(&sampler_near),
                },
            ],
        });
        let image_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_image_bg"),
            layout: &atlas_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bg_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler_photo),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui_pll"),
            bind_group_layouts: &[Some(&atlas_layout)],
            immediate_size: 0,
        });
        let pipeline = make_pipeline(device, &pipeline_layout, &shader, format, false);
        let image_pipeline = make_pipeline(device, &pipeline_layout, &shader, format, true);

        Self {
            pipeline,
            image_pipeline,
            uniforms,
            vertex_buf,
            image_vertex_buf,
            atlas_bind,
            image_bind,
            atlas_tex,
            clip_vertex_buf,
            sans,
            bold,
            glyphs: HashMap::new(),
            atlas_pixels: vec![0; (ATLAS * ATLAS) as usize],
            shelf_x: 1,
            shelf_y: 1,
            shelf_h: 0,
            atlas_dirty: true,
            bg_w,
            bg_h,
            verts: Vec::new(),
            image_verts: Vec::new(),
            clip_verts: Vec::new(),
            opacity: 1.0,
            demo_drawn: false,
            clip: None,
            scissors: Vec::new(),
        }
    }

    pub fn begin(&mut self) {
        self.verts.clear();
        self.image_verts.clear();
        self.clip_verts.clear();
        self.opacity = 1.0;
        self.demo_drawn = false;
        self.clip = None;
        self.scissors.clear();
    }

    /// Routes subsequent draws into a scissored pass: at [`Self::encode`]
    /// they are drawn clipped to `rect` (screen pixels, top-left origin),
    /// so scrolling lists never paint outside their viewport. One region
    /// per call (several regions per frame are allowed); pair with [`Self::clear_clip`] to go back to the normal
    /// pass. The clip pass is drawn after the normal pass.
    pub fn begin_clip(&mut self, rect: (f32, f32, f32, f32)) {
        self.clip = Some(rect);
        self.scissors.push((rect, self.clip_verts.len()));
    }

    /// Ends the scissored region; draws return to the normal pass.
    pub fn clear_clip(&mut self) {
        self.clip = None;
    }

    /// The vertex list new draws go to.
    fn target(&mut self) -> &mut Vec<Vertex> {
        if self.clip.is_some() {
            &mut self.clip_verts
        } else {
            &mut self.verts
        }
    }

    /// Current fade set by [`Self::set_opacity`].
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    /// Fades everything drawn until the next call (1 = opaque).
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
    }

    fn tint(&self, c: [f32; 4]) -> [f32; 4] {
        [c[0], c[1], c[2], c[3] * self.opacity]
    }

    pub fn draw_menu_background(&mut self, width: u32, height: u32) {
        self.draw_menu_background_tinted(width, height, 1.0);
    }

    /// The menu photo at `brightness` (1 = as is).
    pub fn draw_menu_background_tinted(&mut self, width: u32, height: u32, brightness: f32) {
        let uv = cover_uv(
            self.bg_w as f32,
            self.bg_h as f32,
            width as f32,
            height as f32,
        );
        push_tex_quad(
            &mut self.image_verts,
            0.0,
            0.0,
            width as f32,
            height as f32,
            uv,
            [brightness, brightness, brightness, 1.0],
        );
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let color = self.tint(color);
        push_solid(self.target(), x, y, w, h, color);
    }

    /// Axis-aligned panel with quarter-circle corners.
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]) {
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        if r < 0.5 {
            self.rect(x, y, w, h, color);
            return;
        }
        self.rect(x + r, y, w - 2.0 * r, h, color);
        self.rect(x, y + r, r, h - 2.0 * r, color);
        self.rect(x + w - r, y + r, r, h - 2.0 * r, color);
        let segs = (r as usize / 2).clamp(3, 8);
        let pi = std::f32::consts::PI;
        self.arc([x + r, y + r], 0.0, r, pi, pi * 1.5, segs, color);
        self.arc([x + w - r, y + r], 0.0, r, pi * 1.5, pi * 2.0, segs, color);
        self.arc([x + w - r, y + h - r], 0.0, r, 0.0, pi * 0.5, segs, color);
        self.arc([x + r, y + h - r], 0.0, r, pi * 0.5, pi, segs, color);
    }

    /// Rounded rectangle shaded from `top` to `bottom`.
    pub fn rounded_gradient(
        &mut self,
        (x, y, w, h): (f32, f32, f32, f32),
        radius: f32,
        top: [f32; 4],
        bottom: [f32; 4],
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        let segs = (r as usize / 2).clamp(2, 8);
        let quarter = std::f32::consts::FRAC_PI_2;
        let corners = [
            ([x + r, y + r], 2.0),
            ([x + w - r, y + r], 3.0),
            ([x + w - r, y + h - r], 0.0),
            ([x + r, y + h - r], 1.0),
        ];
        let mut edge = Vec::with_capacity(4 * (segs + 1));
        for (c, turn) in corners {
            for i in 0..=segs {
                let a = (turn + i as f32 / segs as f32) * quarter;
                edge.push([c[0] + a.cos() * r, c[1] + a.sin() * r]);
            }
        }
        // Colour is linear in y, so interpolating across a fan is exact.
        let (top, bottom) = (self.tint(top), self.tint(bottom));
        let vertex = |p: [f32; 2]| {
            let t = ((p[1] - y) / h).clamp(0.0, 1.0);
            Vertex {
                pos_uv: [p[0], p[1], -1.0, -1.0],
                color: std::array::from_fn(|i| top[i] + (bottom[i] - top[i]) * t),
            }
        };
        let centre = vertex([x + w * 0.5, y + h * 0.5]);
        for i in 0..edge.len() {
            let next = edge[(i + 1) % edge.len()];
            self.target()
                .extend_from_slice(&[centre, vertex(edge[i]), vertex(next)]);
        }
    }

    /// Solid triangle (gauge needles, map markers).
    pub fn tri(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: [f32; 4]) {
        let u = -1.0;
        let color = self.tint(color);
        for p in [a, b, c] {
            self.target().push(Vertex {
                pos_uv: [p[0], p[1], u, u],
                color,
            });
        }
    }

    /// Thick line segment (two triangles).
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4]) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-4);
        let n = [-d[1] / l * width * 0.5, d[0] / l * width * 0.5];
        let p0 = [a[0] + n[0], a[1] + n[1]];
        let p1 = [b[0] + n[0], b[1] + n[1]];
        let p2 = [b[0] - n[0], b[1] - n[1]];
        let p3 = [a[0] - n[0], a[1] - n[1]];
        self.tri(p0, p1, p2, color);
        self.tri(p0, p2, p3, color);
    }

    /// Ring arc from `a0` to `a1` radians (0 = right, clockwise on screen).
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        c: [f32; 2],
        r_in: f32,
        r_out: f32,
        a0: f32,
        a1: f32,
        segments: usize,
        color: [f32; 4],
    ) {
        let n = segments.max(1);
        for i in 0..n {
            let t0 = a0 + (a1 - a0) * i as f32 / n as f32;
            let t1 = a0 + (a1 - a0) * (i + 1) as f32 / n as f32;
            let p = |t: f32, r: f32| [c[0] + t.cos() * r, c[1] + t.sin() * r];
            let (i0, o0, i1, o1) = (p(t0, r_in), p(t0, r_out), p(t1, r_in), p(t1, r_out));
            self.tri(i0, o0, o1, color);
            self.tri(i0, o1, i1, color);
        }
    }

    /// The standard window panel ([`crate::theme::panel`]).
    pub fn notice_board(&mut self, x: f32, y: f32, w: f32, h: f32) {
        crate::theme::panel(self, (x, y, w, h), 1.0);
    }

    pub fn text(
        &mut self,
        face_bold: bool,
        size: f32,
        x: f32,
        y: f32,
        text: &str,
        color: [f32; 4],
    ) -> f32 {
        let face = if face_bold { Face::Bold } else { Face::Sans };
        let px = size.round().max(8.0) as u32;
        let color = self.tint(color);
        let mut cursor = x;
        for ch in text.chars() {
            let glyph = self.glyph(face, px, ch);
            let gx = cursor + glyph.xmin;
            let gy = y + (size - glyph.ymin - glyph.h);
            push_tex_quad(
                self.target(),
                gx,
                gy,
                glyph.w,
                glyph.h,
                [glyph.u0, glyph.v0, glyph.u1, glyph.v1],
                color,
            );
            cursor += glyph.advance;
        }
        cursor - x
    }

    /// Ink box of `text`, relative to the origin passed to [`Self::text`].
    /// `(left, top, right, bottom)`. Empty text is a zero box.
    pub fn text_ink(&mut self, face_bold: bool, size: f32, text: &str) -> (f32, f32, f32, f32) {
        let face = if face_bold { Face::Bold } else { Face::Sans };
        let px = size.round().max(8.0) as u32;
        let mut cursor = 0.0;
        let mut left = f32::MAX;
        let mut top = f32::MAX;
        let mut right = f32::MIN;
        let mut bottom = f32::MIN;
        let mut any = false;
        for ch in text.chars() {
            let glyph = self.glyph(face, px, ch);
            if glyph.w > 0.0 && glyph.h > 0.0 {
                let gx = cursor + glyph.xmin;
                let gy = size - glyph.ymin - glyph.h;
                left = left.min(gx);
                top = top.min(gy);
                right = right.max(gx + glyph.w);
                bottom = bottom.max(gy + glyph.h);
                any = true;
            }
            cursor += glyph.advance;
        }
        if any {
            (left, top, right, bottom)
        } else {
            (0.0, 0.0, 0.0, 0.0)
        }
    }

    pub fn text_width(&mut self, face_bold: bool, size: f32, text: &str) -> f32 {
        let face = if face_bold { Face::Bold } else { Face::Sans };
        let px = size.round().max(8.0) as u32;
        text.chars()
            .map(|ch| self.glyph(face, px, ch).advance)
            .sum()
    }

    pub fn encode(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target: (u32, u32),
    ) {
        if target.0 == 0 || target.1 == 0 {
            return;
        }
        if !self.demo_drawn
            && let Some(demo) = crate::ui_fx::DEMO.get()
        {
            self.demo_drawn = true;
            self.clip = None;
            self.opacity = 1.0;
            crate::ui_fx::draw_demo(self, *demo, target);
        }
        if self.atlas_dirty {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &self.atlas_pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ATLAS),
                    rows_per_image: Some(ATLAS),
                },
                wgpu::Extent3d {
                    width: ATLAS,
                    height: ATLAS,
                    depth_or_array_layers: 1,
                },
            );
            self.atlas_dirty = false;
        }
        queue.write_buffer(
            &self.uniforms,
            0,
            as_bytes(&[FrameUniforms {
                screen: [target.0 as f32, target.1 as f32, 0.0, 0.0],
            }]),
        );

        if !self.image_verts.is_empty() {
            self.draw_verts(queue, encoder, view, &self.image_verts.clone(), true, None);
        }
        if !self.verts.is_empty() {
            self.draw_verts(queue, encoder, view, &self.verts.clone(), false, None);
        }
        if !self.clip_verts.is_empty() && !self.scissors.is_empty() {
            self.draw_clipped(queue, encoder, view, target);
        }
    }

    /// Draws every scissored region in one pass: all clip vertices share one
    /// buffer upload, each region draws its own slice under its scissor.
    fn draw_clipped(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target: (u32, u32),
    ) {
        let count = self.clip_verts.len().min(MAX_VERTS);
        queue.write_buffer(
            &self.clip_vertex_buf,
            0,
            as_bytes(&self.clip_verts[..count]),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui_draw"),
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
        pass.set_bind_group(0, &self.atlas_bind, &[]);
        pass.set_vertex_buffer(0, self.clip_vertex_buf.slice(..));
        for (i, &(rect, start)) in self.scissors.iter().enumerate() {
            let end = self
                .scissors
                .get(i + 1)
                .map_or(count, |next| next.1)
                .min(count);
            let start = start.min(end);
            if start == end {
                continue;
            }
            if let Some((x, y, w, h)) = Self::scissor_rect(rect, target) {
                pass.set_scissor_rect(x, y, w, h);
                pass.draw(start as u32..end as u32, 0..1);
            }
        }
    }

    /// The clip rectangle in whole pixels, clamped to the render target.
    fn scissor_rect(
        rect: (f32, f32, f32, f32),
        target: (u32, u32),
    ) -> Option<(u32, u32, u32, u32)> {
        let (x, y, w, h) = rect;
        let x0 = x.max(0.0) as u32;
        let y0 = y.max(0.0) as u32;
        let x1 = (x + w).min(target.0 as f32).max(x0 as f32) as u32;
        let y1 = (y + h).min(target.1 as f32).max(y0 as f32) as u32;
        let (w, h) = (x1 - x0, y1 - y0);
        if w == 0 || h == 0 {
            None
        } else {
            Some((x0, y0, w, h))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_verts(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        verts: &[Vertex],
        image: bool,
        scissor: Option<(u32, u32, u32, u32)>,
    ) {
        let count = verts.len().min(MAX_VERTS);
        let buf = if image {
            &self.image_vertex_buf
        } else if scissor.is_some() {
            &self.clip_vertex_buf
        } else {
            &self.vertex_buf
        };
        queue.write_buffer(buf, 0, as_bytes(&verts[..count]));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(if image { "ui_image" } else { "ui_draw" }),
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
        pass.set_pipeline(if image {
            &self.image_pipeline
        } else {
            &self.pipeline
        });
        pass.set_bind_group(
            0,
            if image {
                &self.image_bind
            } else {
                &self.atlas_bind
            },
            &[],
        );
        pass.set_vertex_buffer(0, buf.slice(..));
        if let Some((x, y, w, h)) = scissor {
            pass.set_scissor_rect(x, y, w, h);
        }
        pass.draw(0..count as u32, 0..1);
    }

    fn glyph(&mut self, face: Face, px: u32, ch: char) -> Glyph {
        if let Some(g) = self.glyphs.get(&(face, px, ch)) {
            return *g;
        }
        let font = match face {
            Face::Sans => &self.sans,
            Face::Bold => &self.bold,
        };
        let (metrics, bitmap) = font.rasterize(ch, px as f32);
        let w = metrics.width.max(1) as u32;
        let h = metrics.height.max(1) as u32;
        if self.shelf_x + w + 1 >= ATLAS {
            self.shelf_x = 1;
            self.shelf_y += self.shelf_h + 1;
            self.shelf_h = 0;
        }
        if self.shelf_y + h + 1 >= ATLAS {
            // Atlas full: reuse a blank glyph rather than panic.
            let empty = Glyph {
                u0: 0.0,
                v0: 0.0,
                u1: 0.0,
                v1: 0.0,
                w: 0.0,
                h: 0.0,
                xmin: 0.0,
                ymin: 0.0,
                advance: metrics.advance_width,
            };
            self.glyphs.insert((face, px, ch), empty);
            return empty;
        }
        let ox = self.shelf_x;
        let oy = self.shelf_y;
        for y in 0..metrics.height {
            for x in 0..metrics.width {
                let src = bitmap[y * metrics.width + x];
                let dst = ((oy + y as u32) * ATLAS + ox + x as u32) as usize;
                self.atlas_pixels[dst] = src;
            }
        }
        self.shelf_x += w + 1;
        self.shelf_h = self.shelf_h.max(h);
        self.atlas_dirty = true;
        let glyph = Glyph {
            u0: ox as f32 / ATLAS as f32,
            v0: oy as f32 / ATLAS as f32,
            u1: (ox + metrics.width as u32) as f32 / ATLAS as f32,
            v1: (oy + metrics.height as u32) as f32 / ATLAS as f32,
            w: metrics.width as f32,
            h: metrics.height as f32,
            xmin: metrics.xmin as f32,
            ymin: metrics.ymin as f32,
            advance: metrics.advance_width,
        };
        self.glyphs.insert((face, px, ch), glyph);
        glyph
    }
}

fn decode_menu_jpeg() -> (u32, u32, Vec<u8>) {
    let mut decoder = Decoder::new(std::io::Cursor::new(MENU_JPG));
    let pixels = decoder.decode().expect("main_menu.jpg");
    let info = decoder.info().expect("jpeg info");
    let w = u32::from(info.width);
    let h = u32::from(info.height);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => {
            for chunk in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        jpeg_decoder::PixelFormat::L8 => {
            for y in pixels {
                rgba.extend_from_slice(&[y, y, y, 255]);
            }
        }
        other => panic!("unsupported jpeg format {other:?}"),
    }
    (w, h, rgba)
}

fn make_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    image: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if image { "ui_image_pipe" } else { "ui_pipe" }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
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
            module: shader,
            entry_point: Some(if image { "fs_image" } else { "fs_main" }),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn push_solid(out: &mut Vec<Vertex>, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
    let u = -1.0;
    let x1 = x + w;
    let y1 = y + h;
    out.extend_from_slice(&[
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
    ]);
}

fn push_tex_quad(
    out: &mut Vec<Vertex>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    uv: [f32; 4],
    color: [f32; 4],
) {
    let x1 = x + w;
    let y1 = y + h;
    let [u0, v0, u1, v1] = uv;
    out.extend_from_slice(&[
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
    ]);
}

fn as_bytes<T: Copy>(t: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(t.as_ptr() as *const u8, std::mem::size_of_val(t)) }
}

const SHADER: &str = r#"
struct Uniforms { screen: vec4<f32>, }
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
    output.clip_pos = vec4((v.pos_uv.x / tw) * 2.0 - 1.0, 1.0 - (v.pos_uv.y / th) * 2.0, 0.0, 1.0);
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

@fragment
fn fs_image(v: VsOut) -> @location(0) vec4<f32> {
    return textureSample(atlas, atlas_sampler, v.uv) * v.color;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_crops_the_long_axis_and_keeps_aspect() {
        // Wider photo than window: crop left/right.
        let uv = cover_uv(1600.0, 900.0, 800.0, 600.0);
        assert!(uv[0] > 0.0 && uv[2] < 1.0);
        assert_eq!(uv[1], 0.0);
        assert_eq!(uv[3], 1.0);
        // Taller window than the photo: crop top/bottom.
        let uv = cover_uv(1600.0, 900.0, 1600.0, 400.0);
        assert_eq!(uv[0], 0.0);
        assert!(uv[1] > 0.0 && uv[3] < 1.0);
    }

    #[test]
    fn menu_jpeg_is_the_owner_background() {
        let (w, h, rgba) = decode_menu_jpeg();
        assert_eq!((w, h), (1024, 575));
        assert_eq!(rgba.len(), (w * h * 4) as usize);
    }
}
