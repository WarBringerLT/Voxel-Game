const BRICK_SIZE: f32 = 8.0;
const MAX_STEPS: u32 = 512u;
/// Coarse air-skip tiles (must match `voxel_march::skip::TILE_BRICKS`).
const TILE_BRICKS: u32 = 8u;
/// Cube columns per side of the residue window (must match
/// `voxel_march::renderer::RESIDUE_COLS`; a power of two).
const RESIDUE_COLS: u32 = 8192u;
// One byte per cube, four per word; slots split over sixteen 2^18-brick parts
// (128 MiB each: the portable per-binding storage limit).
const CELLS_WORDS_PER_BRICK: u32 = 128u;
const ATLAS_PART_SHIFT: u32 = 18u;

// Layout must match Rust `FrameUniforms` (vec4-backed fields, 352 bytes).
// Colours are **linear** RGB (the swapchain is sRGB; `grade.z` asks the shader
// to encode itself when the target is a plain UNORM format).
// Primary rays use camera basis (not inv_view_proj) so NDC Y maps to look
// elevation without depending on mat4 uniform multiply conventions.
struct FrameUniforms {
    cam_forward: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sky_horizon: vec4<f32>,
    sky_zenith: vec4<f32>,
    fog_color: vec4<f32>,
    /// Direct sun radiance (rgb, linear, intensity baked in).
    sun_color: vec4<f32>,
    /// Hemispheric ambient: light from the sky dome (n.y = +1).
    ambient_sky: vec4<f32>,
    /// Hemispheric ambient: bounce from the ground (n.y = -1).
    ambient_ground: vec4<f32>,
    /// x = exposure, y = primary-ray far clip (cube units; default 8192),
    /// z = 1 when the shader must sRGB-encode,
    /// w = radians per pixel (pixel footprint for distance fades).
    grade: vec4<f32>,
    tan_half_fov_y: f32,
    aspect: f32,
    fog_start: f32,
    fog_end: f32,
    brick_count: u32,
    max_steps: u32,
    /// 0 = shaded, 1 = ray-step heatmap
    debug_mode: u32,
    /// bit0 empty-brick, bit1 height, bit2 canopy (AABB)
    skip_flags: u32,
    height_origin_bx: i32,
    height_origin_bz: i32,
    height_size_x: u32,
    height_size_z: u32,
    /// Promote to 2× when ray t ≥ enter; 0 disables LOD (WP-E08).
    lod_enter: f32,
    /// Demote to 1× when ray t < exit (`exit < enter`).
    lod_exit: f32,
    /// 0 = Cascades (default), 1 = Ray taps stub, 2 = Off (WP-E10 / SETTINGS)
    shadow_technique: u32,
    /// 0 = Off, 1 = Low, 2 = Medium, 3 = High
    shadow_quality: u32,
    /// Highest solid cube Y in the resident set.
    world_max_y: i32,
    /// Live page-table length − 1 (the table grows with the resident set).
    page_mask: u32,
    /// Coarse max-Y tiles (8 × 8 brick columns) appended after the columns.
    tiles_x: u32,
    tiles_z: u32,
    /// Cascade reach in cube units. Default is farther than the old medium cap.
    shadow_distance: f32,
    /// Fine silhouette range in cube units. 0 disables the HQ close band.
    hq_shadow_range: f32,
    /// Residue window origin (bricks); see `RESIDUE_COLS`.
    residue_origin_bx: i32,
    residue_origin_bz: i32,
    /// Far LOD: x = brick-box ring (8×) enter, y = field proxy start (both
    /// cube units, 0 = off), z = proxy start dither (fraction), w = reserved.
    far_lod: vec4<f32>,
    /// Weather (`voxel_march::SceneWeather`): x = snow cover on sky-exposed
    /// up faces 0..1, y = ground wetness 0..1, z = cloud cover 0..1,
    /// w = falling rain 0..1.
    weather: vec4<f32>,
    /// xy = cloud layer drift (sky units), z = seconds (wraps),
    /// w = 1 when residue slabs are drawn (0 hides them; data stays).
    weather_anim: vec4<f32>,
    /// Backdrop forest: the map rectangle `(x0, z0, x1, z1)` it surrounds.
    forest_rect: vec4<f32>,
    /// x = 1 when the backdrop forest is drawn.
    forest: vec4<f32>,
    /// x = cloud shadow strength 0..1, yzw reserved.
    clouds: vec4<f32>,
    /// Beam pre-pass (`cs_beam`): x = tile size in render pixels (0 = off:
    /// primary rays start at the eye), y / z = render width / height in
    /// pixels, w = distance a tile must clear to count as empty (cubes).
    beam: vec4<f32>,
    /// xy = sub-pixel jitter of primary rays (NDC; temporal upscaling),
    /// zw reserved.
    jitter: vec4<f32>,
    /// Coarse macro word grid (T2.4): x = grid side (macro blocks per
    /// edge), y / z reserved, w = 1 once a real batch has configured the
    /// grid (0 while the provisional all-empty buffer is bound). Slot
    /// validity is pinned by the CPU-side frontier invariant, so the
    /// shader reads unconditionally when w = 1.
    macro_grid: vec4<f32>,
}

/// Cloud layer height in cubes; must match `voxel_march::CLOUD_HEIGHT`.
const CLOUD_HEIGHT: f32 = 3200.0;

/// Must match `voxel_march::PROXY_SAFE_BIAS`: heightfield-safe columns store
/// `min_solid_y - PROXY_SAFE_BIAS` as their min word.
const PROXY_SAFE_BIAS: i32 = 268435456;

/// Coarse macro word for "no solid in this block" (must match
/// `voxel_stream::macros`: `i32::MIN`).
const MACRO_EMPTY: i32 = -2147483648;
/// Cubes per macro block edge (must match `voxel_stream::MACRO_BLOCK_CUBES`).
const MACRO_BLOCK_CUBES: f32 = 64.0;
/// Palette id for the coarse-gated far fill (T2.4): a stand-in shown when a
/// proxy hit has no fine summary and no resident brick below, but the coarse
/// macro word proves the block solid. Must be ≥ 1 (id 0 is air), so the fill
/// is a deterministic non-void colour; the built-in palette maps it to dirt.
const FAR_COARSE_ID: u32 = 1u;

/// T3.1: step budget for the coarse band (ring ≥ 1) of primary rays: outer
/// march iterations counted from the first `lod_scale >= 2` iteration. `0`
/// disables the budget (shadow rays and every trace that must reach `max_t`);
/// the near band keeps the full `MAX_STEPS`. A ray that exhausts its budget
/// falls through to `trace_miss` (sky) — the per-frame start dither in
/// `march_color` decorrelates the truncation noise and TAAU accumulates it.
const FAR_STEP_BUDGET: u32 = 128u;
/// T3.2: macro-cell cap for the sky-path proof. A diagonal ray at the largest
/// preset reaches ~181 cells (8192/64·√2); the cap keeps the loop bounded and
/// failing it is conservative (the ray marches as before).
const MACRO_PROOF_MAX_CELLS: u32 = 256u;

struct BrickHeader {
    pos: vec4<i32>,
    mask0: vec4<u32>,
    mask1: vec4<u32>,
    mask2: vec4<u32>,
    mask3: vec4<u32>,
    aabb_min: vec4<u32>,
    aabb_max: vec4<u32>,
}

struct TraceOut {
    /// (normal.xyz, block_id); miss ⇒ `.w < 0`.
    hit: vec4<f32>,
    steps: u32,
    /// Entry distance of the hit face along the ray (cube units); unused on miss.
    t: f32,
    /// xyz = fine cube that supplied the colour, w = LOD scale of the hit box.
    cell: vec4<i32>,
}

fn trace_miss(steps: u32, t: f32) -> TraceOut {
    return TraceOut(vec4<f32>(0.0, 0.0, 0.0, -1.0), steps, t, vec4<i32>(0, 0, 0, 1));
}

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<storage, read> page_table: array<u32>;
@group(0) @binding(2) var<storage, read> brick_headers0: array<BrickHeader>;
@group(0) @binding(21) var<storage, read> brick_headers1: array<BrickHeader>;
@group(0) @binding(22) var<storage, read> brick_headers2: array<BrickHeader>;
@group(0) @binding(23) var<storage, read> brick_headers3: array<BrickHeader>;
@group(0) @binding(3) var<storage, read> brick_cells0: array<u32>;
@group(0) @binding(6) var<storage, read> brick_cells1: array<u32>;
@group(0) @binding(7) var<storage, read> brick_cells2: array<u32>;
@group(0) @binding(8) var<storage, read> brick_cells3: array<u32>;
@group(0) @binding(9) var<storage, read> brick_cells4: array<u32>;
@group(0) @binding(10) var<storage, read> brick_cells5: array<u32>;
@group(0) @binding(11) var<storage, read> brick_cells6: array<u32>;
@group(0) @binding(12) var<storage, read> brick_cells7: array<u32>;
@group(0) @binding(13) var<storage, read> brick_cells8: array<u32>;
@group(0) @binding(14) var<storage, read> brick_cells9: array<u32>;
@group(0) @binding(15) var<storage, read> brick_cells10: array<u32>;
@group(0) @binding(16) var<storage, read> brick_cells11: array<u32>;
@group(0) @binding(17) var<storage, read> brick_cells12: array<u32>;
@group(0) @binding(18) var<storage, read> brick_cells13: array<u32>;
@group(0) @binding(19) var<storage, read> brick_cells14: array<u32>;
@group(0) @binding(20) var<storage, read> brick_cells15: array<u32>;
@group(0) @binding(4) var<storage, read> block_colors: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> column_skips: array<i32>;
/// Coarse macro word grid (T2.4): one i32 per 64×64-cube block = the
/// block's max solid world Y, `MACRO_EMPTY` where nothing stands.
@group(0) @binding(24) var<storage, read> macro_words: array<i32>;
/// Beam pre-pass result: per screen tile, the distance every primary ray of
/// the tile may skip (see `cs_beam`). Read by `fs_main` only.
@group(1) @binding(0) var beam_tex: texture_2d<f32>;
/// Written by `cs_beam` only.
@group(1) @binding(1) var beam_out: texture_storage_2d<r32float, write>;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VertexOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let pos = positions[vid];
    var out: VertexOut;
    out.clip = vec4<f32>(pos, 0.0, 1.0);
    out.uv = pos * 0.5 + vec2<f32>(0.5, 0.5);
    return out;
}

/// Must match `mix3_page` in `voxel-upload` (CPU page-table insert).
fn mix3(x: i32, y: i32, z: i32) -> u32 {
    var h = u32(x) * 0x9E3779B9u;
    h = (h ^ u32(y)) * 0xC2B2AE3Du;
    h = (h ^ u32(z)) * 0x165667B1u;
    return h ^ (h >> 16u);
}

fn brick_slot(bp: vec3<i32>) -> i32 {
    let key = mix3(bp.x, bp.y, bp.z) & frame.page_mask;
    var probe = key;
    // Must match voxel-upload MAX_PAGE_PROBES (CPU guarantees the bound).
    for (var i = 0u; i < 64u; i++) {
        let entry = page_table[probe];
        if (entry == 0u) {
            return -1;
        }
        let slot = i32(entry - 1u);
        // Read only the position (not the whole 112-byte header) per probe.
        let hp = brick_header(slot).pos;
        if (hp.x == bp.x && hp.y == bp.y && hp.z == bp.z) {
            return slot;
        }
        probe = (probe + 1u) & frame.page_mask;
    }
    return -1;
}

fn mask_word(hdr: BrickHeader, word: u32) -> u32 {
    if (word < 4u) {
        return hdr.mask0[word];
    }
    if (word < 8u) {
        return hdr.mask1[word - 4u];
    }
    if (word < 12u) {
        return hdr.mask2[word - 8u];
    }
    return hdr.mask3[word - 12u];
}

const HEADER_PART_SHIFT: u32 = 20u;

fn brick_header(slot: i32) -> BrickHeader {
    let part = u32(slot) >> HEADER_PART_SHIFT;
    let local = u32(slot) & ((1u << HEADER_PART_SHIFT) - 1u);
    switch (part) {
        case 0u: { return brick_headers0[local]; }
        case 1u: { return brick_headers1[local]; }
        case 2u: { return brick_headers2[local]; }
        default: { return brick_headers3[local]; }
    }
}

fn mask_get(hdr: BrickHeader, index: u32) -> bool {
    let word = index >> 5u;
    let bit = index & 31u;
    let w = mask_word(hdr, word);
    return ((w >> bit) & 1u) == 1u;
}

fn cell_id(slot: i32, index: u32) -> u32 {
    let part = u32(slot) >> ATLAS_PART_SHIFT;
    let local = u32(slot) & ((1u << ATLAS_PART_SHIFT) - 1u);
    let word = local * CELLS_WORDS_PER_BRICK + (index >> 2u);
    var packed: u32;
    switch (part) {
        case 0u: { packed = brick_cells0[word]; }
        case 1u: { packed = brick_cells1[word]; }
        case 2u: { packed = brick_cells2[word]; }
        case 3u: { packed = brick_cells3[word]; }
        case 4u: { packed = brick_cells4[word]; }
        case 5u: { packed = brick_cells5[word]; }
        case 6u: { packed = brick_cells6[word]; }
        case 7u: { packed = brick_cells7[word]; }
        case 8u: { packed = brick_cells8[word]; }
        case 9u: { packed = brick_cells9[word]; }
        case 10u: { packed = brick_cells10[word]; }
        case 11u: { packed = brick_cells11[word]; }
        case 12u: { packed = brick_cells12[word]; }
        case 13u: { packed = brick_cells13[word]; }
        case 14u: { packed = brick_cells14[word]; }
        default: { packed = brick_cells15[word]; }
    }
    return (packed >> ((index & 3u) * 8u)) & 0xFFu;
}

fn floor_brick(p: vec3<f32>) -> vec3<i32> {
    return vec3<i32>(i32(floor(p.x / BRICK_SIZE)), i32(floor(p.y / BRICK_SIZE)), i32(floor(p.z / BRICK_SIZE)));
}

fn dir_sign(d: vec3<f32>) -> vec3<i32> {
    return vec3<i32>(
        select(-1, 1, d.x > 0.0),
        select(-1, 1, d.y > 0.0),
        select(-1, 1, d.z > 0.0),
    );
}

fn t_max_brick(origin: f32, dir: f32, brick: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    let brick_f = f32(brick);
    let next = select(brick_f * BRICK_SIZE, (brick_f + 1.0) * BRICK_SIZE, dir > 0.0);
    return (next - origin) / dir;
}

fn t_delta_brick(dir: f32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    return abs(BRICK_SIZE / dir);
}

fn t_max_voxel_scaled(origin: f32, dir: f32, voxel: i32, scale: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    let vf = f32(voxel);
    let next = select(vf, vf + f32(scale), dir > 0.0);
    return (next - origin) / dir;
}

fn t_delta_voxel_scaled(dir: f32, scale: i32) -> f32 {
    if (abs(dir) < 1e-8) {
        return 1e30;
    }
    return abs(f32(scale) / dir);
}

fn snap_voxel(v: i32, scale: i32) -> i32 {
    // Floor-divide toward −∞ for negative world cubes.
    if (v >= 0) {
        return (v / scale) * scale;
    }
    return ((v - scale + 1) / scale) * scale;
}

/// Ring 3 (8×, one box per brick) on top of [`select_lod_near`].
fn select_lod(prev: i32, distance: f32) -> i32 {
    let enter3 = frame.far_lod.x;
    if (enter3 > 0.0 && frame.lod_enter > 0.0) {
        let d = max(distance, 0.0);
        if (d >= enter3 || (prev == 8 && d >= enter3 * 0.85)) {
            return 8;
        }
    }
    return select_lod_near(min(prev, 4), distance);
}

fn select_lod_near(prev: i32, distance: f32) -> i32 {
    if (frame.lod_enter <= 0.0) {
        return 1;
    }
    let d = max(distance, 0.0);
    let enter2 = frame.lod_enter * 2.0;
    let exit2 = frame.lod_exit * 2.0;
    // Ring 0 (1×) → ring 1 (2×) → ring 2 (4×) with hysteresis.
    // WGSL `select(f, t, cond)` returns `t` when `cond` holds; written as
    // plain branches so the rings read like `lod::select_lod` on the CPU.
    if (prev == 1 && d >= frame.lod_enter) {
        if (d >= enter2) {
            return 4;
        }
        return 2;
    }
    if (prev == 2) {
        if (d >= enter2) {
            return 4;
        }
        if (d < frame.lod_exit) {
            return 1;
        }
        return 2;
    }
    if (prev == 4) {
        if (d < exit2) {
            if (d < frame.lod_exit) {
                return 1;
            }
            return 2;
        }
        return 4;
    }
    return prev;
}

fn sample_virtual_cell(slot: i32, hdr: BrickHeader, base: vec3<i32>, voxel: vec3<i32>, scale: i32) -> vec4<f32> {
    // Highest solid fine cell wins so LOD surfaces keep grass_top (not dirt
    // below). Scans the occupancy mask `scale` bits at a time (one x-row per
    // read) instead of testing scale³ cells one by one.
    let local = voxel - base;
    if (scale == 1) {
        let index = u32(local.x) + u32(local.z) * 8u + u32(local.y) * 64u;
        if (mask_get(hdr, index)) {
            let bid = cell_id(slot, index);
            if (bid != 0u) {
                return vec4<f32>(vec3<f32>(voxel), f32(bid));
            }
        }
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    // Coverage test per layer: a coarse cell only "stands" on a layer that is
    // at least ¼ solid, so sparse tufts / flowers don't balloon into 2–4×
    // blocks at the ring edge (they're sub-pixel there anyway).
    let row_bits = (1u << u32(scale)) - 1u;
    let need = u32(scale * scale) / 4u;
    for (var dy = scale - 1; dy >= 0; dy--) {
        let y = local.y + dy;
        if (y < 0 || y >= 8) {
            continue;
        }
        var count = 0u;
        var pick = vec3<i32>(-1, -1, -1);
        for (var dz = 0; dz < scale; dz++) {
            let z = local.z + dz;
            if (z < 0 || z >= 8) {
                continue;
            }
            let w = mask_word(hdr, u32(y * 2 + (z >> 2u)));
            let bits = (w >> u32((z & 3) * 8 + local.x)) & row_bits;
            count += countOneBits(bits);
            if (bits != 0u && pick.x < 0) {
                pick = vec3<i32>(local.x + i32(firstTrailingBit(bits)), y, z);
            }
        }
        if (count > 0u) {
            let index = u32(pick.x) + u32(pick.z) * 8u + u32(pick.y) * 64u;
            let bid = cell_id(slot, index);
            // Field crops are thin stems on a pitch grid, so a layer is
            // always sparse; they still stand or a growing field reads as
            // bare soil with green specks between the fine ring and the far
            // proxy. The hit box stays the tight stem AABB (`cell_bounds`),
            // so stems keep their real width and look the same on both
            // sides of the ring edge (a widened 4× box read as fat blocks).
            if (bid != 0u && (count >= need || is_crop_block(bid))) {
                return vec4<f32>(vec3<f32>(base + pick), f32(bid));
            }
        }
    }
    return vec4<f32>(0.0, 0.0, 0.0, -1.0);
}

struct CellBounds {
    lo: vec3<f32>,
    hi: vec3<f32>,
}

/// Local-cube AABB (exclusive hi) of the solid cubes in a coarse cell at or
/// below layer `top_y` (world Y of the chosen surface cube).
fn cell_bounds(hdr: BrickHeader, base: vec3<i32>, voxel: vec3<i32>, scale: i32, top_y: i32) -> CellBounds {
    let local = voxel - base;
    let row_bits = (1u << u32(scale)) - 1u;
    var lo = vec3<i32>(8, 8, 8);
    var hi = vec3<i32>(-1, -1, -1);
    let top = min(top_y - base.y, local.y + scale - 1);
    for (var y = local.y; y <= top; y++) {
        for (var dz = 0; dz < scale; dz++) {
            let z = local.z + dz;
            let w = mask_word(hdr, u32(y * 2 + (z >> 2u)));
            let bits = (w >> u32((z & 3) * 8 + local.x)) & row_bits;
            if (bits != 0u) {
                lo = min(lo, vec3<i32>(local.x + i32(firstTrailingBit(bits)), y, z));
                hi = max(hi, vec3<i32>(local.x + i32(firstLeadingBit(bits)), y, z));
            }
        }
    }
    if (hi.x < 0) {
        lo = local;
        hi = local + vec3<i32>(scale - 1);
    }
    hi.y = top;
    return CellBounds(vec3<f32>(lo), vec3<f32>(hi + vec3<i32>(1)));
}

fn smallest_axis(t: vec3<f32>) -> i32 {
    if (t.x < t.y) {
        if (t.x < t.z) {
            return 0;
        }
        return 2;
    }
    if (t.y < t.z) {
        return 1;
    }
    return 2;
}

fn skip_empty() -> bool {
    return (frame.skip_flags & 1u) != 0u;
}

fn skip_height() -> bool {
    return (frame.skip_flags & 2u) != 0u;
}

fn skip_canopy() -> bool {
    return (frame.skip_flags & 4u) != 0u;
}

/// Residue byte of cube column (x, z). The residue window sits after the
/// skip words: a toroidal `RESIDUE_COLS²` byte plane, cube column (x, z) at
/// `(z mod RESIDUE_COLS) * RESIDUE_COLS + (x mod RESIDUE_COLS)` while inside
/// the logical window at `residue_origin * 8`.
fn residue_byte(x: i32, z: i32) -> u32 {
    if (frame.weather_anim.w < 0.5) {
        return 0u;
    }
    let cx = x - frame.residue_origin_bx * 8;
    let cz = z - frame.residue_origin_bz * 8;
    if (cx < 0 || cz < 0 || cx >= i32(RESIDUE_COLS) || cz >= i32(RESIDUE_COLS)) {
        return 0u;
    }
    let m = RESIDUE_COLS - 1u;
    let i = (bitcast<u32>(z) & m) * RESIDUE_COLS + (bitcast<u32>(x) & m);
    let base = frame.height_size_x * frame.height_size_z * 2u + frame.tiles_x * frame.tiles_z;
    let word = u32(column_skips[base + i / 4u]);
    return (word >> ((i & 3u) * 8u)) & 255u;
}

fn residue_shown() -> bool {
    // Snow cover hides the slab. The byte is unchanged.
    return frame.weather_anim.w > 0.5 && frame.weather.x < 0.05;
}

/// Slab height in cubes: amount 1..3 → about 1/16, 2/16, 3/16, with a
/// small deterministic jitter that stays inside the surface cube.
fn residue_slab_h(byte: u32, x: i32, z: i32) -> f32 {
    let amount = (byte >> 4u) & 3u;
    if (amount == 0u) {
        return 0.0;
    }
    var n = bitcast<u32>(x) * 0x9E3779B1u ^ bitcast<u32>(z) * 0x85EBCA6Bu ^ 0x51ED5EEDu * 0xC2B2AE35u;
    n ^= n >> 16u;
    n *= 0x7FEB352Du;
    n ^= n >> 15u;
    n *= 0x846CA68Bu;
    n ^= n >> 16u;
    let h01 = f32(n) / 4294967295.0;
    let base = f32(amount) / 16.0;
    return clamp(base + (h01 - 0.5) * (0.5 / 16.0), 1.0 / 32.0, 3.5 / 16.0);
}

/// Euclidean `v mod n` (`voxel_march::skip::wrap_index`).
fn wrap_index(v: i32, n: u32) -> u32 {
    let m = v % i32(n);
    return u32(select(m, m + i32(n), m < 0));
}

/// Column skip words of brick column (bx, bz). The grid is a toroidal
/// window: physical slot `(bx mod size_x, bz mod size_z)`, valid while the
/// column lies in the logical rect `[height_origin, height_origin + size)`.
fn column_at(bx: i32, bz: i32) -> vec2<i32> {
    if (!column_in_grid(bx, bz)) {
        return vec2<i32>(2147483647, -2147483648);
    }
    let px = wrap_index(bx, frame.height_size_x);
    let pz = wrap_index(bz, frame.height_size_z);
    let idx = (pz * frame.height_size_x + px) * 2u;
    return vec2<i32>(column_skips[idx], column_skips[idx + 1u]);
}

/// Coarse macro word (T2.4) of the 64×64-cube block containing world XZ.
/// Toroidal window: slot = (kx mod side)·side + (kz mod side), matching
/// `voxel_stream::macros::slot_of`. The CPU pins (frontier invariant) that
/// query and resident blocks never alias, so the read is unconditional;
/// `frame.macro_grid.w` gates the whole tier off (provisional / no channel).
fn macro_word_at(pos_xz: vec2<f32>) -> i32 {
    let side = i32(frame.macro_grid.x);
    if (frame.macro_grid.w < 0.5 || side <= 0) {
        return MACRO_EMPTY;
    }
    let n = u32(side);
    let kx = i32(floor(pos_xz.x / MACRO_BLOCK_CUBES));
    let kz = i32(floor(pos_xz.y / MACRO_BLOCK_CUBES));
    let slot = u32(wrap_index(kx, n)) * n + u32(wrap_index(kz, n));
    // Defensive: an out-of-range storage read returns 0 (a valid low word),
    // never the empty sentinel, so clamp to a conservative miss.
    if (slot >= n * n) {
        return MACRO_EMPTY;
    }
    return macro_words[slot];
}

fn aabb_empty(hdr: BrickHeader) -> bool {
    return hdr.aabb_max.x < hdr.aabb_min.x
        || hdr.aabb_max.y < hdr.aabb_min.y
        || hdr.aabb_max.z < hdr.aabb_min.z;
}

fn slab_axis(o: f32, d: f32, mn: f32, mx: f32, t0: ptr<function, f32>, t1: ptr<function, f32>) -> bool {
    if (abs(d) < 1e-8) {
        return o >= mn && o <= mx;
    }
    let inv = 1.0 / d;
    var a = (mn - o) * inv;
    var b = (mx - o) * inv;
    if (a > b) {
        let tmp = a;
        a = b;
        b = tmp;
    }
    *t0 = max(*t0, a);
    *t1 = min(*t1, b);
    return *t0 <= *t1;
}

fn ray_aabb_enter(
    origin: vec3<f32>,
    dir: vec3<f32>,
    bmin: vec3<f32>,
    bmax: vec3<f32>,
    t_min: f32,
) -> f32 {
    var t0 = t_min;
    var t1 = 1e30;
    if (!slab_axis(origin.x, dir.x, bmin.x, bmax.x, &t0, &t1)) {
        return -1.0;
    }
    if (!slab_axis(origin.y, dir.y, bmin.y, bmax.y, &t0, &t1)) {
        return -1.0;
    }
    if (!slab_axis(origin.z, dir.z, bmin.z, bmax.z, &t0, &t1)) {
        return -1.0;
    }
    if (t1 < t_min) {
        return -1.0;
    }
    return max(t0, t_min);
}

/// Returns hit as (normal.xyz, block_id) in `.hit` and distance in `.t`. Miss ⇒ `.hit.w < 0`.
fn march_brick(
    origin: vec3<f32>,
    dir: vec3<f32>,
    slot: i32,
    hdr: BrickHeader,
    start_t: f32,
    scale: i32,
    steps: ptr<function, u32>,
) -> TraceOut {
    var t = max(start_t, 0.0);
    var pos = origin + dir * t;
    var voxel = vec3<i32>(
        snap_voxel(i32(floor(pos.x)), scale),
        snap_voxel(i32(floor(pos.y)), scale),
        snap_voxel(i32(floor(pos.z)), scale),
    );
    let bp = hdr.pos.xyz;
    let base = bp * i32(BRICK_SIZE);
    let max_corner = i32(BRICK_SIZE) - scale;
    voxel = clamp(voxel, base, base + vec3<i32>(max_corner, max_corner, max_corner));
    let step = dir_sign(dir) * scale;
    var t_max = vec3<f32>(
        t_max_voxel_scaled(origin.x, dir.x, voxel.x, scale),
        t_max_voxel_scaled(origin.y, dir.y, voxel.y, scale),
        t_max_voxel_scaled(origin.z, dir.z, voxel.z, scale),
    );
    let t_delta = vec3<f32>(
        t_delta_voxel_scaled(dir.x, scale),
        t_delta_voxel_scaled(dir.y, scale),
        t_delta_voxel_scaled(dir.z, scale),
    );

    let max_iters = 64u / max(u32(scale), 1u);
    for (var i = 0u; i < max_iters; i++) {
        *steps = *steps + 1u;
        let local = voxel - base;
        if (local.x < 0 || local.y < 0 || local.z < 0
            || local.x + scale > i32(BRICK_SIZE)
            || local.y + scale > i32(BRICK_SIZE)
            || local.z + scale > i32(BRICK_SIZE)) {
            break;
        }
        let sample = sample_virtual_cell(slot, hdr, base, voxel, scale);
        if (sample.w >= 0.0) {
            // Residue slab: a thin sheet at the bottom of the surface cube.
            // Empty columns skip the slab test. A miss continues the march
            // so stubs and soil stay visible.
            if (residue_shown()) {
                let byte = residue_byte(voxel.x, voxel.z);
                let amount = (byte >> 4u) & 3u;
                if (amount != 0u) {
                    let ground = column_at(
                        i32(floor(f32(voxel.x) / BRICK_SIZE)),
                        i32(floor(f32(voxel.z) / BRICK_SIZE)),
                    ).y;
                    let slab_h = residue_slab_h(byte, voxel.x, voxel.z);
                    let surface = voxel.y == ground + 1 || (scale > 1 && voxel.y <= ground + 1 && voxel.y + scale > ground + 1);
                    if (slab_h > 0.0 && surface) {
                        let smin = vec3<f32>(f32(voxel.x), f32(ground + 1), f32(voxel.z));
                        let ssize = vec3<f32>(f32(scale), slab_h, f32(scale));
                        let shit = box_hit(origin, dir, smin, ssize);
                        if (shit.w > -0.5 && shit.y >= start_t - 1e-3) {
                            let face = box_entry(origin, dir, smin, ssize);
                            return TraceOut(
                                vec4<f32>(face.xyz, 52.0),
                                *steps,
                                max(face.w, start_t),
                                vec4<i32>(voxel.x, ground + 1, voxel.z, scale),
                            );
                        }
                    }
                }
            }
            // The occupancy cube of a bare slab is air for the rest of the ray.
            if (u32(sample.w) == 52u) {
                let axis_skip = smallest_axis(t_max);
                if (axis_skip == 0) {
                    voxel.x += step.x;
                    t = t_max.x;
                    t_max.x += t_delta.x;
                } else if (axis_skip == 1) {
                    voxel.y += step.y;
                    t = t_max.y;
                    t_max.y += t_delta.y;
                } else {
                    voxel.z += step.z;
                    t = t_max.z;
                    t_max.z += t_delta.z;
                }
                continue;
            }
            // Hit box = virtual cube with its top clipped to the highest solid
            // fine cube inside it, so coarse rings keep the true ground height
            // (no 1–3 cube step + shadow band at each LOD ring boundary).
            var bmin = vec3<f32>(voxel);
            var bsize = vec3<f32>(f32(scale), sample.y + 1.0 - f32(voxel.y), f32(scale));
            if (scale > 1) {
                // Tight box on every side, not just the top: a 2–4× cell's
                // side face otherwise floats up to 3 cubes in front of a
                // wall, so windows / trim read from the wrong cube (lost at
                // 4×, checkerboarded at 2×).
                let tight = cell_bounds(hdr, base, voxel, scale, i32(sample.y));
                bmin = vec3<f32>(base) + tight.lo;
                bsize = tight.hi - tight.lo;
            }
            var entry = box_hit(origin, dir, bmin, bsize);
            if (entry.w > -0.5) {
                if (entry.y < start_t - 1e-3) {
                    // Ray began inside this box (height-plane jump / ring change):
                    // it came down from above, so shade it as the top face.
                    entry = vec4<f32>(0.0, 1.0, 0.0, start_t);
                    if (dir.y > 0.0) {
                        entry.y = -1.0;
                    }
                    return TraceOut(
                        vec4<f32>(entry.x, entry.y, entry.z, sample.w),
                        *steps,
                        start_t,
                        vec4<i32>(i32(sample.x), i32(sample.y), i32(sample.z), scale),
                    );
                }
                let face = box_entry(origin, dir, bmin, bsize);
                return TraceOut(
                    vec4<f32>(face.xyz, sample.w),
                    *steps,
                    max(face.w, start_t),
                    vec4<i32>(i32(sample.x), i32(sample.y), i32(sample.z), scale),
                );
            }
        }
        let axis = smallest_axis(t_max);
        if (axis == 0) {
            voxel.x += step.x;
            t = t_max.x;
            t_max.x += t_delta.x;
        } else if (axis == 1) {
            voxel.y += step.y;
            t = t_max.y;
            t_max.y += t_delta.y;
        } else {
            voxel.z += step.z;
            t = t_max.z;
            t_max.z += t_delta.z;
        }
    }
    return trace_miss(*steps, t);
}

fn safe_inv(dir: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        select(1.0 / dir.x, 1e30, abs(dir.x) < 1e-8),
        select(1.0 / dir.y, 1e30, abs(dir.y) < 1e-8),
        select(1.0 / dir.z, 1e30, abs(dir.z) < 1e-8),
    );
}

/// Slab test: x = 1 when the ray meets the box at t ≥ 0 (else w = -1),
/// y = t_near, z = t_far.
fn box_hit(origin: vec3<f32>, dir: vec3<f32>, bmin: vec3<f32>, size: vec3<f32>) -> vec4<f32> {
    let inv = safe_inv(dir);
    let t0 = (bmin - origin) * inv;
    let t1 = (bmin + size - origin) * inv;
    let tn = min(t0, t1);
    let tf = max(t0, t1);
    let t_near = max(max(tn.x, tn.y), tn.z);
    let t_far = min(min(tf.x, tf.y), tf.z);
    if (t_near > t_far || t_far < 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    return vec4<f32>(1.0, t_near, t_far, 1.0);
}

/// Ray / axis-aligned box entry: xyz = outward normal of the entered face,
/// w = entry distance. Exact for any LOD scale (box = virtual cube).
fn box_entry(origin: vec3<f32>, dir: vec3<f32>, bmin: vec3<f32>, size: vec3<f32>) -> vec4<f32> {
    let inv = safe_inv(dir);
    let t0 = (bmin - origin) * inv;
    let t1 = (bmin + size - origin) * inv;
    let tn = min(t0, t1);
    var n = vec3<f32>(0.0, 0.0, 0.0);
    var t = tn.x;
    if (tn.x >= tn.y && tn.x >= tn.z) {
        n.x = -sign(dir.x);
    } else if (tn.y >= tn.z) {
        n.y = -sign(dir.y);
        t = tn.y;
    } else {
        n.z = -sign(dir.z);
        t = tn.z;
    }
    if (dot(n, n) < 0.5) {
        n = vec3<f32>(0.0, 1.0, 0.0);
    }
    return vec4<f32>(n, t);
}

fn reinit_brick_dda(
    origin: vec3<f32>,
    dir: vec3<f32>,
    t: f32,
) -> vec3<i32> {
    let pos = origin + dir * t;
    return floor_brick(pos);
}

fn column_in_grid(bx: i32, bz: i32) -> bool {
    let ix = bx - frame.height_origin_bx;
    let iz = bz - frame.height_origin_bz;
    return ix >= 0 && iz >= 0 && u32(ix) < frame.height_size_x && u32(iz) < frame.height_size_z;
}

/// Exit `t` of the coarse tile under `brick` when the ray stays above the
/// tile's max solid Y across it; otherwise `t` (no skip).
fn tile_skip_t(origin: vec3<f32>, dir: vec3<f32>, brick: vec3<i32>, t: f32) -> f32 {
    // Origin and size are tile multiples, so a tile is wholly in or out of
    // the logical rect and never straddles the wrap seam.
    if (!column_in_grid(brick.x, brick.z)) {
        return t;
    }
    let px = wrap_index(brick.x, frame.height_size_x);
    let pz = wrap_index(brick.z, frame.height_size_z);
    let tx = px / TILE_BRICKS;
    let tz = pz / TILE_BRICKS;
    let base = frame.height_size_x * frame.height_size_z * 2u;
    let top = f32(column_skips[base + tz * frame.tiles_x + tx]) + 1.0;
    let tile_bricks_f = f32(TILE_BRICKS);
    let tile_cubes = tile_bricks_f * BRICK_SIZE;
    // World bounds from the absolute tile (`px mod TILE == bx mod TILE`).
    let x0 = f32(brick.x - i32(px % TILE_BRICKS)) * BRICK_SIZE;
    let z0 = f32(brick.z - i32(pz % TILE_BRICKS)) * BRICK_SIZE;
    var t_exit = 1e30;
    if (abs(dir.x) > 1e-8) {
        let xe = select(x0, x0 + tile_cubes, dir.x > 0.0);
        t_exit = min(t_exit, (xe - origin.x) / dir.x);
    }
    if (abs(dir.z) > 1e-8) {
        let ze = select(z0, z0 + tile_cubes, dir.z > 0.0);
        t_exit = min(t_exit, (ze - origin.z) / dir.z);
    }
    if (t_exit >= 1e29 || t_exit <= t + 1e-3) {
        return t;
    }
    let y0 = origin.y + dir.y * t;
    let y1 = origin.y + dir.y * t_exit;
    if (min(y0, y1) > top) {
        return t_exit + 1e-3;
    }
    return t;
}

fn column_above_terrain(brick: vec3<i32>, col: vec2<i32>) -> bool {
    // Empty column (min > max) or brick Y above column max solid brick.
    if (col.x > col.y) {
        return true;
    }
    let max_by = i32(floor(f32(col.y) / BRICK_SIZE));
    return brick.y > max_by;
}

/// XZ slab hit against the resident height grid, relative to the current `t`.
/// Returns (t_enter, t_exit) in ray parameter space from the current point
/// (`t_enter`/`t_exit` are offsets along the ray from `t`, not absolute). Miss
/// ⇒ `t_enter > t_exit`.
fn height_grid_xz_interval(origin: vec3<f32>, dir: vec3<f32>, t: f32) -> vec2<f32> {
    let xmin = f32(frame.height_origin_bx) * BRICK_SIZE;
    let xmax = f32(frame.height_origin_bx + i32(frame.height_size_x)) * BRICK_SIZE;
    let zmin = f32(frame.height_origin_bz) * BRICK_SIZE;
    let zmax = f32(frame.height_origin_bz + i32(frame.height_size_z)) * BRICK_SIZE;
    let ox = origin.x + dir.x * t;
    let oz = origin.z + dir.z * t;
    var t0 = 0.0;
    var t1 = 1e30;
    if (abs(dir.x) < 1e-8) {
        if (ox < xmin || ox > xmax) {
            return vec2<f32>(1.0, 0.0);
        }
    } else {
        let inv = 1.0 / dir.x;
        var a = (xmin - ox) * inv;
        var b = (xmax - ox) * inv;
        if (a > b) {
            let tmp = a;
            a = b;
            b = tmp;
        }
        t0 = max(t0, a);
        t1 = min(t1, b);
        if (t0 > t1) {
            return vec2<f32>(1.0, 0.0);
        }
    }
    if (abs(dir.z) < 1e-8) {
        if (oz < zmin || oz > zmax) {
            return vec2<f32>(1.0, 0.0);
        }
    } else {
        let inv = 1.0 / dir.z;
        var a = (zmin - oz) * inv;
        var b = (zmax - oz) * inv;
        if (a > b) {
            let tmp = a;
            a = b;
            b = tmp;
        }
        t0 = max(t0, a);
        t1 = min(t1, b);
        if (t0 > t1) {
            return vec2<f32>(1.0, 0.0);
        }
    }
    return vec2<f32>(t0, t1);
}

fn ray_may_enter_height_grid_xz(origin: vec3<f32>, dir: vec3<f32>, t: f32) -> bool {
    let iv = height_grid_xz_interval(origin, dir, t);
    return iv.y >= 0.0 && iv.x <= iv.y;
}

/// `max_steps` caps brick steps, `max_t` caps distance (cube units).
// ---------------------------------------------------------------------------
// Far LOD: ring 3 brick boxes + field canopy proxy (docs/research/FAR_LOD.md)
// ---------------------------------------------------------------------------

fn proxy_safe(col: vec2<i32>) -> bool {
    return col.x <= col.y && col.x < -(PROXY_SAFE_BIAS / 2);
}

/// Per-column proxy start: jittered so the switch line has no straight edge.
fn proxy_start(bx: i32, bz: i32) -> f32 {
    let h = f32(mix3(bx, 7919, bz) & 1023u) / 1023.0;
    return frame.far_lod.y * (1.0 + frame.far_lod.z * (h * 2.0 - 1.0));
}

/// Outward normal of the brick-column face the point `p` lies on (the one
/// it is closest to on the side the ray comes from).
fn column_side_normal(p: vec3<f32>, dir: vec3<f32>, bx: i32, bz: i32) -> vec3<f32> {
    let x0 = f32(bx) * BRICK_SIZE;
    let z0 = f32(bz) * BRICK_SIZE;
    let dx = select(p.x - x0, x0 + BRICK_SIZE - p.x, dir.x < 0.0);
    let dz = select(p.z - z0, z0 + BRICK_SIZE - p.z, dir.z < 0.0);
    if (abs(dir.x) > 1e-6 && (dx <= dz || abs(dir.z) <= 1e-6)) {
        return vec3<f32>(-sign(dir.x), 0.0, 0.0);
    }
    if (abs(dir.z) > 1e-6) {
        return vec3<f32>(0.0, 0.0, -sign(dir.z));
    }
    return vec3<f32>(0.0, 1.0, 0.0);
}

/// Proxy hit: `cell` = (bx, column top Y, bz, 0); scale 0 marks the proxy.
fn proxy_out(n: vec3<f32>, steps: u32, t: f32, bx: i32, top_y: i32, bz: i32) -> TraceOut {
    return TraceOut(vec4<f32>(n, 1.0), steps, t, vec4<i32>(bx, top_y, bz, 0));
}

/// Ring 3: the brick's tight solid AABB is the hit box. Sparse bricks
/// (fewer than 16 solid cubes) are see-through, like ring 2's ¼ rule.
fn brick_box_hit(origin: vec3<f32>, dir: vec3<f32>, hdr: BrickHeader, t: f32, steps: u32) -> TraceOut {
    var solid = 0u;
    solid += countOneBits(hdr.mask0.x) + countOneBits(hdr.mask0.y) + countOneBits(hdr.mask0.z) + countOneBits(hdr.mask0.w);
    solid += countOneBits(hdr.mask1.x) + countOneBits(hdr.mask1.y) + countOneBits(hdr.mask1.z) + countOneBits(hdr.mask1.w);
    solid += countOneBits(hdr.mask2.x) + countOneBits(hdr.mask2.y) + countOneBits(hdr.mask2.z) + countOneBits(hdr.mask2.w);
    solid += countOneBits(hdr.mask3.x) + countOneBits(hdr.mask3.y) + countOneBits(hdr.mask3.z) + countOneBits(hdr.mask3.w);
    if (solid < 16u) {
        return trace_miss(steps, t);
    }
    let base = vec3<f32>(hdr.pos.xyz * i32(BRICK_SIZE));
    let bmin = base + vec3<f32>(hdr.aabb_min.xyz);
    let size = vec3<f32>(hdr.aabb_max.xyz) + vec3<f32>(1.0) - vec3<f32>(hdr.aabb_min.xyz);
    let hb = box_hit(origin, dir, bmin, size);
    // Only boxes entered from outside at or after `t`: a shadow ray that
    // starts inside a loose AABB must not shadow itself.
    if (hb.w < 0.0 || hb.y < t - 1e-3) {
        return trace_miss(steps, t);
    }
    let face = box_entry(origin, dir, bmin, size);
    return TraceOut(vec4<f32>(face.xyz, 1.0), steps, face.w, vec4<i32>(hdr.pos.xyz, 8));
}

/// T3.2 sky/miss shortcut: proves nothing lies on the ray from `t` to `max_t`
/// using only the coarse macro words — every 64-cube cell the ray crosses is
/// non-empty AND the ray stays strictly above the cell's max solid world Y
/// ("a ray above the word misses", `voxel_stream::macros`). Empty words are
/// never trusted (streaming lag / eviction gaps can hide solids), and a ray
/// that dips to or below a word fails, so the proof is conservative in both
/// directions; any failure means the ray marches to `max_t` as before.
/// Sound because the words derive from the same resident `BrickMap` data the
/// march reads (player edits propagate via `MacroWindow::sync_dirty`), the
/// toroidal grid cannot alias within reach (frontier invariant
/// `macro_grid_aliasing_invariant_holds`), and residue/canopy slabs lie
/// inside their column's solid range (beam invariant, see `cs_beam` header).
fn macro_path_proven(origin: vec3<f32>, dir: vec3<f32>, t: f32, max_t: f32) -> bool {
    if (frame.macro_grid.w < 0.5) {
        return false;
    }
    var t_cur = t;
    var cells = 0u;
    while (t_cur < max_t && cells < MACRO_PROOF_MAX_CELLS) {
        cells += 1u;
        let p = origin + dir * t_cur;
        let word = macro_word_at(p.xz);
        if (word == MACRO_EMPTY) {
            return false;
        }
        // Exit `t` of this cell's XZ column: the far face on each travelling
        // axis, capped by `max_t`; a ray parallel to XZ never exits (stays at
        // `max_t`, so the Y check below spans the whole remaining ray).
        var t_exit = max_t;
        if (abs(dir.x) > 1e-8) {
            let kx = floor(p.x / MACRO_BLOCK_CUBES);
            let edge = select(kx * MACRO_BLOCK_CUBES, (kx + 1.0) * MACRO_BLOCK_CUBES, dir.x > 0.0);
            t_exit = min(t_exit, (edge - origin.x) / dir.x);
        }
        if (abs(dir.z) > 1e-8) {
            let kz = floor(p.z / MACRO_BLOCK_CUBES);
            let edge = select(kz * MACRO_BLOCK_CUBES, (kz + 1.0) * MACRO_BLOCK_CUBES, dir.z > 0.0);
            t_exit = min(t_exit, (edge - origin.z) / dir.z);
        }
        if (t_exit <= t_cur + 1e-3) {
            // Degenerate zero-length stay (the ray sits exactly on the cell's
            // exit face): the word was just checked; step past the face so
            // the next cell gets checked instead of looping here.
            t_cur = t_exit + 1e-3;
            continue;
        }
        // Y is linear in t: the cell's worst-case ray height is the lower
        // endpoint. Strictly above the word ⇒ no solid of this cell can lie
        // on the ray (the word is the block's max solid Y over all Y).
        let y_exit = origin.y + dir.y * t_exit;
        if (min(p.y, y_exit) <= f32(word)) {
            return false;
        }
        t_cur = t_exit;
    }
    // Cells exhausted with the proof still alive: conservative fail (the
    // remaining cells are unverified). Reaching `max_t` proves the whole path.
    return t_cur >= max_t;
}

/// `lod_init` is the starting LOD ring scale and `lod_t0` is added to `t` for
/// ring selection (1 and 0 for primary rays; secondary rays start on the ring
/// of the surface they leave so coarse cubes never self-shadow).
fn trace_world(origin: vec3<f32>, dir: vec3<f32>, max_steps: u32, max_t: f32, lod_init: i32, lod_t0: f32) -> TraceOut {
    // `far_budget = 0`: shadow rays keep the full budget (unchanged).
    return trace_world_from(origin, dir, max_steps, max_t, lod_init, lod_t0, 0.0, 0u);
}

/// [`trace_world`] that starts at `t_start` along the ray instead of the
/// origin. The caller guarantees nothing solid lies on the ray before it
/// (the beam pre-pass, `cs_beam`); every other rule is unchanged.
fn trace_world_from(origin: vec3<f32>, dir: vec3<f32>, max_steps: u32, max_t: f32, lod_init: i32, lod_t0: f32, t_start: f32, far_budget: u32) -> TraceOut {
    var steps = 0u;
    var t = t_start;
    var lod_scale = lod_init;
    // T3.1: outer iteration at which the coarse band (ring ≥ 1) was first
    // entered; `-1` until then. The band budget counts from here.
    var coarse_s: i32 = -1;
    // The proxy never draws the column a ray starts in (shadow rays leave
    // fine surfaces that sit under their own column's top).
    let origin_col = vec2<i32>(i32(floor(origin.x / BRICK_SIZE)), i32(floor(origin.z / BRICK_SIZE)));
    let proxy_on = frame.far_lod.y > 0.0;

    // Height-plane jumps happen in the loop, and only while the ray is still
    // over the column that owns the plane (else it tunnels through hills).
    var brick = reinit_brick_dda(origin, dir, t);
    let step = dir_sign(dir);
    var pos = origin + dir * t;
    var t_max = vec3<f32>(
        t_max_brick(origin.x, dir.x, brick.x),
        t_max_brick(origin.y, dir.y, brick.y),
        t_max_brick(origin.z, dir.z, brick.z),
    );
    let t_delta = vec3<f32>(t_delta_brick(dir.x), t_delta_brick(dir.y), t_delta_brick(dir.z));

    for (var s = 0u; s < MAX_STEPS; s++) {
        if (s >= max_steps) {
            break;
        }
        steps = steps + 1u;
        lod_scale = select_lod(lod_scale, t + lod_t0);
        // T3.1: the coarse band gets its own step budget (`far_budget`),
        // counted from the first coarse iteration; `0` = unlimited, so the
        // near band keeps the full `MAX_STEPS`. On band entry the T3.2 macro
        // proof may end the ray early (proven sky ⇒ `trace_miss`, shaded as
        // direction-based sky + fog below).
        if (far_budget > 0u) {
            if (coarse_s < 0 && lod_scale >= 2) {
                coarse_s = i32(s);
                if (macro_path_proven(origin, dir, t, max_t)) {
                    return trace_miss(steps, t);
                }
            }
            if (coarse_s >= 0 && s >= u32(coarse_s) + far_budget) {
                break;
            }
        }
        // Climbing above the tallest resident column: nothing left to hit.
        if (dir.y > 0.0 && origin.y + dir.y * t > f32(frame.world_max_y) + 1.0) {
            return trace_miss(steps, t);
        }

        // Height-map air jumps: above column max (or empty) → no empty-Y crawl.
        // Looking down jumps onto the plane; sky/level advances XZ only (video height map).
        if (skip_height()) {
            if (!column_in_grid(brick.x, brick.z)) {
                let iv = height_grid_xz_interval(origin, dir, t);
                if (iv.y < 0.0 || iv.x > iv.y) {
                    return trace_miss(steps, t);
                }
                // Outside the resident pad: jump straight to the XZ entry instead
                // of crawling empty bricks through leave-world / off-map air.
                if (iv.x > 1e-3) {
                    t = t + iv.x + 1e-3;
                    lod_scale = select_lod(lod_scale, t + lod_t0);
                    brick = reinit_brick_dda(origin, dir, t);
                    pos = origin + dir * t;
                    t_max = vec3<f32>(
                        t_max_brick(origin.x, dir.x, brick.x),
                        t_max_brick(origin.y, dir.y, brick.y),
                        t_max_brick(origin.z, dir.z, brick.z),
                    );
                    if (t > max_t) {
                        break;
                    }
                    continue;
                }
                // Already overlapping the slab — advance one XZ brick face.
                let axis_xz = select(2, 0, t_max.x < t_max.z);
                let t_face = select(t_max.z, t_max.x, axis_xz == 0);
                if (t_face >= 1e29) {
                    return trace_miss(steps, t);
                }
                if (axis_xz == 0) {
                    brick.x += step.x;
                    t = t_max.x;
                    t_max.x += t_delta.x;
                } else {
                    brick.z += step.z;
                    t = t_max.z;
                    t_max.z += t_delta.z;
                }
                lod_scale = select_lod(lod_scale, t + lod_t0);
                pos = origin + dir * t;
                brick.y = i32(floor(pos.y / BRICK_SIZE));
                t_max.y = t_max_brick(origin.y, dir.y, brick.y);
                if (t > max_t) {
                    break;
                }
                continue;
            }
            let col = column_at(brick.x, brick.z);
            if (proxy_on && proxy_safe(col)
                && (brick.x != origin_col.x || brick.z != origin_col.y)
                && t + lod_t0 >= proxy_start(brick.x, brick.z)) {
                // Field proxy: the whole brick column is one prism up to its
                // top; no page probes, no cube DDA.
                // Prism = [column min, column top]: the real min is the
                // biased word + bias (floating islands have a bottom).
                let top = f32(col.y) + 1.0;
                let bottom = f32(col.x + PROXY_SAFE_BIAS);
                let t_exit_xz = min(t_max.x, t_max.z);
                let p = origin + dir * t;
                if (p.y <= top && p.y >= bottom) {
                    var n = column_side_normal(p, dir, brick.x, brick.z);
                    if (dir.y < 0.0 && top - p.y < 0.5) {
                        n = vec3<f32>(0.0, 1.0, 0.0);
                    } else if (dir.y > 0.0 && p.y - bottom < 0.5) {
                        n = vec3<f32>(0.0, -1.0, 0.0);
                    }
                    return proxy_out(n, steps, t, brick.x, col.y, brick.z);
                }
                if (p.y > top && dir.y < -1e-8) {
                    let t_plane = (top - origin.y) / dir.y;
                    if (t_plane <= t_exit_xz) {
                        return proxy_out(vec3<f32>(0.0, 1.0, 0.0), steps, max(t_plane, t), brick.x, col.y, brick.z);
                    }
                }
                if (p.y < bottom && dir.y > 1e-8) {
                    let t_plane = (bottom - origin.y) / dir.y;
                    if (t_plane <= t_exit_xz) {
                        return proxy_out(vec3<f32>(0.0, -1.0, 0.0), steps, max(t_plane, t), brick.x, col.y, brick.z);
                    }
                }
                // Passes over: skip the whole 8×8-column tile when the ray
                // stays above its tallest column, else the next column.
                if (p.y > top) {
                    let tile_exit = tile_skip_t(origin, dir, brick, t);
                    if (tile_exit > t) {
                        t = tile_exit;
                        lod_scale = select_lod(lod_scale, t + lod_t0);
                        brick = reinit_brick_dda(origin, dir, t);
                        pos = origin + dir * t;
                        t_max = vec3<f32>(
                            t_max_brick(origin.x, dir.x, brick.x),
                            t_max_brick(origin.y, dir.y, brick.y),
                            t_max_brick(origin.z, dir.z, brick.z),
                        );
                        if (t > max_t) {
                            break;
                        }
                        continue;
                    }
                }
                let axis_xz = select(2, 0, t_max.x < t_max.z);
                let t_face = select(t_max.z, t_max.x, axis_xz == 0);
                if (t_face >= 1e29) {
                    return trace_miss(steps, t);
                }
                if (axis_xz == 0) {
                    brick.x += step.x;
                    t = t_max.x;
                    t_max.x += t_delta.x;
                } else {
                    brick.z += step.z;
                    t = t_max.z;
                    t_max.z += t_delta.z;
                }
                lod_scale = select_lod(lod_scale, t + lod_t0);
                pos = origin + dir * t;
                brick.y = i32(floor(pos.y / BRICK_SIZE));
                t_max.y = t_max_brick(origin.y, dir.y, brick.y);
                if (t > max_t) {
                    break;
                }
                continue;
            }
            if (column_above_terrain(brick, col)) {
                var handled = false;
                if (col.x <= col.y && dir.y < -1e-8) {
                    let top = f32(col.y) + 1.0;
                    let t_plane = (top - origin.y) / dir.y;
                    let t_exit_xz = min(t_max.x, t_max.z);
                    if (t_plane > t + 1e-4 && t_plane < t_exit_xz) {
                        // Land just *below* the plane: when the column top is
                        // on a brick boundary, landing exactly on it re-inits
                        // into the empty brick above and the column is skipped
                        // (holes with only brick-edge cubes left).
                        t = t_plane + 1e-3;
                        lod_scale = select_lod(lod_scale, t + lod_t0);
                        brick = reinit_brick_dda(origin, dir, t);
                        pos = origin + dir * t;
                        t_max = vec3<f32>(
                            t_max_brick(origin.x, dir.x, brick.x),
                            t_max_brick(origin.y, dir.y, brick.y),
                            t_max_brick(origin.z, dir.z, brick.z),
                        );
                        handled = true;
                    }
                }
                if (!handled) {
                    // Coarse tile skip: if the ray stays above this 64×64-cube
                    // tile's tallest column all the way across it, jump to its
                    // far edge in one step (long horizon / shadow rays).
                    let tile_exit = tile_skip_t(origin, dir, brick, t);
                    if (tile_exit > t) {
                        t = tile_exit;
                        brick = reinit_brick_dda(origin, dir, t);
                        t_max = vec3<f32>(
                            t_max_brick(origin.x, dir.x, brick.x),
                            t_max_brick(origin.y, dir.y, brick.y),
                            t_max_brick(origin.z, dir.z, brick.z),
                        );
                        if (t > max_t) {
                            break;
                        }
                        continue;
                    }
                    // XZ macro skip — pure vertical sky misses immediately.
                    let axis_xz = select(2, 0, t_max.x < t_max.z);
                    let t_face = select(t_max.z, t_max.x, axis_xz == 0);
                    if (t_face >= 1e29) {
                        return trace_miss(steps, t);
                    }
                    if (axis_xz == 0) {
                        brick.x += step.x;
                        t = t_max.x;
                        t_max.x += t_delta.x;
                    } else {
                        brick.z += step.z;
                        t = t_max.z;
                        t_max.z += t_delta.z;
                    }
                    lod_scale = select_lod(lod_scale, t + lod_t0);
                    pos = origin + dir * t;
                    brick.y = i32(floor(pos.y / BRICK_SIZE));
                    t_max.y = t_max_brick(origin.y, dir.y, brick.y);
                    if (t > max_t) {
                        break;
                    }
                    continue;
                }
                continue;
            }
        }

        let slot = brick_slot(brick);
        if (slot >= 0) {
            let hdr = brick_header(slot);
            var enter = true;
            var start_t = t;
            if (lod_scale >= 8) {
                // Ring 3: one box per brick, no cube DDA.
                enter = false;
                if (!aabb_empty(hdr)) {
                    let hit = brick_box_hit(origin, dir, hdr, t, steps);
                    if (hit.hit.w >= 0.0) {
                        return hit;
                    }
                }
            } else if (skip_empty() && aabb_empty(hdr)) {
                enter = false;
            } else if (skip_canopy() && !aabb_empty(hdr)) {
                // Snap the fine solid AABB out to this ring's virtual-cube grid:
                // LOD boxes are 2–4 cubes tall, so a fine-clipped AABB lets rays
                // slide over one box's top and hit the next box's *side*.
                let base_c = hdr.pos.xyz * i32(BRICK_SIZE);
                // (Y top stays exact: LOD hit boxes are clipped to the real top.)
                let lo = (vec3<i32>(hdr.aabb_min.xyz) / lod_scale) * lod_scale;
                var hi = ((vec3<i32>(hdr.aabb_max.xyz) + vec3<i32>(lod_scale)) / lod_scale) * lod_scale;
                hi.y = i32(hdr.aabb_max.y) + 1;
                let bmin = vec3<f32>(base_c + lo);
                let bmax = vec3<f32>(base_c + hi);
                let t_aabb = ray_aabb_enter(origin, dir, bmin, bmax, t);
                if (t_aabb < 0.0) {
                    enter = false;
                } else {
                    // Keep this brick's ring: the AABB above was snapped to it.
                    start_t = t_aabb;
                }
            }
            if (enter) {
                let hit = march_brick(origin, dir, slot, hdr, start_t, lod_scale, &steps);
                if (hit.hit.w >= 0.0) {
                    return hit;
                }
            }
        }

        let axis = smallest_axis(t_max);
        if (axis == 0) {
            brick.x += step.x;
            t = t_max.x;
            t_max.x += t_delta.x;
        } else if (axis == 1) {
            brick.y += step.y;
            t = t_max.y;
            t_max.y += t_delta.y;
        } else {
            brick.z += step.z;
            t = t_max.z;
            t_max.z += t_delta.z;
        }
        if (t > max_t) {
            break;
        }
    }
    return trace_miss(steps, t);
}

// ---------------------------------------------------------------------------
// Lighting (linear HDR → filmic tonemap). See `renderer.rs` for the defaults.
// ---------------------------------------------------------------------------

/// One resident-cube occupancy probe (page table + brick mask). Missing ⇒ air.
fn solid_at(v: vec3<i32>) -> bool {
    let bp = vec3<i32>(
        i32(floor(f32(v.x) / BRICK_SIZE)),
        i32(floor(f32(v.y) / BRICK_SIZE)),
        i32(floor(f32(v.z) / BRICK_SIZE)),
    );
    let slot = brick_slot(bp);
    if (slot < 0) {
        return false;
    }
    let local = v - bp * i32(BRICK_SIZE);
    let index = u32(local.x) + u32(local.z) * 8u + u32(local.y) * 64u;
    return slot_mask_bit(slot, index);
}

/// One occupancy bit straight from the header's mask (no full-header copy).
fn slot_mask_bit(slot: i32, index: u32) -> bool {
    let word = index >> 5u;
    let lane = word & 3u;
    var w: u32;
    switch (word >> 2u) {
        case 0u: { w = brick_header(slot).mask0[lane]; }
        case 1u: { w = brick_header(slot).mask1[lane]; }
        case 2u: { w = brick_header(slot).mask2[lane]; }
        default: { w = brick_header(slot).mask3[lane]; }
    }
    return ((w >> (index & 31u)) & 1u) == 1u;
}

fn hash31(p: vec3<i32>) -> f32 {
    var h = u32(p.x) * 0x8DA6B343u ^ u32(p.y) * 0xD8163841u ^ u32(p.z) * 0xCB1AB31Fu;
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    h = h ^ (h >> 15u);
    return f32(h & 0xFFFFu) / 65535.0;
}

fn hash21(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

/// Classic per-face voxel AO: the 8 cubes in front of the hit face, blended
/// bilinearly across the face. 1 = open, ~0.45 = inside corner.
fn face_ao(cell: vec3<i32>, n: vec3<i32>, hit_pos: vec3<f32>) -> f32 {
    var u = vec3<i32>(1, 0, 0);
    var w = vec3<i32>(0, 0, 1);
    var fu = 0.0;
    var fw = 0.0;
    let local = hit_pos - vec3<f32>(cell);
    if (n.x != 0) {
        u = vec3<i32>(0, 1, 0);
        w = vec3<i32>(0, 0, 1);
        fu = local.y;
        fw = local.z;
    } else if (n.y != 0) {
        u = vec3<i32>(1, 0, 0);
        w = vec3<i32>(0, 0, 1);
        fu = local.x;
        fw = local.z;
    } else {
        u = vec3<i32>(1, 0, 0);
        w = vec3<i32>(0, 1, 0);
        fu = local.x;
        fw = local.y;
    }
    let f = cell + n;
    let s_un = f32(solid_at(f - u));
    let s_up = f32(solid_at(f + u));
    let s_wn = f32(solid_at(f - w));
    let s_wp = f32(solid_at(f + w));
    let c_nn = f32(solid_at(f - u - w));
    let c_pn = f32(solid_at(f + u - w));
    let c_np = f32(solid_at(f - u + w));
    let c_pp = f32(solid_at(f + u + w));
    // Corner occlusion 0..3 (two sides ⇒ fully occluded corner).
    let a00 = select(s_un + s_wn + c_nn, 3.0, s_un + s_wn > 1.5);
    let a10 = select(s_up + s_wn + c_pn, 3.0, s_up + s_wn > 1.5);
    let a01 = select(s_un + s_wp + c_np, 3.0, s_un + s_wp > 1.5);
    let a11 = select(s_up + s_wp + c_pp, 3.0, s_up + s_wp > 1.5);
    let su = smoothstep(0.0, 1.0, clamp(fu, 0.0, 1.0));
    let sw = smoothstep(0.0, 1.0, clamp(fw, 0.0, 1.0));
    let occ = mix(mix(a00, a10, su), mix(a01, a11, su), sw) / 3.0;
    return 1.0 - 0.55 * occ;
}

/// Broad occlusion from the column max-Y grid (one storage read per tap, no
/// page-table hashing): how far nearby columns rise above this point, in 8
/// directions at two radii, weighted toward the surface normal. Darkens wall
/// feet, valley floors, ground under canopies and between crop rows.
fn macro_ao(p: vec3<f32>, n: vec3<f32>) -> f32 {
    let dirs = array<vec2<f32>, 8>(
        vec2<f32>(1.0, 0.0), vec2<f32>(0.7071, 0.7071), vec2<f32>(0.0, 1.0), vec2<f32>(-0.7071, 0.7071),
        vec2<f32>(-1.0, 0.0), vec2<f32>(-0.7071, -0.7071), vec2<f32>(0.0, -1.0), vec2<f32>(0.7071, -0.7071),
    );
    let radii = array<f32, 2>(9.0, 22.0);
    var occ = 0.0;
    var total = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let d = dirs[k];
        // Up-facing surfaces see every direction; walls only their front half.
        let w = max(n.y, 0.0) + max(dot(d, n.xz), 0.0);
        if (w <= 0.0) {
            continue;
        }
        for (var r = 0u; r < 2u; r++) {
            let q = p.xz + d * radii[r];
            let col = column_at(i32(floor(q.x / BRICK_SIZE)), i32(floor(q.y / BRICK_SIZE)));
            if (col.x <= col.y) {
                // Rise of the column top over this point, as a slope.
                let rise = max((f32(col.y) + 1.0 - p.y) / radii[r], 0.0);
                // Soft saturation: a tall canopy is still only partial cover.
                occ += rise / (1.0 + rise) * w;
            }
            total += w;
        }
    }
    if (total <= 0.0) {
        return 1.0;
    }
    return 1.0 - 0.6 * (occ / total);
}

/// Local column top, or the receiver Y when the column is empty / off-grid.
fn column_top(pos: vec3<f32>) -> f32 {
    let col = column_at(i32(floor(pos.x / BRICK_SIZE)), i32(floor(pos.z / BRICK_SIZE)));
    if (col.x <= col.y) {
        return f32(col.y) + 1.0;
    }
    return pos.y;
}

/// Crop / grass columns sit only a short way above the ground. Trees and
/// buildings rise much farther, so their columns must keep casting.
fn crop_column(pos: vec3<f32>) -> bool {
    return column_top(pos) - pos.y < 48.0;
}

/// Far cascade: column max-Y heightfield taps with a growing stride.
/// Crop columns are ignored so a wheat field does not shadow itself.
fn heightfield_lit(pos: vec3<f32>, sun: vec3<f32>, taps: u32, reach: f32) -> f32 {
    var p = pos + sun * 0.5;
    var stride = BRICK_SIZE;
    var travelled = 0.0;
    let start_bx = i32(floor(pos.x / BRICK_SIZE));
    let start_bz = i32(floor(pos.z / BRICK_SIZE));
    for (var i = 0u; i < taps; i++) {
        p = p + sun * stride;
        travelled += stride;
        stride = stride * 1.18;
        if (p.y > 4096.0 || travelled > reach) {
            break;
        }
        let bx = i32(floor(p.x / BRICK_SIZE));
        let bz = i32(floor(p.z / BRICK_SIZE));
        // The receiver's own brick column is the surface we left, not an occluder.
        if (bx == start_bx && bz == start_bz) {
            continue;
        }
        let col = column_at(bx, bz);
        if (col.x <= col.y && f32(col.y) + 1.0 > p.y) {
            // Short cover (grass, wheat) is not a cascade occluder.
            if (f32(col.y) + 1.0 - pos.y < 48.0) {
                continue;
            }
            return 0.0;
        }
    }
    return 1.0;
}

/// Sun visibility (WP-E10 Cascades): near cascade = capped brick/cube DDA toward
/// the sun through the same skips/LOD as primary rays; far cascade = column
/// heightfield taps (PERFORMANCE.md grass-column max). Ray taps (1) is still a
/// lit stub; Off (2) is lit.
fn sun_visibility(pos: vec3<f32>, n: vec3<f32>, sun: vec3<f32>, cam_dist: f32, scale: i32) -> f32 {
    let technique = frame.shadow_technique;
    if (technique == 2u || technique == 1u || frame.shadow_quality == 0u) {
        return 1.0;
    }
    let shadow_dist = max(frame.shadow_distance, 64.0);
    if (cam_dist > shadow_dist) {
        return 1.0;
    }
    var steps = 48u;
    var hf_taps = 28u;
    if (frame.shadow_quality == 1u) {
        steps = 28u;
        hf_taps = 16u;
    } else if (frame.shadow_quality == 3u) {
        steps = 72u;
        hf_taps = 36u;
    }
    let hq = max(frame.hq_shadow_range, 0.0);
    // Step off the receiver. A 0.02 normal bias left close wall rays inside
    // the plank, and the fine HQ march then shadowed the face black.
    var origin = pos + n * 0.55 + sun * 0.35;
    var lod0 = scale;
    // Ground and crop tops: leave the stalk layer before tracing. A short
    // lift used to start the ray inside wheat, so the near band went dark.
    if (n.y > 0.5) {
        if (crop_column(pos)) {
            origin.y = max(origin.y, column_top(pos) + 0.6);
        } else {
            origin = origin + sun * (2.0 / max(sun.y, 0.2));
        }
    }
    // HQ is the close ground band. Tree silhouettes are a ground-shadow
    // problem; a fine march on barn walls self-shadows the planks black.
    let in_hq = hq > 0.0 && cam_dist < hq && n.y > 0.5;
    if (in_hq) {
        // Close band keeps cube-scale silhouettes for trees.
        // The brick marcher spends one outer step per brick, so a short
        // budget stopped under the barn roof and the miss lit the floor.
        lod0 = 1;
        steps = min(max(steps + 180u, 256u), 360u);
    } else if (n.y > 0.5) {
        // Past the HQ band, ground uses the cascade heightfield.
        return heightfield_lit(origin, sun, hf_taps, shadow_dist);
    } else {
        // Side faces stay on a coarser DDA out to the shadow distance.
        lod0 = max(scale, 2);
    }
    let reach = shadow_dist;
    let lod_t0 = select(cam_dist, max(cam_dist, frame.lod_enter), n.y > 0.5 && !in_hq);
    let tr = trace_world(origin, sun, steps, reach, lod0, lod_t0);
    if (tr.hit.w >= 0.0) {
        // A crop hit is the stalk we started inside, not a real occluder.
        let hit_pos = origin + sun * tr.t;
        if (n.y > 0.5 && crop_column(hit_pos) && tr.t < 8.0) {
            return heightfield_lit(origin, sun, hf_taps, shadow_dist);
        }
        return 0.0;
    }
    // A march that stopped short of the reach is not a lit miss. Fall back
    // to the cascade heightfield so a capped fine ray cannot open a hole.
    if (in_hq && tr.t + 8.0 < reach) {
        return heightfield_lit(origin, sun, hf_taps, shadow_dist);
    }
    return 1.0;
}

fn sun_dir() -> vec3<f32> {
    return normalize(frame.sun_dir.xyz);
}

/// Sky radiance (linear): horizon haze → zenith, plus sun glow + disk and,
/// for the camera's own sky (`with_disk`), the cloud layer.
fn sky_color(dir: vec3<f32>, with_disk: bool) -> vec3<f32> {
    let sun = sun_dir();
    let h = clamp(dir.y, 0.0, 1.0);
    var col = mix(frame.sky_horizon.xyz, frame.sky_zenith.xyz, pow(h, 0.55));
    // Below the horizon: fade into the ground haze so the world edge melts away.
    let below = clamp(-dir.y * 6.0, 0.0, 1.0);
    col = mix(col, frame.fog_color.xyz, below);
    let mu = max(dot(dir, sun), 0.0);
    let glow = 0.10 * pow(mu, 6.0) + 0.35 * pow(mu, 64.0);
    col += frame.sun_color.xyz * glow * (1.0 - 0.6 * below);
    if (with_disk) {
        let cloud = cloud_layer(dir);
        col += frame.sun_color.xyz * 6.0 * smoothstep(0.99955, 0.99975, mu) * (1.0 - cloud.x);
        col = mix(col, cloud_color(dir, cloud.y), cloud.x);
        if (frame.forest.x > 0.5) {
            col = ridge_color(dir, col);
        }
        col *= 1.0 - 0.35 * rain_curtain(dir);
    }
    return col;
}

/// Smooth 2D value noise in 0..1.
fn value_noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u2 = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u2.x), mix(c, d, u2.x), u2.y);
}

/// Where the ray from `pos` along `dir` meets the cloud layer, in noise
/// units. The sky and the ground shadows use the same map, so a shadow lies
/// under the cloud that casts it.
fn cloud_uv(pos: vec3<f32>, dir: vec3<f32>) -> vec2<f32> {
    let t = max(CLOUD_HEIGHT - pos.y, 0.0) / max(dir.y, 0.06);
    return (pos.xz + dir.xz * t) * (1.8 / CLOUD_HEIGHT) + frame.weather_anim.xy;
}

/// x = opacity 0..1, y = thickness 0..1 at `uv` (3 noise octaves). Cover
/// comes from `weather.z`.
fn cloud_density(uv: vec2<f32>) -> vec2<f32> {
    let cover = frame.weather.z;
    let n = value_noise2(uv) * 0.55 + value_noise2(uv * 2.3 + 17.0) * 0.30
        + value_noise2(uv * 5.1 - 9.0) * 0.15;
    let thr = 1.0 - cover * 1.15;
    let opacity = smoothstep(thr - 0.12, thr + 0.22, n);
    let thick = clamp((n - thr) * 1.6 + cover * 0.5, 0.0, 1.0);
    return vec2<f32>(opacity * min(cover * 4.0, 1.0), thick);
}

/// Cloud layer seen toward `dir` from the camera.
fn cloud_layer(dir: vec3<f32>) -> vec2<f32> {
    if (frame.weather.z < 0.01 || dir.y <= 0.0) {
        return vec2<f32>(0.0);
    }
    let d = cloud_density(cloud_uv(frame.camera_pos.xyz, dir));
    return vec2<f32>(d.x * smoothstep(0.0, 0.10, dir.y), d.y);
}

/// Share of the sun reaching `pos` through the clouds (1 = all of it).
fn cloud_light(pos: vec3<f32>, sun: vec3<f32>) -> f32 {
    let strength = frame.clouds.x;
    if (strength <= 0.0 || frame.weather.z < 0.01 || sun.y <= 0.02) {
        return 1.0;
    }
    // Firmer than the sky's soft edge, so the patches read on the ground.
    return 1.0 - smoothstep(0.0, 0.45, cloud_density(cloud_uv(pos, sun)).x) * strength;
}

/// Cloud colour: lit by the sky fill and a little sun, bright rim on the sun
/// side, darker underneath when thick and darker still when it rains.
fn cloud_color(dir: vec3<f32>, thick: f32) -> vec3<f32> {
    let sun = sun_dir();
    let mu = max(dot(dir, sun), 0.0);
    var lit = frame.ambient_sky.xyz * 1.05 + frame.sky_horizon.xyz * 0.25
        + frame.sun_color.xyz * (0.10 + 0.25 * pow(mu, 8.0));
    // One sample toward the sun: thinner there means a lit edge.
    let toward = cloud_density(cloud_uv(frame.camera_pos.xyz, dir) + normalize(sun.xz + vec2<f32>(0.001, 0.0)) * 0.22).y;
    lit += frame.sun_color.xyz * 0.30 * clamp(thick - toward, 0.0, 1.0);
    lit *= 1.0 - 0.22 * clamp(toward - thick + 0.3, 0.0, 1.0);
    let rain = frame.weather.w;
    return lit * mix(1.0, 0.55, thick) * mix(1.0, 0.62, rain * thick);
}

/// Grey rain curtains hanging from the clouds near the horizon.
fn rain_curtain(dir: vec3<f32>) -> f32 {
    let rain = frame.weather.w;
    if (rain < 0.02 || dir.y > 0.3) {
        return 0.0;
    }
    let ring = normalize(dir.xz + vec2<f32>(0.0001, 0.0)) * 11.0 + frame.weather_anim.xy * 3.0;
    let n = value_noise2(ring) * 0.7 + value_noise2(ring * 2.7) * 0.3;
    return smoothstep(0.45, 0.75, n) * rain * (1.0 - smoothstep(0.08, 0.3, dir.y)) * smoothstep(-0.02, 0.03, dir.y);
}

/// Aerial-perspective haze toward `dir`: horizon tint + sun forward scatter.
fn haze_color(dir: vec3<f32>) -> vec3<f32> {
    let sun = sun_dir();
    let mu = max(dot(dir, sun), 0.0);
    return frame.fog_color.xyz + frame.sun_color.xyz * (0.06 * pow(mu, 4.0) + 0.12 * pow(mu, 24.0));
}

fn apply_haze(color: vec3<f32>, dir: vec3<f32>, t: f32) -> vec3<f32> {
    // Exponential haze reaching ~95% at fog_end; nothing before fog_start.
    let span = max(frame.fog_end - frame.fog_start, 1.0);
    let f = 1.0 - exp(-3.0 * max(t - frame.fog_start, 0.0) / span);
    return mix(color, haze_color(dir), clamp(f, 0.0, 1.0));
}

/// Hemispheric ambient for normal `n`.
fn ambient(n: vec3<f32>) -> vec3<f32> {
    return mix(frame.ambient_ground.xyz, frame.ambient_sky.xyz, n.y * 0.5 + 0.5);
}

/// Albedo of a packed id pair `a | b << 8 | share_a << 16` (brick summary).
fn summary_mix(word: u32) -> vec3<f32> {
    let a = block_colors[word & 0xFFu].rgb;
    let b = block_colors[(word >> 8u) & 0xFFu].rgb;
    return mix(b, a, f32((word >> 16u) & 0xFFu) / 255.0);
}

/// Albedo of far hits (ring-3 brick boxes, scale 8; field proxy, scale 0):
/// colour from the brick summaries in the header (`aabb_min.w` top,
/// `aabb_max.w` side), so a far pixel costs one or two page probes instead
/// of cube lookups. Lighting stays in [`shade`] (one `sun_visibility` call
/// site: a second inlined `trace_world` doubles the shader).
fn far_albedo(tr: TraceOut, origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let n = tr.hit.xyz;
    let pos = origin + dir * tr.t;
    let dist = tr.t;
    let proxy = tr.cell.w == 0;
    var bp = tr.cell.xyz;
    if (proxy) {
        bp = vec3<i32>(tr.cell.x, i32(floor(f32(tr.cell.y) / BRICK_SIZE)), tr.cell.z);
    }
    var top_w = 0u;
    var side_w = 0u;
    let slot = brick_slot(bp);
    if (slot >= 0) {
        let hdr = brick_header(slot);
        top_w = hdr.aabb_min.w;
        side_w = hdr.aabb_max.w;
    }
    if (top_w == 0u) {
        // No summary (brick not resident yet). First the fine cube one step
        // below the surface (the old probe). If that is air / not resident,
        // the coarse macro word decides: inside the streamed disc the word
        // proves the block solid, so take the resident brick below (crop-gap
        // pattern) for a real local colour, else a flat non-air fill — never
        // the air colour, which reads as a black hole. Beyond the disc the
        // word is empty and the old air probe stands: absent detail, not
        // fake (plan §2.3, "only where a coarse summary exists").
        let fine = fine_block(vec3<i32>(floor(pos - n * 0.5)));
        if (fine != 0u) {
            top_w = fine | (fine << 8u) | (255u << 16u) | (255u << 24u);
        } else {
            var fill = 0u;
            let below = brick_slot(bp - vec3<i32>(0, 1, 0));
            if (below >= 0) {
                fill = brick_header(below).aabb_min.w;
            }
            if (fill != 0u) {
                top_w = fill | (255u << 24u);
            } else if (macro_word_at(pos.xz) != MACRO_EMPTY) {
                top_w =
                    FAR_COARSE_ID | (FAR_COARSE_ID << 8u) | (255u << 16u) | (255u << 24u);
            } else {
                top_w = (255u << 16u) | (255u << 24u);
            }
        }
    }
    let top_c = summary_mix(top_w);
    let relief = f32(side_w >> 24u) / 255.0;
    let side_c = select(top_c, summary_mix(side_w), (side_w & 0xFFu) != 0u);
    let cover = f32(top_w >> 24u) / 255.0;
    let dy = abs(dir.y);
    var albedo = top_c;
    if (n.y > 0.5) {
        // Stalks lean into view at grazing angles: tops → sides by relief.
        let crop = mix(top_c, side_c, (1.0 - dy) * relief);
        if (proxy && cover < 0.98) {
            // Gaps between plants show the brick below (soil), darkened by
            // the canopy; the share of plant seen grows at grazing angles.
            var ground = top_c;
            let below = brick_slot(bp - vec3<i32>(0, 1, 0));
            if (below >= 0) {
                let gw = brick_header(below).aabb_min.w;
                if (gw != 0u) {
                    ground = summary_mix(gw);
                }
            }
            let seen = 1.0 - pow(1.0 - cover, 1.0 / max(dy, 0.05));
            albedo = mix(ground * (1.0 - 0.35 * cover), crop, seen);
        } else {
            albedo = crop;
        }
    } else {
        albedo = side_c;
    }
    return albedo;
}

struct Surface {
    albedo: vec3<f32>,
    n_shade: vec3<f32>,
    ao: f32,
}

/// Snow lying on up faces: sky-exposed tops of their brick column only
/// (nothing under roofs or tree crowns), patchy while the cover is thin.
fn srgb_lin(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn snow_amount(pos: vec3<f32>, n_shade: vec3<f32>, dist: f32) -> f32 {
    let cover = frame.weather.x;
    if (cover < 0.002 || n_shade.y < 0.5) {
        return 0.0;
    }
    let exposed = 1.0 - smoothstep(4.0, 14.0, column_top(pos) - pos.y);
    if (exposed <= 0.0) {
        return 0.0;
    }
    // Fine patches fade out with distance so far snow does not shimmer.
    let fine = 1.0 - smoothstep(600.0, 2400.0, dist);
    let nz = value_noise2(pos.xz / 40.0) * (1.0 - 0.35 * fine)
        + value_noise2(pos.xz / 7.0) * 0.35 * fine;
    let thr = 1.0 - cover;
    return smoothstep(thr - 0.10, thr + 0.12, nz) * exposed * smoothstep(0.5, 0.8, n_shade.y);
}

fn shade(tr: TraceOut, origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let far = tr.cell.w == 0 || tr.cell.w >= 8;
    var surf = Surface(vec3<f32>(0.0), tr.hit.xyz, 1.0);
    var shadow_scale = tr.cell.w;
    if (far) {
        surf.albedo = far_albedo(tr, origin, dir);
        shadow_scale = select(8, 4, tr.cell.w == 0);
    } else {
        surf = near_surface(tr, origin, dir);
    }
    let n = tr.hit.xyz;
    let pos = origin + dir * tr.t;
    let sun = sun_dir();
    let ndl = max(dot(surf.n_shade, sun), 0.0);
    // Key light at or below the horizon (the game clock keeps it above, as
    // sun or moon): no direct light and no grazing shadow rays. Under a
    // heavy overcast the key is so dim that shadows would not show: skip.
    let above = smoothstep(0.0, 0.03, sun.y);
    let key = dot(frame.sun_color.xyz, vec3<f32>(1.0));
    var vis = 0.0;
    if (ndl > 0.0 && above > 0.0 && key > 0.12) {
        vis = sun_visibility(pos, n, sun, tr.t, shadow_scale);
    } else if (ndl > 0.0) {
        vis = 1.0;
    }
    if (vis > 0.0) {
        vis *= cloud_light(pos, sun);
    }
    // Weather on the surface: wet darkening, then snow on exposed tops.
    var albedo = surf.albedo;
    let wet = frame.weather.y;
    let up = max(surf.n_shade.y, 0.0);
    var sheen = 0.0;
    if (wet > 0.002) {
        albedo = albedo * mix(1.0, 0.6, wet * mix(0.55, 1.0, up));
        if (up > 0.5) {
            // Puddles grow out of the low-frequency noise as it gets wetter.
            let puddle = smoothstep(0.78 - 0.38 * wet, 0.90 - 0.38 * wet, value_noise2(pos.xz / 55.0));
            sheen = wet * mix(0.35, 1.0, puddle);
        }
    }
    let snow = snow_amount(pos, surf.n_shade, tr.t);
    if (snow > 0.0) {
        albedo = mix(albedo, vec3<f32>(0.80, 0.83, 0.88), snow);
        sheen = sheen * (1.0 - snow);
    }
    let direct = frame.sun_color.xyz * ndl * vis * above;
    let amb = ambient(surf.n_shade) * surf.ao;
    var col = albedo * (direct * mix(0.85, 1.0, surf.ao) + amb);
    if (sheen > 0.0) {
        // Wet sheen: Fresnel sky reflection + a tight sun glint.
        let r = reflect(dir, surf.n_shade);
        let fres = 0.03 + 0.97 * pow(1.0 - clamp(-dot(dir, surf.n_shade), 0.0, 1.0), 5.0);
        let glint = pow(max(dot(r, sun), 0.0), 90.0) * vis * above;
        col += sheen * (fres * 0.7 * sky_color(r, false) * surf.ao + frame.sun_color.xyz * glint * 0.8);
    }
    return col;
}

/// Albedo, shading normal and AO of a fine / 2× / 4× hit.
fn near_surface(tr: TraceOut, origin: vec3<f32>, dir: vec3<f32>) -> Surface {
    var bid = u32(tr.hit.w);
    let n = tr.hit.xyz;
    let ni = vec3<i32>(i32(n.x), i32(n.y), i32(n.z));
    let pos = origin + dir * tr.t;
    let dist = tr.t;
    let footprint = dist * frame.grade.w;
    let scale = tr.cell.w;

    // Everything below is keyed to the *fine* cube under the hit point, so
    // texture, colour and contact AO stay the same across LOD rings (the ring
    // edge used to show as a change in block size / tint).
    let hit_cell = vec3<i32>(
        i32(floor(pos.x - n.x * 0.5)),
        i32(floor(pos.y - n.y * 0.5)),
        i32(floor(pos.z - n.z * 0.5)),
    );
    if (scale > 1) {
        // Colour from the real cube at the hit; through a recess (window
        // glass, door) look a few cubes further in.
        for (var k = 0; k < 4; k++) {
            let fine = fine_block(hit_cell - ni * k);
            if (fine != 0u) {
                // A crop canopy cell is mostly air: keep the crop colour
                // rather than the soil a short probe can reach under it.
                if (!is_crop_block(bid) || is_crop_block(fine)) {
                    bid = fine;
                }
                break;
            }
        }
    }
    var albedo = block_colors[bid].rgb;
    if (bid == 52u) {
        let rb = residue_byte(hit_cell.x, hit_cell.z);
        let kind = rb & 15u;
        var srgb = vec3<f32>(0.42, 0.58, 0.22);
        if (kind == 2u) {
            srgb = vec3<f32>(0.72, 0.64, 0.28);
        } else if (kind == 3u || kind == 0u) {
            srgb = vec3<f32>(0.78, 0.66, 0.32);
        }
        albedo = vec3<f32>(srgb_lin(srgb.x), srgb_lin(srgb.y), srgb_lin(srgb.z));
    }

    // Per-cube albedo jitter (reads as texture up close, fades before it aliases).
    let jitter_fade = 1.0 - smoothstep(0.35, 1.2, footprint);
    var h1 = hash31(hit_cell);
    var h2 = hash31(hit_cell + vec3<i32>(17, 59, 3));
    var jitter_amp = 0.32;
    // Barn planks: merge the face the way the outer boards already read.
    // Neighbour hashes on the same wall plane replace the per-cube sparkle,
    // and a vertical board period continues across cube edges.
    if (bid == 55u && n.y == 0.0) {
        // Painted boards: flat colour with faint vertical seams.
        let along = select(f32(hit_cell.x), f32(hit_cell.z), n.x != 0.0);
        let board = abs(fract(along / 11.0) - 0.5);
        albedo = albedo * (1.0 - 0.12 * smoothstep(0.38, 0.50, board) * jitter_fade);
        jitter_amp = 0.07;
    } else if (bid == 59u && jitter_fade > 0.0) {
        // Brickwork: 5-cube courses, offset joints.
        let along = select(hit_cell.x, hit_cell.z, n.x != 0.0);
        let course = i32(floor(f32(hit_cell.y) / 5.0));
        let u = f32(along + course * 5) / 11.0;
        let brick_h = hash31(vec3<i32>(i32(floor(u)), course, 7));
        let mortar = hit_cell.y - course * 5 == 0 || fract(u) < 0.09;
        let shade_b = 1.0 + (brick_h - 0.5) * 0.35;
        albedo = mix(albedo * shade_b, vec3<f32>(0.32, 0.28, 0.24), select(0.0, 0.8, mortar) * jitter_fade);
        jitter_amp = 0.06;
    } else if (bid == 57u || bid == 58u) {
        // Roofing: shingle courses up the slope.
        let course = fract(f32(hit_cell.y) / 6.0);
        albedo = albedo * (1.0 - 0.14 * select(0.0, 1.0, course < 0.17) * jitter_fade);
        jitter_amp = 0.1;
    } else if (bid == 56u || bid == 60u) {
        jitter_amp = 0.04;
    }
    if (bid == 10u && n.y == 0.0 && wall_face_merged(hit_cell, ni)) {
        h1 = wall_hash(hit_cell, ni);
        h2 = wall_hash(hit_cell + vec3<i32>(3, 1, 5), ni);
        jitter_amp = 0.08;
        let along = select(f32(hit_cell.x), f32(hit_cell.z), n.x != 0.0);
        let board = abs(fract(along / 16.0) - 0.5);
        albedo = albedo * (0.94 + 0.06 * smoothstep(0.42, 0.50, board));
    }
    albedo = albedo * (1.0 + (h1 - 0.5) * jitter_amp * jitter_fade);
    albedo = albedo * mix(vec3<f32>(1.0), vec3<f32>(1.0 + (h2 - 0.5) * 0.12, 1.0, 1.0 - (h2 - 0.5) * 0.12), jitter_fade * select(1.0, 0.35, bid == 10u && n.y == 0.0));

    // Ground ramps: the 1-cube riser where a road / field climbs one cube
    // is shaded like the top it belongs to, so gentle grades read as smooth
    // instead of sliced into dark stripes. Walls, crops, props are taller
    // than one cube and keep their side faces.
    var n_shade = n;
    if (n.y == 0.0 && is_ground_block(bid)) {
        let up = vec3<i32>(0, 1, 0);
        if (!solid_at(hit_cell + up) && solid_at(hit_cell + ni - up) && !solid_at(hit_cell + ni)) {
            n_shade = vec3<f32>(0.0, 1.0, 0.0);
        }
    }
    let n_ramp = n_shade.y > 0.5 && n.y == 0.0;

    var ao = 1.0;
    let fine_fade = 1.0 - smoothstep(0.6, 2.5, footprint);
    if (fine_fade > 0.0 && !n_ramp) {
        ao = mix(1.0, face_ao(hit_cell, ni, pos), fine_fade);
        if (bid == 10u && n.y == 0.0 && wall_face_merged(hit_cell, ni)) {
            // Flat plank faces should not keep a cube-edge grid.
            ao = mix(ao, 1.0, 0.72);
        }
    }
    // Macro AO is a near/mid contact cue; far pixels already sit under haze and
    // coarse LOD, so skip the 16 column taps once the footprint is large.
    if (footprint < 1.75) {
        ao = ao * macro_ao(pos + n * 0.5, n_shade);
    }

    return Surface(albedo, n_shade, ao);
}

/// Terrain surface blocks (dirt, grass, gravel, soil, track, asphalt).
fn is_ground_block(id: u32) -> bool {
    return id == 1u || id == 2u || id == 7u || id == 14u || id == 16u || id == 27u
        || id == 30u || id == 31u || id == 32u;
}

/// Field crop cubes (`crop_*` rows in `assets/blocks.toml`): thin stems
/// that coarse LOD rings draw as a canopy instead of dropping.
fn is_crop_block(id: u32) -> bool {
    return id == 12u || id == 13u || id == 20u || (id >= 33u && id <= 42u) || id == 51u || id == 53u || id == 54u;
}

/// Block id of one fine cube (0 when air / not resident).
fn fine_block(v: vec3<i32>) -> u32 {
    let bp = vec3<i32>(
        i32(floor(f32(v.x) / BRICK_SIZE)),
        i32(floor(f32(v.y) / BRICK_SIZE)),
        i32(floor(f32(v.z) / BRICK_SIZE)),
    );
    let slot = brick_slot(bp);
    if (slot < 0) {
        return 0u;
    }
    let local = v - bp * i32(BRICK_SIZE);
    let index = u32(local.x) + u32(local.z) * 8u + u32(local.y) * 64u;
    if (!slot_mask_bit(slot, index)) {
        return 0u;
    }
    return cell_id(slot, index);
}

/// True when the four face-neighbours are the same barn plank, so this hit
/// sits on a continuous wall rather than a one-cube prop edge.
fn wall_face_merged(cell: vec3<i32>, n: vec3<i32>) -> bool {
    var u = vec3<i32>(1, 0, 0);
    var w = vec3<i32>(0, 1, 0);
    if (n.x != 0) {
        u = vec3<i32>(0, 0, 1);
        w = vec3<i32>(0, 1, 0);
    }
    let a = fine_block(cell + u);
    let b = fine_block(cell - u);
    let c = fine_block(cell + w);
    let d = fine_block(cell - w);
    return a == 10u && b == 10u && c == 10u && d == 10u;
}

/// Average hash on the wall plane so neighbouring cubes share one grain.
fn wall_hash(cell: vec3<i32>, n: vec3<i32>) -> f32 {
    var u = vec3<i32>(1, 0, 0);
    var w = vec3<i32>(0, 1, 0);
    if (n.x != 0) {
        u = vec3<i32>(0, 0, 1);
    }
    var acc = 0.0;
    for (var i = -1; i <= 1; i++) {
        for (var j = -1; j <= 1; j++) {
            acc += hash31(cell + u * i + w * j);
        }
    }
    return acc / 9.0;
}

/// Colour grade before the tonemap: pull saturation down a touch (ACES and
/// linear lighting push the block palette toward neon).
fn grade(c: vec3<f32>) -> vec3<f32> {
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    return max(mix(vec3<f32>(luma), c, 0.9), vec3<f32>(0.0)) * frame.grade.x;
}

/// ACES filmic fit (Narkowicz 2015).
fn tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = x * (2.51 * x + 0.03);
    let b = x * (2.43 * x + 0.59) + 0.14;
    return clamp(a / b, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

/// LOD debug tint: 1× none, 2× blue, 4× green, 8× brick boxes orange,
/// field proxy magenta.
fn lod_tint(scale: i32) -> vec3<f32> {
    switch (scale) {
        case 0: { return vec3<f32>(0.95, 0.15, 0.85); }
        case 2: { return vec3<f32>(0.2, 0.45, 1.0); }
        case 4: { return vec3<f32>(0.25, 0.95, 0.3); }
        case 8: { return vec3<f32>(1.0, 0.55, 0.1); }
        default: { return vec3<f32>(0.5, 0.5, 0.5); }
    }
}

fn heatmap_color(steps: u32) -> vec3<f32> {
    let t = clamp(f32(steps) / max(f32(frame.max_steps), 1.0), 0.0, 1.0);
    // cool (few) → hot (many)
    if (t < 0.25) {
        let u = t / 0.25;
        return mix(vec3<f32>(0.05, 0.1, 0.45), vec3<f32>(0.1, 0.55, 0.85), u);
    }
    if (t < 0.5) {
        let u = (t - 0.25) / 0.25;
        return mix(vec3<f32>(0.1, 0.55, 0.85), vec3<f32>(0.2, 0.85, 0.25), u);
    }
    if (t < 0.75) {
        let u = (t - 0.5) / 0.25;
        return mix(vec3<f32>(0.2, 0.85, 0.25), vec3<f32>(0.95, 0.85, 0.15), u);
    }
    let u = (t - 0.75) / 0.25;
    return mix(vec3<f32>(0.95, 0.85, 0.15), vec3<f32>(0.95, 0.15, 0.08), u);
}

// ---------------------------------------------------------------------------
// Backdrop forest: scenery past the map edge, traced procedurally. No cubes
// are stored. Trees stand on a jittered, turned grid in a ring round the map;
// each is a small voxel shape (spruce or birch) walked only where a ray
// enters its bounds. A treeline closes the ring.
// ---------------------------------------------------------------------------

const FOREST_CELL: f32 = 135.0;
/// Depth of the ring of individual trees (cubes, ≈ 29 m).
const FOREST_DEPTH: f32 = 1140.0;
const FOREST_STEPS: u32 = 48u;
/// Tallest tree, and the canopy height seen from above beyond the ring.
const FOREST_TOP: f32 = 780.0;
const FOREST_CANOPY: f32 = 300.0;
/// The tree grid is turned (≈ 21°) so rows do not line up with the map edges.
const FOREST_COS: f32 = 0.9336;
const FOREST_SIN: f32 = 0.3584;
/// Cube steps allowed through one tree.
const TREE_STEPS: u32 = 40u;

struct Woods {
    /// Ray distance, negative on a miss.
    t: f32,
    n: vec3<f32>,
    /// 0 floor, 1 trunk, 2 spruce, 3 birch crown, 4 treeline / far canopy,
    /// 5 road through the woods, 6 birch bark.
    kind: u32,
    /// Per-tree random 0..1.
    seed: f32,
    /// Height of the hit above the ground.
    up: f32,
    steps: u32,
}

/// The map's long ground swell (matches `Fields::terrain` away from roads).
fn forest_ground(x: f32, z: f32) -> f32 {
    let long = 36.0 * sin(x * 0.00028 + 0.7) * cos(z * 0.00038 - 0.4);
    let detail = 14.0 * sin(x * 0.0007 - z * 0.00055 + 1.3) + 8.0 * cos(x * 0.00033 + z * 0.0010);
    let dip = -18.0 * cos(x * 0.00022 - 0.4) * sin(z * 0.00026 + 0.8);
    return 24.0 + long + detail + dip;
}

/// Public roads carry on into the woods (matches the map generator's
/// centre lines): no trees stand on them.
fn forest_road(x: f32, z: f32) -> f32 {
    let main = abs(z - 2.0 * (-330.0 + 170.0 * sin(x * 0.00055 + 0.4)));
    let belt = abs(z - (1800.0 + 80.0 * sin(x * 0.0005 + 0.7)));
    let west = abs(x - (-2800.0 + 90.0 * sin(z * 0.0006)));
    let east = abs(x - (2100.0 + 55.0 * sin(z * 0.00064 + 0.4)));
    return min(min(main, belt), min(west, east));
}

/// Distance past the map rectangle (square corners); 0 or less inside.
fn forest_outside(p: vec2<f32>) -> f32 {
    let r = frame.forest_rect;
    return max(max(r.x - p.x, p.x - r.z), max(r.y - p.y, p.y - r.w));
}

/// Entry and exit of the ray through the XZ rectangle `r`.
fn forest_slab(o: vec3<f32>, inv: vec3<f32>, r: vec4<f32>) -> vec2<f32> {
    let a = (r.xy - o.xz) * inv.xz;
    let b = (r.zw - o.xz) * inv.xz;
    let lo = min(a, b);
    let hi = max(a, b);
    return vec2<f32>(max(lo.x, lo.y), min(hi.x, hi.y));
}

/// Nearest box hit in `(lo_t, best.t)`.
fn forest_box(o: vec3<f32>, inv: vec3<f32>, mn: vec3<f32>, mx: vec3<f32>, lo_t: f32,
    kind: u32, best: ptr<function, Woods>) {
    let a = (mn - o) * inv;
    let b = (mx - o) * inv;
    let near = min(a, b);
    let far = max(a, b);
    let t0 = max(max(near.x, near.y), near.z);
    let t1 = min(min(far.x, far.y), far.z);
    if (t1 < t0 || t1 < lo_t) {
        return;
    }
    let t = max(t0, lo_t);
    if (t >= (*best).t) {
        return;
    }
    var n = vec3<f32>(0.0);
    if (near.x >= near.y && near.x >= near.z) {
        n.x = -sign(inv.x);
    } else if (near.y >= near.z) {
        n.y = -sign(inv.y);
    } else {
        n.z = -sign(inv.z);
    }
    (*best).t = t;
    (*best).n = n;
    (*best).kind = kind;
}

/// World XZ to the turned tree grid, and back.
fn forest_to_grid(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * FOREST_COS + p.y * FOREST_SIN, p.y * FOREST_COS - p.x * FOREST_SIN);
}

fn forest_from_grid(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * FOREST_COS - p.y * FOREST_SIN, p.y * FOREST_COS + p.x * FOREST_SIN);
}

/// What fills the leaf cube centred `rel` from the trunk foot: 0 air, else a
/// `Woods.kind`. `j` is the cube's random value, `size` its edge.
fn tree_cube(rel: vec3<f32>, height: f32, radius: f32, birch: bool, j: f32, size: f32,
    seed: vec3<i32>) -> u32 {
    let h = rel.y;
    if (h < 0.0 || h > height) {
        return 0u;
    }
    let reach = length(rel.xz);
    if (birch) {
        // Slim pale trunk under a few ragged leaf clumps.
        for (var i = 0; i < 4; i++) {
            let a = hash31(seed + vec3<i32>(i * 13, 3, i));
            let off = (vec2<f32>(a, fract(a * 7.3)) - 0.5) * radius * 0.9;
            let centre = vec3<f32>(off.x, height * (0.48 + 0.14 * f32(i)), off.y);
            let d = (rel - centre) * vec3<f32>(1.0, 1.25, 1.0);
            let clump = radius * (0.78 - 0.09 * f32(i)) + (j - 0.5) * 22.0;
            if (dot(d, d) < clump * clump && j > 0.14) {
                return 3u;
            }
        }
        if (h < height * 0.8 && reach < max(6.0, size * 0.75)) {
            return 6u;
        }
        return 0u;
    }
    // Spruce: many thin whorls that flare and step back, ragged at the rim.
    let skirt = height * 0.14;
    if (h > skirt) {
        let u = (h - skirt) / (height - skirt);
        let whorl = 1.0 - 0.45 * fract((h - skirt) / 46.0);
        let r = radius * (1.0 - u) * whorl + 5.0;
        if (reach < r - 8.0 + j * 16.0 && (reach < r * 0.55 || j > 0.2)) {
            return 2u;
        }
    }
    if (h < height * 0.85 && reach < max(8.0, size * 0.75)) {
        return 1u;
    }
    return 0u;
}

/// The tree of one grid cell, within the cell's span `lo_t..hi_t`.
fn forest_tree(o: vec3<f32>, d: vec3<f32>, inv: vec3<f32>, cell: vec2<i32>,
    lo_t: f32, hi_t: f32, best: ptr<function, Woods>) {
    let k = vec3<i32>(cell.x, 11, cell.y);
    let h0 = hash31(k);
    let h1 = hash31(k + vec3<i32>(31, 7, 5));
    let h2 = hash31(k + vec3<i32>(3, 29, 17));
    let jitter = (vec2<f32>(h0, fract(h1 * 9.7)) - 0.5) * 0.36;
    let c = forest_from_grid((vec2<f32>(cell) + 0.5 + jitter) * FOREST_CELL);
    let out = forest_outside(c);
    if (out < 70.0 || forest_road(c.x, c.y) < 125.0) {
        return;
    }
    let base = forest_ground(c.x, c.y) - 8.0;
    // Edge trees are a little lower; the wood rises behind them.
    let grow = mix(0.85, 1.1, smoothstep(0.0, 500.0, out));
    let birch = h1 < 0.2;
    var height = (420.0 + 210.0 * h2 * h2 + 70.0 * h1) * grow;
    var radius = 50.0 + 24.0 * h0;
    if (birch) {
        height *= 0.72;
    }
    let mn = vec3<f32>(c.x - radius - 8.0, base, c.y - radius - 8.0);
    let mx = vec3<f32>(c.x + radius + 8.0, base + height, c.y + radius + 8.0);
    var probe = Woods(1e30, vec3<f32>(0.0), 0u, 0.0, 0.0, 0u);
    forest_box(o, inv, mn, mx, lo_t, 1u, &probe);
    if (probe.t > hi_t || probe.t >= (*best).t) {
        return;
    }
    let leave = max((mn - o) * inv, (mx - o) * inv);
    let tb = min(min(min(leave.x, leave.y), leave.z), min(hi_t, (*best).t));
    // Coarser cubes once they would be only a few pixels wide.
    let size = select(10.0, 20.0, probe.t * frame.grade.w > 4.0);
    var t = probe.t;
    var n = probe.n;
    var v = vec3<i32>(floor((o + d * (t + 0.01)) / size));
    let forward = inv > vec3<f32>(0.0);
    let step = select(vec3<i32>(-1), vec3<i32>(1), forward);
    var next = ((vec3<f32>(v) + select(vec3<f32>(0.0), vec3<f32>(1.0), forward)) * size - o) * inv;
    let delta = abs(vec3<f32>(size) * inv);
    for (var i = 0u; i < TREE_STEPS; i++) {
        if (t > tb) {
            break;
        }
        let rel = (vec3<f32>(v) + 0.5) * size - vec3<f32>(c.x, base, c.y);
        let j = hash31(v);
        let kind = tree_cube(rel, height, radius, birch, j, size, k);
        if (kind != 0u) {
            (*best).t = t;
            (*best).n = n;
            (*best).kind = kind;
            (*best).seed = fract(h2 + 0.35 * j);
            (*best).up = o.y + d.y * t - base;
            return;
        }
        if (next.x < next.y && next.x < next.z) {
            t = next.x;
            next.x += delta.x;
            v.x += step.x;
            n = vec3<f32>(-f32(step.x), 0.0, 0.0);
        } else if (next.y < next.z) {
            t = next.y;
            next.y += delta.y;
            v.y += step.y;
            n = vec3<f32>(0.0, -f32(step.y), 0.0);
        } else {
            t = next.z;
            next.z += delta.z;
            v.z += step.z;
            n = vec3<f32>(0.0, 0.0, -f32(step.z));
        }
    }
}

/// Height of the closing treeline at distance `u` along the ring: narrow,
/// uneven spruce tips.
fn treeline_top(u: f32) -> f32 {
    let i = floor(u / 66.0);
    let tri = 1.0 - abs(fract(u / 66.0) * 2.0 - 1.0);
    let stepped = floor(tri * 8.0) / 8.0;
    return 200.0 + 260.0 * (0.35 + 0.65 * hash21(vec2<f32>(i, 5.0))) * stepped
        + 80.0 * value_noise2(vec2<f32>(u / 700.0, 3.0));
}

fn trace_forest(origin: vec3<f32>, dir: vec3<f32>, max_t: f32) -> Woods {
    var best = Woods(-1.0, vec3<f32>(0.0, 1.0, 0.0), 0u, 0.0, 0.0, 0u);
    if (frame.forest.x < 0.5) {
        return best;
    }
    let safe = select(dir, vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
    let inv = 1.0 / safe;
    let r = frame.forest_rect;
    let inner = forest_slab(origin, inv, r);
    // Start where the ray leaves the map (or here, if already outside).
    var t0 = 0.0;
    if (forest_outside(origin.xz) <= 0.0) {
        t0 = max(inner.y, 0.0);
    }
    // Out of render range, or already over the tallest tree and climbing.
    if (t0 > max_t || (dir.y >= 0.0 && origin.y + dir.y * t0 > FOREST_TOP)) {
        return best;
    }
    let outer_rect = r + vec4<f32>(-FOREST_DEPTH, -FOREST_DEPTH, FOREST_DEPTH, FOREST_DEPTH);
    let outer = forest_slab(origin, inv, outer_rect);
    var t_end = outer.y;
    if (t_end < t0) {
        return best;
    }
    // Ground under the ring (two fixed-point steps follow the swell).
    var floor_t = 1e30;
    if (dir.y < -1e-5) {
        var g = forest_ground(origin.x + dir.x * t0, origin.z + dir.z * t0);
        floor_t = (g - origin.y) * inv.y;
        let q = origin.xz + dir.xz * floor_t;
        g = forest_ground(q.x, q.y);
        floor_t = max((g - origin.y) * inv.y, t0);
    }
    let stop = min(min(t_end, floor_t), max_t);

    best.t = 1e30;
    let grid_o = forest_to_grid(origin.xz);
    var grid_d = forest_to_grid(safe.xz);
    grid_d = select(grid_d, vec2<f32>(1e-6), abs(grid_d) < vec2<f32>(1e-6));
    var cell = vec2<i32>(floor((grid_o + grid_d * (t0 + 0.01)) / FOREST_CELL));
    let step = vec2<i32>(select(-1, 1, grid_d.x > 0.0), select(-1, 1, grid_d.y > 0.0));
    let edge = (vec2<f32>(cell) + select(vec2<f32>(0.0), vec2<f32>(1.0), grid_d > vec2<f32>(0.0))) * FOREST_CELL;
    var next = (edge - grid_o) / grid_d;
    let delta = abs(vec2<f32>(FOREST_CELL) / grid_d);
    var t = t0;
    for (var i = 0u; i < FOREST_STEPS; i++) {
        if (t > stop) {
            break;
        }
        best.steps = i + 1u;
        let exit = min(next.x, next.y);
        forest_tree(origin, dir, inv, cell, t, min(exit, stop) + 0.5, &best);
        if (best.t < 1e29) {
            break;
        }
        t = exit;
        if (next.x < next.y) {
            next.x += delta.x;
            cell.x += step.x;
        } else {
            next.y += delta.y;
            cell.y += step.y;
        }
    }
    if (best.t < 1e29 && best.t <= stop + 0.5) {
        return best;
    }
    // Forest floor.
    let at_floor = origin.xz + dir.xz * floor_t;
    if (floor_t <= min(t_end, max_t) && forest_outside(at_floor) > 0.0) {
        best.t = floor_t;
        best.n = vec3<f32>(0.0, 1.0, 0.0);
        best.kind = select(0u, 5u, forest_road(at_floor.x, at_floor.y) < 100.0);
        best.up = 0.0;
        return best;
    }
    // The closing treeline on the far side of the ring, leaving outwards.
    if (t_end <= max_t && t_end >= t0) {
        let p = origin + dir * t_end;
        let along = select(p.x, p.z, min(abs(p.x - outer_rect.x), abs(p.x - outer_rect.z)) < 1.0);
        let up = p.y - forest_ground(p.x, p.z);
        if (up < treeline_top(along) && up > -200.0) {
            best.t = t_end;
            best.n = vec3<f32>(-sign(dir.x) * 0.5, 0.5, -sign(dir.z) * 0.5);
            best.kind = 4u;
            // One shade per tree column, broken up by leaf cubes.
            best.seed = fract(hash21(vec2<f32>(floor(along / 66.0), 9.0)) * 0.7
                + 0.3 * hash21(floor(vec2<f32>(along, up) / 14.0)));
            best.up = up;
            return best;
        }
    }
    // From above: an endless canopy beyond the ring.
    if (dir.y < -1e-5) {
        let tc = (FOREST_CANOPY - origin.y) * inv.y;
        if (tc > t_end && tc <= max_t) {
            let p = origin.xz + dir.xz * tc;
            best.t = tc;
            best.n = vec3<f32>(0.0, 1.0, 0.0);
            best.kind = 4u;
            best.seed = hash21(floor(p / 110.0));
            best.up = FOREST_CANOPY;
            return best;
        }
    }
    best.t = -1.0;
    return best;
}

fn shade_forest(w: Woods, origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let p = origin + dir * w.t;
    // Leaf cubes 10 across, fading to flat colour with distance.
    let cube = vec3<i32>(floor((p - w.n * 0.5) / 10.0));
    let fade = 1.0 - smoothstep(4.0, 14.0, w.t * frame.grade.w);
    let grain = (hash31(cube) - 0.5) * fade;
    var albedo = vec3<f32>(0.040, 0.080, 0.020);
    if (w.kind == 1u) {
        albedo = vec3<f32>(0.095, 0.055, 0.030);
    } else if (w.kind == 2u) {
        albedo = mix(vec3<f32>(0.034, 0.080, 0.026), vec3<f32>(0.085, 0.155, 0.034), w.seed);
    } else if (w.kind == 3u) {
        albedo = mix(vec3<f32>(0.120, 0.200, 0.030), vec3<f32>(0.240, 0.320, 0.040), w.seed);
    } else if (w.kind == 4u) {
        albedo = mix(vec3<f32>(0.022, 0.052, 0.022), vec3<f32>(0.060, 0.112, 0.030), w.seed);
    } else if (w.kind == 5u) {
        albedo = vec3<f32>(0.043, 0.043, 0.050);
    } else if (w.kind == 6u) {
        albedo = vec3<f32>(0.600, 0.570, 0.500);
    }
    albedo = albedo * (1.0 + grain * 0.55);
    let snow = frame.weather.x * smoothstep(0.5, 0.9, w.n.y);
    albedo = mix(albedo, vec3<f32>(0.80, 0.83, 0.88), snow * select(0.85, 0.35, w.kind == 1u));
    // Darker low down, where the crowns shade each other.
    let ao = mix(0.55, 1.0, smoothstep(0.0, 360.0, w.up));
    let ndl = max(dot(w.n, sun_dir()), 0.0);
    let direct = frame.sun_color.xyz * ndl * smoothstep(0.0, 0.03, sun_dir().y) * ao;
    return albedo * (direct + ambient(w.n) * ao);
}

/// Far wooded hills on the horizon, drawn into the sky.
fn ridge_color(dir: vec3<f32>, sky: vec3<f32>) -> vec3<f32> {
    let flat_len = length(dir.xz);
    if (flat_len < 1e-4 || dir.y > 0.2) {
        return sky;
    }
    let a = dir.xz / flat_len;
    let elev = dir.y / flat_len;
    var col = sky;
    for (var i = 1; i >= 0; i--) {
        let k = f32(i);
        let q = a * (3.2 + 2.1 * k) + vec2<f32>(11.0 * k, 4.0);
        let height = 0.035 + 0.030 * k + 0.075 * value_noise2(q) + 0.018 * value_noise2(q * 5.0)
            + 0.004 * value_noise2(q * 42.0);
        let cover = 1.0 - smoothstep(height - 0.002, height + 0.002, elev);
        let green = vec3<f32>(0.030, 0.062, 0.040) * (frame.ambient_sky.xyz + frame.sun_color.xyz * 0.35);
        let ridge = mix(green, mix(frame.fog_color.xyz, frame.sky_zenith.xyz, 0.45), 0.34 + 0.22 * k);
        col = mix(col, ridge, cover);
    }
    return col;
}

/// Near plane (cube units) of the reverse-Z depth the march writes so later
/// raster passes (vehicles, props) depth-test against the voxel world.
/// Must match `voxel_march::MARCH_DEPTH_NEAR`.
const DEPTH_NEAR: f32 = 1.0;

struct FragOut {
    @location(0) color: vec4<f32>,
    /// Reverse-Z: `near / view_z` (1 at the near plane, 0 at infinity / sky).
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_main(in: VertexOut) -> FragOut {
    var out: FragOut;
    out.color = march_color(in);
    out.depth = march_depth;
    return out;
}

struct FragOutTaa {
    @location(0) color: vec4<f32>,
    /// The march's own colour: passes drawn into the scene afterwards
    /// (vehicles, particles) differ from it, which the TAA resolve reads as
    /// "no history here".
    @location(1) own: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

/// `fs_main` for temporal upscaling (rays jittered by `frame.jitter`).
@fragment
fn fs_main_taa(in: VertexOut) -> FragOutTaa {
    var out: FragOutTaa;
    out.color = march_color(in);
    out.own = out.color;
    out.depth = march_depth;
    return out;
}

var<private> march_depth: f32 = 0.0;

fn march_color(in: VertexOut) -> vec4<f32> {
    // UV from clip xy (`uv = pos * 0.5 + 0.5`) with wgpu Y-up → NDC `uv*2-1`
    // (no extra Y flip). +ndc.y aims along cam_up (sky when pitch ≈ 0).
    // `jitter` is zero unless temporal upscaling is on.
    let ndc = in.uv * 2.0 - 1.0 + frame.jitter.xy;
    let half_v = frame.tan_half_fov_y;
    let half_h = half_v * frame.aspect;
    let dir = normalize(
        frame.cam_forward.xyz
            + frame.cam_right.xyz * (ndc.x * half_h)
            + frame.cam_up.xyz * (ndc.y * half_v)
    );
    let origin = frame.camera_pos.xyz;

    // The backdrop forest is intersected first: nothing of the map lies
    // beyond it, so a ray that hits it stops the voxel march there.
    let far_clip = max(frame.grade.y, 1.0);
    let woods = trace_forest(origin, dir, far_clip);
    let max_t = select(far_clip, min(far_clip, woods.t + 8.0), woods.t >= 0.0);
    // Beam pre-pass: the whole screen tile is clear of solid columns up to
    // `t_beam`, so the ray may start there. A tile clear well past `max_t`
    // misses (every hit of the full march lies within a brick of `max_t`).
    let t_beam = beam_start(in.clip.xy);
    var traced: TraceOut;
    if (t_beam >= max_t + BEAM_TAIL) {
        traced = trace_miss(0u, max_t);
    } else {
        let t0 = max(min(t_beam, max_t - BEAM_TAIL), 0.0);
        // T3.1: dither the start inside the beam-proven air ([0, t_beam] is
        // air for the whole tile cone), so each frame samples the coarse band
        // at a different phase and budget truncations decorrelate for TAAU.
        // Zero when the beam is off or the tile unresolved (`t_beam == 0`) —
        // there is no proven-air interval to dither inside, and starting past
        // unproven air could tunnel through near solids.
        let h = hash21(in.clip.xy + frame.jitter.xy * 1024.0);
        let t0_d = clamp(t0 + (2.0 * h - 1.0) * BRICK_SIZE, 0.0, max(t_beam, 0.0));
        traced = trace_world_from(origin, dir, frame.max_steps, max_t, 1, 0.0, t0_d, FAR_STEP_BUDGET);
    }
    // Depth before any early return: every fragment writes `march_depth`
    // (sky pixels keep the 0.0 init), so the step readout below cannot leak
    // stale depth into `out.depth` for `debug_mode == 3`.
    let in_woods = woods.t >= 0.0 && (traced.hit.w < 0.0 || woods.t < traced.t);
    if (in_woods) {
        let view_z = max(woods.t * dot(dir, frame.cam_forward.xyz), DEPTH_NEAR);
        march_depth = clamp(DEPTH_NEAR / view_z, 0.0, 1.0);
    } else if (traced.hit.w >= 0.0) {
        let view_z = max(traced.t * dot(dir, frame.cam_forward.xyz), DEPTH_NEAR);
        march_depth = clamp(DEPTH_NEAR / view_z, 0.0, 1.0);
    }
    if (frame.debug_mode == 3u) {
        // Step readout for tests / benchmarks: world steps in r (low byte)
        // and g (high byte), backdrop-forest steps in b. Never encoded.
        return vec4<f32>(
            f32(traced.steps & 255u) / 255.0,
            f32((traced.steps >> 8u) & 255u) / 255.0,
            f32(min(woods.steps, 255u)) / 255.0,
            1.0,
        );
    }
    var color: vec3<f32>;
    if (frame.debug_mode == 1u) {
        color = heatmap_color(traced.steps + woods.steps);
    } else if (in_woods) {
        color = apply_haze(shade_forest(woods, origin, dir), dir, woods.t * 0.5);
        color = tonemap(grade(color));
    } else if (traced.hit.w < 0.0) {
        color = sky_color(dir, true);
        color = tonemap(grade(color));
    } else {
        color = shade(traced, origin, dir);
        color = apply_haze(color, dir, traced.t);
        color = tonemap(grade(color));
        if (frame.debug_mode == 2u && traced.cell.w != 1) {
            color = mix(color, lod_tint(traced.cell.w), 0.45);
        }
    }
    // Tiny dither so the sky gradient doesn't band in 8-bit.
    let d = hash21(in.clip.xy) - 0.5;
    if (frame.grade.z > 0.5) {
        color = linear_to_srgb(color) + d / 255.0;
    } else {
        // The sRGB target encodes for us; dither in the encoded domain ≈ linear/12.
        color = max(color + d / 1024.0, vec3<f32>(0.0));
    }
    return vec4<f32>(color, 1.0);
}

// ---------------------------------------------------------------------------
// Beam pre-pass (`cs_beam`): one conservative cone per screen tile.
//
// Every primary ray of a tile stays within `t * chord` of the tile's centre
// ray (chord = largest |d_pixel - d_centre|, corners padded a pixel for the
// TAAU jitter). The centre ray is swept through the column skip grid in
// segments; a segment is clear when the box round it, grown by that radius
// plus `BEAM_PAD`, overlaps no solid column range (coarse 8×8 tiles first,
// then brick columns). Everything the march can hit (cubes, 2×/4× cells,
// ring-3 brick boxes, field proxies, residue slabs) lies inside its brick
// column's solid range, so the full-res ray may start at the cleared
// distance. The backdrop forest, ridges and clouds are traced per pixel as
// before; they never read this.
// ---------------------------------------------------------------------------

/// Extra clearance round the cone (cubes): more than a brick diagonal
/// (8·√3 ≈ 13.9), which also covers float error and residue slab height.
const BEAM_PAD: f32 = 14.0;
/// A brick diagonal plus slack: hits of the full march never lie further
/// than this past the last brick it entered.
const BEAM_TAIL: f32 = 16.0;
const BEAM_ITERS: u32 = 160u;
/// Coarse tiles / brick columns one segment may test before it is halved.
const BEAM_MAX_TILES: i32 = 25;
const BEAM_MAX_COLUMNS: i32 = 64;
const BEAM_MIN_SEGMENT: f32 = 8.0;
const BEAM_MAX_SEGMENT: f32 = 1024.0;

/// Start distance of the primary ray through render pixel `clip` (0 = off).
fn beam_start(clip: vec2<f32>) -> f32 {
    if (frame.beam.x < 0.5) {
        return 0.0;
    }
    let tile = vec2<i32>(clip / frame.beam.x);
    return textureLoad(beam_tex, tile, 0).r;
}

/// Primary-ray direction through render-pixel position `px` (y down, pixel
/// edges at integers): the mapping of `march_color` without jitter.
fn beam_dir(px: vec2<f32>) -> vec3<f32> {
    let ndc = vec2<f32>(px.x / frame.beam.y * 2.0 - 1.0, 1.0 - px.y / frame.beam.z * 2.0);
    let half_v = frame.tan_half_fov_y;
    let half_h = half_v * frame.aspect;
    return normalize(
        frame.cam_forward.xyz
            + frame.cam_right.xyz * (ndc.x * half_h)
            + frame.cam_up.xyz * (ndc.y * half_v)
    );
}

/// Top (cube Y, exclusive) of coarse tile `(tx, tz)`; very low when empty
/// or outside the grid (nothing outside the grid is ever drawn).
fn beam_tile_top(tx: i32, tz: i32) -> f32 {
    if (!column_in_grid(tx * i32(TILE_BRICKS), tz * i32(TILE_BRICKS))) {
        return -1e30;
    }
    let ptx = wrap_index(tx, frame.tiles_x);
    let ptz = wrap_index(tz, frame.tiles_z);
    let base = frame.height_size_x * frame.height_size_z * 2u;
    let w = column_skips[base + ptz * frame.tiles_x + ptx];
    if (w < -2147483000) {
        return -1e30;
    }
    return f32(w) + 1.0;
}

/// True when brick column `(bx, bz)` has solid cubes in `[ylo, yhi]`.
fn beam_column_blocks(bx: i32, bz: i32, ylo: f32, yhi: f32) -> bool {
    let col = column_at(bx, bz);
    if (col.x > col.y) {
        return false;
    }
    var mn = col.x;
    if (proxy_safe(col)) {
        mn = col.x + PROXY_SAFE_BIAS;
    }
    // +1: top face of the highest cube; +0.25: residue slab on top of it.
    return yhi >= f32(mn) && ylo <= f32(col.y) + 1.25;
}

/// True when no solid column range meets the box `[lo, hi]`.
fn beam_region_clear(lo: vec3<f32>, hi: vec3<f32>) -> bool {
    if (lo.y > f32(frame.world_max_y) + 1.25) {
        return true;
    }
    let tile_cubes = f32(TILE_BRICKS) * BRICK_SIZE;
    let t0 = vec2<i32>(floor(lo.xz / tile_cubes));
    let t1 = vec2<i32>(floor(hi.xz / tile_cubes));
    let tn = t1 - t0 + vec2<i32>(1);
    if (tn.x * tn.y <= BEAM_MAX_TILES) {
        var clear = true;
        for (var tz = t0.y; tz <= t1.y; tz++) {
            for (var tx = t0.x; tx <= t1.x; tx++) {
                if (beam_tile_top(tx, tz) + 0.25 >= lo.y) {
                    clear = false;
                }
            }
        }
        if (clear) {
            return true;
        }
    }
    let c0 = vec2<i32>(floor(lo.xz / BRICK_SIZE));
    let c1 = vec2<i32>(floor(hi.xz / BRICK_SIZE));
    let cn = c1 - c0 + vec2<i32>(1);
    if (cn.x * cn.y > BEAM_MAX_COLUMNS) {
        return false;
    }
    for (var bz = c0.y; bz <= c1.y; bz++) {
        for (var bx = c0.x; bx <= c1.x; bx++) {
            if (beam_column_blocks(bx, bz, lo.y, hi.y)) {
                return false;
            }
        }
    }
    return true;
}

/// Moves `s` below the band `[a, b + span)` when it lies in it, so the full
/// march evaluates the first brick / column on the same side of a LOD ring
/// or field-proxy start as a march from the eye would.
fn beam_avoid(s: f32, a: f32, b: f32, span: f32) -> f32 {
    if (a > 0.0 && s >= a && s < b + span) {
        return max(a - 1.0, 0.0);
    }
    return s;
}

/// Cleared distance of the cone (`origin`, centre `dc`, spread `chord`).
fn beam_clear(origin: vec3<f32>, dc: vec3<f32>, chord: f32, far: f32) -> f32 {
    var t = 0.0;
    var seg = 64.0;
    for (var i = 0u; i < BEAM_ITERS; i++) {
        if (t >= far) {
            break;
        }
        let t1 = min(t + seg, far);
        let r = t1 * chord + BEAM_PAD;
        let p0 = origin + dc * t;
        let p1 = origin + dc * t1;
        if (beam_region_clear(min(p0, p1) - vec3<f32>(r), max(p0, p1) + vec3<f32>(r))) {
            t = t1;
            seg = min(seg * 2.0, BEAM_MAX_SEGMENT);
        } else if (seg > BEAM_MIN_SEGMENT) {
            seg = seg * 0.5;
        } else {
            break;
        }
    }
    return t;
}

/// Safe start distance for render-pixel tile `tile`.
fn beam_tile(tile: vec2<u32>) -> f32 {
    // Rays only skip with the height grid (it is what proves air).
    if (!skip_height()) {
        return 0.0;
    }
    let size = frame.beam.x;
    let lo = vec2<f32>(tile) * size - vec2<f32>(1.0);
    let hi = min((vec2<f32>(tile) + vec2<f32>(1.0)) * size, frame.beam.yz) + vec2<f32>(1.0);
    let dc = beam_dir((lo + hi) * 0.5);
    var chord = 0.0;
    chord = max(chord, length(beam_dir(lo) - dc));
    chord = max(chord, length(beam_dir(hi) - dc));
    chord = max(chord, length(beam_dir(vec2<f32>(lo.x, hi.y)) - dc));
    chord = max(chord, length(beam_dir(vec2<f32>(hi.x, lo.y)) - dc));
    chord *= 1.01;
    let far = frame.beam.w;
    var s = beam_clear(frame.camera_pos.xyz, dc, chord, far);
    if (s >= far) {
        return s;
    }
    // Ring / proxy decisions are taken where the march enters a brick or a
    // column; keep the start out of the bands where that would differ.
    let xz = max(length(dc.xz) - chord, 1e-3);
    let column_span = min(BRICK_SIZE * 1.5 / xz, 1e6) + BEAM_TAIL;
    for (var k = 0; k < 2; k++) {
        if (frame.lod_enter > 0.0) {
            s = beam_avoid(s, frame.lod_enter, frame.lod_enter, BEAM_TAIL);
            s = beam_avoid(s, frame.lod_enter * 2.0, frame.lod_enter * 2.0, BEAM_TAIL);
            if (frame.far_lod.x > 0.0) {
                s = beam_avoid(s, frame.far_lod.x, frame.far_lod.x, BEAM_TAIL);
            }
        }
        if (frame.far_lod.y > 0.0) {
            s = beam_avoid(
                s,
                frame.far_lod.y * (1.0 - frame.far_lod.z),
                frame.far_lod.y * (1.0 + frame.far_lod.z),
                column_span,
            );
        }
    }
    return s;
}

@compute @workgroup_size(8, 8)
fn cs_beam(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(beam_out);
    if (id.x >= dims.x || id.y >= dims.y) {
        return;
    }
    textureStore(beam_out, vec2<i32>(id.xy), vec4<f32>(beam_tile(id.xy), 0.0, 0.0, 0.0));
}
