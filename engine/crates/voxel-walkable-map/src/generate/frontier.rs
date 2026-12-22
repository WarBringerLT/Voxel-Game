//! The open world around the designed farm (the *frontier*).
//!
//! Everything here is a pure function of the save's seed, so every machine
//! with the same seed and [`crate::GENERATOR_VERSION`] builds the same
//! world, chunk by chunk, in any order:
//!
//! - **Ring road**: asphalt round the farm, just outside its woodland belt.
//!   The farm's own roads run on through the belt, cross the ring and carry
//!   on to the world edge as arterials (same centreline curves).
//! - **Grid**: straight roads and dirt tracks on irregularly spaced lines
//!   (~107 m apart) beyond the ring. Each cell between them is woodland,
//!   a hay meadow or arable land. Near the farm cells split into four
//!   (~0.2 ha) or two fields; far out a cell is one field of up to 1 ha.
//! - **Petrol stations** beside asphalt, never closer than
//!   [`STATION_MIN_SPACING`] to each other; the first sits on the ring road
//!   by the farm's east exit.
//! - **Terrain** continues the farm's swells ([`swell`]) and is flattened
//!   along roads and on station pads.
//!
//! Field numbers continue after the farm's plots in reading order
//! (north-west first), so field IDs are identical on every client.

use std::collections::HashMap;

use super::petrol::{PetrolStation, RoadSide, build_petrol_station};
use super::village::{
    FACE_EAST, FACE_NORTH, FACE_SOUTH, FACE_WEST, LandmarkKind, LandmarkSite, VILLAGE_D,
    VILLAGE_GAP, VillageSite, build_boulder, build_hay_bale, build_landmark, build_village,
    landmark_site, rects_overlap, village_site,
};
use super::*;
use crate::cache::OverviewImage;
use crate::overview::PlotInfo;
use crate::world::{Poi, PoiKind, WORLD_BOUNDS_MAX, WORLD_BOUNDS_MIN, in_core};

/// Mean spacing of the grid lines (cubes, ≈ 107 m).
const LINE_SPACING: i32 = 4200;
/// Each grid line moves up to this far from its even spacing.
const LINE_JITTER: i32 = 700;
/// Share of grid lines that are asphalt roads (the rest are dirt tracks).
const ASPHALT_SHARE: f32 = 0.3;
/// Ring road centreline distance outside the farm edge (cubes).
const RING_OFFSET: i32 = 520;
/// Corner radius of the ring road (cubes).
const RING_CORNER: f32 = 900.0;
/// Two petrol stations are never closer than this (cubes, ≈ 510 m).
pub const STATION_MIN_SPACING: f32 = 20_000.0;
/// At most this many stations in the world.
const MAX_STATIONS: usize = 14;
/// Two villages are never closer than this (cubes, ≈ 300 m).
const VILLAGE_MIN_SPACING: f32 = 12_000.0;
/// At most this many villages in the world.
const MAX_VILLAGES: usize = 8;
/// Two landmarks are never closer than this (cubes, ≈ 400 m).
const LANDMARK_MIN_SPACING: f32 = 16_000.0;
/// At most this many landmarks of each kind.
const MAX_LANDMARKS_PER_KIND: usize = 3;
/// Scattered decorations (boulders, hay bales): one candidate per this many
/// cubes on each axis.
const DECOR_STEP: i32 = 900;
/// Largest field (m²): 1 ha.
pub const MAX_FIELD_M2: f32 = 10_000.0;
/// Layout keys of frontier fields have this bit set (farm keys never do).
pub const FRONTIER_KEY: u32 = 0x8000_0000;
/// Side of a frontier build chunk (cubes, ≈ 13 m; a multiple of bricks).
pub const FRONTIER_CHUNK: i32 = 512;
/// Cubes per pixel of the frontier map image (≈ 0.8 m).
pub const FRONTIER_CUBES_PER_PX: i32 = 32;
/// Farthest a tree crown reaches from its trunk (cubes).
const TREE_REACH: i32 = 480;
/// Tree candidate grid (one candidate per cell).
const TREE_STEP: i32 = 190;
/// Extra cubes of layout cached round a chunk for plant scatter and flowers.
const CACHE_PAD: i32 = 48;

pub(crate) fn mix(seed: u64, a: i32, b: i32, salt: u32) -> f32 {
    let s = (seed as u32) ^ ((seed >> 32) as u32).rotate_left(13);
    hash01(a, b, s as i32, salt)
}

/// What a frontier cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellKind {
    Wood,
    Meadow,
    /// Arable land split into `nx × nz` fields.
    Fields {
        nx: u8,
        nz: u8,
    },
}

/// One numbered frontier field.
#[derive(Debug, Clone, PartialEq)]
pub struct FrontierField {
    /// Layout key (has [`FRONTIER_KEY`] set).
    pub key: u32,
    /// Global field number (continues after the farm's plots).
    pub number: u16,
    /// Cropped area `[x0, z0, x1, z1]` (cubes, half-open): at most 1 ha.
    pub rect: [i32; 4],
    pub crop: CropKind,
    pub stage: GrowthStage,
}

/// A placed petrol station.
#[derive(Debug, Clone, PartialEq)]
pub struct StationSite {
    /// Station number (1-based, placement order).
    pub number: u16,
    /// Footprint min corner and road side (see `build_petrol_station`).
    pub x0: i32,
    pub z0: i32,
    pub side: RoadSide,
    /// Paved pad: footprint plus the apron joining it to the road.
    pub pad: [i32; 4],
    /// Forecourt floor (ground top).
    pub y: i32,
}

impl StationSite {
    pub fn rect(&self) -> [i32; 4] {
        let (w, d) = self.side.footprint();
        [self.x0, self.z0, self.x0 + w, self.z0 + d]
    }

    pub fn centre(&self) -> [f32; 2] {
        let r = self.rect();
        [(r[0] + r[2]) as f32 * 0.5, (r[1] + r[3]) as f32 * 0.5]
    }

    fn pad_outside(&self, x: i32, z: i32) -> f32 {
        let [x0, z0, x1, z1] = self.pad;
        let dx = (x0 - x).max(x - x1 + 1).max(0) as f32;
        let dz = (z0 - z).max(z - z1 + 1).max(0) as f32;
        (dx * dx + dz * dz).sqrt()
    }
}

/// Seeded layout of the open world. Cheap to build (milliseconds); keep one
/// per save and share it between the chunk workers.
#[derive(Debug, Clone)]
pub struct FrontierLayout {
    pub(super) seed: u64,
    stations: Vec<StationSite>,
    villages: Vec<VillageSite>,
    landmarks: Vec<LandmarkSite>,
    pub(super) fields: Vec<FrontierField>,
    by_key: HashMap<u32, usize>,
    pub(super) props: super::props::PropField,
}

/// Ring road half extents (centreline) and the farm half extents.
const CORE_HX: i32 = MAP_SIZE_X / 2;
const CORE_HZ: i32 = MAP_SIZE_Z / 2;
const RING_HX: f32 = (CORE_HX + RING_OFFSET) as f32;
const RING_HZ: f32 = (CORE_HZ + RING_OFFSET) as f32;

/// Signed distance to the ring road's rounded rectangle (negative inside).
fn ring_sd(x: f32, z: f32) -> f32 {
    let qx = x.abs() - RING_HX + RING_CORNER;
    let qz = z.abs() - RING_HZ + RING_CORNER;
    let ox = qx.max(0.0);
    let oz = qz.max(0.0);
    (ox * ox + oz * oz).sqrt() + qx.max(qz).min(0.0) - RING_CORNER
}

/// Half length of the ring interior along a line at `c` across the other
/// axis (`half_c` = ring half extent along `c`'s axis, `half_o` = along the
/// line). `None` when the line misses the ring.
fn ring_span(c: f32, half_c: f32, half_o: f32) -> Option<f32> {
    let a = c.abs();
    if a >= half_c {
        return None;
    }
    let straight = half_c - RING_CORNER;
    if a <= straight {
        return Some(half_o);
    }
    let u = a - straight;
    Some(half_o - RING_CORNER + (RING_CORNER * RING_CORNER - u * u).max(0.0).sqrt())
}

/// Distance from `(x, z)` to a line at `x = xl` (along Z) that stops at the
/// ring road.
fn x_line_distance(x: i32, z: i32, xl: i32) -> f32 {
    let dx = (x - xl) as f32;
    match ring_span(xl as f32, RING_HX, RING_HZ) {
        Some(zr) if (z as f32).abs() < zr => dx.hypot(zr - (z as f32).abs()),
        _ => dx.abs(),
    }
}

/// Distance to a line at `z = zl` (along X) that stops at the ring road.
fn z_line_distance(x: i32, z: i32, zl: i32) -> f32 {
    let dz = (z - zl) as f32;
    match ring_span(zl as f32, RING_HZ, RING_HX) {
        Some(xr) if (x as f32).abs() < xr => dz.hypot(xr - (x as f32).abs()),
        _ => dz.abs(),
    }
}

/// Cubes past a curve's band beyond which its distance is not needed
/// (wider than any road influence: terrain keep, trees, stations).
const BAND_REJECT: f32 = 600.0;

/// Distance to an east–west arterial `z = f(x)` (outside the farm only);
/// `band` = the curve's Z range (quick reject without trig).
fn ew_curve_distance(x: i32, z: i32, f: fn(f32) -> f32, band: (f32, f32)) -> f32 {
    let zf = z as f32;
    if x.abs() < CORE_HX || zf < band.0 - BAND_REJECT || zf > band.1 + BAND_REJECT {
        return f32::MAX;
    }
    let fx = x as f32;
    let zc = f(fx);
    let slope = f(fx + 1.0) - zc;
    (z as f32 - zc).abs() / (1.0 + slope * slope).sqrt()
}

/// Distance to a north–south arterial `x = f(z)`; `north_only` for the
/// north road (it starts at the main road inside the farm).
fn ns_curve_distance(x: i32, z: i32, f: fn(f32) -> f32, band: (f32, f32), north_only: bool) -> f32 {
    let xf = x as f32;
    if z.abs() < CORE_HZ
        || (north_only && z < 0)
        || xf < band.0 - BAND_REJECT
        || xf > band.1 + BAND_REJECT
    {
        return f32::MAX;
    }
    let fz = z as f32;
    let xc = f(fz);
    let slope = f(fz + 1.0) - xc;
    (x as f32 - xc).abs() / (1.0 + slope * slope).sqrt()
}

/// Road and track distances at a column.
#[derive(Debug, Clone, Copy)]
pub(super) struct Roads {
    /// To the nearest asphalt centreline.
    pub(super) asphalt: f32,
    /// Asphalt is a grid line running along this axis (for centre dashes):
    /// `true` = along X.
    pub(super) asphalt_along_x: bool,
    /// To the nearest dirt-track centreline.
    pub(super) track: f32,
}

impl FrontierLayout {
    /// Lays out the open world for `seed`. `first_number` is the first field
    /// number free after the farm's plots.
    pub fn new(seed: u64, first_number: u16) -> Self {
        let mut layout = Self {
            seed,
            stations: Vec::new(),
            villages: Vec::new(),
            landmarks: Vec::new(),
            fields: Vec::new(),
            by_key: HashMap::new(),
            props: super::props::PropField::default(),
        };
        layout.place_stations();
        layout.place_villages();
        layout.place_landmarks();
        layout.number_fields(first_number);
        layout.props = super::props::place_props(&layout);
        layout
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn stations(&self) -> &[StationSite] {
        &self.stations
    }

    pub fn villages(&self) -> &[VillageSite] {
        &self.villages
    }

    pub fn landmarks(&self) -> &[LandmarkSite] {
        &self.landmarks
    }

    pub fn fields(&self) -> &[FrontierField] {
        &self.fields
    }

    /// The field with layout `key`.
    pub fn field_by_key(&self, key: u32) -> Option<&FrontierField> {
        self.by_key.get(&key).map(|&i| &self.fields[i])
    }

    /// Numbered field under `(x, z)`, if any.
    pub fn field_at(&self, x: i32, z: i32) -> Option<&FrontierField> {
        match self.surface(x, z) {
            Surface::Plot { plot_id, .. } => self.field_by_key(plot_id),
            _ => None,
        }
    }

    /// Map icons of the open world (petrol stations, villages, landmarks).
    pub fn pois(&self) -> Vec<Poi> {
        let mut out: Vec<Poi> = self
            .stations
            .iter()
            .map(|s| Poi {
                kind: PoiKind::PetrolStation,
                pos: s.centre(),
                name: format!("Petrol station {}", s.number),
            })
            .collect();
        out.extend(self.villages.iter().map(|v| Poi {
            kind: PoiKind::Village,
            pos: v.centre(),
            name: v.name.clone(),
        }));
        out.extend(self.landmarks.iter().map(|l| Poi {
            kind: match l.kind {
                LandmarkKind::Windpump => PoiKind::Windpump,
                LandmarkKind::Silo => PoiKind::FrontierSilo,
                LandmarkKind::WaterTower => PoiKind::WaterTower,
            },
            pos: l.centre(),
            name: format!("{} {}", l.kind.label(), l.number),
        }));
        out.extend(super::props::pois(&self.props));
        out
    }

    /// Refuel spots of every station (cubes, on the forecourt).
    pub fn refuel_spots(&self) -> Vec<[f32; 3]> {
        let p = Palette::load(BlockTable::builtin());
        let mut scratch = BrickMap::new();
        let mut out = Vec::new();
        for s in &self.stations {
            // Build into a clip that writes nothing: only the returned spots matter.
            let _clip = ClipGuard::new(&MapRegion::world_rects(&[]));
            let built: PetrolStation =
                build_petrol_station(&mut scratch, &p, s.x0, s.y, s.z0, s.side);
            out.extend(
                built
                    .pumps
                    .iter()
                    .map(|q| [q[0] as f32 + 0.5, q[1] as f32, q[2] as f32 + 0.5]),
            );
        }
        out
    }

    // --- grid ---------------------------------------------------------------

    pub(super) fn line_pos(&self, axis: u32, i: i32) -> i32 {
        let j = (mix(self.seed, i, axis as i32, 0xA11E) * 2.0 - 1.0) * LINE_JITTER as f32;
        i * LINE_SPACING + j as i32
    }

    pub(super) fn line_asphalt(&self, axis: u32, i: i32) -> bool {
        mix(self.seed, i, axis as i32, 0xA5F1) < ASPHALT_SHARE
    }

    /// Cell index along `axis` (0 = X, 1 = Z): `line(i) <= v < line(i + 1)`.
    fn cell_of(&self, axis: u32, v: i32) -> i32 {
        let mut i = v.div_euclid(LINE_SPACING);
        while v < self.line_pos(axis, i) {
            i -= 1;
        }
        while v >= self.line_pos(axis, i + 1) {
            i += 1;
        }
        i
    }

    fn cell_kind(&self, ix: i32, iz: i32) -> CellKind {
        let r = mix(self.seed, ix, iz, 0xCE11);
        if r < 0.16 {
            return CellKind::Wood;
        }
        if r < 0.27 {
            return CellKind::Meadow;
        }
        let cx = (self.line_pos(0, ix) + self.line_pos(0, ix + 1)) / 2;
        let cz = (self.line_pos(1, iz) + self.line_pos(1, iz + 1)) / 2;
        let far = ((cx.abs() - CORE_HX).max(0) as f32).hypot((cz.abs() - CORE_HZ).max(0) as f32);
        if far < 9000.0 {
            CellKind::Fields { nx: 2, nz: 2 }
        } else if far < 22_000.0 {
            let wide = self.line_pos(0, ix + 1) - self.line_pos(0, ix)
                >= self.line_pos(1, iz + 1) - self.line_pos(1, iz);
            if wide {
                CellKind::Fields { nx: 2, nz: 1 }
            } else {
                CellKind::Fields { nx: 1, nz: 2 }
            }
        } else {
            CellKind::Fields { nx: 1, nz: 1 }
        }
    }

    /// Split position `k` of `n` between `a` and `b` (jittered mid-lines).
    fn split(&self, a: i32, b: i32, n: u8, k: u8, salt: i32) -> i32 {
        if k == 0 {
            return a;
        }
        if k >= n {
            return b;
        }
        let t = 0.5 + (mix(self.seed, a, salt, 0x5B17) - 0.5) * 0.3;
        a + ((b - a) as f32 * t) as i32
    }

    /// Sub-field `(sx, sz)` bounds of cell `(ix, iz)` (centrelines).
    fn sub_bounds(&self, ix: i32, iz: i32, nx: u8, nz: u8, sx: u8, sz: u8) -> [i32; 4] {
        let (x0, x1) = (self.line_pos(0, ix), self.line_pos(0, ix + 1));
        let (z0, z1) = (self.line_pos(1, iz), self.line_pos(1, iz + 1));
        [
            self.split(x0, x1, nx, sx, iz),
            self.split(z0, z1, nz, sz, ix),
            self.split(x0, x1, nx, sx + 1, iz),
            self.split(z0, z1, nz, sz + 1, ix),
        ]
    }

    /// Cropped rectangle of a sub-field: its bounds inset past the roads,
    /// verges and margins, then shrunk to at most [`MAX_FIELD_M2`].
    fn crop_rect(bounds: [i32; 4]) -> [i32; 4] {
        let inset = (ROAD_HALF + VERGE) as i32 + MARGIN;
        let mut r = [
            bounds[0] + inset,
            bounds[1] + inset,
            bounds[2] - inset,
            bounds[3] - inset,
        ];
        let m = voxel_bricks::VOXEL_SIZE_M;
        let area = (r[2] - r[0]).max(0) as f32 * (r[3] - r[1]).max(0) as f32 * m * m;
        if area > MAX_FIELD_M2 {
            let k = (MAX_FIELD_M2 / area).sqrt();
            let (cx, cz) = ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
            let hw = ((r[2] - r[0]) as f32 * k * 0.5) as i32;
            let hd = ((r[3] - r[1]) as f32 * k * 0.5) as i32;
            r = [cx - hw, cz - hd, cx + hw, cz + hd];
        }
        r
    }

    fn field_key(ix: i32, iz: i32, sx: u8, sz: u8) -> u32 {
        FRONTIER_KEY
            | (((ix + 512) as u32 & 0x3FF) << 20)
            | (((iz + 512) as u32 & 0x3FF) << 8)
            | (u32::from(sx & 3) << 2)
            | u32::from(sz & 3)
    }

    /// Cell index range covering the world.
    fn cell_range(&self, axis: u32) -> std::ops::RangeInclusive<i32> {
        let (lo, hi) = if axis == 0 {
            (WORLD_BOUNDS_MIN[0], WORLD_BOUNDS_MAX[0])
        } else {
            (WORLD_BOUNDS_MIN[2], WORLD_BOUNDS_MAX[2])
        };
        self.cell_of(axis, lo)..=self.cell_of(axis, hi - 1)
    }

    fn number_fields(&mut self, first: u16) {
        let mut number = first.max(1);
        let rows: Vec<i32> = self.cell_range(1).rev().collect();
        let cols: Vec<i32> = self.cell_range(0).collect();
        for &iz in &rows {
            for &ix in &cols {
                let kind = self.cell_kind(ix, iz);
                let (nx, nz) = match kind {
                    CellKind::Wood => continue,
                    CellKind::Meadow => (1, 1),
                    CellKind::Fields { nx, nz } => (nx, nz),
                };
                for sz in (0..nz).rev() {
                    for sx in 0..nx {
                        let rect = Self::crop_rect(self.sub_bounds(ix, iz, nx, nz, sx, sz));
                        if rect[2] - rect[0] < 400 || rect[3] - rect[1] < 400 {
                            continue;
                        }
                        let (cx, cz) = ((rect[0] + rect[2]) / 2, (rect[1] + rect[3]) / 2);
                        if ring_sd(cx as f32, cz as f32) < 0.0
                            || !crate::world::in_world(cx, cz)
                            || self.station_near(cx, cz, 0.0)
                            || self.villages.iter().any(|v| v.blocks(rect))
                            || self.landmarks.iter().any(|l| rects_overlap(l.pad, rect))
                        {
                            continue;
                        }
                        let key = Self::field_key(ix, iz, sx, sz);
                        let assigned = assign_plot(key, self.seed);
                        let crop = if kind == CellKind::Meadow {
                            CropKind::HayGrass
                        } else {
                            assigned.crop
                        };
                        self.by_key.insert(key, self.fields.len());
                        self.fields.push(FrontierField {
                            key,
                            number,
                            rect,
                            crop,
                            stage: assigned.stage,
                        });
                        number = number.saturating_add(1);
                    }
                }
            }
        }
    }

    fn station_near(&self, x: i32, z: i32, margin: f32) -> bool {
        self.stations.iter().any(|s| s.pad_outside(x, z) <= margin)
    }

    // --- stations -----------------------------------------------------------

    fn station_at(side: RoadSide, road: i32, along: i32) -> StationSite {
        // `road`: road centreline coordinate; `along`: footprint centre along it.
        let gap = (ROAD_HALF + VERGE) as i32 + 24;
        let (w, d) = side.footprint();
        let (x0, z0, pad) = match side {
            RoadSide::West => {
                let x0 = road + gap;
                let z0 = along - d / 2;
                (x0, z0, [road + ROAD_HALF as i32, z0, x0 + w, z0 + d])
            }
            RoadSide::East => {
                let x0 = road - gap - w;
                let z0 = along - d / 2;
                (x0, z0, [x0, z0, road - ROAD_HALF as i32, z0 + d])
            }
            RoadSide::South => {
                let z0 = road + gap;
                let x0 = along - w / 2;
                (x0, z0, [x0, road + ROAD_HALF as i32, x0 + w, z0 + d])
            }
            RoadSide::North => {
                let z0 = road - gap - d;
                let x0 = along - w / 2;
                (x0, z0, [x0, z0, x0 + w, road - ROAD_HALF as i32])
            }
        };
        StationSite {
            number: 0,
            x0,
            z0,
            side,
            pad,
            y: 24,
        }
    }

    /// True when the station's pad is clear of the farm, the ring interior,
    /// other roads and the world edge.
    fn station_fits(&self, s: &StationSite) -> bool {
        let [x0, z0, x1, z1] = s.pad;
        let edge = 2500;
        if x0 < WORLD_BOUNDS_MIN[0] + edge
            || z0 < WORLD_BOUNDS_MIN[2] + edge
            || x1 > WORLD_BOUNDS_MAX[0] - edge
            || z1 > WORLD_BOUNDS_MAX[2] - edge
        {
            return false;
        }
        let r = s.rect();
        let road_edge = (ROAD_HALF + VERGE) as f32;
        // Sample the footprint: outside the ring, no other carriageway
        // (its own road stays `gap` away from the footprint).
        for k in 0..=4 {
            for l in 0..=4 {
                let x = r[0] + (r[2] - r[0]) * k / 4;
                let z = r[1] + (r[3] - r[1]) * l / 4;
                if in_core(x, z) || ring_sd(x as f32, z as f32) < road_edge + 10.0 {
                    return false;
                }
                if self.roads_raw(x, z, false).asphalt < road_edge + 10.0 {
                    return false;
                }
            }
        }
        true
    }

    fn place_stations(&mut self) {
        // First: on the ring road's east side, north of the main road junction.
        let ring_x = RING_HX as i32;
        let junction = main_road_z(RING_HX) as i32;
        let first = Self::station_at(RoadSide::West, ring_x, junction + 1100);
        let mut placed = vec![first];
        // Candidates beside asphalt grid lines, middle of each cell side.
        let mut candidates: Vec<(f32, StationSite)> = Vec::new();
        for iz in self.cell_range(1) {
            for ix in self.cell_range(0) {
                let (x0, x1) = (self.line_pos(0, ix), self.line_pos(0, ix + 1));
                let (z0, z1) = (self.line_pos(1, iz), self.line_pos(1, iz + 1));
                let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
                let mut push = |side, road, along, salt| {
                    let s = Self::station_at(side, road, along);
                    candidates.push((mix(self.seed, ix, iz, salt), s));
                };
                if self.line_asphalt(0, ix) {
                    push(RoadSide::West, x0, cz, 0x57A1);
                }
                if self.line_asphalt(0, ix + 1) {
                    push(RoadSide::East, x1, cz, 0x57A2);
                }
                if self.line_asphalt(1, iz) {
                    push(RoadSide::South, z0, cx, 0x57A3);
                }
                if self.line_asphalt(1, iz + 1) {
                    push(RoadSide::North, z1, cx, 0x57A4);
                }
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, s) in candidates {
            if placed.len() >= MAX_STATIONS {
                break;
            }
            let c = s.centre();
            let spaced = placed.iter().all(|p| {
                let q = p.centre();
                (q[0] - c[0]).hypot(q[1] - c[1]) >= STATION_MIN_SPACING
            });
            if spaced && self.station_fits(&s) {
                placed.push(s);
            }
        }
        for (i, s) in placed.iter_mut().enumerate() {
            s.number = i as u16 + 1;
        }
        self.stations = placed;
    }

    // --- villages and landmarks ---------------------------------------------

    /// True when every sample of `rect` stays clear of the world edge, the
    /// farm, the ring interior, other carriageways and station pads. The
    /// village's own drive is not sampled: it deliberately reaches its road.
    fn site_rect_fits(&self, rect: [i32; 4]) -> bool {
        let edge = 2500;
        let [x0, z0, x1, z1] = rect;
        if x0 < WORLD_BOUNDS_MIN[0] + edge
            || z0 < WORLD_BOUNDS_MIN[2] + edge
            || x1 > WORLD_BOUNDS_MAX[0] - edge
            || z1 > WORLD_BOUNDS_MAX[2] - edge
        {
            return false;
        }
        let road_edge = (ROAD_HALF + VERGE) as f32;
        for k in 0..=4 {
            for l in 0..=4 {
                let x = x0 + (x1 - x0) * k / 4;
                let z = z0 + (z1 - z0) * l / 4;
                if in_core(x, z) || ring_sd(x as f32, z as f32) < road_edge + 10.0 {
                    return false;
                }
                if self.roads_raw(x, z, false).asphalt < road_edge + 10.0 {
                    return false;
                }
                if self.stations.iter().any(|s| s.pad_outside(x, z) < 600.0) {
                    return false;
                }
            }
        }
        true
    }

    /// Villages beside asphalt grid lines: one candidate per cell side, on
    /// the cell's interior side of the line, gate facing the road — sorted
    /// by the layout hash and spaced like stations.
    fn place_villages(&mut self) {
        // Yard edge sits `VILLAGE_GAP` from the road centreline, so the
        // village centre is that much further out.
        let off = VILLAGE_GAP + VILLAGE_D / 2;
        let mut candidates: Vec<(f32, i32, i32, u8)> = Vec::new();
        for iz in self.cell_range(1) {
            for ix in self.cell_range(0) {
                let (x0, x1) = (self.line_pos(0, ix), self.line_pos(0, ix + 1));
                let (z0, z1) = (self.line_pos(1, iz), self.line_pos(1, iz + 1));
                let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
                let mut push = |x, z, side, salt| {
                    candidates.push((mix(self.seed, x, z, salt), x, z, side));
                };
                if self.line_asphalt(0, ix) {
                    push(x0 + off, cz, FACE_WEST, 0x51B1);
                }
                if self.line_asphalt(0, ix + 1) {
                    push(x1 - off, cz, FACE_EAST, 0x51B2);
                }
                if self.line_asphalt(1, iz) {
                    push(cx, z0 + off, FACE_SOUTH, 0x51B3);
                }
                if self.line_asphalt(1, iz + 1) {
                    push(cx, z1 - off, FACE_NORTH, 0x51B4);
                }
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut placed: Vec<VillageSite> = Vec::new();
        for (_, cx, cz, side) in candidates {
            if placed.len() >= MAX_VILLAGES {
                break;
            }
            let c = [cx as f32, cz as f32];
            let spaced = placed.iter().all(|p| {
                let q = p.centre();
                (q[0] - c[0]).hypot(q[1] - c[1]) >= VILLAGE_MIN_SPACING
            });
            if !spaced {
                continue;
            }
            let v = village_site(0, self.seed, cx, cz, side);
            if self.site_rect_fits(v.yard) {
                placed.push(v);
            }
        }
        for (i, v) in placed.iter_mut().enumerate() {
            v.number = i as u16 + 1;
        }
        self.villages = placed;
    }

    /// True when the landmark's pad stays clear of villages as well.
    fn landmark_fits(&self, l: &LandmarkSite) -> bool {
        if !self.site_rect_fits(l.pad) {
            return false;
        }
        let [x0, z0, x1, z1] = l.pad;
        for k in 0..=4 {
            for l2 in 0..=4 {
                let x = x0 + (x1 - x0) * k / 4;
                let z = z0 + (z1 - z0) * l2 / 4;
                if self.villages.iter().any(|v| v.site_outside(x, z) < 260.0) {
                    return false;
                }
            }
        }
        true
    }

    /// Landmarks near villages (diagonal to each yard) plus scattered
    /// candidates beside asphalt lines; the kind cycles windpump, silo,
    /// water tower with the sorted candidate order.
    fn place_landmarks(&mut self) {
        let kinds = [
            LandmarkKind::Windpump,
            LandmarkKind::Silo,
            LandmarkKind::WaterTower,
        ];
        let off = VILLAGE_GAP + VILLAGE_D / 2;
        let mut candidates: Vec<(f32, i32, i32)> = Vec::new();
        for v in &self.villages {
            let [cx, cz] = v.centre();
            let (cx, cz) = (cx as i32, cz as i32);
            for (i, (ox, oz)) in [(2200, 2200), (-2200, 2200), (2200, -2200), (-2200, -2200)]
                .into_iter()
                .enumerate()
            {
                candidates.push((mix(self.seed, cx, cz, 0x51C1 + i as u32), cx + ox, cz + oz));
            }
        }
        for iz in self.cell_range(1) {
            for ix in self.cell_range(0) {
                let (x0, x1) = (self.line_pos(0, ix), self.line_pos(0, ix + 1));
                let (z0, z1) = (self.line_pos(1, iz), self.line_pos(1, iz + 1));
                let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
                let mut push = |x, z, salt| {
                    candidates.push((mix(self.seed, x, z, salt), x, z));
                };
                if self.line_asphalt(0, ix) {
                    push(x0 + off, cz, 0x51D1);
                }
                if self.line_asphalt(0, ix + 1) {
                    push(x1 - off, cz, 0x51D2);
                }
                if self.line_asphalt(1, iz) {
                    push(cx, z0 + off, 0x51D3);
                }
                if self.line_asphalt(1, iz + 1) {
                    push(cx, z1 - off, 0x51D4);
                }
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut placed: Vec<LandmarkSite> = Vec::new();
        let mut per_kind = [0u16; 3];
        for (i, (_, x, z)) in candidates.into_iter().enumerate() {
            let ki = i % kinds.len();
            if per_kind[ki] >= MAX_LANDMARKS_PER_KIND as u16 {
                continue;
            }
            let l = landmark_site(kinds[ki], per_kind[ki] + 1, x, z);
            let c = l.centre();
            let spaced = placed.iter().all(|p| {
                let q = p.centre();
                (q[0] - c[0]).hypot(q[1] - c[1]) >= LANDMARK_MIN_SPACING
            });
            if spaced && self.landmark_fits(&l) {
                per_kind[ki] += 1;
                placed.push(l);
            }
        }
        self.landmarks = placed;
    }

    /// True when `(x, z)` is within `margin` of a station, village or
    /// landmark (decoration scatter keeps clear of all of them).
    fn site_near(&self, x: i32, z: i32, margin: f32) -> bool {
        self.station_near(x, z, margin)
            || self.villages.iter().any(|v| v.site_outside(x, z) <= margin)
            || self.landmarks.iter().any(|l| l.outside(x, z) <= margin)
    }

    // --- per column ---------------------------------------------------------

    /// Distances to the nearest asphalt and dirt-track centrelines.
    pub(super) fn roads_raw(&self, x: i32, z: i32, _grid_only: bool) -> Roads {
        let mut asphalt = ring_sd(x as f32, z as f32).abs();
        let mut along_x = false;
        // Bands: the range each farm road's centreline curve spans.
        for (f, band) in [
            (main_road_z as fn(f32) -> f32, (-1000.0, -320.0)),
            (north_belt_z, (1720.0, 1880.0)),
        ] {
            asphalt = asphalt.min(ew_curve_distance(x, z, f, band));
        }
        for (f, band, north) in [
            (west_road_x as fn(f32) -> f32, (-2890.0, -2710.0), false),
            (east_road_x, (2045.0, 2155.0), false),
            (north_road_x, (740.0, 1340.0), true),
        ] {
            asphalt = asphalt.min(ns_curve_distance(x, z, f, band, north));
        }
        let mut track = f32::MAX;
        if ring_sd(x as f32, z as f32) > 0.0 {
            let ix = self.cell_of(0, x);
            let iz = self.cell_of(1, z);
            for i in [ix, ix + 1] {
                let d = x_line_distance(x, z, self.line_pos(0, i));
                if self.line_asphalt(0, i) {
                    if d < asphalt {
                        asphalt = d;
                        along_x = false;
                    }
                } else {
                    track = track.min(d);
                }
            }
            for i in [iz, iz + 1] {
                let d = z_line_distance(x, z, self.line_pos(1, i));
                if self.line_asphalt(1, i) {
                    if d < asphalt {
                        asphalt = d;
                        along_x = true;
                    }
                } else {
                    track = track.min(d);
                }
            }
            // Tracks between the fields of a split cell.
            if let CellKind::Fields { nx, nz } = self.cell_kind(ix, iz) {
                let (x0, x1) = (self.line_pos(0, ix), self.line_pos(0, ix + 1));
                let (z0, z1) = (self.line_pos(1, iz), self.line_pos(1, iz + 1));
                if nx > 1 {
                    track = track.min((x - self.split(x0, x1, nx, 1, iz)).abs() as f32);
                }
                if nz > 1 {
                    track = track.min((z - self.split(z0, z1, nz, 1, ix)).abs() as f32);
                }
            }
        }
        Roads {
            asphalt,
            asphalt_along_x: along_x,
            track,
        }
    }

    fn terrain(&self, x: i32, z: i32, roads: &Roads) -> i32 {
        self.props
            .terrain(x, z, self.terrain_base(x, z, roads))
            .round() as i32
    }

    pub(super) fn terrain_base(&self, x: i32, z: i32, roads: &Roads) -> f32 {
        let near_road = roads.asphalt.min(255.0);
        let keep = smoothstep(118.0, 300.0, near_road);
        let h = 24.0 + swell(x, z) * keep;
        // The farm's home property is flat right up to the farm edge.
        let t = smoothstep(0.0, 700.0, HOME.outside(x, z));
        let mut y = HOME.y as f32 * (1.0 - t) + h * t;
        for s in &self.stations {
            let d = s.pad_outside(x, z);
            if d < 280.0 {
                let u = smoothstep(0.0, 280.0, d);
                y = s.y as f32 * (1.0 - u) + y * u;
            }
        }
        for v in &self.villages {
            let d = v.site_outside(x, z);
            if d < 280.0 {
                let u = smoothstep(0.0, 280.0, d);
                y = v.y as f32 * (1.0 - u) + y * u;
            }
        }
        for l in &self.landmarks {
            let d = l.outside(x, z);
            if d < 280.0 {
                let u = smoothstep(0.0, 280.0, d);
                y = l.y as f32 * (1.0 - u) + y * u;
            }
        }
        y
    }

    /// Surface and ground top of one column outside the farm.
    fn sample(&self, x: i32, z: i32) -> (Surface, i32) {
        let roads = self.roads_raw(x, z, false);
        let surface = self.classify(x, z, &roads);
        let h = self.terrain(x, z, &roads);
        let top = match surface {
            Surface::Track { d } if rut_zone(d) == Rut::Floor => h - RUT_DEPTH,
            _ => h,
        };
        (surface, top)
    }

    fn classify(&self, x: i32, z: i32, roads: &Roads) -> Surface {
        let road_edge = (ROAD_HALF + VERGE) as f32;
        if roads.asphalt <= ROAD_HALF as f32 {
            let paint = roads.asphalt <= 2.0
                && if roads.asphalt_along_x {
                    x.div_euclid(110) % 2 == 0
                } else {
                    z.div_euclid(110) % 2 == 0
                };
            return Surface::Asphalt { paint };
        }
        for s in &self.stations {
            if s.pad_outside(x, z) == 0.0 {
                return Surface::Hub;
            }
        }
        for v in &self.villages {
            if v.site_outside(x, z) == 0.0 {
                return Surface::Yard;
            }
        }
        for l in &self.landmarks {
            if l.outside(x, z) == 0.0 {
                return Surface::Hub;
            }
        }
        if roads.asphalt <= road_edge {
            return Surface::Verge;
        }
        if roads.track <= TRACK_HALF as f32 {
            return Surface::Track {
                d: roads.track as u8,
            };
        }
        let sd = ring_sd(x as f32, z as f32);
        if sd < 0.0 {
            // Between the farm's woodland belt and the ring road.
            return Surface::Wood;
        }
        let ix = self.cell_of(0, x);
        let iz = self.cell_of(1, z);
        let kind = self.cell_kind(ix, iz);
        let (nx, nz) = match kind {
            CellKind::Wood => return Surface::Wood,
            CellKind::Meadow => (1, 1),
            CellKind::Fields { nx, nz } => (nx, nz),
        };
        let (x0, x1) = (self.line_pos(0, ix), self.line_pos(0, ix + 1));
        let (z0, z1) = (self.line_pos(1, iz), self.line_pos(1, iz + 1));
        let sx = (0..nx)
            .find(|&k| x < self.split(x0, x1, nx, k + 1, iz))
            .unwrap_or(nx - 1);
        let sz = (0..nz)
            .find(|&k| z < self.split(z0, z1, nz, k + 1, ix))
            .unwrap_or(nz - 1);
        let key = Self::field_key(ix, iz, sx, sz);
        let Some(field) = self.field_by_key(key) else {
            return Surface::Margin;
        };
        let [rx0, rz0, rx1, rz1] = field.rect;
        let inside = (x - rx0).min(rx1 - 1 - x).min(z - rz0).min(rz1 - 1 - z);
        let station = self
            .stations
            .iter()
            .map(|s| s.pad_outside(x, z))
            .fold(f32::MAX, f32::min);
        let open = (roads.asphalt - road_edge)
            .min(roads.track - TRACK_HALF as f32)
            .min(sd)
            .min(station) as i32
            - MARGIN;
        let edge = inside.min(open);
        if edge < 0 {
            return Surface::Margin;
        }
        Surface::Plot {
            crop: field.crop,
            stage: field.stage,
            edge,
            rows_x: (rx1 - rx0) >= (rz1 - rz0),
            plot_id: key,
        }
    }
}

impl GroundLayout for FrontierLayout {
    fn surface(&self, x: i32, z: i32) -> Surface {
        let roads = self.roads_raw(x, z, false);
        self.classify(x, z, &roads)
    }

    fn ground_top(&self, x: i32, z: i32) -> i32 {
        self.sample(x, z).1
    }

    fn seed(&self) -> u64 {
        self.seed
    }
}

/// Surfaces and ground tops of a rectangle, computed once (the plant and
/// flower passes look each column up many times).
struct LayoutCache<'a> {
    layout: &'a FrontierLayout,
    x0: i32,
    z0: i32,
    w: i32,
    d: i32,
    cells: Vec<(Surface, i32)>,
}

impl<'a> LayoutCache<'a> {
    fn new(layout: &'a FrontierLayout, rect: [i32; 4]) -> Self {
        let (x0, z0) = (rect[0], rect[1]);
        let (w, d) = (rect[2] - rect[0], rect[3] - rect[1]);
        let mut cells = Vec::with_capacity((w * d).max(0) as usize);
        for z in z0..z0 + d {
            for x in x0..x0 + w {
                cells.push(layout.sample(x, z));
            }
        }
        Self {
            layout,
            x0,
            z0,
            w,
            d,
            cells,
        }
    }

    fn get(&self, x: i32, z: i32) -> (Surface, i32) {
        let (lx, lz) = (x - self.x0, z - self.z0);
        if (0..self.w).contains(&lx) && (0..self.d).contains(&lz) {
            self.cells[(lz * self.w + lx) as usize]
        } else {
            self.layout.sample(x, z)
        }
    }
}

impl GroundLayout for LayoutCache<'_> {
    fn surface(&self, x: i32, z: i32) -> Surface {
        self.get(x, z).0
    }

    fn ground_top(&self, x: i32, z: i32) -> i32 {
        self.get(x, z).1
    }

    fn seed(&self) -> u64 {
        self.layout.seed
    }
}

/// The part of chunk `(cx, cz)` (cubes `cx * FRONTIER_CHUNK ..`) that lies
/// outside the farm and inside the world, as brick-aligned rectangles.
pub fn frontier_chunk_rects(cx: i32, cz: i32) -> Vec<[i32; 4]> {
    let x0 = (cx * FRONTIER_CHUNK).max(WORLD_BOUNDS_MIN[0]);
    let z0 = (cz * FRONTIER_CHUNK).max(WORLD_BOUNDS_MIN[2]);
    let x1 = ((cx + 1) * FRONTIER_CHUNK).min(WORLD_BOUNDS_MAX[0]);
    let z1 = ((cz + 1) * FRONTIER_CHUNK).min(WORLD_BOUNDS_MAX[2]);
    if x0 >= x1 || z0 >= z1 {
        return Vec::new();
    }
    let [fx0, _, fz0] = MAP_BOUNDS_MIN;
    let [fx1, _, fz1] = MAP_BOUNDS_MAX;
    // Subtract the farm rectangle (up to four pieces).
    if x1 <= fx0 || x0 >= fx1 || z1 <= fz0 || z0 >= fz1 {
        return vec![[x0, z0, x1, z1]];
    }
    let mut out = Vec::new();
    if z0 < fz0 {
        out.push([x0, z0, x1, fz0]);
    }
    if z1 > fz1 {
        out.push([x0, fz1, x1, z1]);
    }
    let (mz0, mz1) = (z0.max(fz0), z1.min(fz1));
    if x0 < fx0 {
        out.push([x0, mz0, fx0, mz1]);
    }
    if x1 > fx1 {
        out.push([fx1, mz0, x1, mz1]);
    }
    out.retain(|r| r[0] < r[2] && r[1] < r[3]);
    out
}

/// Builds the bricks of frontier chunk `(cx, cz)`: ground, crops, flowers,
/// trees and petrol stations, clipped to the chunk's frontier part. Runs on
/// the calling thread (call it from worker threads); the result goes
/// straight into [`BrickMap::insert_brick`].
pub fn build_frontier_chunk(
    layout: &FrontierLayout,
    cx: i32,
    cz: i32,
) -> Vec<(BrickPos, voxel_bricks::Brick)> {
    let rects = frontier_chunk_rects(cx, cz);
    if rects.is_empty() {
        return Vec::new();
    }
    let region = MapRegion::world_rects(&rects);
    let _clip = ClipGuard::new(&region);
    let p = Palette::load(BlockTable::builtin());
    let mut world = BrickMap::with_solid(walkable_solid_table());
    let (x0, z0) = (cx * FRONTIER_CHUNK, cz * FRONTIER_CHUNK);
    let cache = LayoutCache::new(
        layout,
        [
            x0 - CACHE_PAD,
            z0 - CACHE_PAD,
            x0 + FRONTIER_CHUNK + CACHE_PAD,
            z0 + FRONTIER_CHUNK + CACHE_PAD,
        ],
    );
    let mut cells = Vec::new();
    let mut ground = Vec::new();
    for (bx, bz) in region.brick_columns() {
        ground_column_bricks(&cache, &p, bx, bz, &mut cells, &mut ground);
    }
    for (pos, brick) in ground {
        world.insert_brick(pos, brick);
    }
    plant_crops(&mut world, &cache, &p, &region);
    plant_flowers(&mut world, &cache, &p, &region);
    scatter_verge_pebbles(&mut world, &cache, &p, &region);
    plant_frontier_trees(&mut world, &cache, &p, x0, z0);
    for s in &layout.stations {
        let [sx0, sz0, sx1, sz1] = s.rect();
        if region::touches(sx0, sz0, sx1, sz1) {
            build_petrol_station(&mut world, &p, s.x0, s.y, s.z0, s.side);
        }
    }
    for v in &layout.villages {
        if region::touches(
            v.yard[0] - 300,
            v.yard[1] - 300,
            v.yard[2] + 300,
            v.yard[3] + 300,
        ) {
            build_village(&mut world, &p, v);
        }
    }
    for l in &layout.landmarks {
        if region::touches(l.pad[0], l.pad[1], l.pad[2], l.pad[3]) {
            build_landmark(&mut world, &p, l);
        }
    }
    scatter_decor(&mut world, &cache, &p, layout, x0, z0);
    // Props stamp last so their pads and structures are never buried under
    // scattered decor (trees already keep clear via `props.near` below).
    super::props::build_props(&mut world, &layout.props, &rects);
    let _ = world.drain_dirty();
    world
        .iter_bricks()
        .map(|(pos, brick)| (pos, brick.clone()))
        .collect()
}

/// Trees whose crowns can reach into the chunk at `(x0, z0)`: woodland
/// cells and the belt inside the ring road densely, lone trees in meadows
/// and on field margins. One candidate per [`TREE_STEP`] cell, so every
/// chunk agrees on every tree.
fn plant_frontier_trees(world: &mut BrickMap, f: &LayoutCache<'_>, p: &Palette, x0: i32, z0: i32) {
    let seed = f.layout.seed;
    let g0x = (x0 - TREE_REACH).div_euclid(TREE_STEP);
    let g1x = (x0 + FRONTIER_CHUNK + TREE_REACH).div_euclid(TREE_STEP);
    let g0z = (z0 - TREE_REACH).div_euclid(TREE_STEP);
    let g1z = (z0 + FRONTIER_CHUNK + TREE_REACH).div_euclid(TREE_STEP);
    for gz in g0z..=g1z {
        for gx in g0x..=g1x {
            let jx = (0.15 + 0.7 * mix(seed, gx, gz, 0x7EE1)) * TREE_STEP as f32;
            let jz = (0.15 + 0.7 * mix(seed, gx, gz, 0x7EE2)) * TREE_STEP as f32;
            let x = gx * TREE_STEP + jx as i32;
            let z = gz * TREE_STEP + jz as i32;
            if in_core(x, z) || !crate::world::in_world(x, z) {
                continue;
            }
            let surface = f.surface(x, z);
            let chance = match surface {
                Surface::Wood => 0.62,
                Surface::Plot {
                    crop: CropKind::HayGrass,
                    edge,
                    ..
                } if edge > 150 => 0.02,
                Surface::Margin => 0.05,
                _ => 0.0,
            };
            if mix(seed, gx, gz, 0x7EE3) >= chance {
                continue;
            }
            let roads = f.layout.roads_raw(x, z, false);
            if roads.asphalt < 200.0
                || roads.track < 110.0
                || f.layout.site_near(x, z, 150.0)
                || f.layout.props.near(x, z, TREE_REACH)
            {
                continue;
            }
            if !region::touches(
                x - TREE_REACH,
                z - TREE_REACH,
                x + TREE_REACH,
                z + TREE_REACH,
            ) {
                continue;
            }
            let r = mix(seed, gx, gz, 0x7EE4);
            let kind = if matches!(surface, Surface::Plot { .. } | Surface::Margin) {
                TreeKind::Oak
            } else if r < 0.3 {
                TreeKind::Birch
            } else if r < 0.55 {
                TreeKind::Oak
            } else {
                TreeKind::Conifer
            };
            let scale = 0.85 + mix(seed, gx, gz, 0x7EE5) * 0.45;
            let base = f.ground_top(x, z) + 1;
            plant_tree(world, p, kind, x, base, z, scale);
        }
    }
}

/// Scattered boulders and hay bales: one candidate per [`DECOR_STEP`] cell —
/// boulders in woodland and on field margins, hay bales in the hay meadows.
/// Candidates near roads, stations, villages and landmarks are skipped, and
/// the grid is global, so every chunk agrees on every decoration.
fn scatter_decor(
    world: &mut BrickMap,
    f: &LayoutCache<'_>,
    p: &Palette,
    layout: &FrontierLayout,
    x0: i32,
    z0: i32,
) {
    let seed = layout.seed;
    let reach = 128;
    let g0x = (x0 - reach).div_euclid(DECOR_STEP);
    let g1x = (x0 + FRONTIER_CHUNK + reach).div_euclid(DECOR_STEP);
    let g0z = (z0 - reach).div_euclid(DECOR_STEP);
    let g1z = (z0 + FRONTIER_CHUNK + reach).div_euclid(DECOR_STEP);
    for gz in g0z..=g1z {
        for gx in g0x..=g1x {
            let jx = (0.15 + 0.7 * mix(seed, gx, gz, 0xDEC1)) * DECOR_STEP as f32;
            let jz = (0.15 + 0.7 * mix(seed, gx, gz, 0xDEC2)) * DECOR_STEP as f32;
            let x = gx * DECOR_STEP + jx as i32;
            let z = gz * DECOR_STEP + jz as i32;
            if in_core(x, z) || !crate::world::in_world(x, z) {
                continue;
            }
            if mix(seed, gx, gz, 0xDEC3) >= 0.045 {
                continue;
            }
            let surface = f.surface(x, z);
            let bale = matches!(
                surface,
                Surface::Plot {
                    crop: CropKind::HayGrass,
                    ..
                }
            );
            if !bale && !matches!(surface, Surface::Wood | Surface::Margin) {
                continue;
            }
            let roads = layout.roads_raw(x, z, false);
            if roads.asphalt < 260.0 || roads.track < 140.0 || layout.site_near(x, z, 400.0) {
                continue;
            }
            if !region::touches(x - reach, z - reach, x + reach, z + reach) {
                continue;
            }
            let y = f.ground_top(x, z) + 1;
            if bale {
                build_hay_bale(world, p, x, z, y);
            } else {
                let salt =
                    (gx as u32).wrapping_mul(0x9E37_79B9) ^ (gz as u32).wrapping_mul(0x85EB_CA6B);
                build_boulder(world, p, x, z, y, salt);
            }
        }
    }
}

/// Top-down map of the whole world at [`FRONTIER_CUBES_PER_PX`]: colour
/// image, field-number raster, numbered fields and map icons. Computed from
/// the layout (no voxels), so it is quick; the farm's own area is painted
/// from its detailed overview by [`FrontierOverview::paint_core`].
#[derive(Clone, PartialEq)]
pub struct FrontierOverview {
    pub seed: u64,
    pub image: OverviewImage,
    /// Field number per pixel (0 = none), row-major, north-up.
    pub ids: Vec<u16>,
    /// Numbered frontier fields (numbers continue after the farm's plots).
    pub plots: Vec<PlotInfo>,
    /// Petrol stations.
    pub pois: Vec<Poi>,
}

impl std::fmt::Debug for FrontierOverview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontierOverview")
            .field("image", &self.image)
            .field("plots", &self.plots.len())
            .field("pois", &self.pois.len())
            .finish_non_exhaustive()
    }
}

const OVERVIEW_MAGIC: &[u8; 4] = b"VXFO";
const OVERVIEW_VERSION: u32 = 1;

impl FrontierOverview {
    pub fn width() -> u32 {
        (crate::world::WORLD_SIZE_X / FRONTIER_CUBES_PER_PX) as u32
    }

    pub fn height() -> u32 {
        (crate::world::WORLD_SIZE_Z / FRONTIER_CUBES_PER_PX) as u32
    }

    /// Pixel `(col, row)` of cube `(x, z)`, fractional (north-up).
    pub fn pixel_f(x: f32, z: f32) -> [f32; 2] {
        let px = FRONTIER_CUBES_PER_PX as f32;
        [
            (x - WORLD_BOUNDS_MIN[0] as f32) / px,
            (WORLD_BOUNDS_MAX[2] as f32 - z) / px,
        ]
    }

    /// Cube `(x, z)` at pixel `(col, row)`.
    pub fn cube_of(col: f32, row: f32) -> [f32; 2] {
        let px = FRONTIER_CUBES_PER_PX as f32;
        [
            WORLD_BOUNDS_MIN[0] as f32 + col * px,
            WORLD_BOUNDS_MAX[2] as f32 - row * px,
        ]
    }

    /// Field number under cube `(x, z)` (0 = none).
    pub fn id_at(&self, x: f32, z: f32) -> u16 {
        let [c, r] = Self::pixel_f(x, z);
        if c < 0.0 || r < 0.0 {
            return 0;
        }
        let (c, r) = (c as u32, r as u32);
        if c >= self.image.width || r >= self.image.height {
            return 0;
        }
        self.ids[(r * self.image.width + c) as usize]
    }

    /// The numbered frontier field `number`.
    pub fn plot(&self, number: u16) -> Option<&PlotInfo> {
        self.plots.iter().find(|p| p.number == number)
    }

    /// Renders the map of `layout` on worker threads.
    pub fn render(layout: &FrontierLayout) -> Self {
        let (w, h) = (Self::width(), Self::height());
        let table = BlockTable::builtin();
        let p = Palette::load(table);
        let colour = |id: u16| {
            let c = table.get(id).map(|b| b.base_color);
            c.map_or([255.0, 0.0, 255.0], |c| {
                [c.r as f32, c.g as f32, c.b as f32]
            })
        };
        let crop_colour = |crop: CropKind, stage: GrowthStage| {
            let ripe = match crop {
                CropKind::Wheat => colour(p.wheat_head),
                CropKind::Carrot => colour(p.carrot_leaf),
                CropKind::Potato => colour(p.potato_leaf),
                CropKind::HayGrass => colour(p.hay),
                CropKind::Sugarcane => colour(p.cane_leaf),
                CropKind::Sunflower => colour(p.sunflower_head),
            };
            let soil = colour(p.soil);
            let t = [0.25, 0.5, 0.8, 1.0][stage.index() as usize % 4];
            [
                soil[0] + (ripe[0] - soil[0]) * t,
                soil[1] + (ripe[1] - soil[1]) * t,
                soil[2] + (ripe[2] - soil[2]) * t,
            ]
        };
        let n = (w * h) as usize;
        let mut rgba = vec![0u8; n * 4];
        let mut ids = vec![0u16; n];
        let mut number_of: HashMap<u32, u16> = HashMap::new();
        for f in &layout.fields {
            number_of.insert(f.key, f.number);
        }
        let rows_per = (h as usize).div_ceil(worker_count());
        std::thread::scope(|scope| {
            let mut rest_c = rgba.as_mut_slice();
            let mut rest_i = ids.as_mut_slice();
            let mut row0 = 0usize;
            while !rest_i.is_empty() {
                let take = (rows_per * w as usize).min(rest_i.len());
                let (c, rc) = rest_c.split_at_mut(take * 4);
                let (i, ri) = rest_i.split_at_mut(take);
                rest_c = rc;
                rest_i = ri;
                let (number_of, crop_colour, colour, p) = (&number_of, &crop_colour, &colour, &p);
                let r0 = row0;
                scope.spawn(move || {
                    for (k, id) in i.iter_mut().enumerate() {
                        let row = r0 + k / w as usize;
                        let col = k % w as usize;
                        let [x, z] = Self::cube_of(col as f32 + 0.5, row as f32 + 0.5);
                        let (x, z) = (x as i32, z as i32);
                        let rgb = if in_core(x, z) {
                            colour(p.grass)
                        } else {
                            let (surface, top) = layout.sample(x, z);
                            let base = match surface {
                                Surface::Asphalt { paint } => {
                                    colour(if paint { p.house } else { p.asphalt })
                                }
                                Surface::Verge => colour(p.gravel),
                                Surface::Hub | Surface::Yard => colour(p.concrete),
                                Surface::Track { .. } => colour(p.track),
                                Surface::Wood => {
                                    let l = colour(p.leaves);
                                    let s = 0.55 + 0.25 * hash01(x, 7, z, 0x0F0F);
                                    [l[0] * s, l[1] * s, l[2] * s]
                                }
                                Surface::Lawn | Surface::Margin => colour(p.grass),
                                Surface::Plot {
                                    crop,
                                    stage,
                                    plot_id,
                                    ..
                                } => {
                                    *id = number_of.get(&plot_id).copied().unwrap_or(0);
                                    crop_colour(crop, stage)
                                }
                            };
                            // Hill shading from the swell gradient (sun from the north-west).
                            let gx = swell(x + 32, z) - swell(x - 32, z);
                            let gz = swell(x, z + 32) - swell(x, z - 32);
                            let shade = (1.0 + (gz - gx) * 0.02).clamp(0.82, 1.15);
                            let _ = top;
                            [base[0] * shade, base[1] * shade, base[2] * shade]
                        };
                        let o = k * 4;
                        c[o] = rgb[0].clamp(0.0, 255.0) as u8;
                        c[o + 1] = rgb[1].clamp(0.0, 255.0) as u8;
                        c[o + 2] = rgb[2].clamp(0.0, 255.0) as u8;
                        c[o + 3] = 255;
                    }
                });
                row0 += rows_per;
            }
        });
        // Stations on top as concrete squares (the map adds an icon).
        let plots = Self::plot_infos(layout, &ids, w, h);
        Self {
            seed: layout.seed,
            image: OverviewImage {
                width: w,
                height: h,
                rgba,
            },
            ids,
            plots,
            pois: layout.pois(),
        }
    }

    fn plot_infos(layout: &FrontierLayout, ids: &[u16], w: u32, h: u32) -> Vec<PlotInfo> {
        struct Acc {
            count: u32,
            sum: [f64; 2],
            bounds: [u32; 4],
        }
        let mut acc: HashMap<u16, Acc> = HashMap::new();
        for row in 0..h {
            for col in 0..w {
                let id = ids[(row * w + col) as usize];
                if id == 0 {
                    continue;
                }
                let a = acc.entry(id).or_insert(Acc {
                    count: 0,
                    sum: [0.0; 2],
                    bounds: [col, row, col, row],
                });
                a.count += 1;
                a.sum[0] += f64::from(col);
                a.sum[1] += f64::from(row);
                a.bounds = [
                    a.bounds[0].min(col),
                    a.bounds[1].min(row),
                    a.bounds[2].max(col),
                    a.bounds[3].max(row),
                ];
            }
        }
        let px_m2 = (FRONTIER_CUBES_PER_PX as f32 * voxel_bricks::VOXEL_SIZE_M).powi(2);
        let mut out = Vec::new();
        for f in &layout.fields {
            let Some(a) = acc.get(&f.number) else {
                continue;
            };
            let c = [a.sum[0] / f64::from(a.count), a.sum[1] / f64::from(a.count)];
            let centre = Self::cube_of(c[0] as f32 + 0.5, c[1] as f32 + 0.5);
            out.push(PlotInfo {
                number: f.number,
                key: f.key,
                crop: f.crop,
                stage: f.stage,
                area_m2: a.count as f32 * px_m2,
                center: centre,
                label_px: [c[0] as u32, c[1] as u32],
                bounds_px: a.bounds,
            });
        }
        out
    }

    /// Paints the farm's detailed overview (4 cubes per pixel, covering
    /// `MAP_BOUNDS`) into the farm's area of this world image.
    pub fn paint_core(&mut self, core: &OverviewImage) {
        let step = (FRONTIER_CUBES_PER_PX / crate::OVERVIEW_CUBES_PER_PX).max(1) as u32;
        let [c0, r0] = Self::pixel_f(MAP_BOUNDS_MIN[0] as f32, MAP_BOUNDS_MAX[2] as f32);
        let (c0, r0) = (c0.round() as u32, r0.round() as u32);
        let cols = core.width / step;
        let rows = core.height / step;
        for r in 0..rows {
            for c in 0..cols {
                let mut sum = [0u32; 3];
                let mut k = 0u32;
                for dy in 0..step {
                    for dx in 0..step {
                        let (sx, sy) = (c * step + dx, r * step + dy);
                        if sx < core.width && sy < core.height {
                            let o = ((sy * core.width + sx) * 4) as usize;
                            for (acc, &v) in sum.iter_mut().zip(&core.rgba[o..o + 3]) {
                                *acc += u32::from(v);
                            }
                            k += 1;
                        }
                    }
                }
                let (dc, dr) = (c0 + c, r0 + r);
                if k == 0 || dc >= self.image.width || dr >= self.image.height {
                    continue;
                }
                let o = ((dr * self.image.width + dc) * 4) as usize;
                for (dst, total) in self.image.rgba[o..o + 3].iter_mut().zip(sum) {
                    *dst = (total / k) as u8;
                }
                self.image.rgba[o + 3] = 255;
            }
        }
    }

    /// Serialises the map (lz4) for the save folder and for multiplayer
    /// clients (`MapImageChunk`).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(OVERVIEW_MAGIC);
        out.extend_from_slice(&OVERVIEW_VERSION.to_le_bytes());
        out.extend_from_slice(&crate::GENERATOR_VERSION.to_le_bytes());
        out.extend_from_slice(&self.seed.to_le_bytes());
        out.extend_from_slice(&self.image.width.to_le_bytes());
        out.extend_from_slice(&self.image.height.to_le_bytes());
        let put_blob = |out: &mut Vec<u8>, b: &[u8]| {
            let c = lz4_flex::compress_prepend_size(b);
            out.extend_from_slice(&(c.len() as u32).to_le_bytes());
            out.extend_from_slice(&c);
        };
        put_blob(&mut out, &self.image.rgba);
        let id_bytes: Vec<u8> = self.ids.iter().flat_map(|v| v.to_le_bytes()).collect();
        put_blob(&mut out, &id_bytes);
        out.extend_from_slice(&(self.plots.len() as u32).to_le_bytes());
        for p in &self.plots {
            out.extend_from_slice(&p.number.to_le_bytes());
            out.extend_from_slice(&p.key.to_le_bytes());
            out.push(CropKind::ALL.iter().position(|&c| c == p.crop).unwrap_or(0) as u8);
            out.push(p.stage.index() as u8);
            out.extend_from_slice(&p.area_m2.to_le_bytes());
            out.extend_from_slice(&p.center[0].to_le_bytes());
            out.extend_from_slice(&p.center[1].to_le_bytes());
            for v in p.label_px.iter().chain(p.bounds_px.iter()) {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend_from_slice(&(self.pois.len() as u32).to_le_bytes());
        for poi in &self.pois {
            out.push(
                PoiKind::ALL
                    .iter()
                    .position(|&k| k == poi.kind)
                    .unwrap_or(0) as u8,
            );
            out.extend_from_slice(&poi.pos[0].to_le_bytes());
            out.extend_from_slice(&poi.pos[1].to_le_bytes());
            let name = poi.name.as_bytes();
            let len = name.len().min(255);
            out.push(len as u8);
            out.extend_from_slice(&name[..len]);
        }
        out
    }

    /// Reads [`to_bytes`](Self::to_bytes) output. `None` when the bytes are
    /// damaged, from another generator version or another seed.
    pub fn from_bytes(bytes: &[u8], seed: u64) -> Option<Self> {
        let mut at = 0usize;
        let mut take = |n: usize| -> Option<&[u8]> {
            let s = bytes.get(at..at.checked_add(n)?)?;
            at += n;
            Some(s)
        };
        if take(4)? != OVERVIEW_MAGIC {
            return None;
        }
        let u32_of = |b: &[u8]| -> Option<u32> { Some(u32::from_le_bytes(b.try_into().ok()?)) };
        let version = u32_of(take(4)?)?;
        let generator = u32_of(take(4)?)?;
        if version != OVERVIEW_VERSION || generator != crate::GENERATOR_VERSION {
            return None;
        }
        let file_seed = u64::from_le_bytes(take(8)?.try_into().ok()?);
        if file_seed != seed {
            return None;
        }
        let width: u32 = u32_of(take(4)?)?;
        let height: u32 = u32_of(take(4)?)?;
        if width != Self::width() || height != Self::height() {
            return None;
        }
        let n = (width as usize) * (height as usize);
        let len = u32_of(take(4)?)? as usize;
        let rgba = lz4_flex::decompress_size_prepended(take(len)?).ok()?;
        let len = u32_of(take(4)?)? as usize;
        let id_bytes = lz4_flex::decompress_size_prepended(take(len)?).ok()?;
        if rgba.len() != n * 4 || id_bytes.len() != n * 2 {
            return None;
        }
        let ids = id_bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let count = u32_of(take(4)?)? as usize;
        if count > 65_535 {
            return None;
        }
        let f32_of = |b: &[u8]| -> Option<f32> { Some(f32::from_le_bytes(b.try_into().ok()?)) };
        let mut plots = Vec::with_capacity(count);
        for _ in 0..count {
            let number = u16::from_le_bytes(take(2)?.try_into().ok()?);
            let key = u32_of(take(4)?)?;
            let crop = CropKind::from_index(u32::from(take(1)?[0]));
            let stage = GrowthStage::from_index(u32::from(take(1)?[0]));
            let area_m2 = f32_of(take(4)?)?;
            let center = [f32_of(take(4)?)?, f32_of(take(4)?)?];
            let mut v = [0u32; 6];
            for slot in &mut v {
                *slot = u32_of(take(4)?)?;
            }
            plots.push(PlotInfo {
                number,
                key,
                crop,
                stage,
                area_m2,
                center,
                label_px: [v[0], v[1]],
                bounds_px: [v[2], v[3], v[4], v[5]],
            });
        }
        let count = u32_of(take(4)?)? as usize;
        if count > 4096 {
            return None;
        }
        let mut pois = Vec::with_capacity(count);
        for _ in 0..count {
            let kind = *PoiKind::ALL.get(take(1)?[0] as usize)?;
            let pos = [f32_of(take(4)?)?, f32_of(take(4)?)?];
            let len = take(1)?[0] as usize;
            let name = String::from_utf8_lossy(take(len)?).into_owned();
            pois.push(Poi { kind, pos, name });
        }
        Some(Self {
            seed,
            image: OverviewImage {
                width,
                height,
                rgba,
            },
            ids,
            plots,
            pois,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_are_spread_out() {
        let layout = FrontierLayout::new(42, 100);
        let s = layout.stations();
        assert!(s.len() >= 3, "{} stations", s.len());
        for (i, a) in s.iter().enumerate() {
            for b in &s[i + 1..] {
                let (p, q) = (a.centre(), b.centre());
                assert!((p[0] - q[0]).hypot(p[1] - q[1]) >= STATION_MIN_SPACING);
            }
        }
    }

    #[test]
    fn fields_are_numbered_after_the_farm_and_capped_at_one_hectare() {
        let layout = FrontierLayout::new(7, 40);
        let f = layout.fields();
        assert!(!f.is_empty());
        assert_eq!(f[0].number, 40);
        let m = voxel_bricks::VOXEL_SIZE_M;
        for field in f {
            let [x0, z0, x1, z1] = field.rect;
            assert!(((x1 - x0) as f32 * (z1 - z0) as f32 * m * m) <= MAX_FIELD_M2 * 1.01);
        }
    }

    #[test]
    fn layout_is_deterministic() {
        let a = FrontierLayout::new(9, 1);
        let b = FrontierLayout::new(9, 1);
        assert_eq!(a.stations(), b.stations());
        assert_eq!(a.villages(), b.villages());
        assert_eq!(a.landmarks(), b.landmarks());
        assert_eq!(a.fields(), b.fields());
        for &(x, z) in &[(9000, 0), (-20_000, 15_000), (40_000, -30_000)] {
            assert_eq!(a.surface(x, z), b.surface(x, z));
        }
    }

    #[test]
    fn villages_are_spread_out_and_numbered() {
        let layout = FrontierLayout::new(42, 100);
        let v = layout.villages();
        assert!(!v.is_empty(), "no villages placed");
        assert!(v.len() <= MAX_VILLAGES);
        for (i, a) in v.iter().enumerate() {
            assert_eq!(a.number, i as u16 + 1);
            for b in &v[i + 1..] {
                let (p, q) = (a.centre(), b.centre());
                assert!((p[0] - q[0]).hypot(p[1] - q[1]) >= VILLAGE_MIN_SPACING);
            }
        }
    }

    #[test]
    fn village_yards_render_as_yard_and_landmark_pads_as_hub() {
        let layout = FrontierLayout::new(42, 100);
        for v in layout.villages() {
            let [x, z] = v.centre();
            assert_eq!(layout.surface(x as i32, z as i32), Surface::Yard);
        }
        for l in layout.landmarks() {
            let [x, z] = l.centre();
            assert_eq!(layout.surface(x as i32, z as i32), Surface::Hub);
        }
    }

    #[test]
    fn landmarks_respect_caps_spacing_and_numbering() {
        let layout = FrontierLayout::new(42, 100);
        let l = layout.landmarks();
        assert!(!l.is_empty(), "no landmarks placed");
        let mut per_kind = [0usize; 3];
        for site in l {
            let ki = match site.kind {
                LandmarkKind::Windpump => 0,
                LandmarkKind::Silo => 1,
                LandmarkKind::WaterTower => 2,
            };
            per_kind[ki] += 1;
            assert!(per_kind[ki] <= MAX_LANDMARKS_PER_KIND);
            // Numbers run 1-based within each kind, in placement order.
            assert_eq!(site.number, per_kind[ki] as u16);
        }
        for (i, a) in l.iter().enumerate() {
            for b in &l[i + 1..] {
                let (p, q) = (a.centre(), b.centre());
                assert!((p[0] - q[0]).hypot(p[1] - q[1]) >= LANDMARK_MIN_SPACING);
            }
        }
    }

    #[test]
    fn village_and_landmark_chunks_build() {
        // Geometry smoke test: every chunk a village or landmark touches must
        // build (clip-aware fills across chunk borders, fences, gates, drives).
        let layout = FrontierLayout::new(42, 100);
        let mut built = 0usize;
        let mut check = |x0: i32, z0: i32, x1: i32, z1: i32| {
            for cz in z0.div_euclid(FRONTIER_CHUNK)..=(z1 - 1).div_euclid(FRONTIER_CHUNK) {
                for cx in x0.div_euclid(FRONTIER_CHUNK)..=(x1 - 1).div_euclid(FRONTIER_CHUNK) {
                    if frontier_chunk_rects(cx, cz).is_empty() {
                        continue;
                    }
                    let bricks = build_frontier_chunk(&layout, cx, cz);
                    assert!(!bricks.is_empty(), "chunk ({cx},{cz}) came back empty");
                    built += 1;
                }
            }
        };
        if let Some(v) = layout.villages().first() {
            // The yard plus a margin for the fence, gate and buildings; the
            // drive to the road is ground, built per column in every chunk.
            check(
                v.yard[0] - 150,
                v.yard[1] - 150,
                v.yard[2] + 150,
                v.yard[3] + 150,
            );
        }
        if let Some(l) = layout.landmarks().first() {
            check(l.pad[0] - 64, l.pad[1] - 64, l.pad[2] + 64, l.pad[3] + 64);
        }
        assert!(built > 0);
    }

    #[test]
    fn village_gates_reach_their_road() {
        // The drive ends at the asphalt edge: a point on the road centreline
        // just past the gate is asphalt, and the yard edge is one setback
        // from it.
        let layout = FrontierLayout::new(42, 100);
        let road_edge = (ROAD_HALF + VERGE) as f32;
        for v in layout.villages() {
            let [x0, z0, x1, z1] = v.yard;
            let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
            // Each drive runs to a road: sample its far end.
            assert!(!v.drives.is_empty(), "village {} has no drive", v.number);
            for d in &v.drives {
                let mid = [(d[0] + d[2]) / 2, (d[1] + d[3]) / 2];
                // The drive's outer end sits on the road shoulder.
                let (ex, ez) = if d[2] - d[0] > d[3] - d[1] {
                    // Along x: the end further from the yard centre.
                    let end = if mid[0] > cx { d[2] } else { d[0] };
                    (end, mid[1])
                } else {
                    let end = if mid[1] > cz { d[3] } else { d[1] };
                    (mid[0], end)
                };
                let roads = layout.roads_raw(ex, ez, false);
                assert!(
                    roads.asphalt <= road_edge + 40.0,
                    "village {} drive end is {} from asphalt",
                    v.number,
                    roads.asphalt
                );
            }
        }
    }

    #[test]
    fn chunk_rects_skip_the_farm() {
        assert!(frontier_chunk_rects(0, 0).is_empty());
        let edge = frontier_chunk_rects(MAP_BOUNDS_MAX[0] / FRONTIER_CHUNK, 0);
        assert!(!edge.is_empty());
        for r in edge {
            assert!(r[0] >= MAP_BOUNDS_MAX[0]);
        }
    }
}
