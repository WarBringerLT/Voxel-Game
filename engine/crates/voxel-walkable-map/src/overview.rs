//! Top-down ("eagle eye") map of the farm: a plot raster made from the
//! layout while the map is generated, and a shaded colour image rendered
//! from the finished world. The full map screen (`M`) and the minimap draw
//! these; nothing here ray-marches.
//!
//! Orientation is north-up: image row 0 is the map's north edge (largest
//! Z), column 0 its west edge (smallest X).

use std::collections::VecDeque;

use voxel_blocks::BlockTable;
use voxel_bricks::{BRICK_SIZE, BrickMap, BrickPos, VOXEL_SIZE_M};

use crate::crops::{CropKind, GrowthStage};
use crate::{MAP_BOUNDS_MAX, MAP_BOUNDS_MIN};

/// Cubes per overview pixel along X and Z (4 cubes ≈ 10 cm).
pub const OVERVIEW_CUBES_PER_PX: i32 = 4;

/// Plots smaller than this (road slivers) get no number.
const MIN_PLOT_M2: f32 = 120.0;

/// One numbered field plot.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotInfo {
    /// 1-based number shown on the map (reading order, north-west first).
    pub number: u16,
    /// Layout key of the plot's largest crop piece (which side of every
    /// road / track it lies on).
    pub key: u32,
    /// Main crop and stage (largest piece; a field may hold two crops).
    pub crop: CropKind,
    pub stage: GrowthStage,
    /// Field area in square metres (sum of its overview pixels).
    pub area_m2: f32,
    /// Area-weighted centre in cubes (`x`, `z`).
    pub center: [f32; 2],
    /// A pixel well inside the plot for its label (`col`, `row`).
    pub label_px: [u32; 2],
    /// Pixel bounds `[col0, row0, col1, row1]` (inclusive).
    pub bounds_px: [u32; 4],
}

impl PlotInfo {
    /// Area in hectares (10 000 m²).
    pub fn hectares(&self) -> f32 {
        self.area_m2 / 10_000.0
    }

    /// Area in ares (100 m²).
    pub fn ares(&self) -> f32 {
        self.area_m2 / 100.0
    }

    /// "0.12 ha · 12.3 a · 1 234 m²" style label.
    pub fn size_label(&self) -> String {
        format!(
            "{:.2} ha · {:.1} a · {} m²",
            self.hectares(),
            self.ares(),
            group_thousands(self.area_m2.round() as u64)
        )
    }
}

/// `12345` → `"12 345"` (thin grouping that reads well on the map).
pub fn group_thousands(v: u64) -> String {
    let digits = v.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// Plot raster for the whole map (always the full map, even for region
/// builds: the layout is decided everywhere).
#[derive(Clone, PartialEq)]
pub struct PlotLayout {
    pub width: u32,
    pub height: u32,
    /// Plot number per pixel (`0` = not a numbered plot), row-major.
    pub ids: Vec<u16>,
    pub plots: Vec<PlotInfo>,
}

impl std::fmt::Debug for PlotLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlotLayout")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("plots", &self.plots.len())
            .finish_non_exhaustive()
    }
}

impl PlotLayout {
    /// Pixel of cube `(x, z)` (clamped to the image).
    pub fn pixel_of(&self, x: f32, z: f32) -> (u32, u32) {
        let col = ((x - MAP_BOUNDS_MIN[0] as f32) / OVERVIEW_CUBES_PER_PX as f32).floor();
        let row = ((MAP_BOUNDS_MAX[2] as f32 - z) / OVERVIEW_CUBES_PER_PX as f32).floor();
        (
            (col.max(0.0) as u32).min(self.width - 1),
            (row.max(0.0) as u32).min(self.height - 1),
        )
    }

    /// Cube `(x, z)` at the centre of pixel `(col, row)`.
    pub fn cube_of(col: f32, row: f32) -> [f32; 2] {
        [
            MAP_BOUNDS_MIN[0] as f32 + col * OVERVIEW_CUBES_PER_PX as f32,
            MAP_BOUNDS_MAX[2] as f32 - row * OVERVIEW_CUBES_PER_PX as f32,
        ]
    }

    /// The numbered plot under cube `(x, z)`.
    pub fn plot_at(&self, x: f32, z: f32) -> Option<&PlotInfo> {
        let (c, r) = self.pixel_of(x, z);
        let id = self.ids[(r * self.width + c) as usize];
        self.plot(id)
    }

    pub fn plot(&self, number: u16) -> Option<&PlotInfo> {
        (number > 0)
            .then(|| self.plots.get(number as usize - 1))
            .flatten()
    }
}

/// What the layout says about one cube column, for the raster.
pub(crate) struct PlotSample {
    pub key: u32,
    pub crop: CropKind,
    pub stage: GrowthStage,
}

/// Rasterises plots from `sample(x, z)` (Some inside a field plot) on
/// worker threads, splits each layout key into connected pieces and
/// numbers the pieces in reading order.
pub(crate) fn build_plot_layout(
    sample: impl Fn(i32, i32) -> Option<PlotSample> + Sync,
) -> PlotLayout {
    let width = ((MAP_BOUNDS_MAX[0] - MAP_BOUNDS_MIN[0]) / OVERVIEW_CUBES_PER_PX) as u32;
    let height = ((MAP_BOUNDS_MAX[2] - MAP_BOUNDS_MIN[2]) / OVERVIEW_CUBES_PER_PX) as u32;
    let n = (width * height) as usize;
    // Per pixel: layout key + 1 (0 = not a plot), crop and stage indices.
    let mut keys = vec![0u32; n];
    let mut looks = vec![(0u8, 0u8); n];
    let rows_per = (height as usize).div_ceil(crate::generate::worker_count());
    std::thread::scope(|scope| {
        let mut rest_k = keys.as_mut_slice();
        let mut rest_l = looks.as_mut_slice();
        let mut row0 = 0usize;
        while !rest_k.is_empty() {
            let take = (rows_per * width as usize).min(rest_k.len());
            let (k, rk) = rest_k.split_at_mut(take);
            let (l, rl) = rest_l.split_at_mut(take);
            rest_k = rk;
            rest_l = rl;
            let sample = &sample;
            let r0 = row0;
            scope.spawn(move || {
                for (i, (key, look)) in k.iter_mut().zip(l.iter_mut()).enumerate() {
                    let row = r0 + i / width as usize;
                    let col = i % width as usize;
                    let [x, z] = PlotLayout::cube_of(col as f32 + 0.5, row as f32 + 0.5);
                    if let Some(s) = sample(x as i32, z as i32) {
                        *key = s.key + 1;
                        *look = (crop_index(s.crop), s.stage.index() as u8);
                    }
                }
            });
            row0 += rows_per;
        }
    });

    // Connected pieces of equal key (4-neighbour flood fill).
    let px_m2 = (OVERVIEW_CUBES_PER_PX as f32 * VOXEL_SIZE_M).powi(2);
    let mut comp = vec![u32::MAX; n];
    struct Piece {
        key: u32,
        look: (u8, u8),
        count: u32,
        sum: [f64; 2],
        bounds: [u32; 4],
        pixels_start: usize,
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut members: Vec<u32> = Vec::new();
    let mut queue = VecDeque::new();
    for start in 0..n {
        if keys[start] == 0 || comp[start] != u32::MAX {
            continue;
        }
        let id = pieces.len() as u32;
        let key = keys[start];
        let mut piece = Piece {
            key,
            look: looks[start],
            count: 0,
            sum: [0.0; 2],
            bounds: [u32::MAX, u32::MAX, 0, 0],
            pixels_start: members.len(),
        };
        comp[start] = id;
        queue.push_back(start);
        while let Some(i) = queue.pop_front() {
            members.push(i as u32);
            let (c, r) = ((i % width as usize) as u32, (i / width as usize) as u32);
            piece.count += 1;
            piece.sum[0] += c as f64;
            piece.sum[1] += r as f64;
            piece.bounds = [
                piece.bounds[0].min(c),
                piece.bounds[1].min(r),
                piece.bounds[2].max(c),
                piece.bounds[3].max(r),
            ];
            // A plot is a physically bounded field: pieces with different
            // layout keys (crop changes mid-field) join into one plot.
            let mut visit = |j: usize| {
                if keys[j] != 0 && comp[j] == u32::MAX {
                    comp[j] = id;
                    queue.push_back(j);
                }
            };
            if c > 0 {
                visit(i - 1);
            }
            if c + 1 < width {
                visit(i + 1);
            }
            if r > 0 {
                visit(i - width as usize);
            }
            if r + 1 < height {
                visit(i + width as usize);
            }
        }
        pieces.push(piece);
    }

    // Number the real fields in reading order: bands of the map's height,
    // west to east inside a band.
    let band = (height / 5).max(1) as f64;
    let mut order: Vec<usize> = (0..pieces.len())
        .filter(|&p| pieces[p].count as f32 * px_m2 >= MIN_PLOT_M2)
        .collect();
    order.sort_by(|&a, &b| {
        let (pa, pb) = (&pieces[a], &pieces[b]);
        let ca = [pa.sum[0] / pa.count as f64, pa.sum[1] / pa.count as f64];
        let cb = [pb.sum[0] / pb.count as f64, pb.sum[1] / pb.count as f64];
        ((ca[1] / band).floor(), ca[0])
            .partial_cmp(&((cb[1] / band).floor(), cb[0]))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut number_of = vec![0u16; pieces.len()];
    let mut plots = Vec::with_capacity(order.len());
    for (k, &p) in order.iter().enumerate() {
        let piece = &pieces[p];
        let number = (k + 1) as u16;
        number_of[p] = number;
        let centre_px = [
            piece.sum[0] / piece.count as f64,
            piece.sum[1] / piece.count as f64,
        ];
        let label_px = label_pixel(
            &members[piece.pixels_start..piece.pixels_start + piece.count as usize],
            &comp,
            p as u32,
            width,
            height,
            centre_px,
        );
        let centre = PlotLayout::cube_of(centre_px[0] as f32 + 0.5, centre_px[1] as f32 + 0.5);
        // Majority crop / stage and layout key over the plot's pixels.
        let mut votes: std::collections::HashMap<(u32, (u8, u8)), u32> = Default::default();
        for &m in &members[piece.pixels_start..piece.pixels_start + piece.count as usize] {
            *votes
                .entry((keys[m as usize], looks[m as usize]))
                .or_default() += 1;
        }
        let (key, look) = votes
            .into_iter()
            .max_by_key(|&(k, v)| (v, std::cmp::Reverse(k)))
            .map(|(k, _)| k)
            .unwrap_or((piece.key, piece.look));
        plots.push(PlotInfo {
            number,
            key: key - 1,
            crop: CropKind::ALL[look.0 as usize],
            stage: GrowthStage::ALL[look.1 as usize],
            area_m2: piece.count as f32 * px_m2,
            center: centre,
            label_px,
            bounds_px: piece.bounds,
        });
    }
    let ids = comp
        .iter()
        .map(|&c| {
            if c == u32::MAX {
                0
            } else {
                number_of[c as usize]
            }
        })
        .collect();
    PlotLayout {
        width,
        height,
        ids,
        plots,
    }
}

fn crop_index(crop: CropKind) -> u8 {
    CropKind::ALL.iter().position(|&c| c == crop).unwrap_or(0) as u8
}

/// The plot pixel nearest its centroid that sits deepest inside (so the
/// label is not drawn over a road on L-shaped plots).
fn label_pixel(
    members: &[u32],
    comp: &[u32],
    id: u32,
    width: u32,
    height: u32,
    centre: [f64; 2],
) -> [u32; 2] {
    let inside = |c: i64, r: i64| {
        c >= 0
            && r >= 0
            && (c as u32) < width
            && (r as u32) < height
            && comp[(r as u32 * width + c as u32) as usize] == id
    };
    let mut best = (f64::MIN, [centre[0] as u32, centre[1] as u32]);
    // Sample a few hundred member pixels; score = clearance − distance.
    let step = (members.len() / 400).max(1);
    for &i in members.iter().step_by(step) {
        let (c, r) = ((i % width) as i64, (i / width) as i64);
        let mut clear = 0i64;
        'grow: for d in (8..160).step_by(8) {
            for (dc, dr) in [(d, 0), (-d, 0), (0, d), (0, -d)] {
                if !inside(c + dc, r + dr) {
                    break 'grow;
                }
            }
            clear = d;
        }
        let dist = ((c as f64 - centre[0]).powi(2) + (r as f64 - centre[1]).powi(2)).sqrt();
        let score = clear.min(60) as f64 * 2.0 - dist * 0.5;
        if score > best.0 {
            best = (score, [c as u32, r as u32]);
        }
    }
    best.1
}

/// Shaded colour image of the finished world (RGBA8, `width × height`,
/// same pixel grid as [`PlotLayout`]). Each pixel blends 2×2 column samples
/// of the top visible cube, lit by a north-west sun with hill shading and
/// cast shadows from the height field (trees and buildings throw shade),
/// so the map reads as a 3D view from straight above.
pub fn render_overview(world: &BrickMap) -> (u32, u32, Vec<u8>) {
    let width = ((MAP_BOUNDS_MAX[0] - MAP_BOUNDS_MIN[0]) / OVERVIEW_CUBES_PER_PX) as u32;
    let height = ((MAP_BOUNDS_MAX[2] - MAP_BOUNDS_MIN[2]) / OVERVIEW_CUBES_PER_PX) as u32;
    let table = BlockTable::builtin();
    let mut colours = [[255.0f32, 0.0, 255.0]; 256];
    for b in table.blocks() {
        if (b.id as usize) < 256 {
            let c = b.base_color;
            colours[b.id as usize] = [c.r as f32, c.g as f32, c.b as f32];
        }
    }

    // Brick-column Y ranges so each column scan starts at its top brick.
    let bx0 = MAP_BOUNDS_MIN[0].div_euclid(BRICK_SIZE);
    let bz0 = MAP_BOUNDS_MIN[2].div_euclid(BRICK_SIZE);
    let bw = ((MAP_BOUNDS_MAX[0] - MAP_BOUNDS_MIN[0]) / BRICK_SIZE) as usize;
    let bd = ((MAP_BOUNDS_MAX[2] - MAP_BOUNDS_MIN[2]) / BRICK_SIZE) as usize;
    let mut span = vec![(i32::MAX, i32::MIN); bw * bd];
    for (pos, _) in world.iter_bricks() {
        let (ix, iz) = (pos.x - bx0, pos.z - bz0);
        if ix < 0 || iz < 0 || ix as usize >= bw || iz as usize >= bd {
            continue;
        }
        let s = &mut span[iz as usize * bw + ix as usize];
        s.0 = s.0.min(pos.y);
        s.1 = s.1.max(pos.y);
    }
    let top_cube = |x: i32, z: i32| -> Option<(i32, u16)> {
        let (bx, bz) = (x.div_euclid(BRICK_SIZE), z.div_euclid(BRICK_SIZE));
        let (ix, iz) = (bx - bx0, bz - bz0);
        if ix < 0 || iz < 0 || ix as usize >= bw || iz as usize >= bd {
            return None;
        }
        let (lo, hi) = span[iz as usize * bw + ix as usize];
        let (lx, lz) = (x.rem_euclid(BRICK_SIZE), z.rem_euclid(BRICK_SIZE));
        let bit = 1u64 << (lx + 8 * lz);
        let mut by = hi;
        while by >= lo {
            if let Some(brick) = world.brick(BrickPos::new(bx, by, bz)) {
                let words = brick.mask().words();
                for ly in (0..8).rev() {
                    if words[ly] & bit != 0 {
                        let idx =
                            voxel_bricks::voxel_index_in_brick([lx as u32, ly as u32, lz as u32]);
                        return Some((by * BRICK_SIZE + ly as i32, brick.get(idx)));
                    }
                }
            }
            by -= 1;
        }
        None
    };

    // Pass 1: colour + height per pixel.
    let n = (width * height) as usize;
    let mut base = vec![[0.0f32; 3]; n];
    let mut heights = vec![0.0f32; n];
    let rows_per = (height as usize).div_ceil(crate::generate::worker_count());
    std::thread::scope(|scope| {
        for (chunk, (b, h)) in base
            .chunks_mut(rows_per * width as usize)
            .zip(heights.chunks_mut(rows_per * width as usize))
            .enumerate()
        {
            let top_cube = &top_cube;
            let colours = &colours;
            scope.spawn(move || {
                for (i, (bc, hh)) in b.iter_mut().zip(h.iter_mut()).enumerate() {
                    let row = chunk * rows_per + i / width as usize;
                    let col = i % width as usize;
                    let [x, z] = PlotLayout::cube_of(col as f32, row as f32);
                    let (x, z) = (x as i32, z as i32 - 1);
                    let mut sum = [0.0f32; 3];
                    let mut top = f32::MIN;
                    let mut k = 0.0;
                    for (dx, dz) in [(1, -1), (3, -1), (1, -3), (3, -3)] {
                        if let Some((y, id)) = top_cube(x + dx, z + dz) {
                            let c = colours[id as usize];
                            sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
                            top = top.max(y as f32);
                            k += 1.0;
                        }
                    }
                    if k > 0.0 {
                        *bc = [sum[0] / k, sum[1] / k, sum[2] / k];
                        *hh = top;
                    } else {
                        *bc = [40.0, 60.0, 40.0];
                        *hh = 0.0;
                    }
                }
            });
        }
    });

    // Pass 2: hill shade + cast shadows.
    let mut rgba = vec![0u8; n * 4];
    let px = OVERVIEW_CUBES_PER_PX as f32;
    // Sun from the north-west (up the image, left), ~35° high.
    let sun = {
        let v = [-0.55f32, 0.62, 0.55]; // x east, y up, z north
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let rise_per_px = sun[1] / (sun[0] * sun[0] + sun[2] * sun[2]).sqrt() * px;
    // Pixel step toward the sun: west = col−1, north = row−1.
    let step = {
        let l = (sun[0] * sun[0] + sun[2] * sun[2]).sqrt();
        [sun[0] / l, -sun[2] / l]
    };
    std::thread::scope(|scope| {
        for (chunk, out) in rgba.chunks_mut(rows_per * width as usize * 4).enumerate() {
            let (base, heights) = (&base, &heights);
            scope.spawn(move || {
                let h = |c: i64, r: i64| -> f32 {
                    let c = c.clamp(0, width as i64 - 1) as usize;
                    let r = r.clamp(0, height as i64 - 1) as usize;
                    heights[r * width as usize + c]
                };
                for (i, o) in out.chunks_mut(4).enumerate() {
                    let row = (chunk * rows_per + i / width as usize) as i64;
                    let col = (i % width as usize) as i64;
                    let here = h(col, row);
                    // Normal from central differences (x east, z north).
                    let dx = (h(col + 1, row) - h(col - 1, row)) / (2.0 * px);
                    let dz = (h(col, row - 1) - h(col, row + 1)) / (2.0 * px);
                    let nl = (dx * dx + 1.0 + dz * dz).sqrt();
                    let normal = [-dx / nl, 1.0 / nl, -dz / nl];
                    let lambert =
                        (normal[0] * sun[0] + normal[1] * sun[1] + normal[2] * sun[2]).max(0.0);
                    // Cast shadow: walk toward the sun over the height field.
                    let mut lit = 1.0f32;
                    let mut t = 1.0f32;
                    while t < 90.0 {
                        let sc = col as f32 + step[0] * t;
                        let sr = row as f32 + step[1] * t;
                        let ray = here + rise_per_px * t;
                        let occ = h(sc.round() as i64, sr.round() as i64);
                        if occ > ray + 1.5 {
                            lit = 0.0;
                            break;
                        }
                        if ray > 420.0 {
                            break;
                        }
                        t += if t < 12.0 { 1.0 } else { 2.0 };
                    }
                    // Ambient occlusion-ish: darker in hollows next to tall things.
                    let around =
                        (h(col - 3, row) + h(col + 3, row) + h(col, row - 3) + h(col, row + 3))
                            * 0.25;
                    let ao = (1.0 - ((around - here).max(0.0) / 60.0)).clamp(0.55, 1.0);
                    let light = (0.42 + 0.75 * lambert * (0.35 + 0.65 * lit)) * ao;
                    let c = base[row as usize * width as usize + col as usize];
                    // Warm sun / cool shade tint like the in-game grade.
                    let tint = if lit > 0.5 {
                        [1.04, 1.0, 0.94]
                    } else {
                        [0.88, 0.94, 1.06]
                    };
                    for k in 0..3 {
                        o[k] = (c[k] * light * tint[k]).clamp(0.0, 255.0) as u8;
                    }
                    o[3] = 255;
                }
            });
        }
    });
    (width, height, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_grouping() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1234), "1 234");
        assert_eq!(group_thousands(1234567), "1 234 567");
    }

    #[test]
    fn pixel_and_cube_round_trip() {
        let layout = PlotLayout {
            width: ((MAP_BOUNDS_MAX[0] - MAP_BOUNDS_MIN[0]) / OVERVIEW_CUBES_PER_PX) as u32,
            height: ((MAP_BOUNDS_MAX[2] - MAP_BOUNDS_MIN[2]) / OVERVIEW_CUBES_PER_PX) as u32,
            ids: Vec::new(),
            plots: Vec::new(),
        };
        let [x, z] = PlotLayout::cube_of(10.5, 20.5);
        assert_eq!(layout.pixel_of(x, z), (10, 20));
        // North-up: row 0 is the north edge.
        assert_eq!(layout.pixel_of(0.0, MAP_BOUNDS_MAX[2] as f32 - 1.0).1, 0);
    }
}
