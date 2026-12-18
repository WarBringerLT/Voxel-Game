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
use voxel_walkable_map::{
    FrontierOverview, OverviewImage, PlotInfo, PlotLayout, Poi, PoiKind, group_thousands,
    home_field_rects,
};

use crate::theme::{self, Glyph, Icon};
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
    /// Coarse map of the whole open world (`None`: the farm map only).
    pub frontier: Option<Arc<FrontierOverview>>,
    /// Places drawn as icons (farm and world).
    pub pois: Vec<Poi>,
}

/// Cubes between the world's north-west corner and the farm's.
fn farm_offset_cubes() -> [f32; 2] {
    [
        (voxel_walkable_map::MAP_BOUNDS_MIN[0] - voxel_walkable_map::WORLD_BOUNDS_MIN[0]) as f32,
        (voxel_walkable_map::WORLD_BOUNDS_MAX[2] - voxel_walkable_map::MAP_BOUNDS_MAX[2]) as f32,
    ]
}

/// The whole world in map pixels `[x0, y0, x1, y1]` (x0, y0 are negative).
pub fn world_rect_px() -> [f32; 4] {
    let a = world_to_map(
        voxel_walkable_map::WORLD_BOUNDS_MIN[0] as f32,
        voxel_walkable_map::WORLD_BOUNDS_MAX[2] as f32,
    );
    let b = world_to_map(
        voxel_walkable_map::WORLD_BOUNDS_MAX[0] as f32,
        voxel_walkable_map::WORLD_BOUNDS_MIN[2] as f32,
    );
    [a[0], a[1], b[0], b[1]]
}

/// Frontier-image pixel under map pixel `m`.
pub fn map_to_frontier_px(m: [f32; 2]) -> [f32; 2] {
    let k = voxel_walkable_map::OVERVIEW_CUBES_PER_PX as f32;
    let f = voxel_walkable_map::FRONTIER_CUBES_PER_PX as f32;
    let o = farm_offset_cubes();
    [(m[0] * k + o[0]) / f, (m[1] * k + o[1]) / f]
}

/// Map pixel at frontier-image pixel `f`.
pub fn frontier_px_to_map(p: [f32; 2]) -> [f32; 2] {
    let k = voxel_walkable_map::OVERVIEW_CUBES_PER_PX as f32;
    let f = voxel_walkable_map::FRONTIER_CUBES_PER_PX as f32;
    let o = farm_offset_cubes();
    [(p[0] * f - o[0]) / k, (p[1] * f - o[1]) / k]
}

impl MapData {
    /// Farm image size in map pixels.
    pub fn size(&self) -> [f32; 2] {
        [self.plots.width as f32, self.plots.height as f32]
    }

    /// Pannable area in map pixels `[x0, y0, x1, y1]`: the world when a
    /// frontier map is present, else the farm image.
    pub fn extent(&self) -> [f32; 4] {
        if self.frontier.is_some() {
            world_rect_px()
        } else {
            let s = self.size();
            [0.0, 0.0, s[0], s[1]]
        }
    }

    fn in_farm(&self, p: [f32; 2]) -> bool {
        p[0] >= 0.0
            && p[1] >= 0.0
            && (p[0] as u32) < self.plots.width
            && (p[1] as u32) < self.plots.height
    }

    /// Plot number at map pixel `p` (0 = none); frontier numbers outside
    /// the farm image.
    pub fn plot_id_at(&self, p: [f32; 2]) -> u16 {
        if self.in_farm(p) {
            return self.plots.ids[(p[1] as u32 * self.plots.width + p[0] as u32) as usize];
        }
        let Some(fr) = &self.frontier else {
            return 0;
        };
        let f = map_to_frontier_px(p);
        if f[0] < 0.0 || f[1] < 0.0 {
            return 0;
        }
        let (c, r) = (f[0] as u32, f[1] as u32);
        if c >= fr.image.width || r >= fr.image.height {
            return 0;
        }
        fr.ids[(r * fr.image.width + c) as usize]
    }

    /// Farm or frontier field `number`.
    pub fn plot_info(&self, number: u16) -> Option<&PlotInfo> {
        self.plots
            .plot(number)
            .or_else(|| self.frontier.as_ref().and_then(|f| f.plot(number)))
    }

    /// Label pixel and bounds `[x0, y0, x1, y1]` of a frontier field, in map
    /// pixels.
    fn frontier_geom(p: &PlotInfo) -> ([f32; 2], [f32; 4]) {
        let at = frontier_px_to_map([p.label_px[0] as f32 + 0.5, p.label_px[1] as f32 + 0.5]);
        let a = frontier_px_to_map([p.bounds_px[0] as f32, p.bounds_px[1] as f32]);
        let b = frontier_px_to_map([p.bounds_px[2] as f32 + 1.0, p.bounds_px[3] as f32 + 1.0]);
        (at, [a[0], a[1], b[0], b[1]])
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

    /// Total numbered field area (m²), farm and world.
    pub fn total_field_m2(&self) -> f32 {
        let farm: f32 = self.plots.plots.iter().map(|p| p.area_m2).sum();
        let world: f32 = self
            .frontier
            .as_ref()
            .map_or(0.0, |f| f.plots.iter().map(|p| p.area_m2).sum());
        farm + world
    }

    /// Number of numbered fields, farm and world.
    pub fn field_count(&self) -> usize {
        self.plots.plots.len() + self.frontier.as_ref().map_or(0, |f| f.plots.len())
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

/// Centre value meaning "not set yet" (the view centres itself).
const UNSET: f32 = -1.0e9;

/// Zoom value meaning "the default farm close-up" (resolved against the
/// loaded map, see [`MapView::effective_zoom`]).
const DEFAULT_ZOOM: f32 = 0.0;
/// Opening zoom, relative to the farm filling the view.
const OPEN_ZOOM_FARM: f32 = 2.0;

/// Full-map view state (lives in the sim; copied into snapshots).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapView {
    pub open: bool,
    /// Map pixel at the centre of the map area.
    pub centre: [f32; 2],
    /// 1 = the whole pannable area (world / farm) fits. 0 = default farm
    /// close-up (set by `toggle`).
    pub zoom: f32,
    pub hover: u16,
    pub selected: u16,
    /// 1-based index of the hovered point of interest (0 = none).
    pub hover_poi: u16,
    drag_from: Option<[f32; 2]>,
    dragged: bool,
    /// Land card button under the cursor: 0 none, 1 buy / sell.
    land_hover: bool,
    land_pressed: bool,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            open: false,
            centre: [UNSET, UNSET],
            zoom: 1.0,
            hover: 0,
            selected: 0,
            hover_poi: 0,
            drag_from: None,
            dragged: false,
            land_hover: false,
            land_pressed: false,
        }
    }
}

/// Map pixels per screen pixel that make an extent of `size` fit `rect`.
fn fit_scale(size: [f32; 2], rect: [f32; 4]) -> f32 {
    (size[0] / (rect[2] - 48.0).max(32.0)).max(size[1] / (rect[3] - 48.0).max(32.0))
}

impl MapView {
    fn map_rect(screen: (u32, u32)) -> [f32; 4] {
        [
            0.0,
            0.0,
            (screen.0 as f32 - SIDE_PANEL_W).max(64.0),
            screen.1 as f32,
        ]
    }

    /// Most zoomed-in value: the same close-up as `MAX_ZOOM` on the farm
    /// alone, whatever the extent.
    pub fn max_zoom(data: &MapData, screen: (u32, u32)) -> f32 {
        let rect = Self::map_rect(screen);
        let e = data.extent();
        let ext = fit_scale([e[2] - e[0], e[3] - e[1]], rect);
        let farm = fit_scale(data.size(), rect);
        (MAX_ZOOM * ext / farm).max(MAX_ZOOM)
    }

    /// `zoom` with the default (0) resolved to the farm close-up.
    pub fn effective_zoom(&self, data: &MapData, screen: (u32, u32)) -> f32 {
        if self.zoom > 0.0 {
            return self.zoom;
        }
        let rect = Self::map_rect(screen);
        let e = data.extent();
        let ext = fit_scale([e[2] - e[0], e[3] - e[1]], rect);
        let farm = fit_scale(data.size(), rect);
        OPEN_ZOOM_FARM * ext / farm
    }

    /// Map area (left of the side panel) for a `w × h` screen.
    pub fn transform(&self, data: &MapData, screen: (u32, u32)) -> MapTransform {
        let rect = Self::map_rect(screen);
        let e = data.extent();
        let fit = fit_scale([e[2] - e[0], e[3] - e[1]], rect);
        let centre = if self.centre[0] < UNSET * 0.5 {
            [(e[0] + e[2]) * 0.5, (e[1] + e[3]) * 0.5]
        } else {
            self.centre
        };
        MapTransform {
            rect,
            centre,
            scale: fit / self.effective_zoom(data, screen),
            rot: 0.0,
        }
    }

    pub fn toggle(&mut self, player_map_px: [f32; 2]) {
        self.open = !self.open;
        if self.open {
            // Open on the player at the farm close-up (not the whole world).
            self.zoom = DEFAULT_ZOOM;
            self.centre = player_map_px;
            self.drag_from = None;
        }
    }

    /// Mouse: wheel zooms about the cursor, drag pans, click selects.
    pub fn handle_input(&mut self, step: &StepContext<'_>, data: &MapData, screen: (u32, u32)) {
        self.zoom = self.effective_zoom(data, screen);
        let t = self.transform(data, screen);
        if self.centre[0] < UNSET * 0.5 {
            self.centre = t.centre;
        }
        let cursor = step.input.cursor_position().map(|(x, y)| [x, y]);
        self.hover = cursor
            .filter(|&c| t.contains(c))
            .map_or(0, |c| data.plot_id_at(t.to_map(c)));
        self.hover_poi = cursor
            .filter(|&c| t.contains(c))
            .and_then(|c| poi_at(data, &t, c))
            .map_or(0, |i| i as u16 + 1);
        let (_, wheel) = step.input.scroll_delta();
        if wheel != 0.0
            && let Some(c) = cursor.filter(|&c| t.contains(c))
        {
            let before = t.to_map(c);
            self.zoom = (self.zoom * 1.18f32.powf(wheel)).clamp(1.0, Self::max_zoom(data, screen));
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
        if self.centre[0] < UNSET * 0.5 {
            let e = data.extent();
            self.centre = [(e[0] + e[2]) * 0.5, (e[1] + e[3]) * 0.5];
        }
        let t = self.transform(data, screen);
        let e = data.extent();
        for k in 0..2 {
            let (lo, hi) = (e[k], e[2 + k]);
            let half_view = t.rect[2 + k] * 0.5 * t.scale;
            self.centre[k] = if half_view * 2.0 >= hi - lo {
                (lo + hi) * 0.5
            } else {
                self.centre[k].clamp(lo + half_view, hi - half_view)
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
    /// Pannable world rect in map px (x0, y0, x1, y1).
    world: [f32; 4],
    /// Frontier image w, h; farm offset in the world (cubes, x then z).
    fro: [f32; 4],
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
struct U { rect: vec4<f32>, screen: vec4<f32>, view: vec4<f32>, params: vec4<f32>, extra: vec4<f32>, owned: vec4<f32>, world: vec4<f32>, fro: vec4<f32>, }
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var img: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var ids: texture_2d<u32>;
@group(0) @binding(4) var fimg: texture_2d<f32>;
@group(0) @binding(5) var fids: texture_2d<u32>;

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

fn in_farm(m: vec2<f32>) -> bool {
    let size = vec2<f32>(u.params.w, u.extra.x);
    return !(m.x < 0.0 || m.y < 0.0 || m.x >= size.x || m.y >= size.y);
}

// Frontier pixel of a map pixel (4 cubes/px -> 32 cubes/px, farm offset).
fn to_frontier(m: vec2<f32>) -> vec2<f32> {
    return (m * 4.0 + u.fro.zw) / 32.0;
}

fn plot_id(m: vec2<f32>) -> u32 {
    if (in_farm(m)) {
        return textureLoad(ids, vec2<i32>(m), 0).r;
    }
    if (u.extra.z < 0.5) { return 0u; }
    let f = to_frontier(m);
    if (f.x < 0.0 || f.y < 0.0 || f.x >= u.fro.x || f.y >= u.fro.y) { return 0u; }
    return textureLoad(fids, vec2<i32>(f), 0).r;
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
    // Sample both images up front (uniform control flow).
    let m = to_map(in.px);
    let farm_col = textureSample(img, samp, clamp(m / size, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
    let fro_col = textureSample(fimg, samp, clamp(to_frontier(m) / max(u.fro.xy, vec2<f32>(1.0)), vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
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
    var col = vec3<f32>(0.0);
    if (in_farm(m)) {
        col = farm_col;
    } else if (u.extra.z > 0.5 && m.x >= u.world.x && m.y >= u.world.y && m.x < u.world.z && m.y < u.world.w) {
        col = fro_col;
    } else {
        return vec4<f32>(encode(vec3<f32>(0.035, 0.05, 0.035)), alpha);
    }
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
                entry(
                    4,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    5,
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
        let img_view = upload_image(
            device,
            queue,
            "map_overview",
            &data.overview.rgba,
            data.overview.width,
            data.overview.height,
        );
        let ids_view = upload_ids(
            device,
            queue,
            "map_plot_ids",
            &data.plots.ids,
            data.plots.width,
            data.plots.height,
        );
        let (fimg_view, fids_view) = match &data.frontier {
            Some(f) => (
                upload_image(
                    device,
                    queue,
                    "map_frontier",
                    &f.image.rgba,
                    f.image.width,
                    f.image.height,
                ),
                upload_ids(
                    device,
                    queue,
                    "map_frontier_ids",
                    &f.ids,
                    f.image.width,
                    f.image.height,
                ),
            ),
            None => (
                upload_image(device, queue, "map_frontier_dummy", &[0; 4], 1, 1),
                upload_ids(device, queue, "map_frontier_ids_dummy", &[0], 1, 1),
            ),
        };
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
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&fimg_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&fids_view),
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
                if data.frontier.is_some() { 1.0 } else { 0.0 },
                0.0,
            ],
            owned: data.owned_ids().map(f32::from),
            world: data.extent(),
            fro: {
                let o = farm_offset_cubes();
                data.frontier.as_ref().map_or([1.0, 1.0, o[0], o[1]], |f| {
                    [f.image.width as f32, f.image.height as f32, o[0], o[1]]
                })
            },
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

/// Uploads an RGBA8 sRGB image with a mip chain.
fn upload_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: &[u8],
    w: u32,
    h: u32,
) -> wgpu::TextureView {
    let mips = mip_chain(rgba, w, h);
    let img = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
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
    img.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Uploads a `u16` id raster.
fn upload_ids(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    ids: &[u16],
    w: u32,
    h: u32,
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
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
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(ids),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 2),
            rows_per_image: Some(h),
        },
        size,
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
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

/// Frontier field labels need this many screen pixels on their short side.
const FRONTIER_LABEL_MIN_PX: f32 = 56.0;
/// POI names are always shown below this many map px per screen px.
const POI_NAMES_SCALE: f32 = 1.8;

fn poi_style(kind: PoiKind) -> (Glyph, theme::Color) {
    match kind {
        PoiKind::Home => (Glyph::House, theme::rgb(38, 150, 140, 1.0)),
        PoiKind::PetrolStation => (Glyph::FuelPump, theme::rgb(228, 92, 40, 1.0)),
        PoiKind::SeedShop => (Glyph::Sprout, theme::rgb(76, 160, 64, 1.0)),
        PoiKind::TractorShop => (Glyph::Tractor, theme::rgb(204, 48, 42, 1.0)),
        PoiKind::AttachmentShop => (Glyph::Plough, theme::rgb(122, 96, 200, 1.0)),
        PoiKind::Garage => (Glyph::Wrench, theme::rgb(60, 124, 208, 1.0)),
        PoiKind::GrainDepot => (Glyph::Silo, theme::rgb(206, 156, 40, 1.0)),
        PoiKind::CropDepot => (Glyph::Sheaf, theme::rgb(150, 104, 56, 1.0)),
        PoiKind::Village => (Glyph::Barn, theme::rgb(172, 84, 44, 1.0)),
        PoiKind::Windpump => (Glyph::Windpump, theme::rgb(96, 116, 140, 1.0)),
        PoiKind::FrontierSilo => (Glyph::Silo, theme::rgb(230, 190, 80, 1.0)),
        PoiKind::WaterTower => (Glyph::Tower, theme::rgb(56, 148, 168, 1.0)),
        PoiKind::Landmark => (Glyph::Windpump, theme::rgb(184, 142, 72, 1.0)),
        PoiKind::Hamlet => (Glyph::House, theme::rgb(188, 112, 64, 1.0)),
    }
}

/// Round coloured badge with the white glyph of `kind` (always upright).
fn poi_badge(ui: &mut UiDraw, kind: PoiKind, at: [f32; 2], size: f32) {
    let (glyph, fill) = poi_style(kind);
    theme::badge(ui, glyph, at, size, fill);
}

/// Name tag to the right of a badge.
fn poi_label(ui: &mut UiDraw, at: [f32; 2], badge: f32, name: &str) {
    let size = 15.0;
    let w = ui.text_width(true, size, name);
    let x = at[0] + badge * 0.5 + 5.0;
    ui.rounded_rect(
        x,
        at[1] - 11.0,
        w + 12.0,
        22.0,
        6.0,
        theme::rgb(16, 22, 26, 0.85),
    );
    theme::text_left(ui, true, size, x + 6.0, at[1], name, theme::INK);
}

/// Index of the POI under screen point `c` (within the badge radius).
fn poi_at(data: &MapData, t: &MapTransform, c: [f32; 2]) -> Option<usize> {
    data.pois
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let at = t.to_screen(world_to_map(p.pos[0], p.pos[1]));
            (i, (at[0] - c[0]).hypot(at[1] - c[1]))
        })
        .filter(|&(_, d)| d <= 16.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Plot number tag centred at `at`; `w_px` / `h_px` are the plot's size on screen.
fn draw_plot_label(
    ui: &mut UiDraw,
    view: &MapView,
    p: &PlotInfo,
    at: [f32; 2],
    w_px: f32,
    h_px: f32,
) {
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
        draw_plot_label(ui, view, p, at, w_px, h_px);
    }
    // Frontier fields: only once they are big enough on screen.
    if let Some(fr) = &data.frontier {
        for p in &fr.plots {
            let (centre, b) = MapData::frontier_geom(p);
            let at = t.to_screen(centre);
            if !t.contains(at) {
                continue;
            }
            let w_px = (b[2] - b[0]) / t.scale;
            let h_px = (b[3] - b[1]) / t.scale;
            if w_px.min(h_px) < FRONTIER_LABEL_MIN_PX && view.selected != p.number {
                continue;
            }
            draw_plot_label(ui, view, p, at, w_px, h_px);
        }
    }
    // Points of interest: badge, name on hover or when zoomed in.
    let labels_always = t.scale < POI_NAMES_SCALE;
    let mut hovered = None;
    for (i, poi) in data.pois.iter().enumerate() {
        let at = t.to_screen(world_to_map(poi.pos[0], poi.pos[1]));
        if !t.contains(at) {
            continue;
        }
        let is_hover = view.hover_poi as usize == i + 1;
        let size = if is_hover { 34.0 } else { 28.0 };
        poi_badge(ui, poi.kind, at, size);
        if is_hover {
            hovered = Some((at, poi));
        } else if labels_always {
            poi_label(ui, at, size, &poi.name);
        }
    }
    if let Some((at, poi)) = hovered {
        poi_label(ui, at, 34.0, &poi.name);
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
    let bar_m = [
        1.0f32, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0,
    ]
    .into_iter()
    .find(|m| m / metres_per_screen_px > 90.0)
    .unwrap_or(2000.0);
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
        &if bar_m >= 1000.0 {
            format!("{:.0} km", bar_m / 1000.0)
        } else {
            format!("{bar_m:.0} m")
        },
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
    ui.text(
        true,
        30.0,
        px + 66.0,
        y,
        if data.frontier.is_some() {
            "WORLD MAP"
        } else {
            "FARM MAP"
        },
        gold,
    );
    y += 46.0;
    let total = data.total_field_m2();
    ui.text(
        false,
        16.0,
        px + 24.0,
        y,
        &format!(
            "{} fields · {:.2} ha of land",
            data.field_count(),
            total / 10_000.0
        ),
        text,
    );
    y += 22.0;
    let e = data.extent();
    let size = [e[2] - e[0], e[3] - e[1]];
    let px_m = voxel_walkable_map::OVERVIEW_CUBES_PER_PX as f32 * voxel_bricks::VOXEL_SIZE_M;
    ui.text(
        false,
        16.0,
        px + 24.0,
        y,
        &if size[0] * px_m >= 2000.0 {
            format!(
                "Map {:.1} × {:.1} km",
                size[0] * px_m / 1000.0,
                size[1] * px_m / 1000.0
            )
        } else {
            format!("Map {:.0} × {:.0} m", size[0] * px_m, size[1] * px_m)
        },
        dim,
    );
    y += 40.0;
    let shown = if view.selected != 0 {
        view.selected
    } else {
        view.hover
    };
    if let Some(p) = data.plot_info(shown) {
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
    // Points of interest that fall inside the circle (upright badges).
    let k = t.rect[2] / MINIMAP_D;
    let badge = 20.0 * k;
    for poi in &data.pois {
        let at = t.to_screen(world_to_map(poi.pos[0], poi.pos[1]));
        let d = (at[0] - rc[0]).hypot(at[1] - rc[1]);
        if d <= radius - badge * 0.5 - 7.0 {
            poi_badge(ui, poi.kind, at, badge);
        }
    }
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
    let label = match data.plot_info(under) {
        Some(p) => format!("Plot {} · {:.2} ha", p.number, p.hectares()),
        None if data.in_farm(t.centre) => "Yard · roads".to_string(),
        None => "Open country".to_string(),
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

// --- other players, land card (farms) ------------------------------------------------

/// Another player on the map / minimap (world cubes).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerMarker {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub name: String,
    /// Their farm's colour.
    pub colour: theme::Color,
    /// Last reported position of a player who is gone quiet.
    pub stale: bool,
}

/// Player arrow: farm colour fill, white outline.
fn player_arrow(ui: &mut UiDraw, p: [f32; 2], angle: f32, size: f32, fill: theme::Color) {
    let (s, c) = angle.sin_cos();
    let f = [s, -c];
    let r = [c, s];
    let pt = |fw: f32, rt: f32, k: f32| {
        [
            p[0] + (f[0] * fw + r[0] * rt) * size * k,
            p[1] + (f[1] * fw + r[1] * rt) * size * k,
        ]
    };
    for (k, col) in [(1.35, [1.0, 1.0, 1.0, fill[3]]), (1.0, fill)] {
        let tip = pt(1.0, 0.0, k);
        let l = pt(-0.7, -0.65, k);
        let rr = pt(-0.7, 0.65, k);
        let notch = pt(-0.3, 0.0, k);
        ui.tri(tip, l, notch, col);
        ui.tri(tip, notch, rr, col);
    }
}

/// Name under a marker: bold white on a dark plate, centred on `at`.
fn marker_label(ui: &mut UiDraw, at: [f32; 2], size: f32, text: &str, alpha: f32) {
    let w = ui.text_width(true, size, text);
    let (bw, bh) = (w + 10.0, size + 6.0);
    ui.rounded_rect(
        at[0] - bw * 0.5,
        at[1],
        bw,
        bh,
        4.0,
        [0.02, 0.03, 0.03, 0.72 * alpha],
    );
    theme::text_left(
        ui,
        true,
        size,
        at[0] - w * 0.5,
        at[1] + bh * 0.5,
        text,
        [1.0, 1.0, 1.0, alpha],
    );
}

/// Draws other players on the full map (`minimap == false`) or the
/// minimap, where off-circle players stick to the rim like the tractor.
pub fn draw_player_markers(
    ui: &mut UiDraw,
    t: &MapTransform,
    markers: &[PlayerMarker],
    minimap: bool,
) {
    let rc = t.rect_centre();
    let radius = t.rect[2] * 0.5;
    let k = if minimap { t.rect[2] / MINIMAP_D } else { 1.0 };
    for m in markers {
        let mut at = t.to_screen(world_to_map(m.pos[0], m.pos[2]));
        if minimap {
            let d = [at[0] - rc[0], at[1] - rc[1]];
            let len = d[0].hypot(d[1]);
            if len > radius - 16.0 * k {
                let s = (radius - 16.0 * k) / len;
                at = [rc[0] + d[0] * s, rc[1] + d[1] * s];
            }
        } else if !t.contains(at) {
            continue;
        }
        let (fill, alpha) = if m.stale {
            ([0.6, 0.62, 0.62, 0.75], 0.75)
        } else {
            (m.colour, 1.0)
        };
        let size = if minimap { 9.0 * k } else { 12.0 };
        player_arrow(ui, at, screen_angle(m.yaw, t), size, fill);
        let label = if m.stale {
            format!("{} (last seen)", m.name)
        } else {
            m.name.clone()
        };
        let ls = if minimap { 12.0 * k.max(0.8) } else { 14.0 };
        marker_label(ui, [at[0], at[1] + size * 1.4], ls, &label, alpha);
    }
}

/// What the land card shows for the selected field (built by the session
/// from the farm registry).
#[derive(Debug, Clone, PartialEq)]
pub struct LandInfo {
    pub field: u16,
    pub area_ha: f32,
    /// Owner farm name; `None` = for sale.
    pub owner: Option<String>,
    pub owner_colour: theme::Color,
    /// My farm owns it.
    pub mine: bool,
    /// Homestead field: never sold.
    pub permanent: bool,
    pub price_pence: i64,
    pub sell_pence: i64,
    pub can_buy: bool,
    pub can_sell: bool,
    /// Why the button is disabled.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandAction {
    Buy(u16),
    Sell(u16),
}

const LAND_CARD_H: f32 = 262.0;

/// Land card rectangle and its button, at the bottom of the side panel.
fn land_layout(screen: (u32, u32)) -> (theme::Rect, theme::Rect) {
    let (sw, sh) = (screen.0 as f32, screen.1 as f32);
    let x = sw - SIDE_PANEL_W + 16.0;
    let w = SIDE_PANEL_W - 32.0;
    let y = sh - 24.0 - 82.0 - 12.0 - LAND_CARD_H;
    (
        (x, y, w, LAND_CARD_H),
        (x + 16.0, y + LAND_CARD_H - 62.0, w - 32.0, 46.0),
    )
}

/// The land card's primary action for `info`, if it applies at all.
fn land_action(info: &LandInfo) -> Option<(LandAction, bool, &'static str)> {
    if info.permanent {
        None
    } else if info.owner.is_none() {
        Some((LandAction::Buy(info.field), info.can_buy, "Buy field"))
    } else if info.mine {
        Some((LandAction::Sell(info.field), info.can_sell, "Sell field"))
    } else {
        None
    }
}

impl MapView {
    /// Mouse for the land card (call after `handle_input`). Returns the
    /// action when its enabled button is clicked.
    pub fn land_tick(
        &mut self,
        input: &voxel_engine::input::InputState,
        screen: (u32, u32),
        info: Option<&LandInfo>,
    ) -> Option<LandAction> {
        self.land_hover = false;
        self.land_pressed = input.mouse_button_down(MouseButton::Left);
        let info = info?;
        let (action, enabled, _) = land_action(info)?;
        let (_, button) = land_layout(screen);
        let (x, y) = input.cursor_position()?;
        self.land_hover = enabled && theme::in_rect(button, x, y);
        (self.land_hover && input.mouse_button_pressed(MouseButton::Left)).then_some(action)
    }
}

/// Draws the land card over the side panel's lower half (nothing without
/// `info`).
pub fn draw_land_card(
    ui: &mut UiDraw,
    screen: (u32, u32),
    info: Option<&LandInfo>,
    view: &MapView,
) {
    let Some(info) = info else {
        return;
    };
    let (card, button) = land_layout(screen);
    let (x, y, w, _) = card;
    // Opaque backing so the field list underneath doesn't show through.
    ui.rect(
        x - 16.0,
        y - 10.0,
        SIDE_PANEL_W,
        LAND_CARD_H + 20.0,
        theme::rgb(28, 37, 42, 1.0),
    );
    theme::card(ui, card, 1.0);
    theme::accent(ui, card, 1.0, theme::GOLD);
    theme::text_left(
        ui,
        true,
        26.0,
        x + 16.0,
        y + 30.0,
        &format!("Field {}", info.field),
        theme::GOLD,
    );
    theme::text_right(
        ui,
        true,
        18.0,
        x + w - 16.0,
        y + 30.0,
        &format!("{:.2} ha", info.area_ha),
        theme::INK,
    );
    // Owner row.
    let oy = y + 68.0;
    match &info.owner {
        Some(name) => {
            ui.rounded_rect(x + 16.0, oy - 12.0, 24.0, 24.0, 6.0, [1.0, 1.0, 1.0, 0.6]);
            ui.rounded_rect(x + 18.0, oy - 10.0, 20.0, 20.0, 5.0, info.owner_colour);
            let t = theme::fit(ui, true, 18.0, name, w - 100.0);
            theme::text_left(ui, true, 18.0, x + 50.0, oy, &t, theme::INK);
            if info.mine {
                theme::pill(
                    ui,
                    (x + w - 16.0 - 54.0, oy - 11.0, 54.0, 22.0),
                    12.0,
                    "Yours",
                    theme::rgb(236, 176, 48, 1.0),
                    theme::rgb(40, 28, 4, 1.0),
                );
            }
        }
        None => {
            theme::pill(
                ui,
                (x + 16.0, oy - 12.0, 92.0, 24.0),
                14.0,
                "For sale",
                theme::rgb(58, 150, 82, 1.0),
                theme::WHITE,
            );
        }
    }
    let money = crate::farms_ui::money;
    let lines: Vec<(&str, String)> = if info.permanent {
        vec![]
    } else if info.owner.is_none() {
        vec![("Price", money(info.price_pence))]
    } else if info.mine {
        vec![("Sell value", money(info.sell_pence))]
    } else {
        vec![]
    };
    for (i, (label, value)) in lines.iter().enumerate() {
        let ly = y + 104.0 + i as f32 * 28.0;
        theme::text_left(ui, true, 16.0, x + 16.0, ly, label, theme::MUTED);
        theme::text_right(ui, true, 22.0, x + w - 16.0, ly, value, theme::GOLD);
    }
    if info.permanent {
        theme::icon(ui, Icon::Home, [x + 30.0, y + 122.0], 28.0);
        theme::text_left(
            ui,
            true,
            17.0,
            x + 52.0,
            y + 122.0,
            "Homestead — can't be sold",
            theme::INK,
        );
    } else if let Some((_, enabled, label)) = land_action(info) {
        let tone = if info.mine {
            theme::Tone::Danger
        } else {
            theme::Tone::Primary
        };
        theme::button_tone(
            ui,
            button,
            1.0,
            Some(if info.mine { Icon::Flag } else { Icon::Cart }),
            label,
            20.0,
            theme::State {
                selected: false,
                hover: view.land_hover,
                pressed: view.land_pressed,
            },
            enabled,
            tone,
        );
        if !enabled && let Some(reason) = &info.reason {
            let lines = theme::wrap(ui, false, 15.0, reason, w - 32.0);
            for (i, l) in lines.iter().take(2).enumerate() {
                theme::text_left(
                    ui,
                    false,
                    15.0,
                    x + 16.0,
                    y + 146.0 + i as f32 * 20.0,
                    l,
                    theme::WARN,
                );
            }
        }
    } else {
        theme::text_left(
            ui,
            false,
            15.0,
            x + 16.0,
            y + 122.0,
            "Owned by another farm",
            theme::MUTED,
        );
    }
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

    #[test]
    fn frontier_and_map_pixels_round_trip() {
        for p in [[0.0, 0.0], [1500.0, 900.0], [-4000.0, -3000.0]] {
            let back = frontier_px_to_map(map_to_frontier_px(p));
            assert!((back[0] - p[0]).abs() < 1e-2 && (back[1] - p[1]).abs() < 1e-2);
        }
    }

    #[test]
    fn world_rect_contains_the_farm_in_the_middle() {
        let w = world_rect_px();
        assert!(w[0] < 0.0 && w[1] < 0.0);
        let farm_far = world_to_map(
            voxel_walkable_map::MAP_BOUNDS_MAX[0] as f32,
            voxel_walkable_map::MAP_BOUNDS_MIN[2] as f32,
        );
        assert!(w[2] > farm_far[0] && w[3] > farm_far[1]);
        // The world's NW corner is the frontier image origin.
        let f = map_to_frontier_px([w[0], w[1]]);
        assert!(f[0].abs() < 1e-3 && f[1].abs() < 1e-3);
    }

    fn info(owner: Option<&str>, mine: bool, permanent: bool, can: bool) -> LandInfo {
        LandInfo {
            field: 7,
            area_ha: 1.25,
            owner: owner.map(str::to_string),
            owner_colour: [1.0; 4],
            mine,
            permanent,
            price_pence: 300_000,
            sell_pence: 270_000,
            can_buy: can,
            can_sell: can,
            reason: (!can).then(|| "Supervisors only.".to_string()),
        }
    }

    #[test]
    fn land_action_follows_ownership() {
        assert_eq!(
            land_action(&info(None, false, false, true)).map(|a| (a.0, a.1)),
            Some((LandAction::Buy(7), true))
        );
        assert_eq!(
            land_action(&info(Some("Me"), true, false, false)).map(|a| (a.0, a.1)),
            Some((LandAction::Sell(7), false))
        );
        assert!(land_action(&info(Some("Me"), true, true, true)).is_none());
        assert!(land_action(&info(Some("Them"), false, false, true)).is_none());
    }

    #[test]
    fn land_card_button_clicks_only_when_enabled() {
        use voxel_engine::input::InputCollector;
        let screen = (1600, 900);
        let (_, b) = land_layout(screen);
        let click = |at: (f32, f32)| {
            let mut c = InputCollector::default();
            c.cursor_moved(at.0, at.1);
            c.mouse_button(MouseButton::Left, true);
            c.take_tick()
        };
        let mid = (b.0 + b.2 * 0.5, b.1 + b.3 * 0.5);
        let mut v = MapView::default();
        assert_eq!(
            v.land_tick(&click(mid), screen, Some(&info(None, false, false, true))),
            Some(LandAction::Buy(7))
        );
        assert_eq!(
            v.land_tick(&click(mid), screen, Some(&info(None, false, false, false))),
            None
        );
        assert_eq!(
            v.land_tick(
                &click((10.0, 10.0)),
                screen,
                Some(&info(None, false, false, true))
            ),
            None
        );
        assert_eq!(v.land_tick(&click(mid), screen, None), None);
    }
}
