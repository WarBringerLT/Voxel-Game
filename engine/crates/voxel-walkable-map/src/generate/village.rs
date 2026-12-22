//! Frontier villages, landmarks and field decorations.
//!
//! Everything here is a pure function of the layout seed: the same seed and
//! generator version build the same village in every client and in any chunk
//! order. Coordinates are absolute cubes (1 cube = 1 inch, +X east, +Z
//! north); `y` values are the flattened ground top under the structure.
//!
//! Sizes are real-scale: a house is ~16 m wide (640 cubes), a windpump tower
//! ~16 m tall, a round hay bale ~2.4 m across.

use super::frontier::mix;
use super::*;

/// Entrance faces south (outward −Z from the wall it is cut into).
pub const FACE_SOUTH: u8 = 0;
/// Entrance faces east (+X).
pub const FACE_EAST: u8 = 1;
/// Entrance faces north (+Z).
pub const FACE_NORTH: u8 = 2;
/// Entrance faces west (−X).
pub const FACE_WEST: u8 = 3;

/// What a village slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VillageBuildingKind {
    House,
    Barn,
    Shed,
    Church,
}

/// One building of a village.
#[derive(Debug, Clone, PartialEq)]
pub struct VillageBuilding {
    pub kind: VillageBuildingKind,
    /// Footprint `[x0, z0, x1, z1]` (half-open, absolute cubes).
    pub rect: [i32; 4],
    /// Wall the entrance faces (see `FACE_*`).
    pub facing: u8,
    /// Wall / roof variant (layout hash-driven).
    pub variant: u8,
}

/// Distance outside a half-open rect `[x0, z0, x1, z1]`; 0 inside.
pub(crate) fn rect_outside(r: [i32; 4], x: i32, z: i32) -> f32 {
    let dx = (r[0] - x).max(x - r[2] + 1).max(0) as f32;
    let dz = (r[1] - z).max(z - r[3] + 1).max(0) as f32;
    (dx * dx + dz * dz).sqrt()
}

/// True when two half-open rects overlap.
pub(crate) fn rects_overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// A frontier village: a gravel yard with houses, a barn, a fence and a gate.
#[derive(Debug, Clone, PartialEq)]
pub struct VillageSite {
    /// Village number (1-based, placement order).
    pub number: u16,
    /// Display name.
    pub name: String,
    /// Yard rectangle `[x0, z0, x1, z1]` (half-open).
    pub yard: [i32; 4],
    /// Flattened ground top inside the yard and on the drives.
    pub y: i32,
    /// Gate gap through the fence: a rectangle on one yard edge.
    pub gate: [i32; 4],
    /// Gravel drives from the gate to the road.
    pub drives: Vec<[i32; 4]>,
    pub buildings: Vec<VillageBuilding>,
}

impl VillageSite {
    /// True inside the yard.
    pub fn contains(&self, x: i32, z: i32) -> bool {
        (self.yard[0]..self.yard[2]).contains(&x) && (self.yard[1]..self.yard[3]).contains(&z)
    }

    /// Distance (cubes) outside the yard; 0 inside.
    pub fn outside(&self, x: i32, z: i32) -> f32 {
        rect_outside(self.yard, x, z)
    }

    /// Distance (cubes) outside the yard or any drive; 0 on either.
    pub fn site_outside(&self, x: i32, z: i32) -> f32 {
        let mut d = self.outside(x, z);
        for &dr in &self.drives {
            d = d.min(rect_outside(dr, x, z));
        }
        d
    }

    /// Village centre (cubes).
    pub fn centre(&self) -> [f32; 2] {
        let [x0, z0, x1, z1] = self.yard;
        [((x0 + x1) / 2) as f32, ((z0 + z1) / 2) as f32]
    }

    /// True when a field's crop rect overlaps the yard or a drive.
    pub(crate) fn blocks(&self, rect: [i32; 4]) -> bool {
        rects_overlap(self.yard, rect) || self.drives.iter().any(|&d| rects_overlap(d, rect))
    }
}

/// What a frontier landmark holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandmarkKind {
    Windpump,
    Silo,
    WaterTower,
}

impl LandmarkKind {
    /// Display name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Windpump => "Windpump",
            Self::Silo => "Grain silo",
            Self::WaterTower => "Water tower",
        }
    }
}

/// One landmark of the open world.
#[derive(Debug, Clone, PartialEq)]
pub struct LandmarkSite {
    pub kind: LandmarkKind,
    /// Number within its kind (1-based).
    pub number: u16,
    /// Centre column and flattened ground top.
    pub x: i32,
    pub z: i32,
    pub y: i32,
    /// Flattened pad `[x0, z0, x1, z1]` (half-open).
    pub pad: [i32; 4],
}

impl LandmarkSite {
    /// Distance (cubes) outside the pad; 0 inside.
    pub fn outside(&self, x: i32, z: i32) -> f32 {
        rect_outside(self.pad, x, z)
    }

    /// Landmark centre (cubes).
    pub fn centre(&self) -> [f32; 2] {
        [self.x as f32, self.z as f32]
    }
}

/// Yard width along the gate wall (cubes, ≈ 61 m).
pub(crate) const VILLAGE_W: i32 = 2400;
/// Yard depth away from the gate (cubes, ≈ 46 m).
pub(crate) const VILLAGE_D: i32 = 1800;
/// Fence post height and thickness (cubes).
const FENCE_H: i32 = 44;
const FENCE_POST: i32 = 8;
/// Gravel drive width (cubes, ≈ 7.6 m — a two-track road).
const DRIVE_W: i32 = 300;
/// Yard setback from the road centreline (cubes): the drive spans the verge
/// plus a ~15 m gravel apron up to the gate.
pub(crate) const VILLAGE_GAP: i32 = (ROAD_HALF + VERGE) as i32 + 600;
/// Fence post spacing (cubes).
const FENCE_STEP: i32 = 96;
/// Gate opening width (cubes).
const GATE_W: i32 = 320;

/// Village names, picked by the layout hash.
const VILLAGE_NAMES: [&str; 12] = [
    "Brookside",
    "Willow End",
    "Stone Row",
    "Mill Hollow",
    "Oak Fork",
    "Prairie View",
    "Elm Crossing",
    "Redlands",
    "Birch Row",
    "Clover Flat",
    "Sagebrush",
    "Dustfield",
];

/// Rotates a template point about the yard centre: `side` 0 = south gate
/// (identity), each +1 is a quarter turn (south → east → north → west).
fn turn(side: u8, cx: i32, cz: i32, x: i32, z: i32) -> (i32, i32) {
    match side & 3 {
        1 => (cx - (z - cz), cz + (x - cx)),
        2 => (x, 2 * cz - z),
        3 => (cx + (z - cz), cz - (x - cx)),
        _ => (x, z),
    }
}

/// Rotates a template rectangle for a gate side (normalised).
fn turn_rect(side: u8, cx: i32, cz: i32, r: [i32; 4]) -> [i32; 4] {
    let (a, b) = turn(side, cx, cz, r[0], r[1]);
    let (c, d) = turn(side, cx, cz, r[2], r[3]);
    [a.min(c), b.min(d), a.max(c), b.max(d)]
}

/// Wall thickness of village buildings (cubes).
const WALL_T: i32 = 8;

/// Overwrites a `w × h` patch centred on the facing wall, 2 cubes proud of
/// the outer face: doors, windows and loft openings need no hole cutting.
#[allow(clippy::too_many_arguments)]
fn wall_feature(
    world: &mut BrickMap,
    r: [i32; 4],
    facing: u8,
    y: i32,
    w: i32,
    h: i32,
    along: i32,
    id: u16,
) {
    let [x0, z0, x1, z1] = r;
    let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
    let d = WALL_T + 4;
    match facing {
        FACE_SOUTH => fill(world, [cx + along - w / 2, y, z0 - 2], [w, h, d], id),
        FACE_NORTH => fill(world, [cx + along - w / 2, y, z1 - d + 2], [w, h, d], id),
        FACE_EAST => fill(world, [x1 - 2, y, cz + along - w / 2], [d, h, w], id),
        _ => fill(world, [x0 - 2, y, cz + along - w / 2], [d, h, w], id),
    }
}

/// Wall / roof ids for a house variant.
fn house_colours(p: &Palette, variant: u8) -> (u16, u16) {
    match variant % 3 {
        0 => (p.house, p.roof),
        1 => (p.brick, p.slate),
        _ => (p.board, p.roof),
    }
}

/// Chimney column on the wall opposite the entrance.
fn chimney(
    world: &mut BrickMap,
    p: &Palette,
    r: [i32; 4],
    facing: u8,
    y: i32,
    wall_h: i32,
    rise: i32,
) {
    let [x0, z0, x1, z1] = r;
    let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
    let (bx, bz) = match facing {
        FACE_SOUTH => (cx + 140, z1 - 30),
        FACE_NORTH => (cx - 140, z0 + 30 - 40),
        FACE_EAST => (x0 + 30 - 40, cz + 140),
        _ => (x1 - 30, cz - 140 - 40),
    };
    fill(
        world,
        [bx, y + 1, bz],
        [44, wall_h + rise + 40, 44],
        p.brick,
    );
}

/// A farmhouse: plaster, brick or plank walls under a gable roof, entrance
/// door and windows on the facing wall, chimney on the back slope.
fn build_house(world: &mut BrickMap, p: &Palette, b: &VillageBuilding, y: i32) {
    let [x0, z0, x1, z1] = b.rect;
    let (wall, roof) = house_colours(p, b.variant);
    let (wall_h, rise) = (130, 70);
    shell(world, x0, x1, z0, z1, y + 1, wall_h, WALL_T, wall);
    gable_roof(world, x0, x1, z0, z1, y + 1 + wall_h, rise, roof, wall);
    // Door in the middle of the facing wall, one window each side, one per
    // side wall.
    wall_feature(world, b.rect, b.facing, y + 1, 44, 92, 0, p.plank);
    for along in [-190, 190] {
        wall_feature(world, b.rect, b.facing, y + 52, 40, 40, along, p.pane);
    }
    let side = match b.facing {
        FACE_SOUTH | FACE_NORTH => FACE_EAST,
        _ => FACE_SOUTH,
    };
    for f in [side, (side + 2) % 4] {
        wall_feature(world, b.rect, f, y + 52, 40, 40, 0, p.pane);
    }
    chimney(world, p, b.rect, b.facing, y, wall_h, rise);
}

/// A drive-in barn: red plank walls, steep zinc roof, double doors facing
/// the yard and a hay-loft window in the gable.
fn build_barn(world: &mut BrickMap, p: &Palette, b: &VillageBuilding, y: i32) {
    let [x0, z0, x1, z1] = b.rect;
    let (wall_h, rise) = (150, 110);
    shell(world, x0, x1, z0, z1, y + 1, wall_h, WALL_T, p.red);
    gable_roof(world, x0, x1, z0, z1, y + 1 + wall_h, rise, p.zinc, p.red);
    // White double doors and the hay-loft window in the gable ends.
    wall_feature(world, b.rect, b.facing, y + 1, 136, 120, -70, p.trim);
    wall_feature(world, b.rect, b.facing, y + 1, 136, 120, 70, p.trim);
    let gable = match b.facing {
        FACE_SOUTH | FACE_NORTH => FACE_EAST,
        _ => FACE_SOUTH,
    };
    wall_feature(world, b.rect, gable, y + 1 + wall_h - 20, 56, 40, 0, p.pane);
}

/// A machine shed: corrugated-metal walls, low zinc roof, one metal door.
fn build_shed(world: &mut BrickMap, p: &Palette, b: &VillageBuilding, y: i32) {
    let [x0, z0, x1, z1] = b.rect;
    let (wall_h, rise) = (110, 50);
    shell(world, x0, x1, z0, z1, y + 1, wall_h, 6, p.shed_metal);
    gable_roof(
        world,
        x0,
        x1,
        z0,
        z1,
        y + 1 + wall_h,
        rise,
        p.zinc,
        p.shed_metal,
    );
    wall_feature(world, b.rect, b.facing, y + 1, 100, 96, 0, p.metal);
}

/// A chapel: cream nave under a steep slate roof, a square tower with a
/// spire and cross on the facing wall, tall windows flanking the tower.
fn build_church(world: &mut BrickMap, p: &Palette, b: &VillageBuilding, y: i32) {
    let [x0, z0, x1, z1] = b.rect;
    let (wall_h, rise) = (170, 120);
    shell(world, x0, x1, z0, z1, y + 1, wall_h, WALL_T, p.house);
    gable_roof(
        world,
        x0,
        x1,
        z0,
        z1,
        y + 1 + wall_h,
        rise,
        p.slate,
        p.house,
    );
    // Tall windows on the facing wall, one each side of the tower.
    for along in [-180, 180] {
        wall_feature(world, b.rect, b.facing, y + 60, 34, 96, along, p.pane);
    }
    // Tower: 260 × 260 centred on the facing wall, 252 cubes outside it.
    let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
    let t = 260;
    let (tx0, tz0) = match b.facing {
        FACE_SOUTH => (cx - t / 2, z0 - 252),
        FACE_NORTH => (cx - t / 2, z1 + 252 - t),
        FACE_EAST => (x1 + 252 - t, cz - t / 2),
        _ => (x0 - 252, cz - t / 2),
    };
    let tower_h = 430;
    shell(
        world,
        tx0,
        tx0 + t,
        tz0,
        tz0 + t,
        y + 1,
        tower_h,
        WALL_T,
        p.house,
    );
    // Spire: stacked shrinking squares over the tower.
    for i in 0..210 {
        let inset = (i * (t / 2 - 20)) / 210;
        fill(
            world,
            [tx0 + inset, y + 1 + tower_h + i, tz0 + inset],
            [t - 2 * inset, 6, t - 2 * inset],
            p.slate,
        );
    }
    // Cross on the spire tip.
    let tcx = tx0 + t / 2;
    let tcz = tz0 + t / 2;
    let top = y + 1 + tower_h + 210;
    fill(world, [tcx - 6, top, tcz - 6], [12, 70, 12], p.trim);
    fill(world, [tcx - 26, top + 22, tcz - 6], [52, 12, 12], p.trim);
    // Door under the tower, facing the yard.
    wall_feature(
        world,
        [tx0, tz0, tx0 + t, tz0 + t],
        b.facing,
        y + 1,
        48,
        96,
        0,
        p.plank,
    );
}

// ---------------------------------------------------------------------------
// Landmarks
// ---------------------------------------------------------------------------

/// A farm windpump: tapered four-leg timber tower, multi-blade fan on top
/// and a tail vane. `dir` (0..3) picks the wind axis the fan faces.
fn build_windpump(world: &mut BrickMap, p: &Palette, site: &LandmarkSite) {
    let (x, z, y) = (site.x, site.z, site.y);
    let h = 560;
    // Legs: square base (half-width 100) tapering to a square head (28).
    let half = |t: f32| 100.0 - 72.0 * t;
    for s in (0..h).step_by(10) {
        let w = half(s as f32 / h as f32);
        for sx in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                fill(
                    world,
                    [x + (sx * w) as i32 - 4, y + 1 + s, z + (sz * w) as i32 - 4],
                    [8, 10, 8],
                    p.log,
                );
            }
        }
    }
    // Square frames tying the legs together every 56 cubes.
    for s in (56..h).step_by(56) {
        let w = half(s as f32 / h as f32);
        let wi = w as i32;
        fill(world, [x - wi, y + s, z - wi - 3], [2 * wi, 6, 6], p.log);
        fill(world, [x - wi, y + s, z + wi - 3], [2 * wi, 6, 6], p.log);
        fill(world, [x - wi - 3, y + s, z - wi], [6, 6, 2 * wi], p.log);
        fill(world, [x + wi - 3, y + s, z - wi], [6, 6, 2 * wi], p.log);
    }
    // Head box and fan hub.
    fill(world, [x - 34, y + h, z - 34], [68, 44, 68], p.metal);
    let hub = y + h + 22;
    // Fan: 12 blades radiating in the vertical plane the wind blows through.
    // `dir` 0..3 = fan faces east, west, south, north.
    let dir = site.number % 4;
    for b in 0..12 {
        let a = b as f32 / 12.0 * std::f32::consts::TAU;
        for t in (12..=108).step_by(6) {
            let (u, v) = ((a.cos() * t as f32) as i32, (a.sin() * t as f32) as i32);
            match dir {
                0 => fill(world, [x + 34, hub + v - 3, z + u - 3], [10, 6, 6], p.metal),
                1 => fill(world, [x - 44, hub + v - 3, z + u - 3], [10, 6, 6], p.metal),
                2 => fill(world, [x + u - 3, hub + v - 3, z + 34], [6, 6, 10], p.metal),
                _ => fill(world, [x + u - 3, hub + v - 3, z - 44], [6, 6, 10], p.metal),
            }
        }
    }
    // Tail boom and vane, opposite the fan.
    match dir {
        0 => {
            fill(world, [x - 150, hub - 4, z - 4], [116, 8, 8], p.log);
            fill(world, [x - 166, hub - 26, z - 4], [12, 64, 8], p.metal);
        }
        1 => {
            fill(world, [x + 34, hub - 4, z - 4], [116, 8, 8], p.log);
            fill(world, [x + 154, hub - 26, z - 4], [12, 64, 8], p.metal);
        }
        2 => {
            fill(world, [x - 4, hub - 4, z - 150], [8, 8, 116], p.log);
            fill(world, [x - 4, hub - 26, z - 166], [8, 64, 12], p.metal);
        }
        _ => {
            fill(world, [x - 4, hub - 4, z + 34], [8, 8, 116], p.log);
            fill(world, [x - 4, hub - 26, z + 154], [8, 64, 12], p.metal);
        }
    }
}

/// A grain silo: steel bin with a conical roof, on a concrete pad.
fn build_silo(world: &mut BrickMap, p: &Palette, site: &LandmarkSite) {
    let (x, z, y) = (site.x, site.z, site.y);
    // Concrete pad.
    fill(world, [x - 160, y, z - 160], [320, 2, 320], p.concrete);
    // Bin body: vertical corrugated steel.
    let r = 110;
    let h = 460;
    fill(world, [x - r, y + 2, z - r], [2 * r, h, 2 * r], p.zinc);
    // Corrugation ribs every 16 cubes.
    for s in (16..h).step_by(16) {
        fill(
            world,
            [x - r - 2, y + 2 + s, z - r - 2],
            [2 * r + 4, 4, 2 * r + 4],
            p.metal,
        );
    }
    // Conical roof (stacked shrinking rings) + vent cap.
    for s in 0..70 {
        let rr = r - (s as f32 / 70.0 * (r as f32 - 16.0)) as i32;
        fill(
            world,
            [x - rr, y + 2 + h + s, z - rr],
            [2 * rr, 1, 2 * rr],
            p.metal,
        );
    }
    fill(
        world,
        [x - 18, y + 2 + h + 70, z - 18],
        [36, 14, 36],
        p.metal,
    );
    // Door at the base, facing the yard.
    wall_feature(
        world,
        [x - 60, z - r - 6, x - 60 + WALL_T, z - r],
        0,
        y + 3,
        120,
        120,
        0,
        p.plank,
    );
}

/// A water tower: four legs, a tank and a conical cap, on a concrete pad.
fn build_water_tower(world: &mut BrickMap, p: &Palette, site: &LandmarkSite) {
    let (x, z, y) = (site.x, site.z, site.y);
    fill(world, [x - 150, y, z - 150], [300, 2, 300], p.concrete);
    // Four legs, 12x12, up to 300.
    let o = 90;
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            fill(
                world,
                [
                    x + (sx * o as f64) as i32 - 6,
                    y + 2,
                    z + (sz * o as f64) as i32 - 6,
                ],
                [12, 300, 12],
                p.metal,
            );
        }
    }
    // Cross-bracing every 60 cubes.
    for s in (60..300).step_by(60) {
        fill(
            world,
            [x - o - 6, y + s, z - o - 6],
            [2 * o + 12, 6, 6],
            p.metal,
        );
        fill(
            world,
            [x - o - 6, y + s, z + o],
            [2 * o + 12, 6, 6],
            p.metal,
        );
        fill(
            world,
            [x - o - 6, y + s, z - o - 6],
            [6, 6, 2 * o + 12],
            p.metal,
        );
        fill(
            world,
            [x + o, y + s, z - o - 6],
            [6, 6, 2 * o + 12],
            p.metal,
        );
    }
    // Tank: wide drum + conical cap.
    let tr = 130;
    fill(
        world,
        [x - tr, y + 300, z - tr],
        [2 * tr, 120, 2 * tr],
        p.zinc,
    );
    for s in 0..50 {
        let rr = tr - (s as f32 / 50.0 * (tr as f32 - 20.0)) as i32;
        fill(
            world,
            [x - rr, y + 420 + s, z - rr],
            [2 * rr, 1, 2 * rr],
            p.metal,
        );
    }
    fill(world, [x - 16, y + 470, z - 16], [32, 20, 32], p.metal);
}

// ---------------------------------------------------------------------------
// Scattered decorations
// ---------------------------------------------------------------------------

/// A boulder: a squashed cluster of slate cubes.
pub(super) fn build_boulder(world: &mut BrickMap, p: &Palette, x: i32, z: i32, y: i32, seed: u32) {
    let n = 8 + (hash01(x, y, z, seed) * 10.0) as i32;
    for i in 0..n {
        let a = hash01(x + i, y, z, seed + 1) * std::f32::consts::TAU;
        let d = hash01(x, y + i, z, seed + 2) * 40.0;
        let s = 14 + (hash01(x + i, y + i, z, seed + 3) * 26.0) as i32;
        let bx = x + (a.cos() * d) as i32;
        let bz = z + (a.sin() * d) as i32;
        fill(
            world,
            [bx - s / 2, y - s / 4, bz - s / 2],
            [s, (s * 3) / 4, s],
            if i % 3 == 0 { p.gravel } else { p.stone },
        );
    }
}

/// A round hay bale lying on the ground.
pub(super) fn build_hay_bale(world: &mut BrickMap, p: &Palette, x: i32, z: i32, y: i32) {
    let r = 26;
    fill(world, [x - r, y, z - r], [2 * r, 2 * r, 2 * r], p.straw);
    // Banding.
    fill(
        world,
        [x - r, y + r / 2, z - r - 2],
        [2 * r, 6, 2 * r + 4],
        p.plank,
    );
    fill(
        world,
        [x - r - 2, y + r / 2, z - r],
        [2 * r + 4, 6, 2 * r],
        p.plank,
    );
}

// ---------------------------------------------------------------------------
// Site placement
// ---------------------------------------------------------------------------

/// Builds a village site: the yard is centred on `(cx, cz)` with its gate
/// facing `side` (see `FACE_*`), the drive running from the gate back to the
/// road it faces. Building mix, wall colours and the name vary with `seed`.
///
/// The template is authored with the gate on the yard's south edge (side 0)
/// and every rect rotated about the centre by `side`.
pub(crate) fn village_site(number: u16, seed: u64, cx: i32, cz: i32, side: u8) -> VillageSite {
    let side = side & 3;
    let t = |r: [i32; 4]| turn_rect(side, cx, cz, r);
    let facing = (FACE_SOUTH + side) & 3;
    let (w, d) = (VILLAGE_W, VILLAGE_D);
    let yard = t([cx - w / 2, cz - d / 2, cx + w / 2, cz + d / 2]);
    let mut buildings = vec![
        VillageBuilding {
            kind: VillageBuildingKind::House,
            rect: t([cx - 1100, cz + 150, cx - 600, cz + 550]),
            facing,
            variant: (mix(seed, cx, cz, 0x51A1) * 3.0) as u8,
        },
        VillageBuilding {
            kind: VillageBuildingKind::House,
            rect: t([cx + 600, cz + 150, cx + 1100, cz + 550]),
            facing,
            variant: (mix(seed, cx, cz, 0x51A2) * 3.0) as u8,
        },
        VillageBuilding {
            kind: VillageBuildingKind::Barn,
            rect: t([cx - 450, cz + 250, cx + 450, cz + 850]),
            facing,
            variant: 0,
        },
        VillageBuilding {
            kind: VillageBuildingKind::Shed,
            rect: t([cx - 1050, cz - 800, cx - 650, cz - 500]),
            facing,
            variant: 0,
        },
    ];
    // A church in most villages: nave with the tower between it and the gate.
    if mix(seed, cx, cz, 0x51A5) < 0.72 {
        buildings.push(VillageBuilding {
            kind: VillageBuildingKind::Church,
            rect: t([cx + 350, cz - 350, cx + 950, cz + 50]),
            facing,
            variant: 0,
        });
    }
    let gate = t([
        cx - GATE_W / 2,
        cz - d / 2,
        cx + GATE_W / 2,
        cz - d / 2 + FENCE_POST,
    ]);
    let drive_len = VILLAGE_GAP - ROAD_HALF as i32;
    let drives = vec![t([
        cx - DRIVE_W / 2,
        cz - d / 2 - drive_len,
        cx + DRIVE_W / 2,
        cz - d / 2,
    ])];
    let name = VILLAGE_NAMES
        [(mix(seed, cx, cz, 0x51A6) * VILLAGE_NAMES.len() as f32) as usize % VILLAGE_NAMES.len()]
    .to_string();
    VillageSite {
        number,
        name,
        yard,
        y: 24,
        gate,
        drives,
        buildings,
    }
}

/// Builds a landmark site: `kind` number `number` centred on `(x, z)`, on a
/// flattened concrete pad.
pub(crate) fn landmark_site(kind: LandmarkKind, number: u16, x: i32, z: i32) -> LandmarkSite {
    const PAD: i32 = 500;
    LandmarkSite {
        kind,
        number,
        x,
        z,
        y: 24,
        pad: [x - PAD / 2, z - PAD / 2, x + PAD / 2, z + PAD / 2],
    }
}

// ---------------------------------------------------------------------------
// Per-chunk builds (clipped to the current region by `fill`)
// ---------------------------------------------------------------------------

/// Builds one village's bricks (buildings, fence and gate posts), clipped to
/// the current region. The yard and drives are ground surface (see
/// `FrontierLayout::classify`), not stamped bricks.
pub(super) fn build_village(world: &mut BrickMap, p: &Palette, v: &VillageSite) {
    // Buildings first: generous reach because roofs overhang and the church
    // tower stands outside its nave.
    for b in &v.buildings {
        if !region::touches(
            b.rect[0] - 300,
            b.rect[1] - 300,
            b.rect[2] + 300,
            b.rect[3] + 300,
        ) {
            continue;
        }
        match b.kind {
            VillageBuildingKind::House => build_house(world, p, b, v.y),
            VillageBuildingKind::Barn => build_barn(world, p, b, v.y),
            VillageBuildingKind::Shed => build_shed(world, p, b, v.y),
            VillageBuildingKind::Church => build_church(world, p, b, v.y),
        }
    }
    if region::touches(v.yard[0], v.yard[1], v.yard[2], v.yard[3]) {
        build_fence(world, p, v);
    }
}

/// The village fence: a post-and-rail run just inside each yard edge, the
/// gate edge left open, flanked by taller posts.
fn build_fence(world: &mut BrickMap, p: &Palette, v: &VillageSite) {
    let [x0, z0, x1, z1] = v.yard;
    let y = v.y + 1;
    let g = v.gate;
    let on = |band: [i32; 4]| band[0] < g[2] && g[0] < band[2] && band[1] < g[3] && g[1] < band[3];
    let south = [x0, z0, x1, z0 + FENCE_POST];
    let east = [x1 - FENCE_POST, z0, x1, z1];
    let north = [x0, z1 - FENCE_POST, x1, z1];
    let west = [x0, z0, x0 + FENCE_POST, z1];
    fence_run(
        world,
        p,
        y,
        true,
        z0,
        x0,
        x1,
        on(south).then_some((g[0], g[2])),
    );
    fence_run(
        world,
        p,
        y,
        false,
        x1 - FENCE_POST,
        z0,
        z1,
        on(east).then_some((g[1], g[3])),
    );
    fence_run(
        world,
        p,
        y,
        true,
        z1 - FENCE_POST,
        x0,
        x1,
        on(north).then_some((g[0], g[2])),
    );
    fence_run(
        world,
        p,
        y,
        false,
        x0,
        z0,
        z1,
        on(west).then_some((g[1], g[3])),
    );
    // Flanking posts.
    let h = FENCE_H + 28;
    let mut post = |at: [i32; 3]| fill(world, at, [FENCE_POST, h, FENCE_POST], p.fence);
    if g[3] - z0 <= FENCE_POST + 1 && g[1] >= z0 - 1 {
        post([g[0] - FENCE_POST, y, z0]);
        post([g[2], y, z0]);
    } else if g[1] >= z1 - FENCE_POST - 1 && g[3] <= z1 + 1 {
        post([g[0] - FENCE_POST, y, z1 - FENCE_POST]);
        post([g[2], y, z1 - FENCE_POST]);
    } else if g[2] - x1 <= FENCE_POST + 1 && g[0] >= x1 - FENCE_POST - 1 {
        post([x1 - FENCE_POST, y, g[1] - FENCE_POST]);
        post([x1 - FENCE_POST, y, g[3]]);
    } else {
        post([x0, y, g[1] - FENCE_POST]);
        post([x0, y, g[3]]);
    }
}

/// One straight fence run from `from` to `to` along one axis at the fixed
/// cross-axis coordinate: a post every [`FENCE_STEP`] cubes with two plank
/// rails between them. `gap` (an along-axis range) leaves the gate open.
#[allow(clippy::too_many_arguments)]
fn fence_run(
    world: &mut BrickMap,
    p: &Palette,
    y: i32,
    along_x: bool,
    fixed: i32,
    from: i32,
    to: i32,
    gap: Option<(i32, i32)>,
) {
    let post = |world: &mut BrickMap, at: i32| {
        if along_x {
            fill(
                world,
                [at, y, fixed],
                [FENCE_POST, FENCE_H, FENCE_POST],
                p.fence,
            );
        } else {
            fill(
                world,
                [fixed, y, at],
                [FENCE_POST, FENCE_H, FENCE_POST],
                p.fence,
            );
        }
    };
    let mut pos = from;
    while pos < to {
        let next = (pos + FENCE_STEP).min(to);
        let blocked = gap.is_some_and(|(g0, g1)| pos < g1 && g0 < next);
        if !blocked {
            post(world, pos);
            if next > pos + FENCE_POST {
                let (a, b) = (pos + FENCE_POST, next);
                for ry in [14, 32] {
                    if along_x {
                        fill(world, [a, y + ry, fixed + 2], [b - a, 6, 4], p.plank);
                    } else {
                        fill(world, [fixed + 2, y + ry, a], [4, 6, b - a], p.plank);
                    }
                }
            }
        }
        pos = next;
    }
    // Corner post where the run ends between posts.
    let end = to - FENCE_POST;
    if end > from && !gap.is_some_and(|(g0, g1)| end < g1 && g0 < to) {
        post(world, end);
    }
}

/// Builds one landmark, clipped to the current region.
pub(super) fn build_landmark(world: &mut BrickMap, p: &Palette, l: &LandmarkSite) {
    if !region::touches(l.pad[0], l.pad[1], l.pad[2], l.pad[3]) {
        return;
    }
    match l.kind {
        LandmarkKind::Windpump => build_windpump(world, p, l),
        LandmarkKind::Silo => build_silo(world, p, l),
        LandmarkKind::WaterTower => build_water_tower(world, p, l),
    }
}
