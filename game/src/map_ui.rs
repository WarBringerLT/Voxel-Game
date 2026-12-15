//! Farm map: full map on `M` and the HUD minimap.
//!
//! Both draw the top-down ("eagle eye") image rendered from the world when
//! it was generated ([`voxel_walkable_map::render_overview`]) plus the plot
//! raster: a GPU quad samples the image and the plot-id texture (outlines,
//! hover and selection), then [`UiDraw`] adds plot numbers with their sizes,
//! markers and the side panel. Nothing here ray-marches.
//!
//! Screen ↔ map: `screen = rect_centre + R(−rot) · (map_px − centre) / scale`
//! where `scale` is map pixels per screen pixel. The full map is north-up
//! (`rot = 0`); the minimap turns with the player (`rot = yaw`).

use std::sync::Arc;

use voxel_engine::app::StepContext;
use voxel_engine::input::MouseButton;
use voxel_walkable_map::{OverviewImage, PlotInfo, PlotLayout, group_thousands, home_field_rects};

use crate::theme::{self, Icon};
use crate::ui_draw::UiDraw;

/// Width of the full map's side panel (screen pixels).
pub const SIDE_PANEL_W: f32 = 380.0;
/// Most the full map zooms in (× fit-to-screen).
pub const MAX_ZOOM: f32 = 14.0;
/// Minimap diameter (screen pixels at 1080p; scales with height).
pub const MINIMAP_D: f32 = 280.0;
/// Map pixels per screen pixel on the minimap (≈ 70 m across).
const MINIMAP_SCALE: f32 = 2.6;

/// Map image + plot raster for one loaded farm (shared sim → render).
pub struct MapData {
    pub overview: OverviewImage,
    pub plots: PlotLayout,
}

impl MapData {
    pub fn size(&self) -> [f32; 2] {
        [self.plots.width as f32, self.plots.height as f32]
    }

    /// Plot number at map pixel `p` (0 = none).
    pub fn plot_id_at(&self, p: [f32; 2]) -> u16 {
        if p[0] < 0.0 || p[1] < 0.0 {
            return 0;
        }
        let (c, r) = (p[0] as u32, p[1] as u32);
        if c >= self.plots.width || r >= self.plots.height {
            return 0;
        }
        self.plots.ids[(r * self.plots.width + c) as usize]
    }

    /// Map numbers of the plots the player owns (0 = unused slot).
    pub fn owned_ids(&self) -> [u16; 4] {
        let mut out = [0; 4];
        for (slot, [x0, z0, x1, z1]) in out.iter_mut().zip(home_field_rects()) {
            let centre = world_to_map((x0 + x1) as f32 * 0.5, (z0 + z1) as f32 * 0.5);
            *slot = self.plot_id_at(centre);
        }
        out
    }

    /// Total numbered field area (m²).
    pub fn total_field_m2(&self) -> f32 {
        self.plots.plots.iter().map(|p| p.area_m2).sum()
    }
}

/// Map pixel of world cube `(x, z)` (fractional, no clamping).
pub fn world_to_map(x: f32, z: f32) -> [f32; 2] {
    let px = voxel_walkable_map::OVERVIEW_CUBES_PER_PX as f32;
    [
        (x - voxel_walkable_map::MAP_BOUNDS_MIN[0] as f32) / px,
        (voxel_walkable_map::MAP_BOUNDS_MAX[2] as f32 - z) / px,
    ]
}

/// A screen rectangle showing part of the map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapTransform {
    /// Screen rect `[x, y, w, h]`.
    pub rect: [f32; 4],
    /// Map pixel at the rect centre.
    pub centre: [f32; 2],
    /// Map pixels per screen pixel.
    pub scale: f32,
    /// Radians (heading-up minimap); 0 = north-up.
    pub rot: f32,
}

impl MapTransform {
    pub fn rect_centre(self) -> [f32; 2] {
        [
            self.rect[0] + self.rect[2] * 0.5,
            self.rect[1] + self.rect[3] * 0.5,
        ]
    }

    pub fn to_screen(self, map: [f32; 2]) -> [f32; 2] {
        let d = [
            (map[0] - self.centre[0]) / self.scale,
            (map[1] - self.centre[1]) / self.scale,
        ];
        let (s, c) = (-self.rot).sin_cos();
        let rc = self.rect_centre();
        [rc[0] + c * d[0] - s * d[1], rc[1] + s * d[0] + c * d[1]]
    }

    pub fn to_map(self, screen: [f32; 2]) -> [f32; 2] {
        let rc = self.rect_centre();
        let d = [screen[0] - rc[0], screen[1] - rc[1]];
        let (s, c) = self.rot.sin_cos();
        [
            self.centre[0] + (c * d[0] - s * d[1]) * self.scale,
            self.centre[1] + (s * d[0] + c * d[1]) * self.scale,
        ]
    }

    pub fn contains(self, p: [f32; 2]) -> bool {
        p[0] >= self.rect[0]
            && p[1] >= self.rect[1]
            && p[0] < self.rect[0] + self.rect[2]
            && p[1] < self.rect[1] + self.rect[3]
    }
}

/// Full-map view state (lives in the sim; copied into snapshots).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapView {
    pub open: bool,
    /// Map pixel at the centre of the map area.
    pub centre: [f32; 2],
    /// 1 = whole map fits.
    pub zoom: f32,
    pub hover: u16,
    pub selected: u16,
    drag_from: Option<[f32; 2]>,
    dragged: bool,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            open: false,
            centre: [-1.0, -1.0],
            zoom: 1.0,
            hover: 0,
            selected: 0,
            drag_from: None,
            dragged: false,
        }
    }
}

impl MapView {
    /// Map area (left of the side panel) for a `w × h` screen.
    pub fn transform(&self, data: &MapData, screen: (u32, u32)) -> MapTransform {
        let (w, h) = (screen.0 as f32, screen.1 as f32);
        let rect = [0.0, 0.0, (w - SIDE_PANEL_W).max(64.0), h];
        let size = data.size();
        let fit = (size[0] / (rect[2] - 48.0).max(32.0)).max(size[1] / (rect[3] - 48.0).max(32.0));
        let centre = if self.centre[0] < 0.0 {
            [size[0] * 0.5, size[1] * 0.5]
        } else {
            self.centre
        };
        MapTransform {
            rect,
            centre,
            scale: fit / self.zoom,
            rot: 0.0,
        }
    }

    pub fn toggle(&mut self, player_map_px: [f32; 2]) {
        self.open = !self.open;
        if self.open {
            // Open on the player at a moderate zoom.
            self.zoom = 2.0;
            self.centre = player_map_px;
            self.drag_from = None;
        }
    }

    /// Mouse: wheel zooms about the cursor, drag pans, click selects.
    pub fn handle_input(&mut self, step: &StepContext<'_>, data: &MapData, screen: (u32, u32)) {
        let t = self.transform(data, screen);
        if self.centre[0] < 0.0 {
            self.centre = t.centre;
        }
        let cursor = step.input.cursor_position().map(|(x, y)| [x, y]);
        self.hover = cursor
            .filter(|&c| t.contains(c))
            .map_or(0, |c| data.plot_id_at(t.to_map(c)));
        let (_, wheel) = step.input.scroll_delta();
        if wheel != 0.0
            && let Some(c) = cursor.filter(|&c| t.contains(c))
        {
            let before = t.to_map(c);
            self.zoom = (self.zoom * 1.18f32.powf(wheel)).clamp(1.0, MAX_ZOOM);
            let after = self.transform(data, screen).to_map(c);
            self.centre[0] += before[0] - after[0];
            self.centre[1] += before[1] - after[1];
        }
        if step.input.mouse_button_pressed(MouseButton::Left)
            && let Some(c) = cursor.filter(|&c| t.contains(c))
        {
            self.drag_from = Some(c);
            self.dragged = false;
        }
        if let (Some(from), Some(c)) = (self.drag_from, cursor)
            && step.input.mouse_button_down(MouseButton::Left)
        {
            let d = [c[0] - from[0], c[1] - from[1]];
            if self.dragged || d[0].abs() + d[1].abs() > 4.0 {
                self.dragged = true;
                self.centre[0] -= d[0] * t.scale;
                self.centre[1] -= d[1] * t.scale;
                self.drag_from = Some(c);
            }
        }
        if step.input.mouse_button_released(MouseButton::Left) {
            if !self.dragged
                && let Some(c) = cursor.filter(|&c| t.contains(c))
            {
                let id = data.plot_id_at(t.to_map(c));
                self.selected = if id == self.selected { 0 } else { id };
            }
            self.drag_from = None;
            self.dragged = false;
        }
        self.clamp_centre(data, screen);
    }

    /// Keeps the map filling the view (centred when it is smaller).
    pub fn clamp_centre(&mut self, data: &MapData, screen: (u32, u32)) {
        let t = self.transform(data, screen);
        let size = data.size();
        for (k, &extent) in size.iter().enumerate() {
            let half_view = t.rect[2 + k] * 0.5 * t.scale;
            self.centre[k] = if half_view * 2.0 >= extent {
                extent * 0.5
            } else {
                self.centre[k].clamp(half_view, extent - half_view)
            };
        }
    }
}

/// Markers drawn over the map (world cubes / yaw).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapMarkers {
    pub player: [f32; 3],
    pub player_yaw: f32,
    pub tractor: [f32; 3],
    pub tractor_yaw: f32,
    pub driving: bool,
}

// --- GPU ---------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MapUniforms {
    rect: [f32; 4],
    /// x, y screen size; z 1 = encode sRGB; w time (s).
    screen: [f32; 4],
    /// centre (map px), scale, rot.
    view: [f32; 4],
    /// x mode (0 full, 1 minimap circle), y selected id, z hover id, w map w.
    params: [f32; 4],
    /// x map h, y outline strength.
    extra: [f32; 4],
    /// Map numbers of the player's plots (0 = unused).
    owned: [f32; 4],
}

/// Draws the map image quad (full map or minimap).
pub struct MapRenderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: [wgpu::Buffer; 2],
    bind: Option<[wgpu::BindGroup; 2]>,
    /// Identity of the uploaded map (pointer of its Arc).
    loaded: usize,
    encode_srgb: bool,
    sampler: wgpu::Sampler,
}

const MAP_SHADER: &str = r#"
struct U { rect: vec4<f32>, screen: vec4<f32>, view: vec4<f32>, params: vec4<f32>, extra: vec4<f32>, owned: vec4<f32>, }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var img: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var ids: texture_2d<u32>;

struct VOut { @builtin(position) pos: vec4<f32>, @location(0) px: vec2<f32>, }

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let c = corners[i];
    let px = u.rect.xy + c * u.rect.zw;
    var o: VOut;
    o.pos = vec4<f32>(px.x / u.screen.x * 2.0 - 1.0, 1.0 - px.y / u.screen.y * 2.0, 0.0, 1.0);
    o.px = px;
    return o;
}

fn to_map(p: vec2<f32>) -> vec2<f32> {
    let rc = u.rect.xy + u.rect.zw * 0.5;
    let d = p - rc;
    let s = sin(u.view.w);
    let c = cos(u.view.w);
    return u.view.xy + vec2<f32>(c * d.x - s * d.y, s * d.x + c * d.y) * u.view.z;
}

fn plot_id(m: vec2<f32>) -> u32 {
    let size = vec2<f32>(u.params.w, u.extra.x);
    if (m.x < 0.0 || m.y < 0.0 || m.x >= size.x || m.y >= size.y) { return 0u; }
    return textureLoad(ids, vec2<i32>(m), 0).r;
}

fn is_owned(id: u32) -> bool {
    return id != 0u && any(u.owned == vec4<f32>(f32(id)));
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    if (u.screen.z < 0.5) { return c; }
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let size = vec2<f32>(u.params.w, u.extra.x);
    var alpha = 1.0;
    let rc = u.rect.xy + u.rect.zw * 0.5;
    let radius = u.rect.z * 0.5;
    if (u.params.x > 0.5) {
        let r = length(in.px - rc);
        if (r > radius) { discard; }
        // Rim.
        if (r > radius - 4.0) {
            return vec4<f32>(encode(vec3<f32>(0.10, 0.08, 0.05)), 0.95);
        }
        if (r > radius - 6.0) {
            return vec4<f32>(encode(vec3<f32>(0.75, 0.62, 0.32)), 1.0);
        }
    }
    let m = to_map(in.px);
    if (m.x < 0.0 || m.y < 0.0 || m.x >= size.x || m.y >= size.y) {
        return vec4<f32>(encode(vec3<f32>(0.035, 0.05, 0.035)), alpha);
    }
    var col = textureSample(img, samp, m / size).rgb;
    let id = plot_id(m);
    // Plot outlines: the plot id changes within ~1.2 screen pixels.
    let step = max(u.view.z * 1.2, 1.0);
    let edge = id != 0u && (plot_id(m + vec2<f32>(step, 0.0)) != id || plot_id(m - vec2<f32>(step, 0.0)) != id
        || plot_id(m + vec2<f32>(0.0, step)) != id || plot_id(m - vec2<f32>(0.0, step)) != id);
    let sel = u32(u.params.y + 0.5);
    let hov = u32(u.params.z + 0.5);
    if (id != 0u) {
        if (id == sel) {
            let pulse = 0.5 + 0.5 * sin(u.screen.w * 5.0);
            col = mix(col, vec3<f32>(1.0, 0.96, 0.85), 0.20 + 0.12 * pulse);
        } else if (id == hov) {
            col = mix(col, vec3<f32>(1.0, 0.92, 0.6), 0.16);
        }
        if (edge) {
            var e = vec3<f32>(0.92, 0.70, 0.0);
            if (id == sel) { e = vec3<f32>(1.0, 1.0, 1.0); }
            col = mix(col, e, u.extra.y);
        }
    }
    // The player's own fields: a solid cyan border 2 screen pixels thick.
    if (is_owned(id)) {
        let two = u.view.z * 2.0;
        if (plot_id(m + vec2<f32>(two, 0.0)) != id || plot_id(m - vec2<f32>(two, 0.0)) != id
            || plot_id(m + vec2<f32>(0.0, two)) != id || plot_id(m - vec2<f32>(0.0, two)) != id) {
            col = vec3<f32>(0.0, 1.0, 1.0);
        }
    }
    return vec4<f32>(encode(col), alpha);
}
"#;

impl MapRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map_shader"),
            source: wgpu::ShaderSource::Wgsl(MAP_SHADER.into()),
        });
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("map_bgl"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map_pll"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map_pipeline"),
            layout: Some(&pl),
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
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("map_uniforms"),
                size: std::mem::size_of::<MapUniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("map_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        Self {
            pipeline,
            layout,
            uniforms,
            bind: None,
            loaded: 0,
            encode_srgb: format.remove_srgb_suffix() == format,
            sampler,
        }
    }

    /// Uploads `data` once (re-uploads when a different farm loads).
    pub fn ensure_uploaded(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &Arc<MapData>,
    ) {
        let key = Arc::as_ptr(data) as usize;
        if self.loaded == key {
            return;
        }
        self.loaded = key;
        let (w, h) = (data.overview.width, data.overview.height);
        let mips = mip_chain(&data.overview.rgba, w, h);
        let img = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("map_overview"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        for (level, (mw, mh, pixels)) in mips.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &img,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mw * 4),
                    rows_per_image: Some(*mh),
                },
                wgpu::Extent3d {
                    width: *mw,
                    height: *mh,
                    depth_or_array_layers: 1,
                },
            );
        }
        let ids = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("map_plot_ids"),
            size: wgpu::Extent3d {
                width: data.plots.width,
                height: data.plots.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &ids,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&data.plots.ids),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(data.plots.width * 2),
                rows_per_image: Some(data.plots.height),
            },
            wgpu::Extent3d {
                width: data.plots.width,
                height: data.plots.height,
                depth_or_array_layers: 1,
            },
        );
        let img_view = img.create_view(&wgpu::TextureViewDescriptor::default());
        let ids_view = ids.create_view(&wgpu::TextureViewDescriptor::default());
        self.bind = Some(std::array::from_fn(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("map_bg"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms[i].as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&img_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&ids_view),
                    },
                ],
            })
        }));
    }

    /// Draws the map quad. `slot` 0 = full map, 1 = minimap (each has its
    /// own uniform buffer so both can be drawn in one frame).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        target: &mut voxel_engine::app::RenderTarget<'_>,
        slot: usize,
        t: &MapTransform,
        data: &MapData,
        selected: u16,
        hover: u16,
        time: f32,
    ) {
        let Some(bind) = &self.bind else {
            return;
        };
        let u = MapUniforms {
            rect: t.rect,
            screen: [
                target.width as f32,
                target.height as f32,
                if self.encode_srgb { 1.0 } else { 0.0 },
                time,
            ],
            view: [t.centre[0], t.centre[1], t.scale, t.rot],
            params: [
                slot as f32,
                selected as f32,
                hover as f32,
                data.plots.width as f32,
            ],
            extra: [
                data.plots.height as f32,
                if slot == 0 { 0.85 } else { 0.5 },
                0.0,
                0.0,
            ],
            owned: data.owned_ids().map(f32::from),
        };
        target
            .queue
            .write_buffer(&self.uniforms[slot], 0, bytemuck::bytes_of(&u));
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("map"),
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
        pass.set_bind_group(0, &bind[slot], &[]);
        pass.draw(0..6, 0..1);
    }
}

/// Box-filtered mip chain (RGBA8; averaged in linear light).
fn mip_chain(rgba: &[u8], w: u32, h: u32) -> Vec<(u32, u32, Vec<u8>)> {
    let to_lin = |c: u8| (c as f32 / 255.0).powf(2.2);
    let to_srgb = |c: f32| (c.max(0.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
    let mut out = vec![(w, h, rgba.to_vec())];
    while out.len() < 6 {
        let (pw, ph, prev) = out.last().expect("level");
        let (nw, nh) = ((pw / 2).max(1), (ph / 2).max(1));
        if *pw == 1 && *ph == 1 {
            break;
        }
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for k in 0..4 {
                    let mut sum = 0.0;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(pw - 1);
                        let sy = (y * 2 + dy).min(ph - 1);
                        let v = prev[((sy * pw + sx) * 4 + k) as usize];
                        sum += if k == 3 { v as f32 / 255.0 } else { to_lin(v) };
                    }
                    let avg = sum * 0.25;
                    next[((y * nw + x) * 4 + k) as usize] = if k == 3 {
                        (avg * 255.0 + 0.5) as u8
                    } else {
                        to_srgb(avg)
                    };
                }
            }
        }
        out.push((nw, nh, next));
    }
    out
}

// --- overlays (UiDraw) ---------------------------------------------------------

/// Arrow marker (player / tractor) at `p` pointing along `yaw` on screen.
fn arrow(ui: &mut UiDraw, p: [f32; 2], screen_angle: f32, size: f32, color: [f32; 4]) {
    let (s, c) = screen_angle.sin_cos();
    // Screen "up" rotated by the angle.
    let f = [s, -c];
    let r = [c, s];
    let tip = [p[0] + f[0] * size, p[1] + f[1] * size];
    let l = [
        p[0] - f[0] * size * 0.7 - r[0] * size * 0.65,
        p[1] - f[1] * size * 0.7 - r[1] * size * 0.65,
    ];
    let rr = [
        p[0] - f[0] * size * 0.7 + r[0] * size * 0.65,
        p[1] - f[1] * size * 0.7 + r[1] * size * 0.65,
    ];
    let notch = [p[0] - f[0] * size * 0.3, p[1] - f[1] * size * 0.3];
    let outline = [0.05, 0.04, 0.03, 0.9];
    let grow = |q: [f32; 2], k: f32| [p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k];
    ui.tri(grow(tip, 1.25), grow(l, 1.25), grow(notch, 1.25), outline);
    ui.tri(grow(tip, 1.25), grow(notch, 1.25), grow(rr, 1.25), outline);
    ui.tri(tip, l, notch, color);
    ui.tri(tip, notch, rr, color);
}

/// Tractor marker: small rounded box with a heading tick.
fn tractor_marker(ui: &mut UiDraw, p: [f32; 2], screen_angle: f32, size: f32) {
    ui.rect(
        p[0] - size,
        p[1] - size,
        size * 2.0,
        size * 2.0,
        [0.05, 0.04, 0.03, 0.9],
    );
    ui.rect(
        p[0] - size + 2.0,
        p[1] - size + 2.0,
        size * 2.0 - 4.0,
        size * 2.0 - 4.0,
        [0.80, 0.10, 0.08, 1.0],
    );
    arrow(ui, p, screen_angle, size * 0.75, [1.0, 0.95, 0.85, 1.0]);
}

/// Screen angle of a world yaw under transform `t` (north-up: yaw itself).
fn screen_angle(yaw: f32, t: &MapTransform) -> f32 {
    yaw - t.rot
}

fn plot_title(p: &PlotInfo) -> String {
    format!("Plot {}", p.number)
}

fn crop_label(p: &PlotInfo) -> String {
    let crop = match p.crop.name() {
        "hay_grass" => "Hay grass",
        "sugarcane" => "Sugarcane",
        "sunflower" => "Sunflower",
        "carrot" => "Carrot",
        "potato" => "Potato",
        "wheat" => "Wheat",
        other => other,
    };
    let stage = p.stage.name();
    format!("{crop}, {stage}")
}

/// Full-map overlays: plot numbers + sizes, markers, side panel.
pub fn draw_full_map_overlay(
    ui: &mut UiDraw,
    screen: (u32, u32),
    t: &MapTransform,
    view: &MapView,
    data: &MapData,
    markers: &MapMarkers,
) {
    let (sw, sh) = (screen.0 as f32, screen.1 as f32);
    // Plot labels: number always, size underneath when it fits.
    for p in &data.plots.plots {
        let at = t.to_screen([p.label_px[0] as f32 + 0.5, p.label_px[1] as f32 + 0.5]);
        if !t.contains(at) {
            continue;
        }
        let w_px = (p.bounds_px[2] - p.bounds_px[0]) as f32 / t.scale;
        let h_px = (p.bounds_px[3] - p.bounds_px[1]) as f32 / t.scale;
        let big = (w_px.min(h_px) / 4.0).clamp(12.0, 30.0);
        let num = p.number.to_string();
        let nw = ui.text_width(true, big, &num);
        let pad = 5.0;
        let selected = view.selected == p.number;
        let bg = if selected {
            [0.98, 0.96, 0.88, 0.92]
        } else {
            [0.06, 0.05, 0.03, 0.62]
        };
        let fg = if selected {
            [0.12, 0.08, 0.02, 1.0]
        } else {
            [1.0, 0.93, 0.62, 1.0]
        };
        // Size lines when the plot is big enough on screen.
        let small = (big * 0.5).clamp(11.0, 15.0);
        let ha = format!("{:.2} ha", p.hectares());
        let detail = format!(
            "{:.1} a · {} m²",
            p.ares(),
            group_thousands(p.area_m2.round() as u64)
        );
        let show_ha = w_px > 54.0 && h_px > 40.0;
        let show_detail = w_px > 120.0 && h_px > 64.0;
        let mut lines_w = nw;
        if show_ha {
            lines_w = lines_w.max(ui.text_width(false, small, &ha));
        }
        if show_detail {
            lines_w = lines_w.max(ui.text_width(false, small, &detail));
        }
        let mut box_h = big + pad * 2.0;
        if show_ha {
            box_h += small + 2.0;
        }
        if show_detail {
            box_h += small + 2.0;
        }
        let x0 = at[0] - lines_w * 0.5 - pad;
        let y0 = at[1] - box_h * 0.5;
        ui.rect(x0, y0, lines_w + pad * 2.0, box_h, bg);
        ui.text(true, big, at[0] - nw * 0.5, y0 + pad - big * 0.12, &num, fg);
        let mut y = y0 + pad + big;
        let sub = if selected {
            [0.25, 0.18, 0.06, 1.0]
        } else {
            [0.92, 0.90, 0.82, 1.0]
        };
        if show_ha {
            let hw = ui.text_width(false, small, &ha);
            ui.text(false, small, at[0] - hw * 0.5, y, &ha, sub);
            y += small + 2.0;
        }
        if show_detail {
            let dw = ui.text_width(false, small, &detail);
            ui.text(false, small, at[0] - dw * 0.5, y, &detail, sub);
        }
    }
    // Markers.
    let tp = t.to_screen(world_to_map(markers.tractor[0], markers.tractor[2]));
    if t.contains(tp) {
        tractor_marker(ui, tp, screen_angle(markers.tractor_yaw, t), 9.0);
    }
    if !markers.driving {
        let pp = t.to_screen(world_to_map(markers.player[0], markers.player[2]));
        if t.contains(pp) {
            arrow(
                ui,
                pp,
                screen_angle(markers.player_yaw, t),
                13.0,
                [0.30, 0.85, 1.0, 1.0],
            );
        }
    }
    // North arrow + scale bar.
    let na = [t.rect[0] + 40.0, t.rect[1] + 48.0];
    arrow(ui, na, 0.0, 16.0, [0.95, 0.95, 0.92, 1.0]);
    ui.text(
        true,
        16.0,
        na[0] - 6.0,
        na[1] + 14.0,
        "N",
        [0.95, 0.95, 0.92, 1.0],
    );
    let metres_per_screen_px =
        t.scale * voxel_walkable_map::OVERVIEW_CUBES_PER_PX as f32 * voxel_bricks::VOXEL_SIZE_M;
    let bar_m = [1.0f32, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0]
        .into_iter()
        .find(|m| m / metres_per_screen_px > 90.0)
        .unwrap_or(100.0);
    let bar_px = bar_m / metres_per_screen_px;
    let bx = t.rect[0] + 24.0;
    let by = t.rect[1] + t.rect[3] - 36.0;
    ui.rect(
        bx - 6.0,
        by - 22.0,
        bar_px + 12.0,
        34.0,
        [0.05, 0.04, 0.03, 0.6],
    );
    ui.rect(bx, by, bar_px, 4.0, [0.98, 0.96, 0.9, 1.0]);
    ui.rect(bx, by - 6.0, 2.0, 10.0, [0.98, 0.96, 0.9, 1.0]);
    ui.rect(
        bx + bar_px - 2.0,
        by - 6.0,
        2.0,
        10.0,
        [0.98, 0.96, 0.9, 1.0],
    );
    ui.text(
        false,
        14.0,
        bx,
        by - 20.0,
        &format!("{bar_m:.0} m"),
        [0.98, 0.96, 0.9, 1.0],
    );

    // Side panel.
    let px = sw - SIDE_PANEL_W;
    ui.rounded_gradient(
        (px, 0.0, SIDE_PANEL_W, sh),
        0.0,
        theme::rgb(42, 55, 60, 1.0),
        theme::rgb(20, 27, 32, 1.0),
    );
    ui.rect(px, 0.0, 3.0, sh, theme::GOLD);
    let gold = theme::GOLD;
    let text = theme::INK;
    let dim = theme::MUTED;
    let mut y = 28.0;
    theme::icon(ui, Icon::Map, [px + 40.0, y + 17.0], 34.0);
    ui.text(true, 30.0, px + 66.0, y, "FARM MAP", gold);
    y += 46.0;
    let total = data.total_field_m2();
    ui.text(
        false,
        16.0,
        px + 24.0,
        y,
        &format!(
            "{} fields · {:.2} ha of land",
            data.plots.plots.len(),
            total / 10_000.0
        ),
        text,
    );
    y += 22.0;
    let size = data.size();
    let px_m = voxel_walkable_map::OVERVIEW_CUBES_PER_PX as f32 * voxel_bricks::VOXEL_SIZE_M;
    ui.text(
        false,
        16.0,
        px + 24.0,
        y,
        &format!("Map {:.0} × {:.0} m", size[0] * px_m, size[1] * px_m),
        dim,
    );
    y += 40.0;
    let shown = if view.selected != 0 {
        view.selected
    } else {
        view.hover
    };
    if let Some(p) = data.plots.plot(shown) {
        theme::card(ui, (px + 16.0, y - 8.0, SIDE_PANEL_W - 32.0, 196.0), 1.0);
        ui.text(true, 28.0, px + 28.0, y, &plot_title(p), gold);
        y += 40.0;
        ui.text(false, 18.0, px + 28.0, y, &crop_label(p), text);
        y += 30.0;
        ui.text(
            true,
            20.0,
            px + 28.0,
            y,
            &format!("{:.3} ha", p.hectares()),
            text,
        );
        y += 26.0;
        ui.text(
            false,
            17.0,
            px + 28.0,
            y,
            &format!("{:.1} a", p.ares()),
            text,
        );
        y += 24.0;
        ui.text(
            false,
            17.0,
            px + 28.0,
            y,
            &format!("{} m²", group_thousands(p.area_m2.round() as u64)),
            text,
        );
        y += 28.0;
        ui.text(
            false,
            15.0,
            px + 28.0,
            y,
            if view.selected == p.number {
                "Selected · For sale (shop coming soon)"
            } else {
                "Click to select"
            },
            dim,
        );
        y += 40.0;
    } else {
        ui.text(
            false,
            17.0,
            px + 24.0,
            y,
            "Hover or click a field plot",
            dim,
        );
        y += 40.0;
    }
    // Largest plots list.
    ui.text(true, 18.0, px + 24.0, y, "Fields", gold);
    y += 28.0;
    let rows = ((sh - y - 140.0) / 22.0).max(0.0) as usize;
    for p in data.plots.plots.iter().take(rows) {
        let color = if p.number == view.selected {
            gold
        } else if p.number == view.hover {
            text
        } else {
            dim
        };
        if p.number == view.selected || p.number == view.hover {
            ui.rounded_rect(
                px + 16.0,
                y - 2.0,
                SIDE_PANEL_W - 32.0,
                21.0,
                5.0,
                theme::rgb(92, 116, 110, 0.5),
            );
        }
        ui.text(
            false,
            15.0,
            px + 24.0,
            y,
            &format!("{:>2}", p.number),
            color,
        );
        ui.text(false, 15.0, px + 64.0, y, &crop_label(p), color);
        let ha = format!("{:.2} ha", p.hectares());
        let hw = ui.text_width(false, 15.0, &ha);
        ui.text(false, 15.0, sw - 28.0 - hw, y, &ha, color);
        y += 22.0;
    }
    let help = [
        "Wheel: zoom   Drag: pan",
        "Click: select plot",
        "M or Esc: close",
    ];
    let mut hy = sh - 24.0 - help.len() as f32 * 22.0;
    ui.rounded_rect(
        px + 16.0,
        hy - 8.0,
        SIDE_PANEL_W - 32.0,
        help.len() as f32 * 22.0 + 16.0,
        8.0,
        theme::WELL,
    );
    for line in help {
        ui.text(false, 15.0, px + 24.0, hy, line, dim);
        hy += 22.0;
    }
}

/// Minimap transform for a `w × h` screen (bottom-right corner).
pub fn minimap_transform(screen: (u32, u32), player: [f32; 3], yaw: f32) -> MapTransform {
    let k = (screen.1 as f32 / 1080.0).clamp(0.6, 2.0);
    let d = MINIMAP_D * k;
    let margin = 22.0 * k;
    MapTransform {
        rect: [
            screen.0 as f32 - d - margin,
            screen.1 as f32 - d - margin,
            d,
            d,
        ],
        centre: world_to_map(player[0], player[2]),
        scale: MINIMAP_SCALE / k,
        rot: yaw,
    }
}

/// Minimap overlays: markers, north tick, plot under the player.
pub fn draw_minimap_overlay(
    ui: &mut UiDraw,
    t: &MapTransform,
    data: &MapData,
    markers: &MapMarkers,
) {
    let rc = t.rect_centre();
    let radius = t.rect[2] * 0.5;
    // Frame ring round the minimap.
    let tau = std::f32::consts::TAU;
    ui.arc(rc, radius - 1.0, radius + 4.0, 0.0, tau, 64, theme::WELL);
    ui.arc(
        rc,
        radius - 1.0,
        radius + 1.0,
        0.0,
        tau,
        64,
        theme::fade(theme::GOLD, 0.8),
    );
    // Tractor (clamped to the rim when off the minimap).
    let mut tp = t.to_screen(world_to_map(markers.tractor[0], markers.tractor[2]));
    let d = [tp[0] - rc[0], tp[1] - rc[1]];
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if len > radius - 14.0 {
        let k = (radius - 14.0) / len;
        tp = [rc[0] + d[0] * k, rc[1] + d[1] * k];
    }
    tractor_marker(ui, tp, screen_angle(markers.tractor_yaw, t), 7.0);
    // Player arrow (heading up) at the centre.
    arrow(
        ui,
        rc,
        screen_angle(markers.player_yaw, t),
        11.0,
        [0.30, 0.85, 1.0, 1.0],
    );
    // North marker on the rim.
    let north = t.to_screen([t.centre[0], t.centre[1] - 10_000.0]);
    let nd = [north[0] - rc[0], north[1] - rc[1]];
    let nl = (nd[0] * nd[0] + nd[1] * nd[1]).sqrt().max(1e-3);
    let np = [
        rc[0] + nd[0] / nl * (radius - 14.0),
        rc[1] + nd[1] / nl * (radius - 14.0),
    ];
    ui.rounded_rect(
        np[0] - 11.0,
        np[1] - 11.0,
        22.0,
        22.0,
        11.0,
        theme::rgb(20, 27, 32, 0.92),
    );
    ui.text(
        true,
        16.0,
        np[0] - 6.0,
        np[1] - 9.0,
        "N",
        [1.0, 0.92, 0.6, 1.0],
    );
    // Field under the player.
    let under = data.plot_id_at(t.centre);
    let label = match data.plots.plot(under) {
        Some(p) => format!("Plot {} · {:.2} ha", p.number, p.hectares()),
        None => "Yard · roads".to_string(),
    };
    let lw = ui.text_width(true, 15.0, &label);
    let ly = t.rect[1] - 26.0;
    theme::card(
        ui,
        (rc[0] - lw * 0.5 - 10.0, ly - 4.0, lw + 20.0, 24.0),
        0.7,
    );
    ui.text(
        true,
        15.0,
        rc[0] - lw * 0.5,
        ly,
        &label,
        [1.0, 0.93, 0.62, 1.0],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_round_trips_with_rotation() {
        let t = MapTransform {
            rect: [100.0, 50.0, 300.0, 300.0],
            centre: [500.0, 400.0],
            scale: 2.5,
            rot: 0.8,
        };
        for p in [[0.0, 0.0], [512.0, 333.0], [900.0, 10.0]] {
            let s = t.to_screen(p);
            let back = t.to_map(s);
            assert!((back[0] - p[0]).abs() < 1e-2 && (back[1] - p[1]).abs() < 1e-2);
        }
        // Heading-up: the player's forward points up the screen.
        let yaw = 1.1f32;
        let t = MapTransform { rot: yaw, ..t };
        let fwd = [
            t.centre[0] + yaw.sin() * 10.0,
            t.centre[1] - yaw.cos() * 10.0,
        ];
        let s = t.to_screen(fwd);
        let rc = t.rect_centre();
        assert!((s[0] - rc[0]).abs() < 1e-3 && s[1] < rc[1]);
    }

    #[test]
    fn world_to_map_is_north_up() {
        let a = world_to_map(0.0, 100.0);
        let b = world_to_map(0.0, -100.0);
        assert!(a[1] < b[1], "north is up the image");
    }
}
