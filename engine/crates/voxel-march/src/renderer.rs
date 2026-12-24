//! [`MarchRenderer`] — implements `voxel_engine::app::Renderer`.

use std::sync::mpsc::Receiver;

use glam::Vec3;
use voxel_blocks::BlockTable;
use voxel_engine::app::{Frame, RenderTarget, Renderer, SimView, SurfaceInfo};

use crate::camera::{CameraSnapshot, MarchView};
use crate::cpu_trace::MAX_TRACE_STEPS;
use crate::fx::VisualFx;
use crate::lod::LodConfig;
use crate::post::PostPass;
use crate::shadow::{ShadowQuality, ShadowTechnique};
use crate::skip::SkipFlags;
use crate::staging::StagedWrites;
use crate::upload::{
    ATLAS_PART_BRICKS, BrickUploadBatch, CELL_WORDS_PER_BRICK, GpuBrickHeader, MacroWordBatch,
    PAGE_TABLE_SIZE, ResidentBricks, macro_grid_buffer_bytes,
};

const SHADER: &str = include_str!("shaders/march.wgsl");

/// Depth format of the march pass (reverse-Z: 1 = near, 0 = far / sky).
pub const MARCH_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Near plane in cube units; must match `DEPTH_NEAR` in `march.wgsl`.
pub const MARCH_DEPTH_NEAR: f32 = 1.0;
/// Cubes per brick edge, as a float (camera → brick column).
const BRICK_CUBES: f32 = voxel_bricks::BRICK_SIZE as f32;
/// Bricks the atlas buffers start with (grows by powers of two).
const INITIAL_ATLAS_BRICKS: usize = 4096;
/// Must match `FrameUniforms` in `march.wgsl` (std140-style align to 16).
const UNIFORM_SIZE: u64 = 432;
/// Side of the provisional coarse macro word grid (T2.3) until the first
/// whole batch arrives from the sim: the smallest addressable grid, filled
/// with `i32::MIN` (empty = conservative miss). Recreated on that batch.
const MACRO_GRID_PROVISIONAL_SIDE: u32 = 8;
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
    /// Residue window origin in bricks (see `ResidueWindow`).
    residue_origin_bx: i32,
    residue_origin_bz: i32,
    /// Far LOD (see [`FarLod`]): x = brick-box ring enter (cubes, 0 = off),
    /// y = field proxy start (cubes, 0 = off), z = per-column dither of the
    /// proxy start (fraction), w = reserved.
    far_lod: [f32; 4],
    /// Weather on surfaces (see [`SceneWeather`]): x snow cover, y wetness,
    /// z cloud cover, w falling rain.
    weather: [f32; 4],
    /// xy cloud-layer drift (sky units), z seconds (wraps hourly), w reserved.
    weather_anim: [f32; 4],
    /// Backdrop forest: the map rectangle `(x0, z0, x1, z1)` it surrounds.
    forest_rect: [f32; 4],
    /// x = 1 when the backdrop forest is drawn.
    forest: [f32; 4],
    /// x cloud shadow strength, yzw reserved.
    clouds: [f32; 4],
    /// Beam pre-pass: x tile size (render px, 0 = off), y / z render size,
    /// w distance a tile must clear to count as empty.
    beam: [f32; 4],
    /// xy primary-ray jitter (NDC) for temporal upscaling, zw reserved.
    jitter: [f32; 4],
    /// Coarse macro word grid (T2.4): x = grid side (macro blocks per edge),
    /// y / z reserved, w = 1 once a real batch has configured the grid (0
    /// while the provisional all-empty buffer is bound). Slot validity is
    /// pinned by the CPU-side frontier invariant.
    macro_grid: [f32; 4],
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
    /// The march with jittered rays and its own-colour target (TAAU).
    taa_pipeline: wgpu::RenderPipeline,
    taa: crate::taa::TaaPass,
    taa_enabled: bool,
    bind_group: wgpu::BindGroup,
    bind_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    page_table_buf: wgpu::Buffer,
    /// Writes scattered page-table / skip-grid words in one dispatch.
    scatter: crate::staging::Scatter,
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
    /// Coarse macro word grid (T2.3): one `i32` per macro block — the
    /// block's max solid world Y, `i32::MIN` = empty. Toroidal slot
    /// `(kx mod side) · side + (kz mod side)`. Provisional all-empty at
    /// [`MACRO_GRID_PROVISIONAL_SIDE`]; recreated on the first whole batch
    /// from [`Self::set_macro_channel`]. Not bound to the pipeline until
    /// T2.4 (binding 24).
    macro_buf: wgpu::Buffer,
    /// Side of [`Self::macro_buf`]; slots = side².
    macro_side: u32,
    /// Sim → render coarse word channel (T2.3); `None` on paths that never
    /// drive the macro grid (smoke tests), which keep the provisional grid.
    macro_rx: Option<Receiver<MacroWordBatch>>,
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
    post: PostPass,
    fx: VisualFx,
    /// This frame's sun for the post pass: UV position and ray strength.
    frame_sun: ([f32; 2], f32),
    frame_aspect: f32,
    /// Cloud drift and cover of the last frame (for prop lighting).
    cloud_drift: [f32; 2],
    format: wgpu::TextureFormat,
    weather: SceneWeather,
    /// Map rectangle the backdrop forest surrounds; `None` = no forest.
    forest: Option<[f32; 4]>,
    precip: crate::precip::PrecipPass,
    /// Animation clock for clouds and falling particles.
    started: std::time::Instant,
    /// Residue bytes (one per cube column) in a toroidal window that
    /// follows the column grid; stored after the grid words in `column_buf`.
    residue: ResidueWindow,
    /// F8: draw residue slabs (the shader hides them; data stays).
    residue_visible: bool,
    /// Camera brick column of the last drawn frame: the grid window centre.
    focus: Option<(i32, i32)>,
    work: crate::work::WorkPass,
    /// Per-tile start distances for primary rays (see [`crate::beam`]).
    beam: crate::beam::BeamPass,
    beam_enabled: bool,
    /// Skip-grid columns per side wanted by [`Self::set_view_columns`].
    view_columns: u32,
    /// Largest column buffer the device can bind.
    max_column_bytes: u64,
    /// The grid was resized: the column buffer is rebuilt on the next write.
    grid_resized: bool,
    /// Debug: write raw primary step counts instead of colour.
    step_readout: bool,
    /// Evidence hook (still captures): force the primary-ray jitter (NDC xy)
    /// without the TAA accumulation pass. `[0, 0]` keeps normal behaviour.
    forced_jitter: [f32; 2],
}

/// Offscreen colour target for reduced-resolution marching.
struct SceneTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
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
                storage_entry(24),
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

        // Column grid + tiles + residue window: fixed for the renderer's
        // lifetime (both are toroidal windows), so it is allocated once.
        let resident = ResidentBricks::new();
        let column_capacity_words =
            (resident.column_grid().gpu_word_count() + RESIDUE_WORDS) as u64;
        let column_buf = storage_buffer(
            device,
            "voxel_march_column_skips",
            column_capacity_words * 4,
        );

        // Coarse macro word grid (T2.3): the provisional buffer exists on
        // every path (T2.4 binds it unconditionally); the first whole batch
        // from the sim recreates it at the real side. All-empty = every ray
        // above a word is a conservative miss, safe before any data lands.
        let macro_buf = storage_buffer(
            device,
            "voxel_march_macro_grid",
            macro_grid_buffer_bytes(u64::from(MACRO_GRID_PROVISIONAL_SIDE)),
        );
        queue.write_buffer(
            &macro_buf,
            0,
            bytemuck::cast_slice(&vec![
                i32::MIN;
                MACRO_GRID_PROVISIONAL_SIDE as usize
                    * MACRO_GRID_PROVISIONAL_SIDE as usize
            ]),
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
            &macro_buf,
        );

        let beam =
            crate::beam::BeamPass::new(device, &shader, &uniforms, UNIFORM_SIZE, &column_buf);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxel_march_pl"),
            bind_group_layouts: &[Some(&bind_layout), Some(&beam.read_layout)],
            immediate_size: 0,
        });

        let pipeline = march_pipeline(device, &shader, &pipeline_layout, surface.format, false);
        // Both pipelines compile here, not on the first TAA frame: a lazily
        // built TAA pipeline stalls that frame on shader compilation.
        let taa_pipeline = march_pipeline(device, &shader, &pipeline_layout, surface.format, true);

        let precip = crate::precip::PrecipPass::new(device, surface.format, &column_buf);

        Self {
            pipeline,
            taa_pipeline,
            taa: crate::taa::TaaPass::new(device),
            taa_enabled: false,
            bind_group,
            bind_layout,
            uniforms,
            page_table_buf,
            scatter: crate::staging::Scatter::new(device),
            headers_bufs,
            cells_bufs,
            colors_buf,
            column_buf,
            column_capacity_words,
            atlas_capacity,
            page_capacity: PAGE_TABLE_SIZE,
            page_len: PAGE_TABLE_SIZE,
            resident,
            upload_rx,
            macro_buf,
            macro_side: MACRO_GRID_PROVISIONAL_SIDE,
            macro_rx: None,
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
            post: PostPass::new(device, surface.format),
            fx: VisualFx::OFF,
            frame_sun: ([0.5, 0.5], 0.0),
            frame_aspect: 1.0,
            cloud_drift: [0.0, 0.0],
            format: surface.format,
            weather: SceneWeather::default(),
            forest: None,
            precip,
            started: std::time::Instant::now(),
            residue: ResidueWindow::new(RESIDUE_WINDOW_BRICKS),
            residue_visible: true,
            focus: None,
            work: crate::work::WorkPass::new(device, surface.format),
            beam,
            beam_enabled: true,
            view_columns: crate::upload::GPU_GRID_COLUMNS,
            max_column_bytes: {
                let limits = device.limits();
                limits
                    .max_storage_buffer_binding_size
                    .min(limits.max_buffer_size)
            },
            grid_resized: false,
            step_readout: false,
            forced_jitter: [0.0; 2],
        }
    }

    pub fn set_visual_fx(&mut self, fx: VisualFx) {
        self.fx = fx;
    }

    /// Cloud cover drawn: the weather's, or the fair-weather minimum.
    fn cloud_cover(&self) -> f32 {
        self.weather.cloud.max(self.fx.fair_clouds).clamp(0.0, 1.0)
    }

    /// Light rig for raster props (vehicles, characters): dimmed when a cloud
    /// shadows the ground around `eye`.
    pub fn prop_lighting(&self, eye: [f32; 3]) -> SceneLighting {
        let mut light = self.lighting;
        light.sun_color *= crate::fx::cloud_light(
            eye,
            light.sun_dir.normalize_or(Vec3::Y),
            self.cloud_cover(),
            self.cloud_drift,
            self.fx.cloud_shadows,
        );
        light
    }

    fn offscreen(&self) -> bool {
        self.taa_enabled || self.fx.post || (self.render_scale - 1.0).abs() > 0.001
    }

    /// Traces at `scale` × the target resolution. Below 1 is faster; above 1
    /// supersamples (smoother edges, much more GPU work).
    pub fn set_render_scale(&mut self, scale: f32) {
        self.render_scale = scale.clamp(0.5, 1.5);
    }

    pub fn render_scale(&self) -> f32 {
        self.render_scale
    }

    /// Size the march traces at for a `width × height` target.
    pub fn scene_size(&self, width: u32, height: u32) -> (u32, u32) {
        let scaled = |v: u32| ((v as f32 * self.render_scale).round() as u32).clamp(1, 8192);
        (scaled(width), scaled(height))
    }

    /// Offscreen colour target of the last draw (`None` when neither scaling
    /// nor effects are on: passes then draw straight into the frame).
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
        self.scene = Some(SceneTarget {
            _texture: texture,
            view,
            size,
        });
    }

    /// Runs the final pass (scaling and effects) from the offscreen scene into
    /// the frame; no-op when there is none. Call after every pass that draws
    /// into [`Self::scene_view`].
    pub fn present(&self, target: &mut RenderTarget<'_>) {
        let (Some(scene), Some(depth)) = (&self.scene, self.depth_view()) else {
            return;
        };
        let mut source = (&scene.view, scene.size, false);
        if self.taa_enabled {
            self.taa.resolve(target, &scene.view, depth);
            if let Some(view) = self.taa.output_view() {
                source = (view, (target.width, target.height), true);
            }
        }
        self.post.draw(
            target,
            crate::post::PostFrame {
                scene: source.0,
                depth,
                size: source.1,
                taau: source.2,
                fx: &self.fx,
                render_scale: self.render_scale,
                sun_uv: self.frame_sun.0,
                sun_strength: self.frame_sun.1,
                sun_color: self.lighting.sun_color,
                aspect: self.frame_aspect,
                encode_srgb: self.encode_srgb,
            },
        );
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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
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

    /// Draws a procedural forest around `rect` (`[x0, z0, x1, z1]`, cubes),
    /// or none. It exists only in the march shader: no cubes are stored,
    /// uploaded, saved or collided with, and only pixels that look past the
    /// rectangle pay for it.
    pub fn set_backdrop_forest(&mut self, rect: Option<[f32; 4]>) {
        self.forest = rect;
    }

    /// Columns per side of the GPU skip grid the brick window must fit in
    /// (view distance). Takes effect on the next upload poll; cheap to call
    /// every frame with the same value.
    ///
    /// Rounded up to a power of two in [`MIN_VIEW_COLUMNS`,
    /// `MAX_VIEW_COLUMNS`], and down again while the column buffer would
    /// not fit the device's storage-binding limit. A change rebuilds the
    /// grid from the resident set and re-uploads it whole (a one-off
    /// hitch: 32 MiB of words at 2048, 512 MiB at 8192).
    pub fn set_view_columns(&mut self, columns: u32) {
        self.view_columns = view_grid_columns(columns, self.max_column_bytes);
    }

    /// Tests: any grid size (whole tiles), without the view clamps.
    #[doc(hidden)]
    pub fn set_view_columns_unclamped(&mut self, columns: u32) {
        self.view_columns = columns;
    }

    /// Skip-grid columns per side in use (after the next poll: requested).
    pub fn view_columns(&self) -> u32 {
        self.view_columns
    }

    /// Applies a pending [`Self::set_view_columns`]; true when the grid changed.
    fn apply_view_columns(&mut self) -> bool {
        let changed = self.resident.set_grid_columns(self.view_columns);
        self.grid_resized |= changed;
        changed
    }

    /// Temporal upscaling (jittered render at `render_scale`, history
    /// reprojection to output size). Off = the spatial upscale + FXAA path.
    ///
    /// On, the march's primary rays follow a Halton (2, 3) sub-pixel
    /// pattern and [`Self::present`] resolves them into an output-size
    /// history before the post pass (no FXAA; sharpen kept). Passes drawn
    /// into [`Self::scene_view`] after the march (vehicles, characters,
    /// particles, rain) take no history, so they never smear. Lets a render
    /// scale of ~0.6–0.7 look close to native.
    pub fn set_temporal_upscale(&mut self, enabled: bool) {
        if enabled != self.taa_enabled {
            self.taa_enabled = enabled;
            self.taa.reset();
        }
    }

    pub fn temporal_upscale(&self) -> bool {
        self.taa_enabled
    }

    /// Beam pre-pass (default on): primary rays start where their screen
    /// tile is proven clear. Off traces every ray from the eye (A/B tests).
    pub fn set_beam_prepass(&mut self, enabled: bool) {
        self.beam_enabled = enabled;
    }

    pub fn beam_prepass(&self) -> bool {
        self.beam_enabled
    }

    /// Debug / benchmarks: the march writes raw step counts (world steps in
    /// r + 256·g, backdrop-forest steps in b; unencoded) instead of colour.
    #[doc(hidden)]
    pub fn set_step_readout(&mut self, enabled: bool) {
        self.step_readout = enabled;
    }

    /// Evidence hook (still captures): force the primary-ray jitter (NDC xy)
    /// used by the march (pixel sampling + the T3.1 start dither), bypassing
    /// the TAA accumulation pass so each capture shows one jitter phase raw.
    #[doc(hidden)]
    pub fn set_forced_jitter(&mut self, jitter: [f32; 2]) {
        self.forced_jitter = jitter;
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

    /// Sets the primary-ray far clip directly, in cube units. The game
    /// derives it from the resolved view distance (plan P1.2:
    /// `clip = min(8192 × scale, streamed_land_radius × 1.05)`), so the
    /// march never runs past the streamed land into void. 8192 cubes
    /// (≈ 208 m) keeps the shipped look at scale 1.0.
    pub fn set_max_trace_cubes(&mut self, cubes: f32) {
        self.max_trace = cubes.max(256.0);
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
            let n = batch.updates.len();
            uploads += self.resident.apply_batch_owned(batch);
            voxel_upload::note_bricks_applied(n);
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
        let resized = self.apply_view_columns();
        // Follow the camera: the grid / residue windows move in tile steps
        // and only the columns that enter or leave are rewritten.
        let moved = match self.focus {
            Some((bx, bz)) => self.resident.set_focus(bx, bz),
            None => false,
        };
        self.place_residue();
        // Only when something changed (every write is incremental).
        if changed || moved || resized || self.residue.has_dirty() {
            let _t = voxel_prof::scope(voxel_prof::Probe::UploadWrite);
            self.write_brick_buffers(device, queue);
        }
        // Coarse macro grid (T2.3): independent of the fine grid. Macro
        // updates only change on chunk mount / eviction / edits, which the
        // sim side already budgets, so the whole channel drains here.
        self.drain_macro_uploads(device, queue);
    }

    /// Connects the sim-side coarse word channel (T2.3). Paths that never
    /// call this keep the provisional all-empty grid (conservative miss).
    pub fn set_macro_channel(&mut self, rx: Receiver<MacroWordBatch>) {
        self.macro_rx = Some(rx);
    }

    /// Side of the coarse macro word grid currently on the GPU (T2.3).
    pub fn macro_grid_side(&self) -> u32 {
        self.macro_side
    }

    /// Applies pending coarse word batches (T2.3), folded into
    /// [`Self::poll_uploads`]. A whole batch re-creates the buffer at its
    /// side and supersedes everything queued before it (its snapshot
    /// includes those changes); dirty batches for a side the renderer never
    /// saw are stale and dropped. Batches are tiny (dirty slots are a
    /// handful per tick), so each gets one scoped [`StagedWrites`] flush.
    fn drain_macro_uploads(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(rx) = self.macro_rx.as_ref() else {
            return;
        };
        let mut batches: Vec<MacroWordBatch> = Vec::new();
        while let Ok(batch) = rx.try_recv() {
            batches.push(batch);
        }
        if batches.is_empty() {
            return;
        }
        let batches = &batches[macro_superseded_prefix(&batches)..];
        for batch in batches {
            if batch.whole {
                self.macro_side = batch.side;
                self.macro_buf = storage_buffer(
                    device,
                    "voxel_march_macro_grid",
                    macro_grid_buffer_bytes(u64::from(batch.side)),
                );
                let mut staged = StagedWrites::new(device, queue, None);
                staged.write(&self.macro_buf, 0, bytemuck::cast_slice(&batch.words));
                staged.flush();
                // The new buffer must be bound before the next draw (T2.4):
                // same rebuild path as the column-resize rebind above. Only
                // whole batches replace the buffer, so this stays rare.
                self.bind_group = make_bind_group(
                    device,
                    &self.bind_layout,
                    &self.uniforms,
                    &self.page_table_buf,
                    &self.headers_bufs,
                    &self.cells_bufs,
                    &self.colors_buf,
                    &self.column_buf,
                    &self.macro_buf,
                );
            } else if batch.side == self.macro_side {
                // Dirty slots: one tiny staged write per slot. (Runs would
                // need the in-between words, which the batch does not carry;
                // the staging buffer merges the copies anyway.)
                let mut staged = StagedWrites::new(device, queue, None);
                for (&slot, &word) in batch.slots.iter().zip(batch.words.iter()) {
                    staged.write(
                        &self.macro_buf,
                        u64::from(slot) * 4,
                        bytemuck::cast_slice(std::slice::from_ref(&word)),
                    );
                }
                staged.flush();
            }
        }
    }

    /// Where the camera is (cubes): the skip-grid and residue windows follow
    /// it on the next [`Self::poll_uploads`]. [`Self::draw`] calls this.
    pub fn follow_camera(&mut self, eye: [f32; 3]) {
        self.focus = Some((
            (eye[0] / BRICK_CUBES).floor() as i32,
            (eye[2] / BRICK_CUBES).floor() as i32,
        ));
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
        self.apply_view_columns();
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
        let mut staged = StagedWrites::new(device, queue, Some(&self.scatter));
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
        let grid_words = grid.gpu_word_count();
        let need = (grid_words + RESIDUE_WORDS) as u64;
        let mut whole = ranges.is_none();
        let resized = std::mem::take(&mut self.grid_resized);
        if need > self.column_capacity_words || resized {
            // Only when the view distance changes the grid size: a fresh
            // (zeroed) buffer, so the residue window after the grid words
            // starts clean at its new offset.
            log::info!(
                "skip grid {}x{} columns: column buffer {} MiB",
                grid.size_x,
                grid.size_z,
                (need * 4) >> 20
            );
            self.column_capacity_words = need;
            self.column_buf = storage_buffer(
                device,
                "voxel_march_column_skips",
                self.column_capacity_words * 4,
            );
            rebind = true;
            whole = true;
        }
        if whole {
            // In slices: a big grid's words are hundreds of MiB.
            let mut scratch = Vec::new();
            for start in (0..grid_words).step_by(WHOLE_GRID_CHUNK_WORDS) {
                let end = (start + WHOLE_GRID_CHUNK_WORDS).min(grid_words);
                scratch.clear();
                grid.gpu_words_range(start, end, &mut scratch);
                staged.write(
                    &self.column_buf,
                    start as u64 * 4,
                    bytemuck::cast_slice(&scratch),
                );
            }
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
        // Residue window: changed spans only (the buffer starts zeroed).
        let offset = grid_words as u64 * 4;
        let spans = self.residue.take_spans();
        if rebind && !self.residue.words.is_empty() {
            staged.write(
                &self.column_buf,
                offset,
                bytemuck::cast_slice(&self.residue.words),
            );
        } else {
            for (start, end) in spans {
                staged.write(
                    &self.column_buf,
                    offset + start as u64 * 4,
                    bytemuck::cast_slice(&self.residue.words[start..end]),
                );
            }
        }
        staged.flush();
        if rebind {
            self.precip.rebind(device, &self.column_buf);
            self.beam.rebind(device, &self.uniforms, &self.column_buf);
            self.bind_group = make_bind_group(
                device,
                &self.bind_layout,
                &self.uniforms,
                &self.page_table_buf,
                &self.headers_bufs,
                &self.cells_bufs,
                &self.colors_buf,
                &self.column_buf,
                &self.macro_buf,
            );
        }
    }

    /// Records the march pass into `target` (also used by headless tests).
    pub fn draw(&mut self, target: &mut RenderTarget<'_>, camera: CameraSnapshot, aspect: f32) {
        let size = self.scene_size(target.width, target.height);
        self.ensure_depth(target.device, size.0, size.1);
        if self.offscreen() {
            self.ensure_scene(target.device, size);
        } else {
            self.scene = None;
        }
        let taa = self.taa_enabled;
        let mut jitter = [0.0f32; 4];
        if taa {
            let j = self.taa.next_jitter(self.render_scale);
            // Render pixels (y down) → NDC (y up).
            jitter[0] = 2.0 * j[0] / size.0 as f32;
            jitter[1] = -2.0 * j[1] / size.1 as f32;
            self.taa.begin_frame(
                target.device,
                target.queue,
                self.format,
                crate::taa::TaaFrame {
                    camera,
                    key: crate::taa::TaaKey {
                        output: (target.width, target.height),
                        render: size,
                        fov_y: self.fov_y,
                        aspect: aspect.max(0.01),
                    },
                    jitter: j,
                },
            );
        }
        if self.forced_jitter != [0.0; 2] {
            // Evidence hook: one fixed jitter phase, raw march output (no TAA).
            jitter[0] = self.forced_jitter[0];
            jitter[1] = self.forced_jitter[1];
        }
        let forward = camera.forward();
        let right = camera.right();
        let up = camera.up();
        let light = self.lighting;
        let sun = light.sun_dir.normalize_or(Vec3::Y);
        self.follow_camera(camera.eye);
        let grid = self.resident.column_grid();
        let aspect = aspect.max(0.01);
        let tan_half = (self.fov_y * 0.5).tan();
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

        // The pre-pass proves air with the height grid only.
        let beam_on = self.beam_enabled && self.skips.height;
        let cover = self.cloud_cover();
        self.frame_sun = crate::fx::sun_on_screen(camera, &light, cover, tan_half, aspect);
        self.frame_aspect = aspect;
        // Clouds drift with the wind.
        let seconds = self.started.elapsed().as_secs_f64();
        let drift = |w: f32| ((w as f64 * 0.004 * seconds).rem_euclid(1000.0)) as f32;
        self.cloud_drift = [drift(self.weather.wind[0]), drift(self.weather.wind[1])];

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
            debug_mode: if self.step_readout {
                3
            } else if self.heatmap {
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
            residue_origin_bx: self.residue.origin_bx,
            residue_origin_bz: self.residue.origin_bz,
            far_lod: [
                box_enter * far_scale,
                proxy_start * far_scale,
                FIELD_PROXY_DITHER,
                0.0,
            ],
            weather: [
                self.weather.snow_cover.clamp(0.0, 1.0),
                self.weather.wetness.clamp(0.0, 1.0),
                cover,
                self.weather.rain.clamp(0.0, 1.0),
            ],
            weather_anim: [
                self.cloud_drift[0],
                self.cloud_drift[1],
                (seconds % 3600.0) as f32,
                if self.residue_visible { 1.0 } else { 0.0 },
            ],
            clouds: [self.fx.cloud_shadows.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
            world_max_y: self.world_max_y,
            page_mask: (self.page_len - 1) as u32,
            tiles_x: grid.tiles_x,
            tiles_z: grid.tiles_z,
            forest_rect: self.forest.unwrap_or_default(),
            forest: [if self.forest.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            beam: [
                if beam_on {
                    crate::beam::BEAM_TILE as f32
                } else {
                    0.0
                },
                size.0 as f32,
                size.1 as f32,
                self.max_trace + 32.0,
            ],
            jitter,
            macro_grid: [
                self.macro_side as f32,
                0.0,
                0.0,
                if self.macro_side > MACRO_GRID_PROVISIONAL_SIDE {
                    1.0
                } else {
                    0.0
                },
            ],
        };
        target
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        if beam_on {
            self.beam
                .ensure(target.device, crate::beam::beam_tiles(size.0, size.1));
            self.beam.dispatch(target.encoder);
        }

        // No clear on the colour targets: the pass draws a fullscreen
        // triangle and every fragment writes a colour (sky included), so a
        // clear would be pure bandwidth. Depth still clears — cheap, and it
        // keeps pixels a later pass might skip defined.
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let main = self.scene.as_ref().map_or(target.view, |s| &s.view);
        let own = self.taa.copy_view().filter(|_| taa);
        let attachments = [attachment(main), own.and_then(attachment)];
        let pipeline = if own.is_some() {
            &self.taa_pipeline
        } else {
            &self.pipeline
        };
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxel_march"),
                color_attachments: &attachments[..if own.is_some() { 2 } else { 1 }],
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
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_bind_group(1, self.beam.read_group(), &[]);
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

    /// Keeps the residue window centred on the column grid window.
    fn place_residue(&mut self) {
        let (cx, cz) = self.resident.grid_centre();
        let half = (self.residue.window_bricks() / 2) as i32;
        self.residue.move_origin(cx - half, cz - half);
    }

    /// Keep the residue plane in step with the field snapshot.
    ///
    /// A mowing pass changes a handful of 16×16 tiles: only their changed
    /// bytes inside the residue window are patched and uploaded. The window
    /// itself follows the column grid (only entering strips are rebuilt).
    /// Visibility is a uniform; it never rewrites data.
    pub fn sync_residue_tiles(
        &mut self,
        tiles: &[((i32, i32), [u8; 256])],
        generation: u64,
        visible: bool,
    ) {
        self.residue_visible = visible;
        self.place_residue();
        self.residue.sync(tiles, generation);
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

/// Fewest skip-grid columns per side [`MarchRenderer::set_view_columns`] uses.
pub const MIN_VIEW_COLUMNS: u32 = crate::upload::GPU_GRID_COLUMNS;
/// Most skip-grid columns per side (512 MiB of column words on the GPU).
pub const MAX_VIEW_COLUMNS: u32 = 8192;
/// Words per write when the whole grid is uploaded.
const WHOLE_GRID_CHUNK_WORDS: usize = 1 << 20;

/// Bytes of the column buffer for a `columns²` grid: two words per column,
/// one per 8×8 tile, then the residue window.
fn column_buffer_bytes(columns: u32) -> u64 {
    let c = u64::from(columns);
    let tiles = c / crate::skip::TILE_BRICKS as u64;
    (c * c * 2 + tiles * tiles + RESIDUE_WORDS as u64) * 4
}

/// Grid size for a view of `requested` columns: a power of two in
/// [`MIN_VIEW_COLUMNS`, `MAX_VIEW_COLUMNS`], halved while its column buffer
/// exceeds `max_bytes`.
pub(crate) fn view_grid_columns(requested: u32, max_bytes: u64) -> u32 {
    let mut columns = requested
        .clamp(MIN_VIEW_COLUMNS, MAX_VIEW_COLUMNS)
        .next_power_of_two();
    while columns > MIN_VIEW_COLUMNS && column_buffer_bytes(columns) > max_bytes {
        columns /= 2;
    }
    columns
}

/// Brick columns per side of the residue window (8192² cube columns, one
/// byte each = 64 MiB on the GPU). Residue slabs are 1/16-cube stubble,
/// invisible past ~100 m, so this is smaller than the column grid.
pub const RESIDUE_WINDOW_BRICKS: u32 = 1024;
/// Cube columns per side of the GPU residue window. Must match
/// `RESIDUE_COLS` in `shaders/march.wgsl` (a power of two).
const RESIDUE_COLS: u32 = RESIDUE_WINDOW_BRICKS * 8;
/// GPU words of the residue window (four cube columns per word).
const RESIDUE_WORDS: usize = (RESIDUE_COLS as usize * RESIDUE_COLS as usize) / 4;

/// Residue bytes (one per cube column) in a fixed toroidal window that
/// follows the column grid: cube column `(x, z)` lives at byte
/// `(z mod cols) * cols + (x mod cols)` while `[origin*8, origin*8 + cols)`
/// holds it. Moving rebuilds only the strips that entered.
struct ResidueWindow {
    /// Logical origin in bricks.
    origin_bx: i32,
    origin_bz: i32,
    /// Cube columns per side (power of two, multiple of 8).
    cols: u32,
    /// Physical bytes packed four per word, first column in the low byte.
    /// Empty until the first non-empty residue arrives (GPU starts zeroed).
    words: Vec<i32>,
    /// Word spans to upload, unordered (coalesced on take).
    spans: Vec<(usize, usize)>,
    /// Field tiles last synced (16 × 16 cube columns each). The retained
    /// snapshot doubles as the diff map for the next [`Self::sync`], so a
    /// sync clones the incoming tiles exactly once.
    tiles: std::collections::HashMap<(i32, i32), [u8; 256]>,
    generation: Option<u64>,
}

impl ResidueWindow {
    fn new(window_bricks: u32) -> Self {
        let cols = window_bricks * 8;
        debug_assert!(cols.is_power_of_two());
        Self {
            origin_bx: 0,
            origin_bz: 0,
            cols,
            words: Vec::new(),
            spans: Vec::new(),
            tiles: std::collections::HashMap::new(),
            generation: None,
        }
    }

    fn word_count(&self) -> usize {
        self.cols as usize * self.cols as usize / 4
    }

    fn window_bricks(&self) -> u32 {
        self.cols / 8
    }

    fn contains(&self, x: i32, z: i32) -> bool {
        let cx = x.wrapping_sub(self.origin_bx * 8);
        let cz = z.wrapping_sub(self.origin_bz * 8);
        cx >= 0 && cz >= 0 && (cx as u32) < self.cols && (cz as u32) < self.cols
    }

    /// Physical byte index of cube column `(x, z)` (the shader's lookup).
    fn byte_index(&self, x: i32, z: i32) -> usize {
        let m = self.cols - 1;
        ((z as u32 & m) * self.cols + (x as u32 & m)) as usize
    }

    /// Byte of cube column `(x, z)`; 0 outside the window.
    #[cfg(test)]
    fn byte(&self, x: i32, z: i32) -> u8 {
        if !self.contains(x, z) || self.words.is_empty() {
            return 0;
        }
        let i = self.byte_index(x, z);
        (self.words[i / 4] >> ((i & 3) * 8)) as u8
    }

    fn set_byte(&mut self, x: i32, z: i32, byte: u8) {
        if !self.contains(x, z) {
            return;
        }
        if self.words.is_empty() {
            if byte == 0 {
                return;
            }
            self.words = vec![0; self.word_count()];
        }
        let i = self.byte_index(x, z);
        let shift = (i & 3) * 8;
        let w = &mut self.words[i / 4];
        let next = (*w & !(0xff << shift)) | (i32::from(byte) << shift);
        if next != *w {
            *w = next;
            self.spans.push((i / 4, i / 4 + 1));
        }
    }

    /// Writes the bytes of `tile` that fall in cube rect `r` (`[x0, z0,
    /// x1, z1)`, or everywhere with `None`), skipping zeros.
    fn write_tile(&mut self, key: (i32, i32), bytes: &[u8; 256], r: Option<[i32; 4]>) {
        for (i, &byte) in bytes.iter().enumerate() {
            if byte == 0 {
                continue;
            }
            let x = key.0 * 16 + (i as i32 % 16);
            let z = key.1 * 16 + (i as i32 / 16);
            let outside = r.is_some_and(|r| x < r[0] || x >= r[2] || z < r[1] || z >= r[3]);
            if outside {
                continue;
            }
            self.set_byte(x, z, byte);
        }
    }

    /// Moves the logical window to `(origin_bx, origin_bz)` (bricks): clears
    /// the cube strips that left and refills them from the synced tiles.
    fn move_origin(&mut self, origin_bx: i32, origin_bz: i32) {
        let old = (self.origin_bx, self.origin_bz);
        let new = (origin_bx, origin_bz);
        if old == new {
            return;
        }
        let bricks = self.window_bricks();
        let rects = crate::skip::window_entering(old, new, bricks, bricks);
        self.origin_bx = origin_bx;
        self.origin_bz = origin_bz;
        if self.words.is_empty() {
            return;
        }
        let cols = self.cols;
        let rects: Vec<[i32; 4]> = rects.iter().map(|r| r.map(|v| v * 8)).collect();
        for r in &rects {
            for z in r[1]..r[3] {
                let row = (z as u32 & (cols - 1)) as usize * cols as usize;
                for (a, b) in crate::skip::wrap_runs(r[0], r[2], cols) {
                    if a == b {
                        continue;
                    }
                    // Brick-aligned runs: whole words (4 | 8).
                    let (w0, w1) = ((row + a) / 4, (row + b) / 4);
                    if self.words[w0..w1].iter().any(|&w| w != 0) {
                        self.words[w0..w1].fill(0);
                        self.spans.push((w0, w1));
                    }
                }
            }
        }
        let tiles = std::mem::take(&mut self.tiles);
        for (key, bytes) in &tiles {
            let (tx0, tz0) = (key.0 * 16, key.1 * 16);
            for r in &rects {
                if tx0 + 16 > r[0] && tx0 < r[2] && tz0 + 16 > r[1] && tz0 < r[3] {
                    self.write_tile(*key, bytes, Some(*r));
                }
            }
        }
        self.tiles = tiles;
    }

    /// Patches the window to a new field snapshot (only changed bytes).
    fn sync(&mut self, tiles: &[((i32, i32), [u8; 256])], generation: u64) {
        if self.generation == Some(generation) {
            return;
        }
        // One clone per snapshot: the incoming tiles become the retained
        // diff map; only changed or new tiles reach the byte writers.
        let incoming: std::collections::HashMap<(i32, i32), [u8; 256]> =
            tiles.iter().copied().collect();
        for (&key, &bytes) in &incoming {
            let prev = self.tiles.get(&key).copied();
            match prev {
                None => self.write_tile(key, &bytes, None),
                Some(prev) if prev == bytes => {}
                Some(prev) => {
                    for i in 0..256 {
                        if prev[i] != bytes[i] {
                            let x = key.0 * 16 + (i as i32 % 16);
                            let z = key.1 * 16 + (i as i32 / 16);
                            self.set_byte(x, z, bytes[i]);
                        }
                    }
                }
            }
        }
        let stale: Vec<((i32, i32), [u8; 256])> = self
            .tiles
            .iter()
            .filter(|(key, _)| !incoming.contains_key(*key))
            .map(|(key, bytes)| (*key, *bytes))
            .collect();
        for (key, prev) in stale {
            for (i, &byte) in prev.iter().enumerate() {
                if byte != 0 {
                    self.set_byte(
                        key.0 * 16 + (i as i32 % 16),
                        key.1 * 16 + (i as i32 / 16),
                        0,
                    );
                }
            }
        }
        self.tiles = incoming;
        self.generation = Some(generation);
    }

    fn has_dirty(&self) -> bool {
        !self.spans.is_empty()
    }

    /// Changed word spans since the last call, sorted and merged.
    fn take_spans(&mut self) -> Vec<(usize, usize)> {
        let mut spans = std::mem::take(&mut self.spans);
        spans.sort_unstable();
        let mut out: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
        for (s, e) in spans {
            match out.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => out.push((s, e)),
            }
        }
        out
    }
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

/// The march pipeline; `taa` adds the march's own colour as a second target
/// (`fs_main_taa`, see [`crate::taa`]).
fn march_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    taa: bool,
) -> wgpu::RenderPipeline {
    let target = Some(wgpu::ColorTargetState {
        format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    });
    let targets = [target.clone(), target];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if taa {
            "voxel_march_taa_pipeline"
        } else {
            "voxel_march_pipeline"
        }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(if taa { "fs_main_taa" } else { "fs_main" }),
            targets: if taa { &targets } else { &targets[..1] },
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
    })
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
    macro_words: &wgpu::Buffer,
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
            wgpu::BindGroupEntry {
                binding: 24,
                resource: macro_words.as_entire_binding(),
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
    fn residue_cols_match_shader() {
        let wgsl = include_str!("shaders/march.wgsl");
        assert!(wgsl.contains(&format!("const RESIDUE_COLS: u32 = {RESIDUE_COLS}u;")));
        assert!(RESIDUE_COLS.is_power_of_two());
    }

    /// Residue bytes of a field: tile (tx, tz) holds `tx ^ tz` (non-zero).
    fn field_tiles(t0: i32, t1: i32) -> Vec<((i32, i32), [u8; 256])> {
        let mut out = Vec::new();
        for tz in t0..t1 {
            for tx in t0..t1 {
                let mut bytes = [0u8; 256];
                for (i, b) in bytes.iter_mut().enumerate() {
                    *b = (((tx ^ tz) as u8) & 0x0f) | 0x10 | ((i % 3) as u8) << 5;
                }
                out.push(((tx, tz), bytes));
            }
        }
        out
    }

    fn expect_byte(tiles: &[((i32, i32), [u8; 256])], x: i32, z: i32) -> u8 {
        let key = (x.div_euclid(16), z.div_euclid(16));
        let i = (x.rem_euclid(16) + 16 * z.rem_euclid(16)) as usize;
        tiles.iter().find(|t| t.0 == key).map_or(0, |t| t.1[i])
    }

    /// The residue window wraps: after many moves (and a field edit) a GPU
    /// mirror patched only by the dirty spans matches the CPU words, every
    /// byte in the window reads back the field, and outside reads 0.
    #[test]
    fn residue_window_wraps() {
        let mut win = ResidueWindow::new(16); // 128² cube columns
        let mut tiles = field_tiles(-40, 40); // 1280² cubes
        let mut generation = 1;
        win.sync(&tiles, generation);
        let mut gpu = vec![0i32; win.word_count()];
        let moves = (0..30)
            .map(|i| (i * 3 - 40, 20 - i * 2))
            .chain([(-70, 50), (-69, 50)]);
        for (step, (ox, oz)) in moves.enumerate() {
            win.move_origin(ox, oz);
            if step == 10 {
                // A mowing pass inside the window.
                generation += 1;
                let x = ox * 8;
                let key = (x.div_euclid(16) + 1, (oz * 8).div_euclid(16) + 1);
                tiles.iter_mut().find(|t| t.0 == key).unwrap().1 = [0x23; 256];
                tiles.retain(|t| t.0 != (key.0 + 1, key.1));
                win.sync(&tiles, generation);
            }
            for (a, b) in win.take_spans() {
                gpu[a..b].copy_from_slice(&win.words[a..b]);
            }
            assert_eq!(gpu, win.words, "move to ({ox},{oz})");
            let (x0, z0) = (ox * 8, oz * 8);
            for z in z0 - 4..z0 + 132 {
                for x in x0 - 4..x0 + 132 {
                    let inside = x >= x0 && x < x0 + 128 && z >= z0 && z < z0 + 128;
                    let want = if inside { expect_byte(&tiles, x, z) } else { 0 };
                    assert_eq!(win.byte(x, z), want, "({x},{z}) window ({ox},{oz})");
                }
            }
        }
    }

    #[test]
    fn view_columns_round_and_clamp() {
        let big = u64::MAX;
        assert_eq!(view_grid_columns(0, big), 2048);
        assert_eq!(view_grid_columns(2048, big), 2048);
        assert_eq!(view_grid_columns(2049, big), 4096);
        assert_eq!(view_grid_columns(3000, big), 4096);
        assert_eq!(view_grid_columns(8192, big), 8192);
        assert_eq!(view_grid_columns(100_000, big), 8192);
        // The column buffer must fit one storage binding.
        assert_eq!(
            column_buffer_bytes(2048),
            (2048 * 2048 * 2 + 256 * 256) * 4 + (64 << 20)
        );
        assert_eq!(view_grid_columns(8192, column_buffer_bytes(8192)), 8192);
        assert_eq!(view_grid_columns(8192, column_buffer_bytes(8192) - 1), 4096);
        assert_eq!(view_grid_columns(8192, 128 << 20), 2048);
        // The atlas limit request covers the largest grid.
        let req = voxel_upload::required_device_limits();
        assert!(req.max_storage_buffer_binding_size >= column_buffer_bytes(MAX_VIEW_COLUMNS));
        assert!(req.max_buffer_size >= column_buffer_bytes(MAX_VIEW_COLUMNS));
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

/// Pure part of [`MarchRenderer::drain_macro_uploads`] (T2.3): the last
/// whole batch is a full snapshot that supersedes every batch queued before
/// it (the snapshot carries those changes), so the drain starts after it.
/// Returns how many leading batches to drop. Unit-tested without a GPU.
fn macro_superseded_prefix(batches: &[MacroWordBatch]) -> usize {
    // Everything strictly before the LAST whole batch is superseded by its
    // snapshot; the whole batch itself and anything newer must apply (it is
    // the only thing that (re)configures the grid side).
    batches.iter().rposition(|b| b.whole).unwrap_or(0)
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

    /// The coarse-drain plan (T2.3): only the last whole batch truncates the
    /// queue; dirty-only queues apply from the front.
    #[test]
    fn macro_drain_truncates_at_the_last_whole_batch() {
        use super::{MacroWordBatch, macro_superseded_prefix};
        let dirty = |side: u32| MacroWordBatch {
            side,
            whole: false,
            slots: vec![1],
            words: vec![5],
        };
        let whole = |side: u32| MacroWordBatch {
            side,
            whole: true,
            slots: Vec::new(),
            words: Vec::new(),
        };
        // Nothing superseded without a whole batch.
        assert_eq!(macro_superseded_prefix(&[]), 0);
        assert_eq!(macro_superseded_prefix(&[dirty(192), dirty(192)]), 0);
        // One whole at p: everything before it drops; IT AND EVERYTHING
        // AFTER it apply (the whole batch is what configures the side).
        assert_eq!(macro_superseded_prefix(&[whole(224), dirty(224)]), 0);
        assert_eq!(
            macro_superseded_prefix(&[dirty(192), whole(224), dirty(224)]),
            1
        );
        // Two side changes in one frame: only the last snapshot wins (the
        // first whole and the middle dirty batch are superseded by it).
        assert_eq!(
            macro_superseded_prefix(&[whole(192), dirty(192), whole(224)]),
            2
        );
    }
}
