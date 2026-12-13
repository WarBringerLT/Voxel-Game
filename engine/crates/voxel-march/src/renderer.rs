//! [`MarchRenderer`] — implements `voxel_engine::app::Renderer`.

use std::sync::mpsc::Receiver;

use glam::Vec3;
use voxel_blocks::BlockTable;
use voxel_engine::app::{Frame, RenderTarget, Renderer, SimView, SurfaceInfo};

use crate::camera::{CameraSnapshot, MarchView};
use crate::cpu_trace::MAX_TRACE_STEPS;
use crate::lod::LodConfig;
use crate::shadow::{ShadowQuality, ShadowTechnique};
use crate::skip::SkipFlags;
use crate::staging::StagedWrites;
use crate::upload::{
    ATLAS_PART_BRICKS, BrickUploadBatch, CELL_WORDS_PER_BRICK, GpuBrickHeader, PAGE_TABLE_SIZE,
    ResidentBricks,
};

const SHADER: &str = include_str!("shaders/march.wgsl");
const POSTFX_SHADER: &str = include_str!("shaders/postfx.wgsl");

/// Depth format of the march pass (reverse-Z: 1 = near, 0 = far / sky).
pub const MARCH_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Near plane in cube units; must match `DEPTH_NEAR` in `march.wgsl`.
pub const MARCH_DEPTH_NEAR: f32 = 1.0;
/// Bricks the atlas buffers start with (grows by powers of two).
const INITIAL_ATLAS_BRICKS: usize = 4096;
/// Must match `FrameUniforms` in `march.wgsl` (std140-style align to 16).
const UNIFORM_SIZE: u64 = 336;
/// Default cascade reach in cubes (~52 m). Farther than the old medium cap.
pub const DEFAULT_SHADOW_DISTANCE: f32 = 2048.0;
/// Cubes of fine silhouette shadow per HQ slider step. Default step is 1.
pub const HQ_SHADOW_STEP: f32 = 160.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    cam_forward: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sky_horizon: [f32; 4],
    sky_zenith: [f32; 4],
    fog_color: [f32; 4],
    sun_color: [f32; 4],
    ambient_sky: [f32; 4],
    ambient_ground: [f32; 4],
    /// x exposure, y unused, z 1 = shader sRGB-encodes (UNORM target), w rad/pixel.
    grade: [f32; 4],
    tan_half_fov_y: f32,
    aspect: f32,
    fog_start: f32,
    fog_end: f32,
    brick_count: u32,
    max_steps: u32,
    debug_mode: u32,
    skip_flags: u32,
    height_origin_bx: i32,
    height_origin_bz: i32,
    height_size_x: u32,
    height_size_z: u32,
    /// WP-E08: promote to 2× beyond enter; 0 disables.
    lod_enter: f32,
    /// Demote to 1× inside exit (`exit < enter`).
    lod_exit: f32,
    /// WP-E10: 0 Cascades, 1 Ray taps stub, 2 Off.
    shadow_technique: u32,
    shadow_quality: u32,
    /// Highest solid cube Y in the resident set (up-going rays stop above it).
    world_max_y: i32,
    /// Live page-table length − 1 (power of two).
    page_mask: u32,
    /// Coarse skip tiles per row / column (see `ColumnSkipGrid::tiles`).
    tiles_x: u32,
    tiles_z: u32,
    shadow_distance: f32,
    hq_shadow_range: f32,
    _shadow_pad0: f32,
    _shadow_pad1: f32,
    /// Far LOD (see [`FarLod`]): x = brick-box ring enter (cubes, 0 = off),
    /// y = field proxy start (cubes, 0 = off), z = per-column dither of the
    /// proxy start (fraction), w = reserved.
    far_lod: [f32; 4],
    /// Weather on surfaces (see [`SceneWeather`]): x snow cover, y wetness,
    /// z cloud cover, w falling rain.
    weather: [f32; 4],
    /// xy cloud-layer drift (sky units), z seconds (wraps hourly), w reserved.
    weather_anim: [f32; 4],
}

/// Pixel footprint (cubes per pixel) where whole bricks become one box.
pub const BRICK_BOX_FOOTPRINT: f32 = 4.0;
/// Pixel footprint where heightfield-safe columns switch to the field proxy.
pub const FIELD_PROXY_FOOTPRINT: f32 = 5.0;
/// Per-column jitter of the proxy start so the switch has no straight edge.
pub const FIELD_PROXY_DITHER: f32 = 0.08;

/// Far LOD switches (settings "LOD" tab). Both default on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FarLod {
    /// Ring 3: bricks past ~4 cubes/pixel are one coloured box (no cube DDA).
    pub brick_boxes: bool,
    /// Heightfield-safe brick columns (fields, ground) past ~5 cubes/pixel
    /// are traced as one prism each, coloured from the brick summaries.
    pub field_proxy: bool,
    /// Scales both start distances (0.5–2.0, 1 = footprint default).
    pub distance_scale: f32,
}

impl Default for FarLod {
    fn default() -> Self {
        Self {
            brick_boxes: true,
            field_proxy: true,
            distance_scale: 1.0,
        }
    }
}

impl FarLod {
    pub const OFF: Self = Self {
        brick_boxes: false,
        field_proxy: false,
        distance_scale: 1.0,
    };

    /// `(brick_box_enter, proxy_start)` in cubes for a pixel footprint of
    /// `rad_per_px` radians. Neither starts inside ring 2 (`ring2_enter`).
    /// `0` ⇒ off.
    pub fn distances(self, rad_per_px: f32, ring2_enter: f32) -> (f32, f32) {
        let rpp = rad_per_px.max(1e-6);
        let scale = self.distance_scale.clamp(0.5, 2.0);
        let floor = ring2_enter.max(0.0) * 1.25;
        let boxes = if self.brick_boxes && ring2_enter > 0.0 {
            (BRICK_BOX_FOOTPRINT / rpp * scale).max(floor)
        } else {
            0.0
        };
        let proxy = if self.field_proxy {
            (FIELD_PROXY_FOOTPRINT / rpp * scale).max(floor.max(256.0))
        } else {
            0.0
        };
        (boxes, proxy)
    }
}

/// Golden-hour light rig for the marcher. All colours are **linear** RGB
/// (the shader works in linear HDR and tonemaps; the swapchain is sRGB).
///
/// Defaults follow `docs/art/ART_DIRECTION.md`: low warm key with long
/// shadows, warm horizon haze, cool-blue sky fill. The game replaces the
/// rig every frame from its clock (`game/src/daylight.rs`, see
/// `docs/architecture/GAME_TIME.md`); the default equals its 24° sun row.
///
/// `sun_dir` / `sun_color` are the one directional **key** light: the sun by
/// day, a dim moon at night. Keep `sun_dir.y > 0`; the shader drops direct
/// light (and shadow rays) as the key reaches the horizon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneLighting {
    /// Unit-ish vector **toward** the key light (cube space, +Y up).
    pub sun_dir: Vec3,
    /// Direct sun radiance (intensity baked in).
    pub sun_color: Vec3,
    pub sky_horizon: Vec3,
    pub sky_zenith: Vec3,
    /// Aerial-perspective haze tint (horizon / far ground).
    pub haze: Vec3,
    pub ambient_sky: Vec3,
    pub ambient_ground: Vec3,
    pub exposure: f32,
    /// Haze starts after this distance (cube units).
    pub haze_start: f32,
    /// Haze reaches ~95% here (cube units).
    pub haze_end: f32,
    /// How far the real sun is above the horizon, 0..1 (0 at night). `sun_dir`
    /// is the key light — the moon at night — so it can't tell day from night;
    /// post effects that should follow the sun (god rays) fade on this.
    pub sun_up: f32,
}

impl Default for SceneLighting {
    fn default() -> Self {
        Self {
            // ~24° elevation from the north-west: long raking shadows that fall
            // toward the camera's right when looking north/north-east.
            sun_dir: Vec3::new(-0.52, 0.41, 0.75).normalize(),
            sun_color: Vec3::new(1.0, 0.70, 0.40) * 3.0,
            sky_horizon: Vec3::new(0.95, 0.70, 0.40),
            sky_zenith: Vec3::new(0.20, 0.36, 0.72),
            // #D6C78F class warm haze, a touch deeper in linear.
            haze: Vec3::new(0.80, 0.62, 0.36),
            ambient_sky: Vec3::new(0.42, 0.48, 0.62),
            ambient_ground: Vec3::new(0.20, 0.17, 0.10),
            exposure: 0.72,
            // 1 cube = 1 inch: clear for ~15 m, ~95% haze by ~1 km.
            haze_start: 600.0,
            haze_end: 40_000.0,
            // The default rig is a 24° sun: full daylight.
            sun_up: 1.0,
        }
    }
}

/// Weather the marcher and the precipitation pass draw. The game fills it
/// from `voxel-weather` every frame (`game/src/weather.rs`); the light rig
/// ([`SceneLighting`]) carries the overcast dimming and thicker haze
/// separately. Default: dry, clear, nothing falling.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SceneWeather {
    /// Snow lying on up-facing, sky-exposed surfaces (0..1 coverage).
    pub snow_cover: f32,
    /// Ground wetness 0..1: darker albedo and a sky / sun sheen.
    pub wetness: f32,
    /// Cloud cover 0..1 (cloud layer in the sky).
    pub cloud: f32,
    /// Falling rain 0..1 (streak count).
    pub rain: f32,
    /// Falling snow 0..1 (flake count).
    pub snow: f32,
    /// Wind (m/s) toward +X east, +Z north: slants rain, drifts snow and clouds.
    pub wind: [f32; 2],
}

/// Last-frame counters for E12 / acceptance HUD (WP-E05 + E06).
#[derive(Debug, Clone, Copy, Default)]
pub struct MarchHudCounters {
    pub resident_bricks: u32,
    pub uploads_last_frame: u32,
    pub upload_bytes_last_frame: u64,
    pub upload_bytes_total: u64,
    /// Dirty bricks still queued on the sim side when last reported (optional).
    pub dirty_pending: u32,
    /// 1 when step heatmap is on (F4).
    pub heatmap_enabled: u32,
    /// Packed [`ShadowTechnique`] (WP-E10).
    pub shadow_technique: u32,
}

/// Primary ray marcher + upload + skips (E07) + LOD (E08) + cascades (E10).
pub struct MarchRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    bind_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    page_table_buf: wgpu::Buffer,
    headers_bufs: [wgpu::Buffer; HEADER_PARTS],
    cells_bufs: [wgpu::Buffer; CELL_PARTS],
    colors_buf: wgpu::Buffer,
    column_buf: wgpu::Buffer,
    column_capacity_words: u64,
    /// Bricks the headers / cells buffers can hold.
    atlas_capacity: usize,
    /// Entries the page-table buffer can hold.
    page_capacity: usize,
    /// Live page-table length (power of two) for the shader mask.
    page_len: usize,
    resident: ResidentBricks,
    upload_rx: Receiver<BrickUploadBatch>,
    pub hud: MarchHudCounters,
    fov_y: f32,
    /// Primary-ray far clip in cube units. Default 8192 keeps the shipped look.
    max_trace: f32,
    /// Extra LOD ring scale from the LOD Distance setting (1 = default).
    lod_distance_scale: f32,
    heatmap: bool,
    /// Tint pixels by LOD ring / proxy (settings "LOD debug tint").
    lod_debug: bool,
    far_lod: FarLod,
    skips: SkipFlags,
    lod: LodConfig,
    shadow_technique: ShadowTechnique,
    shadow_quality: ShadowQuality,
    /// Cascade reach in cube units.
    shadow_distance: f32,
    /// Fine close-shadow range in cube units. 0 = HQ band off.
    hq_shadow_range: f32,
    lighting: SceneLighting,
    /// Target is not an sRGB format ⇒ the shader encodes itself.
    encode_srgb: bool,
    /// Cached [`ColumnSkipGrid::max_solid_y`](crate::ColumnSkipGrid::max_solid_y).
    world_max_y: i32,
    /// CPU time one frame may spend applying streamed upload batches.
    upload_frame_budget: std::time::Duration,
    /// Depth target sized to the last drawn frame (see [`Self::depth_view`]).
    depth: Option<(wgpu::Texture, wgpu::TextureView, (u32, u32))>,
    /// Fraction of the target resolution the march traces at.
    render_scale: f32,
    /// Reduced-resolution colour target while `render_scale < 1`.
    scene: Option<SceneTarget>,
    upscale: Upscaler,
    /// Lens post-processing (god rays + grade); replaces the upscaler when on.
    postfx: Postfx,
    /// "Lens FX" setting: contrast / saturation / sharpen boost.
    lens_fx: bool,
    /// "Vignette" setting.
    vignette: bool,
    /// "God Rays" setting.
    god_rays: bool,
    /// Sun screen position for god rays: `[uv_x, uv_y, strength, 0]`,
    /// recomputed every [`Self::draw`].
    postfx_sun: [f32; 4],
    format: wgpu::TextureFormat,
    weather: SceneWeather,
    precip: crate::precip::PrecipPass,
    /// Animation clock for clouds and falling particles.
    started: std::time::Instant,
    /// Residue bytes for the current skip grid (one per cube column).
    residue_plane: Vec<u8>,
    /// Packed residue words last written, four columns per word.
    residue_words: Vec<i32>,
    residue_plane_dirty: bool,
    /// Rewrite every residue word (grid change, visibility, or a full plane).
    residue_upload_all: bool,
    /// Word spans inside the residue section that changed since the last write.
    residue_word_spans: Vec<(usize, usize)>,
    residue_sync_gen: Option<u64>,
    residue_sync_grid: Option<(i32, i32, u32, u32)>,
    residue_sync_tiles: Vec<((i32, i32), [u8; 256])>,
    /// F8: draw residue slabs. Off uploads zeros.
    residue_visible: bool,
    work: crate::work::WorkPass,
}

/// Offscreen colour target for reduced-resolution marching.
struct SceneTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    bind: wgpu::BindGroup,
}

/// Bilinear upscale with a light unsharp mask (scene → swapchain).
struct Upscaler {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
}

const UPSCALE_SHADER: &str = r#"
struct U { texel: vec4<f32>, }
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> u: U;
struct V { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, }
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> V {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: V;
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    o.uv = vec2<f32>(p[i].x * 0.5 + 0.5, 0.5 - p[i].y * 0.5);
    return o;
}
@fragment fn fs_main(in: V) -> @location(0) vec4<f32> {
    let t = u.texel.xy;
    let c = textureSampleLevel(src, samp, in.uv, 0.0).rgb;
    let n = textureSampleLevel(src, samp, in.uv + vec2<f32>(0.0, -t.y), 0.0).rgb
        + textureSampleLevel(src, samp, in.uv + vec2<f32>(0.0, t.y), 0.0).rgb
        + textureSampleLevel(src, samp, in.uv + vec2<f32>(-t.x, 0.0), 0.0).rgb
        + textureSampleLevel(src, samp, in.uv + vec2<f32>(t.x, 0.0), 0.0).rgb;
    // Unsharp mask restores some of the detail the upscale softens.
    let sharp = c + (c - n * 0.25) * u.texel.z;
    return vec4<f32>(clamp(sharp, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

impl Upscaler {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_march_upscale"),
            source: wgpu::ShaderSource::Wgsl(UPSCALE_SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_march_upscale_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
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
            label: Some("voxel_march_upscale_pl"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_march_upscale"),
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
            label: Some("voxel_march_upscale_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_upscale_uniforms"),
            size: 16,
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
}

/// Lens post-processing (god rays + composite grade). When any effect is on,
/// [`MarchRenderer::present`] runs the composite pass instead of the plain
/// upscaler; the composite also does the bilinear upscale, so nothing is
/// sharpened twice. The rays pass renders into a small additive buffer at
/// quarter resolution; the two passes share one uniform buffer but need
/// separate bind-group layouts, because a subpass may not sample the image
/// it renders into (the rays pass has no binding for the rays texture).
struct Postfx {
    rays_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    /// Format of the ray buffer (R16Float: renderable, filterable, no
    /// device feature needed, 16-bit precision so the glow has no banding).
    rays_format: wgpu::TextureFormat,
    /// Bindings 0 (scene), 2 (sampler), 3 (uniforms).
    rays_layout: wgpu::BindGroupLayout,
    /// Bindings 0 (scene), 1 (rays), 2 (sampler), 3 (uniforms).
    composite_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    /// Quarter-res additive ray buffer, sized to the last target.
    rays: Option<RaysTarget>,
    /// Cached bind groups + the scene / rays sizes they were built for.
    rays_bind: Option<RaysBind>,
    composite_bind: Option<CompositeBind>,
}

/// Cached rays bind group + the scene size it was built for.
type RaysBind = (wgpu::BindGroup, (u32, u32));
/// Cached composite bind group + the scene / rays sizes it was built for.
type CompositeBind = (wgpu::BindGroup, (u32, u32), (u32, u32));

/// Additive god-ray buffer (linear, quarter-res of the target).
struct RaysTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
}

/// Must match `PostfxUniforms` in `postfx.wgsl` (four vec4s, no padding).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PostfxUniforms {
    /// x/y unused; z lens strength, w vignette strength.
    grade: [f32; 4],
    /// x/y sun UV (v=0 top), z rays strength.
    rays: [f32; 4],
    /// x/y 1 / scene-texel size; z 1 = non-sRGB scene (decode / encode).
    texel: [f32; 4],
    /// x ray step scale, z base sharpen amount.
    params: [f32; 4],
}

impl Postfx {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        // R16Float is renderable + filterable with no device feature, and its
        // 16-bit precision keeps the additive glow gradient banding-free.
        let rays_format = wgpu::TextureFormat::R16Float;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_march_postfx"),
            source: wgpu::ShaderSource::Wgsl(POSTFX_SHADER.into()),
        });
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let uniforms_entry = wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        // The rays pass renders into the rays texture, so its layout must not
        // include a binding for it (Vulkan forbids sampling an image that is
        // a color attachment in the same subpass).
        let rays_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_march_postfx_rays_bgl"),
            entries: &[tex_entry(0), sampler_entry, uniforms_entry],
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_march_postfx_composite_bgl"),
            entries: &[tex_entry(0), tex_entry(1), sampler_entry, uniforms_entry],
        });
        let rays_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_march_postfx_rays_pl"),
            bind_group_layouts: &[Some(&rays_layout)],
            immediate_size: 0,
        });
        let composite_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_march_postfx_composite_pl"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        });
        let vertex = wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        };
        let rays_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_march_postfx_rays"),
            layout: Some(&rays_pl),
            vertex: vertex.clone(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("rays_fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: rays_format,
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
        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_march_postfx_composite"),
            layout: Some(&composite_pl),
            vertex,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("composite_fs"),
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
            label: Some("voxel_march_postfx_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_postfx_uniforms"),
            size: std::mem::size_of::<PostfxUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            rays_pipeline,
            composite_pipeline,
            rays_format,
            rays_layout,
            composite_layout,
            sampler,
            uniforms,
            rays: None,
            rays_bind: None,
            composite_bind: None,
        }
    }

    /// (Re)create the quarter-res ray buffer for a `width × height` target.
    fn ensure_rays(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.rays.as_ref().is_some_and(|r| r.size == size) {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel_march_rays"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.rays_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.rays = Some(RaysTarget {
            _texture: texture,
            view,
            size,
        });
    }

    /// Bind group for the rays pass (scene only — the rays pass must not
    /// sample the rays texture it renders into). Rebuilt only on resize.
    fn rays_bind(&mut self, device: &wgpu::Device, scene: &SceneTarget) -> wgpu::BindGroup {
        if let Some((bind, _)) = self.rays_bind.as_ref().filter(|(_, s)| *s == scene.size) {
            return bind.clone();
        }
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel_march_postfx_rays_bg"),
            layout: &self.rays_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.uniforms.as_entire_binding(),
                },
            ],
        });
        self.rays_bind = Some((bind.clone(), scene.size));
        bind
    }

    /// Bind group for the composite pass (scene + rays). Rebuilt only when
    /// either texture is resized.
    fn composite_bind(&mut self, device: &wgpu::Device, scene: &SceneTarget) -> wgpu::BindGroup {
        let rays = self.rays.as_ref().expect("rays target allocated");
        let key = (scene.size, rays.size);
        if let Some((bind, _, _)) = self
            .composite_bind
            .as_ref()
            .filter(|(_, s, r)| (*s, *r) == key)
        {
            return bind.clone();
        }
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel_march_postfx_composite_bg"),
            layout: &self.composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&scene.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&rays.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.uniforms.as_entire_binding(),
                },
            ],
        });
        self.composite_bind = Some((bind.clone(), key.0, key.1));
        bind
    }
}

impl MarchRenderer {
    /// `upload_rx` receives [`BrickUploadBatch`] from the simulation thread.
    pub fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: Receiver<BrickUploadBatch>,
        blocks: &'static BlockTable,
    ) -> Self {
        let device = surface.device;
        let queue = surface.queue;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxel_march_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxel_march_bgl"),
            entries: &[
                uniform_entry(0),
                storage_entry(1),
                storage_entry(2),
                storage_entry(3),
                storage_entry(4),
                storage_entry(5),
                storage_entry(6),
                storage_entry(7),
                storage_entry(8),
                storage_entry(9),
                storage_entry(10),
                storage_entry(11),
                storage_entry(12),
                storage_entry(13),
                storage_entry(14),
                storage_entry(15),
                storage_entry(16),
                storage_entry(17),
                storage_entry(18),
                storage_entry(19),
                storage_entry(20),
                storage_entry(21),
                storage_entry(22),
                storage_entry(23),
            ],
        });

        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_uniforms"),
            size: UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Atlas buffers start small and grow (power of two) with the resident
        // set; see `write_brick_buffers`.
        let page_table_buf =
            storage_buffer(device, "voxel_march_page_table", PAGE_TABLE_SIZE as u64 * 4);
        let atlas_capacity = INITIAL_ATLAS_BRICKS;
        let headers_bufs: [wgpu::Buffer; HEADER_PARTS] = std::array::from_fn(|part| {
            let bricks = header_part_bricks(atlas_capacity, part);
            storage_buffer(
                device,
                "voxel_march_headers",
                std::mem::size_of::<GpuBrickHeader>() as u64 * bricks as u64,
            )
        });
        // Cells: sixteen parts of up to ATLAS_PART_BRICKS each (128 MiB, the
        // portable per-binding limit). Unused parts stay tiny.
        let cells_bufs: [wgpu::Buffer; CELL_PARTS] = std::array::from_fn(|part| {
            let bricks = part_bricks(atlas_capacity, part);
            storage_buffer(device, "voxel_march_cells", cell_bytes(bricks))
        });
        let colors_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxel_march_block_colors"),
            size: 256 * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        upload_block_colors(queue, &colors_buf, blocks);

        // Placeholder column grid (2 i32 words + 1 tile word).
        let column_capacity_words = 4u64;
        let column_buf = storage_buffer(
            device,
            "voxel_march_column_skips",
            column_capacity_words * 4,
        );

        let bind_group = make_bind_group(
            device,
            &bind_layout,
            &uniforms,
            &page_table_buf,
            &headers_bufs,
            &cells_bufs,
            &colors_buf,
            &column_buf,
        );

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_march_pl"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxel_march_pipeline"),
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
                    format: surface.format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            // Writes the hit depth so vehicles / props drawn after the
            // march are hidden behind voxel geometry.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: MARCH_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let precip = crate::precip::PrecipPass::new(device, surface.format, &column_buf);

        Self {
            pipeline,
            bind_group,
            bind_layout,
            uniforms,
            page_table_buf,
            headers_bufs,
            cells_bufs,
            colors_buf,
            column_buf,
            column_capacity_words,
            atlas_capacity,
            page_capacity: PAGE_TABLE_SIZE,
            page_len: PAGE_TABLE_SIZE,
            resident: ResidentBricks::new(),
            upload_rx,
            hud: MarchHudCounters {
                shadow_technique: ShadowTechnique::Cascades.pack(),
                ..MarchHudCounters::default()
            },
            fov_y: 70.0_f32.to_radians(),
            max_trace: 8192.0,
            lod_distance_scale: 1.0,
            heatmap: false,
            lod_debug: false,
            far_lod: FarLod::default(),
            skips: SkipFlags::ALL,
            lod: LodConfig::default(),
            shadow_technique: ShadowTechnique::Cascades,
            shadow_quality: ShadowQuality::Medium,
            shadow_distance: DEFAULT_SHADOW_DISTANCE,
            hq_shadow_range: HQ_SHADOW_STEP,
            lighting: SceneLighting::default(),
            encode_srgb: surface.format.remove_srgb_suffix() == surface.format,
            world_max_y: i32::MIN / 2,
            upload_frame_budget: std::time::Duration::from_millis(4),
            depth: None,
            render_scale: 1.0,
            scene: None,
            upscale: Upscaler::new(device, surface.format),
            postfx: Postfx::new(device, surface.format),
            lens_fx: false,
            vignette: false,
            god_rays: false,
            postfx_sun: [0.0, 0.0, 0.0, 0.0],
            format: surface.format,
            weather: SceneWeather::default(),
            precip,
            started: std::time::Instant::now(),
            residue_plane: Vec::new(),
            residue_words: Vec::new(),
            residue_plane_dirty: true,
            residue_upload_all: true,
            residue_word_spans: Vec::new(),
            residue_sync_gen: None,
            residue_sync_grid: None,
            residue_sync_tiles: Vec::new(),
            residue_visible: true,
            work: crate::work::WorkPass::new(device, surface.format),
        }
    }

    /// Traces at `scale` × the target resolution (0.5..=1) and upscales.
    pub fn set_render_scale(&mut self, scale: f32) {
        self.render_scale = scale.clamp(0.5, 1.0);
    }

    pub fn render_scale(&self) -> f32 {
        self.render_scale
    }

    /// "Lens FX": contrast / saturation / sharpen boost in the composite.
    pub fn set_lens_fx(&mut self, on: bool) {
        self.lens_fx = on;
    }

    /// "Vignette": corner darkening in the composite.
    pub fn set_vignette(&mut self, on: bool) {
        self.vignette = on;
    }

    /// "God Rays": screen-space radial blur from the sun.
    pub fn set_god_rays(&mut self, on: bool) {
        self.god_rays = on;
    }

    /// True when any lens effect is on (forces the offscreen scene texture).
    fn postfx_on(&self) -> bool {
        self.lens_fx || self.vignette || self.god_rays
    }

    /// Projects the sun into screen space for the god-ray pass and stores
    /// `[u, v, strength, 0]` in `postfx_sun`. `strength` is zero when the sun
    /// is behind the camera or below the horizon (night), and fades out as the
    /// sun approaches the screen edge.
    fn update_postfx_sun(
        &mut self,
        sun: Vec3,
        sun_up: f32,
        camera: CameraSnapshot,
        tan_half: f32,
        aspect: f32,
    ) {
        let forward = camera.forward();
        let right = camera.right();
        let up = camera.up();
        let z = sun.dot(forward);
        if z <= 0.001 {
            self.postfx_sun = [0.0, 0.0, 0.0, 0.0];
            return;
        }
        let ndc_x = sun.dot(right) / (z * tan_half * aspect);
        let ndc_y = sun.dot(up) / (z * tan_half);
        let edge = 1.0 - smoothstep(1.0, 1.5, ndc_x.abs().max(ndc_y.abs()));
        self.postfx_sun = [ndc_x * 0.5 + 0.5, 0.5 - ndc_y * 0.5, sun_up * edge, 0.0];
    }

    /// Size the march traces at for a `width × height` target.
    pub fn scene_size(&self, width: u32, height: u32) -> (u32, u32) {
        if self.render_scale >= 0.999 {
            return (width.max(1), height.max(1));
        }
        (
            ((width as f32 * self.render_scale).round() as u32).max(1),
            ((height as f32 * self.render_scale).round() as u32).max(1),
        )
    }

    /// Reduced-resolution colour target of the last draw (`None` at full
    /// resolution: passes then draw straight into the frame).
    pub fn scene_view(&self) -> Option<&wgpu::TextureView> {
        self.scene.as_ref().map(|s| &s.view)
    }

    fn ensure_scene(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.scene.as_ref().is_some_and(|s| s.size == size) {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel_march_scene"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel_march_upscale_bg"),
            layout: &self.upscale.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.upscale.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.upscale.uniforms.as_entire_binding(),
                },
            ],
        });
        self.scene = Some(SceneTarget {
            _texture: texture,
            view,
            size,
            bind,
        });
    }

    /// Upscales the reduced-resolution scene into the frame (no-op at full
    /// resolution). Call after every pass that draws into
    /// [`Self::scene_view`]. When any lens effect is on, the composite pass
    /// replaces the plain upscaler and also does the bilinear upscale.
    pub fn present(&mut self, target: &mut RenderTarget<'_>) {
        let Some(scene) = &self.scene else {
            return;
        };
        if !self.postfx_on() {
            let texel = [
                1.0 / scene.size.0 as f32,
                1.0 / scene.size.1 as f32,
                ((1.0 - self.render_scale) * 1.6).clamp(0.0, 0.6),
                0.0,
            ];
            target
                .queue
                .write_buffer(&self.upscale.uniforms, 0, bytemuck::cast_slice(&texel));
            let mut pass = target
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("voxel_march_upscale"),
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
            pass.set_pipeline(&self.upscale.pipeline);
            pass.set_bind_group(0, &scene.bind, &[]);
            pass.draw(0..3, 0..1);
            return;
        }
        // Lens path: god rays into a quarter-res buffer, then a composite
        // that grades, sharpens and upscales in one pass.
        let rays_size = ((target.width / 4).max(1), (target.height / 4).max(1));
        self.postfx.ensure_rays(target.device, rays_size);
        let uniforms = PostfxUniforms {
            grade: [
                0.0,
                0.0,
                if self.lens_fx { 1.0 } else { 0.0 },
                if self.vignette { 1.0 } else { 0.0 },
            ],
            rays: [
                self.postfx_sun[0],
                self.postfx_sun[1],
                if self.god_rays {
                    self.postfx_sun[2]
                } else {
                    0.0
                },
                0.0,
            ],
            texel: [
                1.0 / scene.size.0 as f32,
                1.0 / scene.size.1 as f32,
                if self.encode_srgb { 1.0 } else { 0.0 },
                0.0,
            ],
            params: [
                1.0,
                0.0,
                ((1.0 - self.render_scale) * 1.6).clamp(0.0, 0.6),
                0.0,
            ],
        };
        target
            .queue
            .write_buffer(&self.postfx.uniforms, 0, bytemuck::bytes_of(&uniforms));
        let rays_bind = self.postfx.rays_bind(target.device, scene);
        let rays_view = &self.postfx.rays.as_ref().expect("rays target").view;
        let mut rays_pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_march_postfx_rays"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: rays_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        rays_pass.set_pipeline(&self.postfx.rays_pipeline);
        rays_pass.set_bind_group(0, &rays_bind, &[]);
        rays_pass.draw(0..3, 0..1);
        drop(rays_pass);
        let composite_bind = self.postfx.composite_bind(target.device, scene);
        let mut composite_pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_march_postfx_composite"),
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
        composite_pass.set_pipeline(&self.postfx.composite_pipeline);
        composite_pass.set_bind_group(0, &composite_bind, &[]);
        composite_pass.draw(0..3, 0..1);
    }

    /// Reverse-Z depth written by the last [`Self::draw`] (same size as its
    /// target). Raster passes after the march load it with
    /// `CompareFunction::Greater`.
    pub fn depth_view(&self) -> Option<&wgpu::TextureView> {
        self.depth.as_ref().map(|d| &d.1)
    }

    fn ensure_depth(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if self.depth.as_ref().is_some_and(|d| d.2 == size) {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxel_march_depth"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: MARCH_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.depth = Some((texture, view, size));
    }

    /// Vertical field of view in radians.
    pub fn fov_y_radians(&self) -> f32 {
        self.fov_y
    }

    /// `false` drops CPU cell copies once bricks are on the GPU (large
    /// streamed maps); CPU reference tracing needs the default `true`.
    pub fn set_retain_cpu_cells(&mut self, retain: bool) {
        self.resident.set_retain_cells(retain);
    }

    /// CPU time one frame may spend applying upload batches (loading
    /// screens raise it; play keeps it small so frames stay even).
    pub fn set_upload_frame_budget(&mut self, budget: std::time::Duration) {
        self.upload_frame_budget = budget;
    }

    pub fn lighting(&self) -> SceneLighting {
        self.lighting
    }

    pub fn weather(&self) -> SceneWeather {
        self.weather
    }

    /// Weather for the next frames (surfaces, sky clouds, precipitation).
    pub fn set_weather(&mut self, weather: SceneWeather) {
        self.weather = weather;
    }

    pub fn set_lighting(&mut self, lighting: SceneLighting) {
        self.lighting = lighting;
    }

    /// F4 / debug: colour pixels by primary ray step count.
    pub fn set_heatmap_enabled(&mut self, enabled: bool) {
        self.heatmap = enabled;
        self.hud.heatmap_enabled = u32::from(enabled);
    }

    pub fn heatmap_enabled(&self) -> bool {
        self.heatmap
    }

    pub fn toggle_heatmap(&mut self) -> bool {
        self.set_heatmap_enabled(!self.heatmap);
        self.heatmap
    }

    pub fn set_skip_flags(&mut self, flags: SkipFlags) {
        self.skips = flags;
    }

    pub fn skip_flags(&self) -> SkipFlags {
        self.skips
    }

    /// WP-E08 LOD ring radii (validated or `LodConfig::OFF`).
    pub fn set_lod_config(&mut self, lod: LodConfig) {
        self.lod = lod.validated().unwrap_or(LodConfig::OFF);
    }

    pub fn lod_config(&self) -> LodConfig {
        self.lod
    }

    /// Vertical FOV in degrees. Settings allow the default 70° up to +20% (84°).
    pub fn set_fov_degrees(&mut self, degrees: f32) {
        self.fov_y = degrees.clamp(70.0, 84.0).to_radians();
    }

    pub fn fov_degrees(&self) -> f32 {
        self.fov_y.to_degrees()
    }

    /// Scales the primary-ray far clip. `1.0` keeps the current 8192 look;
    /// up to 2.0 (16384 cubes ≈ 416 m) now that far LOD keeps it cheap.
    pub fn set_render_distance_scale(&mut self, scale: f32) {
        self.max_trace = (8192.0 * scale.clamp(0.5, 2.0)).max(256.0);
    }

    /// Far LOD switches (brick boxes, field proxy, distance scale).
    pub fn set_far_lod(&mut self, far: FarLod) {
        self.far_lod = far;
    }

    pub fn far_lod(&self) -> FarLod {
        self.far_lod
    }

    /// Tints the image by LOD ring (debug view; the heatmap wins when both on).
    pub fn set_lod_debug(&mut self, on: bool) {
        self.lod_debug = on;
    }

    pub fn lod_debug(&self) -> bool {
        self.lod_debug
    }

    /// Scales LOD ring radii without changing the default silhouette at 1.0.
    pub fn set_lod_distance_scale(&mut self, scale: f32) {
        self.lod_distance_scale = scale.clamp(0.5, 2.0);
    }

    /// SETTINGS shadow technique (default [`ShadowTechnique::Cascades`]).
    pub fn set_shadow_technique(&mut self, technique: ShadowTechnique) {
        self.shadow_technique = technique;
        self.hud.shadow_technique = technique.pack();
    }

    pub fn shadow_technique(&self) -> ShadowTechnique {
        self.shadow_technique
    }

    /// Cycles Cascades → Ray taps (stub) → Off → Cascades (F5 until WP-U02).
    pub fn cycle_shadow_technique(&mut self) -> ShadowTechnique {
        let next = self.shadow_technique.next();
        self.set_shadow_technique(next);
        next
    }

    pub fn set_shadow_quality(&mut self, quality: ShadowQuality) {
        self.shadow_quality = quality;
    }

    pub fn shadow_quality(&self) -> ShadowQuality {
        self.shadow_quality
    }

    /// Scales the default cascade reach. `1.0` is [`DEFAULT_SHADOW_DISTANCE`].
    pub fn set_shadow_distance_scale(&mut self, scale: f32) {
        self.shadow_distance = DEFAULT_SHADOW_DISTANCE * scale.clamp(0.5, 2.0);
    }

    pub fn shadow_distance(&self) -> f32 {
        self.shadow_distance
    }

    /// HQ close shadow level, 0..=16. `0` turns the fine band off. `1` is default.
    pub fn set_hq_shadow_level(&mut self, level: u32) {
        let level = level.min(16);
        self.hq_shadow_range = HQ_SHADOW_STEP * level as f32;
    }

    pub fn hq_shadow_range(&self) -> f32 {
        self.hq_shadow_range
    }

    /// Applies any pending upload batches (call at start of each frame).
    pub fn poll_uploads(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut uploads = 0u32;
        let mut bytes = 0u64;
        let mut changed = false;
        // Cap the CPU work one frame may spend on uploads; the rest waits in
        // the channel for the next frame (streaming never stalls a frame).
        let started = std::time::Instant::now();
        let apply = voxel_prof::scope(voxel_prof::Probe::UploadApply);
        while let Ok(batch) = self.upload_rx.try_recv() {
            bytes += batch.upload_bytes;
            changed |= !batch.updates.is_empty();
            uploads += self.resident.apply_batch_owned(batch);
            if started.elapsed() > self.upload_frame_budget {
                break;
            }
        }
        drop(apply);
        voxel_prof::count(voxel_prof::Counter::UploadBricks, u64::from(uploads));
        voxel_prof::count(voxel_prof::Counter::UploadBytes, bytes);
        self.hud.uploads_last_frame = uploads;
        self.hud.upload_bytes_last_frame = bytes;
        self.hud.resident_bricks = self.resident.brick_count;
        voxel_prof::gauge(
            voxel_prof::Gauge::ResidentBricks,
            u64::from(self.resident.brick_count),
        );
        self.hud.upload_bytes_total = self.resident.total_upload_bytes;
        // Only when something changed: writes are incremental, but the column
        // grid upload is whole-grid.
        if changed || self.residue_plane_dirty {
            let _t = voxel_prof::scope(voxel_prof::Probe::UploadWrite);
            self.write_brick_buffers(device, queue);
        }
    }

    /// Lets the sim publish remaining dirty-queue depth for the HUD.
    pub fn set_dirty_pending(&mut self, dirty_pending: u32) {
        self.hud.dirty_pending = dirty_pending;
    }

    /// Seeds the resident set synchronously (e.g. before the render loop starts).
    pub fn upload_initial(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batch: BrickUploadBatch,
    ) {
        self.resident.apply_batch_owned(batch);
        self.write_brick_buffers(device, queue);
        self.hud.resident_bricks = self.resident.brick_count;
        self.hud.upload_bytes_total = self.resident.total_upload_bytes;
    }

    fn write_brick_buffers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let dirty = self.resident.take_dirty();
        let high_water = self.resident.slot_high_water();
        let page = self.resident.page_table();
        let mut rebind = false;

        // Grow when the resident set outgrows the atlas. Only parts whose
        // size changes are reallocated, and their old contents are copied
        // GPU-side, so growth never re-uploads the resident set from the
        // CPU (that was an O(n²) gigabyte stream while loading).
        if high_water > self.atlas_capacity {
            let old_cap = self.atlas_capacity;
            let new_cap = grow_atlas_capacity(high_water);
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxel_march_atlas_grow"),
            });
            let header_size = std::mem::size_of::<GpuBrickHeader>() as u64;
            for (part, slot) in self.headers_bufs.iter_mut().enumerate().take(HEADER_PARTS) {
                let (old_b, new_b) = (
                    header_part_bricks(old_cap, part),
                    header_part_bricks(new_cap, part),
                );
                if old_b == new_b {
                    continue;
                }
                let buf = storage_buffer(device, "voxel_march_headers", header_size * new_b as u64);
                encoder.copy_buffer_to_buffer(slot, 0, &buf, 0, header_size * old_b as u64);
                *slot = buf;
            }
            for (part, slot) in self.cells_bufs.iter_mut().enumerate().take(CELL_PARTS) {
                let (old_b, new_b) = (part_bricks(old_cap, part), part_bricks(new_cap, part));
                if old_b == new_b {
                    continue;
                }
                let buf = storage_buffer(device, "voxel_march_cells", cell_bytes(new_b));
                if old_b > 0 {
                    encoder.copy_buffer_to_buffer(slot, 0, &buf, 0, cell_bytes(old_b));
                }
                *slot = buf;
            }
            queue.submit([encoder.finish()]);
            self.atlas_capacity = new_cap;
            rebind = true;
        }
        if page.len() > self.page_capacity {
            self.page_capacity = page.len();
            self.page_table_buf = storage_buffer(
                device,
                "voxel_march_page_table",
                self.page_capacity as u64 * 4,
            );
            rebind = true;
        }
        self.page_len = page.len();
        // Every write below goes through one staging buffer: a streaming
        // batch is thousands of small runs, and `Queue::write_buffer`
        // allocates GPU memory for each call.
        let mut staged = StagedWrites::new(device, queue);
        if dirty.page_table || rebind {
            staged.write(&self.page_table_buf, 0, bytemuck::cast_slice(page));
        } else {
            // Only the entries that changed. The CPU table is exact, so
            // rewriting a few unchanged entries costs less than another copy.
            for (start, end) in slot_runs(&dirty.page_entries, PAGE_RUN_GAP) {
                staged.write(
                    &self.page_table_buf,
                    start as u64 * 4,
                    bytemuck::cast_slice(&page[start..end]),
                );
            }
        }

        // Write the dirty slots as contiguous runs. Freed slots are skipped:
        // nothing on the GPU can reach them once their page entry is gone,
        // and zeroing them was most of a streaming batch's upload.
        // With CPU cell copies a run may cross a few clean slots. Without
        // them that would zero live bricks, so runs are exact then.
        let gap = if self.resident.retain_cells() { 16 } else { 0 };
        let live: Vec<u32> = dirty
            .slots
            .iter()
            .copied()
            .filter(|&slot| self.resident.is_occupied(slot))
            .collect();
        for (start, end) in slot_runs(&live, gap) {
            stage_slot_range(
                &mut staged,
                &self.resident,
                &self.headers_bufs,
                &self.cells_bufs,
                start,
                end,
            );
        }
        self.resident.release_cells(&dirty.slots);

        let ranges = self.resident.column_grid_mut().take_gpu_dirty();
        self.world_max_y = self
            .resident
            .column_grid()
            .max_solid_y()
            .unwrap_or(i32::MIN / 2);
        let grid = self.resident.column_grid();
        let residue_words = residue_word_count(grid.size_x, grid.size_z);
        let need = (grid.gpu_word_count() + residue_words).max(4) as u64;
        let mut whole = ranges.is_none();
        if need > self.column_capacity_words {
            self.column_capacity_words = need.next_power_of_two();
            self.column_buf = storage_buffer(
                device,
                "voxel_march_column_skips",
                self.column_capacity_words * 4,
            );
            rebind = true;
            whole = true;
        }
        if whole {
            let words = grid.gpu_words();
            staged.write(&self.column_buf, 0, bytemuck::cast_slice(&words));
        } else if let Some(ranges) = ranges {
            let mut scratch = Vec::new();
            for r in ranges {
                scratch.clear();
                grid.gpu_words_range(r.start, r.end, &mut scratch);
                staged.write(
                    &self.column_buf,
                    r.start as u64 * 4,
                    bytemuck::cast_slice(&scratch),
                );
            }
        }
        if whole || self.residue_plane_dirty || rebind {
            let expect = residue_word_count(grid.size_x, grid.size_z);
            if self.residue_words.len() != expect {
                // The grid was re-laid. Rebuild the plane for the new grid
                // here, so `sync_residue_tiles` does not send it all again.
                let dims = (grid.origin_bx, grid.origin_bz, grid.size_x, grid.size_z);
                if self.residue_sync_grid.is_some() {
                    self.residue_plane = residue_plane_from_tiles(
                        &self.residue_sync_tiles,
                        dims.0,
                        dims.1,
                        dims.2,
                        dims.3,
                    );
                    self.residue_sync_grid = Some(dims);
                }
                self.residue_words = pack_residue_words(
                    &self.residue_plane,
                    grid.size_x,
                    grid.size_z,
                    self.residue_visible,
                );
                self.residue_upload_all = true;
            }
            let offset = grid.gpu_word_count() as u64 * 4;
            if self.residue_upload_all || whole || rebind {
                if !self.residue_words.is_empty() {
                    staged.write(
                        &self.column_buf,
                        offset,
                        bytemuck::cast_slice(&self.residue_words),
                    );
                }
            } else {
                for &(start, end) in &self.residue_word_spans {
                    if start >= end || end > self.residue_words.len() {
                        continue;
                    }
                    staged.write(
                        &self.column_buf,
                        offset + start as u64 * 4,
                        bytemuck::cast_slice(&self.residue_words[start..end]),
                    );
                }
            }
            self.residue_plane_dirty = false;
            self.residue_upload_all = false;
            self.residue_word_spans.clear();
        }
        staged.flush();
        if rebind {
            self.precip.rebind(device, &self.column_buf);
            self.bind_group = make_bind_group(
                device,
                &self.bind_layout,
                &self.uniforms,
                &self.page_table_buf,
                &self.headers_bufs,
                &self.cells_bufs,
                &self.colors_buf,
                &self.column_buf,
            );
        }
    }

    /// Records the march pass into `target` (also used by headless tests).
    pub fn draw(&mut self, target: &mut RenderTarget<'_>, camera: CameraSnapshot, aspect: f32) {
        let size = self.scene_size(target.width, target.height);
        self.ensure_depth(target.device, size.0, size.1);
        // Post-processing always needs the offscreen scene texture, even at
        // full resolution, so `present()` has something to composite.
        let full = size == (target.width.max(1), target.height.max(1));
        if !full || self.postfx_on() {
            self.ensure_scene(target.device, size);
        } else {
            self.scene = None;
        }
        let forward = camera.forward();
        let right = camera.right();
        let up = camera.up();
        let light = self.lighting;
        let sun = light.sun_dir.normalize_or(Vec3::Y);
        let aspect = aspect.max(0.01);
        let tan_half = (self.fov_y * 0.5).tan();
        self.update_postfx_sun(sun, light.sun_up, camera, tan_half, aspect);
        let grid = self.resident.column_grid();
        let v4 = |v: Vec3| [v.x, v.y, v.z, 0.0];
        let rad_per_px = 2.0 * tan_half / size.1.max(1) as f32;
        // Unscaled ring 2 enter; LOD Distance scales the result below.
        let (box_enter, proxy_start) = self
            .far_lod
            .distances(rad_per_px, self.lod.gpu_radii().0 * 2.0);
        // Far LOD also scales with the LOD Distance setting.
        let far_scale = if self.lod.enabled {
            self.lod_distance_scale
        } else {
            1.0
        };

        let uniforms = FrameUniforms {
            cam_forward: [forward.x, forward.y, forward.z, 0.0],
            cam_right: [right.x, right.y, right.z, 0.0],
            cam_up: [up.x, up.y, up.z, 0.0],
            camera_pos: [camera.eye[0], camera.eye[1], camera.eye[2], 0.0],
            sun_dir: v4(sun),
            sky_horizon: v4(light.sky_horizon),
            sky_zenith: v4(light.sky_zenith),
            fog_color: v4(light.haze),
            sun_color: v4(light.sun_color),
            ambient_sky: v4(light.ambient_sky),
            ambient_ground: v4(light.ambient_ground),
            grade: [
                light.exposure,
                self.max_trace,
                if self.encode_srgb { 1.0 } else { 0.0 },
                rad_per_px,
            ],
            tan_half_fov_y: tan_half,
            aspect,
            fog_start: light.haze_start,
            fog_end: light.haze_end,
            brick_count: self.resident.brick_count,
            max_steps: MAX_TRACE_STEPS,
            debug_mode: if self.heatmap {
                1
            } else if self.lod_debug {
                2
            } else {
                0
            },
            skip_flags: self.skips.pack(),
            height_origin_bx: grid.origin_bx,
            height_origin_bz: grid.origin_bz,
            height_size_x: grid.size_x,
            height_size_z: grid.size_z,
            lod_enter: self.lod.gpu_radii().0 * self.lod_distance_scale,
            lod_exit: self.lod.gpu_radii().1 * self.lod_distance_scale,
            shadow_technique: self.shadow_technique.pack(),
            shadow_quality: self.shadow_quality.pack(),
            shadow_distance: self.shadow_distance,
            hq_shadow_range: self.hq_shadow_range,
            _shadow_pad0: 0.0,
            _shadow_pad1: 0.0,
            far_lod: [
                box_enter * far_scale,
                proxy_start * far_scale,
                FIELD_PROXY_DITHER,
                0.0,
            ],
            weather: [
                self.weather.snow_cover.clamp(0.0, 1.0),
                self.weather.wetness.clamp(0.0, 1.0),
                self.weather.cloud.clamp(0.0, 1.0),
                self.weather.rain.clamp(0.0, 1.0),
            ],
            weather_anim: {
                // Clouds drift with the wind (slowly; the layer is far).
                let t = self.started.elapsed().as_secs_f64();
                let drift = |w: f32| ((w as f64 * 0.004 * t).rem_euclid(1000.0)) as f32;
                [
                    drift(self.weather.wind[0]),
                    drift(self.weather.wind[1]),
                    (t % 3600.0) as f32,
                    if self.residue_visible { 1.0 } else { 0.0 },
                ]
            },
            world_max_y: self.world_max_y,
            page_mask: (self.page_len - 1) as u32,
            tiles_x: grid.tiles_x,
            tiles_z: grid.tiles_z,
        };
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));

        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_march"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.scene.as_ref().map_or(target.view, |s| &s.view),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.45,
                            g: 0.62,
                            b: 0.92,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.as_ref().expect("depth ensured").1,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Falling rain / snow into this frame's march target, depth-tested
    /// against the march depth. Call after [`Self::draw`] and any other
    /// raster pass (vehicles), before [`Self::present`]. Nothing is drawn
    /// while nothing falls.
    pub fn draw_precipitation(&self, target: &mut RenderTarget<'_>, camera: CameraSnapshot) {
        let (rain, snow) = crate::precip::particle_counts(&self.weather);
        if rain + snow == 0 {
            return;
        }
        let Some(depth) = self.depth_view() else {
            return;
        };
        let size = self.scene_size(target.width, target.height);
        let grid = self.resident.column_grid();
        let color: &wgpu::TextureView = match &self.scene {
            Some(scene) => &scene.view,
            None => target.view,
        };
        self.precip.draw(
            target,
            camera,
            crate::precip::PrecipFrame {
                color,
                depth,
                size,
                fov_y: self.fov_y,
                lighting: &self.lighting,
                weather: &self.weather,
                grid: [
                    grid.origin_bx,
                    grid.origin_bz,
                    grid.size_x as i32,
                    grid.size_z as i32,
                ],
                seconds: self.started.elapsed().as_secs_f64(),
                encode_srgb: self.encode_srgb,
            },
        );
    }

    pub fn resident(&self) -> &ResidentBricks {
        &self.resident
    }

    /// Skip-grid origin and size in bricks, for building the residue plane.
    pub fn column_grid_dims(&self) -> (i32, i32, u32, u32) {
        let g = self.resident.column_grid();
        (g.origin_bx, g.origin_bz, g.size_x, g.size_z)
    }

    /// Upload residue bytes (one per cube column of the current grid).
    pub fn set_residue_plane(&mut self, plane: Vec<u8>, visible: bool) {
        if self.residue_visible != visible {
            self.residue_visible = visible;
            self.residue_plane_dirty = true;
            self.residue_upload_all = true;
        }
        if self.residue_plane != plane {
            self.residue_plane = plane;
            self.residue_plane_dirty = true;
            self.residue_upload_all = true;
        }
        if self.residue_plane_dirty {
            let (_, _, sx, sz) = self.column_grid_dims();
            self.residue_words =
                pack_residue_words(&self.residue_plane, sx, sz, self.residue_visible);
        }
    }

    /// Keep the residue plane in step with the field snapshot.
    ///
    /// A mowing pass changes a handful of 16×16 tiles. Those columns are
    /// patched in the plane and in the packed words. The full plane is
    /// rebuilt only when the column grid or visibility changes.
    pub fn sync_residue_tiles(
        &mut self,
        tiles: &[((i32, i32), [u8; 256])],
        generation: u64,
        visible: bool,
    ) {
        let grid = self.column_grid_dims();
        let grid_changed = self.residue_sync_grid != Some(grid);
        let vis_changed = self.residue_visible != visible;
        if !grid_changed
            && !vis_changed
            && self.residue_sync_gen == Some(generation)
            && !self.residue_words.is_empty()
        {
            return;
        }
        let cols = grid.2 as usize * 8 * grid.3 as usize * 8;
        if grid_changed || self.residue_plane.len() != cols || vis_changed {
            self.residue_visible = visible;
            self.residue_plane = residue_plane_from_tiles(tiles, grid.0, grid.1, grid.2, grid.3);
            self.residue_words = pack_residue_words(&self.residue_plane, grid.2, grid.3, visible);
            self.residue_upload_all = true;
            self.residue_word_spans.clear();
            self.residue_plane_dirty = true;
        } else {
            let mut dirty = Vec::new();
            patch_residue_tiles(
                &mut self.residue_plane,
                &mut self.residue_words,
                grid.0,
                grid.1,
                grid.2,
                grid.3,
                &self.residue_sync_tiles,
                tiles,
                visible,
                &mut dirty,
            );
            if !dirty.is_empty() {
                self.residue_word_spans = coalesce_words(dirty);
                self.residue_plane_dirty = true;
                self.residue_upload_all = false;
            }
        }
        self.residue_sync_gen = Some(generation);
        self.residue_sync_grid = Some(grid);
        self.residue_sync_tiles = tiles.to_vec();
    }

    /// Draw field-work particles against the march depth.
    pub fn draw_work_particles(
        &self,
        target: &mut RenderTarget<'_>,
        camera: CameraSnapshot,
        particles: &[crate::work::WorkParticle],
    ) {
        if particles.is_empty() {
            return;
        }
        let Some(depth) = self.depth_view() else {
            return;
        };
        let size = self.scene_size(target.width, target.height);
        let color: &wgpu::TextureView = match &self.scene {
            Some(scene) => &scene.view,
            None => target.view,
        };
        self.work
            .draw(target, camera, color, depth, size, self.fov_y, particles);
    }
}

fn residue_word_count(size_x: u32, size_z: u32) -> usize {
    let cols = size_x as usize * 8 * size_z as usize * 8;
    cols.div_ceil(4)
}

fn residue_plane_from_tiles(
    tiles: &[((i32, i32), [u8; 256])],
    origin_bx: i32,
    origin_bz: i32,
    size_x: u32,
    size_z: u32,
) -> Vec<u8> {
    let cols_x = size_x as usize * 8;
    let cols_z = size_z as usize * 8;
    let mut out = vec![0u8; cols_x.saturating_mul(cols_z)];
    if cols_x == 0 {
        return out;
    }
    let x0 = origin_bx * 8;
    let z0 = origin_bz * 8;
    for &((tx, tz), ref bytes) in tiles {
        let bx = tx * 16;
        let bz = tz * 16;
        for (i, &byte) in bytes.iter().enumerate() {
            if byte == 0 {
                continue;
            }
            let x = bx + (i as i32 % 16);
            let z = bz + (i as i32 / 16);
            let cx = x - x0;
            let cz = z - z0;
            if cx < 0 || cz < 0 || cx >= cols_x as i32 || cz >= cols_z as i32 {
                continue;
            }
            out[cx as usize + cz as usize * cols_x] = byte;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn patch_residue_tiles(
    plane: &mut [u8],
    words: &mut [i32],
    origin_bx: i32,
    origin_bz: i32,
    size_x: u32,
    size_z: u32,
    previous: &[((i32, i32), [u8; 256])],
    next: &[((i32, i32), [u8; 256])],
    visible: bool,
    dirty: &mut Vec<usize>,
) {
    let mut old = std::collections::HashMap::with_capacity(previous.len());
    for &(key, bytes) in previous {
        old.insert(key, bytes);
    }
    for &(key, bytes) in next {
        match old.remove(&key) {
            Some(prev) if prev == bytes => {}
            Some(prev) => patch_tile(
                plane, words, origin_bx, origin_bz, size_x, size_z, key, &prev, &bytes, visible,
                dirty,
            ),
            None => patch_tile(
                plane, words, origin_bx, origin_bz, size_x, size_z, key, &[0; 256], &bytes,
                visible, dirty,
            ),
        }
    }
    for (key, prev) in old {
        patch_tile(
            plane, words, origin_bx, origin_bz, size_x, size_z, key, &prev, &[0; 256], visible,
            dirty,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn patch_tile(
    plane: &mut [u8],
    words: &mut [i32],
    origin_bx: i32,
    origin_bz: i32,
    size_x: u32,
    size_z: u32,
    key: (i32, i32),
    previous: &[u8; 256],
    next: &[u8; 256],
    visible: bool,
    dirty: &mut Vec<usize>,
) {
    let cols_x = size_x as i32 * 8;
    let cols_z = size_z as i32 * 8;
    let x0 = origin_bx * 8;
    let z0 = origin_bz * 8;
    for i in 0..256 {
        if previous[i] == next[i] {
            continue;
        }
        let x = key.0 * 16 + (i as i32 % 16);
        let z = key.1 * 16 + (i as i32 / 16);
        let cx = x - x0;
        let cz = z - z0;
        if cx < 0 || cz < 0 || cx >= cols_x || cz >= cols_z {
            continue;
        }
        let index = cx as usize + cz as usize * cols_x as usize;
        if index >= plane.len() {
            continue;
        }
        plane[index] = next[i];
        if !visible {
            continue;
        }
        let word = index / 4;
        if word >= words.len() {
            continue;
        }
        let shift = (index & 3) * 8;
        let mask = !(0xffi32 << shift);
        words[word] = (words[word] & mask) | ((next[i] as i32) << shift);
        dirty.push(word);
    }
}

fn coalesce_words(mut words: Vec<usize>) -> Vec<(usize, usize)> {
    words.sort_unstable();
    words.dedup();
    let mut spans = Vec::new();
    let mut start = None;
    let mut end = 0usize;
    for word in words {
        match start {
            None => {
                start = Some(word);
                end = word + 1;
            }
            Some(_) if word == end => end = word + 1,
            Some(s) => {
                spans.push((s, end));
                start = Some(word);
                end = word + 1;
            }
        }
    }
    if let Some(s) = start {
        spans.push((s, end));
    }
    spans
}

fn pack_residue_words(plane: &[u8], size_x: u32, size_z: u32, visible: bool) -> Vec<i32> {
    let n = residue_word_count(size_x, size_z);
    let mut words = vec![0i32; n];
    if !visible {
        return words;
    }
    // Four bytes a word, first column in the low byte. A grid holds hundreds
    // of millions of columns, so this is a block copy, not a byte loop.
    let out: &mut [u8] = bytemuck::cast_slice_mut(&mut words);
    let len = plane
        .len()
        .min(size_x as usize * 8 * size_z as usize * 8)
        .min(out.len());
    out[..len].copy_from_slice(&plane[..len]);
    words
}

impl<S> Renderer<S> for MarchRenderer
where
    S: MarchView,
{
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.poll_uploads(frame.target.device, frame.target.queue);
        let camera = interpolated_camera(&frame.sim);
        let aspect = frame.target.width as f32 / frame.target.height.max(1) as f32;
        self.draw(&mut frame.target, camera, aspect);
        self.draw_precipitation(&mut frame.target, camera);
        self.present(&mut frame.target);
    }
}

fn interpolated_camera<S: MarchView>(sim: &SimView<S>) -> CameraSnapshot {
    let a = sim.previous.march_camera();
    let b = sim.current.march_camera();
    a.lerp(b, sim.alpha)
}

#[allow(clippy::too_many_arguments)]
fn make_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    page_table: &wgpu::Buffer,
    headers: &[wgpu::Buffer; HEADER_PARTS],
    cells: &[wgpu::Buffer; CELL_PARTS],
    colors: &wgpu::Buffer,
    columns: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxel_march_bg"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: page_table.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: headers[0].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 21,
                resource: headers[1].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 22,
                resource: headers[2].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 23,
                resource: headers[3].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: cells[0].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: cells[1].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: cells[2].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: cells[3].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: cells[4].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: cells[5].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: cells[6].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 12,
                resource: cells[7].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 13,
                resource: cells[8].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 14,
                resource: cells[9].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 15,
                resource: cells[10].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 16,
                resource: cells[11].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 17,
                resource: cells[12].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 18,
                resource: cells[13].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 19,
                resource: cells[14].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 20,
                resource: cells[15].as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: colors.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: columns.as_entire_binding(),
            },
        ],
    })
}

/// Cell buffers bound by the shader (`cells0..cells15`).
const CELL_PARTS: usize = 16;
/// Header buffers: 1 M bricks × 112 B stays under the 128 MiB binding cap.
const HEADER_PARTS: usize = 4;
const HEADER_PART_BRICKS: usize = 1 << 20;

/// Bricks that part `part` must hold for an atlas of `capacity` bricks.
fn header_part_bricks(capacity: usize, part: usize) -> usize {
    // wgpu requires the binding to cover one BrickHeader (112 B) even when
    // this part is still unused. A 16-byte stub fails the draw.
    capacity
        .saturating_sub(part * HEADER_PART_BRICKS)
        .clamp(1, HEADER_PART_BRICKS)
}

fn part_bricks(capacity: usize, part: usize) -> usize {
    capacity
        .saturating_sub(part * ATLAS_PART_BRICKS)
        .min(ATLAS_PART_BRICKS)
}

fn cell_bytes(bricks: usize) -> u64 {
    (bricks * CELL_WORDS_PER_BRICK * 4) as u64
}

fn storage_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(16),
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// Atlas capacity for `high_water` slots: powers of two while small (tests,
/// smoke scenes), then whole 64 Ki-brick steps with ~12% headroom so a
/// 2.2 M-brick farm reserves ~2.5 M slots instead of 4 M.
fn grow_atlas_capacity(high_water: usize) -> usize {
    const STEP: usize = ATLAS_PART_BRICKS / 4;
    if high_water <= ATLAS_PART_BRICKS {
        return high_water.next_power_of_two();
    }
    (high_water + high_water / 8).div_ceil(STEP) * STEP
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: std::num::NonZeroU64::new(UNIFORM_SIZE),
        },
        count: None,
    }
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn upload_block_colors(queue: &wgpu::Queue, buf: &wgpu::Buffer, table: &BlockTable) {
    let mut colors = [[0.0f32; 4]; 256];
    for id in 0..256u16 {
        let c = table
            .get(id)
            .map(|b| b.base_color)
            .unwrap_or(voxel_blocks::Rgba8::TRANSPARENT);
        // blocks.toml colours are sRGB; the shader lights in linear space.
        colors[id as usize] = [
            srgb_to_linear(c.r),
            srgb_to_linear(c.g),
            srgb_to_linear(c.b),
            c.a as f32 / 255.0,
        ];
    }
    queue.write_buffer(buf, 0, bytemuck::cast_slice(&colors));
}

/// sRGB 8-bit channel → linear `0..=1`.
fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod size_checks {
    use super::*;

    #[test]
    fn frame_uniforms_matches_wgsl_layout() {
        assert_eq!(std::mem::size_of::<FrameUniforms>() as u64, UNIFORM_SIZE);
    }

    #[test]
    fn srgb_decode_endpoints_and_midpoint() {
        assert_eq!(srgb_to_linear(0), 0.0);
        assert!((srgb_to_linear(255) - 1.0).abs() < 1e-6);
        // sRGB 50% grey is ~21.4% linear.
        assert!((srgb_to_linear(128) - 0.2158).abs() < 1e-3);
    }
}

/// Clean page-table entries a run may cross (256 bytes).
const PAGE_RUN_GAP: u32 = 64;

/// Stages headers and cells for slots `start..end`, split at part edges.
fn stage_slot_range<'a>(
    staged: &mut StagedWrites<'a>,
    resident: &ResidentBricks,
    headers_bufs: &'a [wgpu::Buffer],
    cells_bufs: &'a [wgpu::Buffer],
    start: usize,
    end: usize,
) {
    let header_size = std::mem::size_of::<GpuBrickHeader>() as u64;
    let mut s = start;
    while s < end {
        let part = s / HEADER_PART_BRICKS;
        let e = end.min((part + 1) * HEADER_PART_BRICKS);
        let headers = resident.headers_range(s, e);
        let local = (s % HEADER_PART_BRICKS) as u64;
        staged.write(
            &headers_bufs[part],
            local * header_size,
            bytemuck::cast_slice(&headers),
        );
        s = e;
    }
    let mut s = start;
    while s < end {
        let part = s / ATLAS_PART_BRICKS;
        let e = end.min((part + 1) * ATLAS_PART_BRICKS);
        let cells = resident.cells_flat_range(s, e);
        let local = (s % ATLAS_PART_BRICKS) as u64;
        staged.write(
            &cells_bufs[part],
            local * cell_bytes(1),
            bytemuck::cast_slice(&cells),
        );
        s = e;
    }
}

/// Sorted, deduplicated slots → half-open runs, merging runs whose gap is at
/// most `max_gap` clean slots.
fn slot_runs(slots: &[u32], max_gap: u32) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &slot in slots {
        let slot = slot as usize;
        match runs.last_mut() {
            Some((_, end)) if slot <= *end + max_gap as usize => *end = slot + 1,
            _ => runs.push((slot, slot + 1)),
        }
    }
    runs
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod slot_run_tests {
    use super::slot_runs;

    #[test]
    fn runs_merge_small_gaps_only() {
        assert_eq!(slot_runs(&[], 4), vec![]);
        assert_eq!(slot_runs(&[3, 4, 5], 0), vec![(3, 6)]);
        assert_eq!(
            slot_runs(&[1, 3, 20, 21, 40], 4),
            vec![(1, 4), (20, 22), (40, 41)]
        );
        assert_eq!(slot_runs(&[1, 3, 20, 21, 40], 30), vec![(1, 41)]);
    }
}
