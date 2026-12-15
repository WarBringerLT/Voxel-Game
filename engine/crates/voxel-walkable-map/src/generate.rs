//! Farm map generation for [`super::STOCK_MAP_ID`].
//!
//! A designed farm layout (the art reference `docs/art/refs/07-homestead-map-v1.png`
//! is a rough guide for plot scale, asphalt, hubs and the compact starter):
//! smooth asphalt roads sized for farm machinery, dirt farm tracks with
//! sunken wheel ruts, crop plots with wildflower margins, a woodland border,
//! birch avenues and the starter farmyard (house, barn, machine shed,
//! tractor) in the south-east. The playfield is twice the original
//! 234 × 156 m farm on each axis (about 30% larger; owner, 2026-12-12).
//! Road curves stay in world coordinates so the starter yard does not move.
//!
//! The ground is built brick by brick from per-column rules through the bulk
//! insert path; trees and buildings are stamped on top with ordinary fills.
//! Units are inch cubes (`voxel_bricks::VOXEL_SIZE_M`), everything real-scale.

use voxel_blocks::BlockTable;
use voxel_bricks::{
    AIR, BRICK_VOXELS, BlockId, BrickMap, BrickPos, SolidTable, VoxelBox, VoxelPos,
};

use crate::crops::{
    CropBlocks, CropKind, GrowthStage, PlantRecipe, PlotCrop, TALL_REACH, assign_plot,
    is_tall_crop, tall_cell, tall_site, tall_wobble,
};
use crate::garage::{GarageDoorSpec, apply_garage_door};
use crate::overview::{PlotLayout, PlotSample, build_plot_layout};
use crate::region::{self, ClipGuard, MapRegion};
use crate::{MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, MAP_SIZE_X, MAP_SIZE_Z, STOCK_MAP_ID};

/// Cubes per brick column.
const CELL: i32 = 8;
const MAP_W: i32 = MAP_SIZE_X;
const MAP_D: i32 = MAP_SIZE_Z;
const X0: i32 = -MAP_W / 2;
const Z0: i32 = -MAP_D / 2;

/// World volume plus metadata for I01 / P00.
#[derive(Debug, Clone)]
pub struct WalkableMap {
    pub world: BrickMap,
    pub meta: WalkableMapMeta,
}

/// Spawn pose and axis-aligned bounds in voxel units.
#[derive(Debug, Clone, PartialEq)]
pub struct WalkableMapMeta {
    pub stock_map_id: &'static str,
    pub bounds: VoxelBox,
    pub spawn: SpawnPose,
    pub landmarks: Landmarks,
    /// Seed used for crop rolls and sparse bushes.
    pub world_seed: u64,
    /// Crop + stage assigned to each field plot.
    pub plot_crops: Vec<PlotCrop>,
    /// Mechanic shutter geometry (runtime open/close).
    pub garage_door: GarageDoorSpec,
    /// Numbered field plots and their raster (map screen / minimap).
    pub plots: PlotLayout,
    /// Where the drivable tractor parks (rear-axle centre on the ground).
    pub tractor_spawn: SpawnPose,
    /// Machinery park: plough, seed drill, sprayer (axle on the ground,
    /// drawbars facing north toward the yard's open side).
    pub implement_spawns: [SpawnPose; 3],
    /// Parking bays inside the open spawn barn for the tutorial mower,
    /// collector and trailer. Axle on the concrete floor, hitch toward
    /// the west gates. Later attachment models occupy these poses.
    pub tutorial_attachment_spawns: [SpawnPose; 3],
}

/// Player start: feet on the top face of the surface voxel, facing +Z north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnPose {
    /// Capsule / feet origin in **voxel units** (not metres).
    pub position_voxels: [f32; 3],
    /// Yaw about +Y; `0` = look toward +Z.
    pub yaw_radians: f32,
}

/// Integer voxels tests can probe for each authored feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landmarks {
    pub spawn_air: VoxelPos,
    pub spawn_solid_under: VoxelPos,
    /// A cube in the farmhouse wall.
    pub house_wall: VoxelPos,
    /// A cube in the barn wall.
    pub barn_wall: VoxelPos,
    /// A cube inside the parked tractor's body (air in the brick world:
    /// the tractor is a vehicle, not baked cubes).
    pub tractor_body: VoxelPos,
    /// Top asphalt cube of a road.
    pub road_surface: VoxelPos,
    /// Floor cube of a sunken dirt-track rut.
    pub track_rut: VoxelPos,
    /// A tree trunk cube.
    pub tree_trunk: VoxelPos,
    /// Silo dump grate the player stands on to deposit.
    pub silo_grate: VoxelPos,
    /// Closed garage shutter probe.
    pub garage_shutter: VoxelPos,
    /// A crop cube inside a field (stage look).
    pub crop_sample: VoxelPos,
    /// Cream wall of the seeds and fertilizer shop.
    pub seed_shop_wall: VoxelPos,
    /// Metal wall of the tractor shop.
    pub tractor_shop_wall: VoxelPos,
    /// Plank wall of the attachment shop.
    pub attachment_shop_wall: VoxelPos,
}

/// Block ids used by the generator (resolved once from `blocks.toml`).
struct Palette {
    dirt: u16,
    grass: u16,
    scrub: u16,
    stone: u16,
    gravel: u16,
    track: u16,
    soil: u16,
    wheat_head: u16,
    wheat_stem: u16,
    flower_red: u16,
    flower_blue: u16,
    flower_yellow: u16,
    flower_white: u16,
    vine: u16,
    leaves: u16,
    log: u16,
    birch: u16,
    house: u16,
    roof: u16,
    plank: u16,
    fence: u16,
    glass: u16,
    metal: u16,
    asphalt: u16,
    concrete: u16,
    shed_metal: u16,
    carrot_leaf: u16,
    carrot: u16,
    potato_leaf: u16,
    potato: u16,
    hay: u16,
    hay_ripe: u16,
    cane: u16,
    cane_ripe: u16,
    cane_leaf: u16,
    cane_joint: u16,
    sunflower_stem: u16,
    sunflower_head: u16,
    sunflower_center: u16,
    bush: u16,
    grate: u16,
    wheat_young: u16,
}

impl Palette {
    fn load(table: &BlockTable) -> Self {
        let id = |name: &str| table.by_name(name).unwrap_or_else(|| panic!("{name}")).id;
        Self {
            dirt: id("dirt"),
            grass: id("grass_top"),
            scrub: id("scrub"),
            stone: id("stone"),
            gravel: id("gravel"),
            track: id("dirt_track"),
            soil: id("soil_tilled"),
            wheat_head: id("crop_wheat_ripe"),
            wheat_stem: id("crop_gold"),
            flower_red: id("flower_red"),
            flower_blue: id("flower_blue"),
            flower_yellow: id("flower_yellow"),
            flower_white: id("flower_white"),
            vine: id("vine_green"),
            leaves: id("leaves"),
            log: id("wood_log"),
            birch: id("birch_bark"),
            house: id("house_cream"),
            roof: id("roof_tile_red"),
            plank: id("barn_plank"),
            fence: id("fence_wood"),
            glass: id("metal_store"),
            metal: id("metal_gray"),
            asphalt: id("asphalt"),
            concrete: id("concrete_silo"),
            shed_metal: id("metal_store"),
            carrot_leaf: id("crop_carrot_leaf"),
            carrot: id("crop_carrot"),
            potato_leaf: id("crop_potato_leaf"),
            potato: id("crop_potato"),
            hay: id("crop_hay"),
            hay_ripe: id("crop_hay_ripe"),
            cane: id("crop_cane"),
            cane_ripe: id("crop_cane_ripe"),
            cane_leaf: id("crop_cane_leaf"),
            cane_joint: id("crop_cane_joint"),
            sunflower_stem: id("crop_sunflower_stem"),
            sunflower_head: id("crop_sunflower_head"),
            sunflower_center: id("crop_sunflower_center"),
            bush: id("bush_leaf"),
            grate: id("silo_grate"),
            wheat_young: id("crop_wheat_young"),
        }
    }

    fn crops(&self) -> CropBlocks {
        CropBlocks {
            wheat_young: self.wheat_young,
            wheat_ripe: self.wheat_head,
            wheat_stem: self.wheat_stem,
            carrot_leaf: self.carrot_leaf,
            carrot: self.carrot,
            potato_leaf: self.potato_leaf,
            potato: self.potato,
            hay: self.hay,
            hay_ripe: self.hay_ripe,
            cane: self.cane,
            cane_ripe: self.cane_ripe,
            cane_leaf: self.cane_leaf,
            cane_joint: self.cane_joint,
            sunflower_stem: self.sunflower_stem,
            sunflower_head: self.sunflower_head,
            sunflower_center: self.sunflower_center,
            vine: self.vine,
        }
    }

    /// Plants the player walks through (movement ignores them; they still
    /// render and are cuttable).
    fn flora(&self) -> [u16; 26] {
        [
            52,
            self.scrub,
            self.vine,
            self.flower_red,
            self.flower_blue,
            self.flower_yellow,
            self.flower_white,
            self.wheat_head,
            self.wheat_stem,
            self.leaves,
            self.wheat_young,
            self.carrot_leaf,
            self.carrot,
            self.potato_leaf,
            self.potato,
            self.hay,
            self.hay_ripe,
            self.cane,
            self.cane_ripe,
            self.cane_leaf,
            self.cane_joint,
            self.sunflower_stem,
            self.sunflower_head,
            self.sunflower_center,
            self.bush,
            12,
        ]
    }
}

/// Deterministic per-cell hash in `0..1`.
fn hash01(x: i32, y: i32, z: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343)
        ^ (y as u32).wrapping_mul(0xD816_3841)
        ^ (z as u32).wrapping_mul(0xCB1A_B31F)
        ^ salt.wrapping_mul(0x9E37_79B9);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

fn fill(world: &mut BrickMap, min: [i32; 3], size: [i32; 3], id: u16) {
    if size.iter().any(|&s| s <= 0) {
        return;
    }
    region::fill(
        world,
        VoxelBox::from_min_size(VoxelPos::from_array(min), size),
        id,
    )
    .expect("fill within edit limits");
}

// ---------------------------------------------------------------------------
// Layout: roads, tracks, plots, terrain
// ---------------------------------------------------------------------------

/// Woodland belt depth around the map edge (cubes).
const BORDER: i32 = 220;
/// Asphalt half-widths: main roads 5 m, farm driveway 4 m.
const ROAD_HALF: u8 = 100;
const DRIVE_HALF: u8 = 80;
/// Gravel verge beyond the asphalt.
const VERGE: u8 = 16;
/// Dirt farm tracks: 3.5 m between grass verges (two wheel ruts ~1.8 m apart).
const TRACK_HALF: u8 = 70;
/// Rut floors sit this many cubes below the crown.
const RUT_DEPTH: i32 = 3;
/// Grass / wildflower strip between a plot and its road, track or hedge.
const MARGIN: i32 = 60;

/// Original 117 × 78 m farm span; the road curves that use this factor stay
/// at the previous farm's world positions. The 30% larger envelope adds land
/// outside those curves; starter-yard coordinates are unchanged.
const LAYOUT_SCALE: f32 = 2.0;

// Centrelines (smooth, gently curving). Widths stay real-scale.
fn main_road_z(x: f32) -> f32 {
    LAYOUT_SCALE * (-330.0 + 170.0 * ((x / LAYOUT_SCALE) * 0.0011 + 0.4).sin())
}
fn north_road_x(z: f32) -> f32 {
    LAYOUT_SCALE * (520.0 + 150.0 * ((z / LAYOUT_SCALE) * 0.0014 - 0.3).sin())
}
fn drive_x(z: f32) -> f32 {
    3400.0 + 30.0 * (z * 0.001).sin()
}
fn track_a_x(z: f32) -> f32 {
    LAYOUT_SCALE * (-950.0 + 90.0 * ((z / LAYOUT_SCALE) * 0.0016).sin())
}
fn track_b_z(x: f32) -> f32 {
    LAYOUT_SCALE * (660.0 + 60.0 * ((x / LAYOUT_SCALE) * 0.0012 + 1.0).sin())
}
fn track_c_x(z: f32) -> f32 {
    LAYOUT_SCALE * (-250.0 + 70.0 * ((z / LAYOUT_SCALE) * 0.002 + 0.5).sin())
}
/// Farm track just north of the starter yard (west road → drive).
fn track_d_z(x: f32) -> f32 {
    -1880.0 + 40.0 * (x * 0.00075).sin()
}
fn north_belt_z(x: f32) -> f32 {
    1800.0 + 80.0 * (x * 0.0005 + 0.7).sin()
}
fn west_road_x(z: f32) -> f32 {
    -2800.0 + 90.0 * (z * 0.0006).sin()
}
fn east_road_x(z: f32) -> f32 {
    2100.0 + 55.0 * (z * 0.00064 + 0.4).sin()
}
fn track_e_z(x: f32) -> f32 {
    -1200.0 + 45.0 * (x * 0.0008).sin()
}
fn track_f_x(z: f32) -> f32 {
    300.0 + 40.0 * (z * 0.0009).sin()
}
fn track_g_z(x: f32) -> f32 {
    700.0 + 35.0 * (x * 0.00076 + 1.1).sin()
}
/// Z of the spur from the commercial pad east to the west road.
const COMMERCIAL_SPUR_Z: f32 = -2260.0;
/// X of the spurs north from the belt road to the silo / intake pads.
const SILO_SPUR_X: f32 = -3700.0;
const INTAKE_SPUR_X: f32 = 3400.0;

/// What a column's surface is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Surface {
    Wood,
    /// Asphalt; `paint` = centre-line dash.
    Asphalt {
        paint: bool,
    },
    Verge,
    /// Dirt track at chamfer distance `d` from its centreline.
    Track {
        d: u8,
    },
    Yard,
    /// Grass / wildflower strip around plots.
    Margin,
    /// Inside a plot, `edge` cubes in from its margin; `rows_x` = furrows run
    /// along X.
    Plot {
        crop: CropKind,
        stage: GrowthStage,
        edge: i32,
        rows_x: bool,
        plot_id: u32,
    },
    /// Collection / commercial paved pad.
    Hub,
}

#[derive(Debug, Clone, Copy)]
struct Yard {
    x0: i32,
    x1: i32,
    z0: i32,
    z1: i32,
    /// Ground level of the flattened yard.
    y: i32,
}

impl Yard {
    fn contains(&self, x: i32, z: i32) -> bool {
        (self.x0..self.x1).contains(&x) && (self.z0..self.z1).contains(&z)
    }

    /// Distance (cubes) outside the yard rectangle; 0 inside.
    fn outside(&self, x: i32, z: i32) -> f32 {
        let dx = (self.x0 - x).max(x - self.x1 + 1).max(0) as f32;
        let dz = (self.z0 - z).max(z - self.z1 + 1).max(0) as f32;
        (dx * dx + dz * dz).sqrt()
    }
}

/// SE starter farmyard (house + barn + machine shed + tractor). Same real
/// size as the previous farm; sits in the south-east of the larger map.
const FARMYARD: Yard = Yard {
    x0: 2840,
    x1: 4320,
    z0: -2760,
    z1: -2040,
    y: 24,
};
/// Plough / drill / sprayer parking, west of the house. Moved off the
/// east yard so the spawn barn can run deeper without covering those bays.
const MACHINERY_PARK: Yard = Yard {
    x0: 2360,
    x1: 2820,
    z0: -2680,
    z1: -2280,
    y: 24,
};
/// Farmhouse / barn / machine-shed footprints `(x0, x1, z0, z1)`.
const HOUSE: (i32, i32, i32, i32) = (2920, 3260, -2400, -2140);
/// Spawn barn. West doors face the yard. Depth along X is 2.5× the old
/// 240-cube barn so the tutorial attachments fit inside.
const BARN: (i32, i32, i32, i32) = (3540, 4140, -2660, -2200);
const SHED: (i32, i32, i32, i32) = (2920, 3440, -2740, -2520);

/// Two grown hay-grass tutorial fields of ~0.2 ha each, as
/// `(x0, x1, z0, z1, plot_id)`: one east of the barn (south of `track_e`),
/// one west of the yard beyond the east road (west of `track_c`). No road,
/// track, pad or building lies inside either rectangle.
const TUTORIAL_FIELDS: [(i32, i32, i32, i32, u32); 2] = [
    (4400, 5704, -3720, -1376, 0x00A0_0001),
    (-2640, -800, -3712, -2032, 0x00A0_0002),
];

/// The starter fields as `(plot_id, [x0, z0, x1, z1])`, max-exclusive cubes.
pub fn starter_field_rects() -> [(u32, [i32; 4]); 2] {
    TUTORIAL_FIELDS.map(|(x0, x1, z0, z1, id)| (id, [x0, z0, x1, z1]))
}

fn tutorial_field_at(x: i32, z: i32) -> Option<(i32, i32, i32, i32, u32)> {
    TUTORIAL_FIELDS
        .iter()
        .copied()
        .find(|&(x0, x1, z0, z1, _)| (x0..x1).contains(&x) && (z0..z1).contains(&z))
}

fn tutorial_margin(x: i32, z: i32) -> bool {
    TUTORIAL_FIELDS.iter().any(|&(x0, x1, z0, z1, _)| {
        let dx = (x0 - x).max(x - x1 + 1).max(0);
        let dz = (z0 - z).max(z - z1 + 1).max(0);
        let inside = (x0..x1).contains(&x) && (z0..z1).contains(&z);
        !inside && dx.max(dz) < MARGIN
    })
}

/// Cubes outside the nearest tutorial rectangle, measured the same way as
/// [`tutorial_margin`] (square corners), so a plot's `edge` reaches 0 just
/// where that margin starts.
fn tutorial_outside(x: i32, z: i32) -> f32 {
    TUTORIAL_FIELDS
        .iter()
        .map(|&(x0, x1, z0, z1, _)| {
            let dx = (x0 - x).max(x - x1 + 1).max(0);
            let dz = (z0 - z).max(z - z1 + 1).max(0);
            dx.max(dz) as f32
        })
        .fold(f32::MAX, f32::min)
}

/// SW mechanic / commercial pad.
const COMMERCIAL: Yard = Yard {
    x0: -4300,
    x1: -3100,
    z0: -2760,
    z1: -1760,
    y: 24,
};
/// NW silo collection pad.
const SILO_PAD: Yard = Yard {
    x0: -4200,
    x1: -3200,
    z0: 2040,
    z1: 2800,
    y: 24,
};
/// NE crop-intake pad.
const INTAKE_PAD: Yard = Yard {
    x0: 2900,
    x1: 3900,
    z0: 2040,
    z1: 2800,
    y: 24,
};

const GARAGE: (i32, i32, i32, i32) = (-4180, -3700, -2540, -2180);

/// Seeds and fertilizer shop, north of the main east–west road, west of the
/// starter campus. Asphalt pad; a short spur joins the main road.
const SEED_PAD: Yard = Yard {
    x0: -1560,
    x1: -840,
    z0: -560,
    z1: -80,
    y: 24,
};
const SEED_SHOP: (i32, i32, i32, i32) = (-1460, -980, -480, -180);
/// X of the seed-shop spur from the main road onto [`SEED_PAD`].
const SEED_SPUR_X: f32 = -1200.0;

/// Tractor shop on the west road, north of the mechanic pad. Door faces the road.
const TRACTOR_PAD: Yard = Yard {
    x0: -3720,
    x1: -2940,
    z0: -1700,
    z1: -1300,
    y: 24,
};
const TRACTOR_SHOP: (i32, i32, i32, i32) = (-3640, -3180, -1640, -1360);
const TRACTOR_SPUR_Z: f32 = -1500.0;

/// Attachment shop further north on the same west road.
const ATTACH_PAD: Yard = Yard {
    x0: -3700,
    x1: -2940,
    z0: -760,
    z1: -300,
    y: 24,
};
const ATTACH_SHOP: (i32, i32, i32, i32) = (-3600, -3160, -700, -380);
const ATTACH_SPUR_Z: f32 = -530.0;

const SHOP_PADS: [Yard; 3] = [SEED_PAD, TRACTOR_PAD, ATTACH_PAD];

/// Where a player stands to open a roadside shop, facing the door.
/// `id` is `seeds`, `tractors`, or `attachments`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShopStand {
    pub id: &'static str,
    /// Feet on the asphalt apron, cubes.
    pub feet: [f32; 3],
    /// Yaw with 0 = north, increasing toward east (radians).
    pub yaw: f32,
}

/// Door aprons for the three roadside shops. Layout only; the buildings
/// themselves are the same shells already on the farm.
pub fn shop_stands() -> [ShopStand; 3] {
    let y = |pad: Yard| pad.y as f32 + 2.0;
    [
        ShopStand {
            id: "seeds",
            feet: [
                ((SEED_SHOP.0 + SEED_SHOP.1) / 2) as f32,
                y(SEED_PAD),
                (SEED_SHOP.2 - 48) as f32,
            ],
            yaw: 0.0,
        },
        ShopStand {
            id: "tractors",
            feet: [
                (TRACTOR_SHOP.1 + 48) as f32,
                y(TRACTOR_PAD),
                ((TRACTOR_SHOP.2 + TRACTOR_SHOP.3) / 2) as f32,
            ],
            yaw: -std::f32::consts::FRAC_PI_2,
        },
        ShopStand {
            id: "attachments",
            feet: [
                (ATTACH_SHOP.1 + 48) as f32,
                y(ATTACH_PAD),
                ((ATTACH_SHOP.2 + ATTACH_SHOP.3) / 2) as f32,
            ],
            yaw: -std::f32::consts::FRAC_PI_2,
        },
    ]
}

pub fn shop_stand(id: &str) -> Option<ShopStand> {
    shop_stands().into_iter().find(|s| s.id == id)
}

fn on_shop_pad(x: i32, z: i32) -> bool {
    SHOP_PADS.iter().any(|pad| pad.contains(x, z))
}

fn shop_outside(x: i32, z: i32) -> f32 {
    SHOP_PADS
        .iter()
        .map(|pad| pad.outside(x, z))
        .fold(f32::MAX, f32::min)
}

/// Chamfer distance fields (cubes from each centreline, capped at 255).
struct Fields {
    road_ew: Vec<u8>,
    road_ns: Vec<u8>,
    drive: Vec<u8>,
    track: Vec<u8>,
    seed: u64,
    /// Layout key → the key of the physical field it belongs to (the
    /// smallest key in that field). Line extensions that cross a field
    /// without a road or track split it into several keys; folding them
    /// here gives every stock field one crop, stage and row direction.
    canon: std::collections::HashMap<u32, u32>,
}

/// Marks every cube along `curve(t)` for `t` in `t0..t1` (step ½ cube).
fn rasterise(seeds: &mut [bool], t0: f32, t1: f32, curve: impl Fn(f32) -> (f32, f32)) {
    let mut t = t0;
    while t <= t1 {
        let (x, z) = curve(t);
        let (ix, iz) = (x.round() as i32 - X0, z.round() as i32 - Z0);
        if (0..MAP_W).contains(&ix) && (0..MAP_D).contains(&iz) {
            seeds[(iz * MAP_W + ix) as usize] = true;
        }
        t += 0.5;
    }
}

/// Two-pass 3-4 chamfer distance (cubes, capped at 255) to `seeds`.
fn chamfer(seeds: &[bool]) -> Vec<u8> {
    let w = MAP_W as usize;
    let h = MAP_D as usize;
    const INF: u16 = 255 * 3;
    let mut d: Vec<u16> = seeds.iter().map(|&s| if s { 0 } else { INF }).collect();
    for z in 0..h {
        for x in 0..w {
            let i = z * w + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + 3);
            }
            if z > 0 {
                v = v.min(d[i - w] + 3);
                if x > 0 {
                    v = v.min(d[i - w - 1] + 4);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + 4);
                }
            }
            d[i] = v;
        }
    }
    for z in (0..h).rev() {
        for x in (0..w).rev() {
            let i = z * w + x;
            let mut v = d[i];
            if x + 1 < w {
                v = v.min(d[i + 1] + 3);
            }
            if z + 1 < h {
                v = v.min(d[i + w] + 3);
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + 4);
                }
                if x > 0 {
                    v = v.min(d[i + w - 1] + 4);
                }
            }
            d[i] = v;
        }
    }
    d.into_iter().map(|v| (v / 3).min(255) as u8).collect()
}

impl Fields {
    fn build(seed: u64) -> Self {
        let n = (MAP_W * MAP_D) as usize;
        let (xa, xb) = (X0 as f32 - 50.0, (X0 + MAP_W) as f32 + 50.0);
        let (za, zb) = (Z0 as f32 - 50.0, (Z0 + MAP_D) as f32 + 50.0);

        let mut s = vec![false; n];
        rasterise(&mut s, xa, xb, |x| (x, main_road_z(x)));
        rasterise(&mut s, xa, xb, |x| (x, north_belt_z(x)));
        // Spur from the commercial pad east to the west road.
        rasterise(
            &mut s,
            COMMERCIAL.x1 as f32 - 40.0,
            west_road_x(COMMERCIAL_SPUR_Z),
            |x| (x, COMMERCIAL_SPUR_Z),
        );
        // Spurs from the west road onto the tractor and attachment pads.
        rasterise(
            &mut s,
            TRACTOR_PAD.x1 as f32 - 20.0,
            west_road_x(TRACTOR_SPUR_Z),
            |x| (x, TRACTOR_SPUR_Z),
        );
        rasterise(
            &mut s,
            ATTACH_PAD.x1 as f32 - 20.0,
            west_road_x(ATTACH_SPUR_Z),
            |x| (x, ATTACH_SPUR_Z),
        );
        let road_ew_seeds = s;

        let mut s = vec![false; n];
        let junction = main_road_z(north_road_x(0.0));
        rasterise(&mut s, junction - 20.0, zb, |z| (north_road_x(z), z));
        rasterise(&mut s, za, zb, |z| (west_road_x(z), z));
        rasterise(&mut s, za, zb, |z| (east_road_x(z), z));
        // Spurs into the collection pads.
        rasterise(
            &mut s,
            north_belt_z(SILO_SPUR_X),
            SILO_PAD.z0 as f32 + 40.0,
            |z| (SILO_SPUR_X, z),
        );
        rasterise(
            &mut s,
            north_belt_z(INTAKE_SPUR_X),
            INTAKE_PAD.z0 as f32 + 40.0,
            |z| (INTAKE_SPUR_X, z),
        );
        // Spur from the main road north onto the seed shop pad.
        rasterise(
            &mut s,
            main_road_z(SEED_SPUR_X),
            SEED_PAD.z0 as f32 + 40.0,
            |z| (SEED_SPUR_X, z),
        );
        let road_ns_seeds = s;

        let mut s = vec![false; n];
        let top = main_road_z(drive_x(0.0));
        rasterise(
            &mut s,
            FARMYARD.z1 as f32 - 140.0,
            top.max(FARMYARD.z1 as f32),
            |z| (drive_x(z), z),
        );
        let drive_seeds = s;

        let mut s = vec![false; n];
        rasterise(&mut s, main_road_z(track_a_x(0.0)), zb, |z| {
            (track_a_x(z), z)
        });
        rasterise(&mut s, xa, xb, |x| (x, track_b_z(x)));
        rasterise(&mut s, za, main_road_z(track_c_x(0.0)), |z| {
            (track_c_x(z), z)
        });
        rasterise(&mut s, west_road_x(-1880.0), drive_x(-1880.0), |x| {
            (x, track_d_z(x))
        });
        rasterise(&mut s, xa, xb, |x| (x, track_e_z(x)));
        rasterise(&mut s, za, zb, |z| (track_f_x(z), z));
        rasterise(&mut s, xa, xb, |x| (x, track_g_z(x)));
        let track_seeds = s;

        // The four distance fields are independent: one thread each.
        let (road_ew, road_ns, drive, track) = std::thread::scope(|scope| {
            let a = scope.spawn(|| chamfer(&road_ew_seeds));
            let b = scope.spawn(|| chamfer(&road_ns_seeds));
            let c = scope.spawn(|| chamfer(&drive_seeds));
            let d = chamfer(&track_seeds);
            (
                a.join().expect("chamfer"),
                b.join().expect("chamfer"),
                c.join().expect("chamfer"),
                d,
            )
        });

        let mut f = Self {
            road_ew,
            road_ns,
            drive,
            track,
            seed,
            canon: Default::default(),
        };
        f.canon = f.unify_plot_keys();
        f
    }

    /// Joins layout keys that touch inside one physical field (4-cube
    /// raster, same as the overview's plot raster). Union–find over keys;
    /// each set maps to its smallest key.
    fn unify_plot_keys(&self) -> std::collections::HashMap<u32, u32> {
        use std::collections::HashMap;
        const STEP: i32 = crate::overview::OVERVIEW_CUBES_PER_PX;
        let w = (MAP_W / STEP) as usize;
        let h = (MAP_D / STEP) as usize;
        // Key + 1 per pixel (0 = not a field), rows split across workers.
        let mut keys = vec![0u32; w * h];
        let rows_per = h.div_ceil(worker_count());
        std::thread::scope(|scope| {
            for (chunk, rows) in keys.chunks_mut(rows_per * w).enumerate() {
                scope.spawn(move || {
                    for (i, k) in rows.iter_mut().enumerate() {
                        let row = chunk * rows_per + i / w;
                        let col = i % w;
                        let x = X0 + col as i32 * STEP + STEP / 2;
                        let z = Z0 + row as i32 * STEP + STEP / 2;
                        if let Surface::Plot { plot_id, .. } = self.surface(x, z) {
                            *k = plot_id + 1;
                        }
                    }
                });
            }
        });
        let mut parent: HashMap<u32, u32> = HashMap::new();
        fn find(parent: &mut HashMap<u32, u32>, k: u32) -> u32 {
            let mut r = k;
            while let Some(&p) = parent.get(&r) {
                if p == r {
                    break;
                }
                r = p;
            }
            // Path compression.
            let mut c = k;
            while c != r {
                let next = parent[&c];
                parent.insert(c, r);
                c = next;
            }
            r
        }
        let union = |parent: &mut HashMap<u32, u32>, a: u32, b: u32| {
            parent.entry(a).or_insert(a);
            parent.entry(b).or_insert(b);
            let (ra, rb) = (find(parent, a), find(parent, b));
            if ra != rb {
                let (lo, hi) = (ra.min(rb), ra.max(rb));
                parent.insert(hi, lo);
            }
        };
        for row in 0..h {
            for col in 0..w {
                let k = keys[row * w + col];
                if k == 0 {
                    continue;
                }
                union(&mut parent, k - 1, k - 1);
                if col + 1 < w {
                    let r = keys[row * w + col + 1];
                    if r != 0 && r != k {
                        union(&mut parent, k - 1, r - 1);
                    }
                }
                if row + 1 < h {
                    let d = keys[(row + 1) * w + col];
                    if d != 0 && d != k {
                        union(&mut parent, k - 1, d - 1);
                    }
                }
            }
        }
        let all: Vec<u32> = parent.keys().copied().collect();
        all.into_iter()
            .map(|k| (k, find(&mut parent, k)))
            .filter(|(k, r)| k != r)
            .collect()
    }

    fn idx(x: i32, z: i32) -> usize {
        let lx = (x - X0).clamp(0, MAP_W - 1);
        let lz = (z - Z0).clamp(0, MAP_D - 1);
        (lz * MAP_W + lx) as usize
    }

    fn road_d(&self, x: i32, z: i32) -> u8 {
        let i = Self::idx(x, z);
        self.road_ew[i].min(self.road_ns[i])
    }

    fn drive_d(&self, x: i32, z: i32) -> u8 {
        self.drive[Self::idx(x, z)]
    }

    fn track_d(&self, x: i32, z: i32) -> u8 {
        self.track[Self::idx(x, z)]
    }

    /// Cubes inside the woodland belt's inner edge (negative = in the belt).
    fn border(x: i32, z: i32) -> i32 {
        let e = (x - X0)
            .min(X0 + MAP_W - 1 - x)
            .min(z - Z0)
            .min(Z0 + MAP_D - 1 - z);
        e - BORDER
    }

    fn surface(&self, x: i32, z: i32) -> Surface {
        if Self::border(x, z) < 0 {
            return Surface::Wood;
        }
        let i = Self::idx(x, z);
        let (ew, ns) = (self.road_ew[i], self.road_ns[i]);
        if ew <= ROAD_HALF || ns <= ROAD_HALF {
            let paint = if ew <= ns {
                ew <= 2 && x.div_euclid(110) % 2 == 0
            } else {
                ns <= 2 && z.div_euclid(110) % 2 == 0
            };
            return Surface::Asphalt { paint };
        }
        let drive = self.drive[i];
        if drive <= DRIVE_HALF {
            return Surface::Asphalt { paint: false };
        }
        if ew.min(ns) <= ROAD_HALF + VERGE || drive <= DRIVE_HALF + VERGE {
            return Surface::Verge;
        }
        let track = self.track[i];
        if track <= TRACK_HALF {
            return Surface::Track { d: track };
        }
        if FARMYARD.contains(x, z) || COMMERCIAL.contains(x, z) || MACHINERY_PARK.contains(x, z) {
            return Surface::Yard;
        }
        if SILO_PAD.contains(x, z) || INTAKE_PAD.contains(x, z) || on_shop_pad(x, z) {
            return Surface::Hub;
        }
        // Cubes to the nearest road verge, track, yard, pad or woodland: the
        // ground that wins over a plot in the checks above.
        let open = (ew.min(ns) as i32 - (ROAD_HALF + VERGE) as i32)
            .min(drive as i32 - (DRIVE_HALF + VERGE) as i32)
            .min(track as i32 - TRACK_HALF as i32)
            .min(Self::border(x, z))
            .min(FARMYARD.outside(x, z) as i32)
            .min(MACHINERY_PARK.outside(x, z) as i32)
            .min(COMMERCIAL.outside(x, z) as i32)
            .min(SILO_PAD.outside(x, z) as i32)
            .min(INTAKE_PAD.outside(x, z) as i32)
            .min(shop_outside(x, z) as i32);
        if let Some((x0, x1, z0, z1, plot_id)) = tutorial_field_at(x, z) {
            // Where a road or track verge is nearer than the rectangle,
            // it is the visible edge (see FAR_LOD.md "Field edges").
            let edge = (x - x0)
                .min(x1 - 1 - x)
                .min(z - z0)
                .min(z1 - 1 - z)
                .min(open);
            return Surface::Plot {
                crop: CropKind::HayGrass,
                stage: GrowthStage::Ripe,
                edge,
                rows_x: true,
                plot_id,
            };
        }
        if tutorial_margin(x, z) {
            return Surface::Margin;
        }
        let edge = open.min(tutorial_outside(x, z) as i32) - MARGIN;
        if edge < 0 {
            return Surface::Margin;
        }
        let raw = plot_at(x, z);
        let plot_id = self.canon.get(&raw).copied().unwrap_or(raw);
        let rows_x = plot_rows_x(plot_id);
        let assigned = assign_plot(plot_id, self.seed);
        Surface::Plot {
            crop: assigned.crop,
            stage: assigned.stage,
            edge,
            rows_x,
            plot_id,
        }
    }

    /// Natural ground: long, low swells (walkable everywhere). Near roads only
    /// the longest swell remains (no cross-fall on the carriageway); the yard
    /// is flattened.
    fn terrain(&self, x: i32, z: i32) -> i32 {
        let fx = x as f32;
        let fz = z as f32;
        let long = 36.0 * (fx * 0.00028 + 0.7).sin() * (fz * 0.00038 - 0.4).cos();
        let detail = 14.0 * (fx * 0.0007 - fz * 0.00055 + 1.3).sin()
            + 8.0 * (fx * 0.00033 + fz * 0.0010).cos();
        let dip = -18.0 * (fx * 0.00022 - 0.4).cos() * (fz * 0.00026 + 0.8).sin();
        // Carriageways are dead level (no 1-cube steps to slice the asphalt);
        // the land eases back into its swells beyond the verge.
        let near_road = self.road_d(x, z).min(self.drive_d(x, z)) as f32;
        let keep = smoothstep(118.0, 300.0, near_road);
        let h = 24.0 + (long + detail + dip) * keep;
        // Starter campus, the two tutorial grass fields, and the beginner
        // fields around them stay flat.
        let starter = FARMYARD
            .outside(x, z)
            .min(MACHINERY_PARK.outside(x, z))
            .min(tutorial_outside(x, z))
            .min(((x - 2240).max(0) as f32).hypot((z + 1480).max(0) as f32));
        let t = smoothstep(0.0, 700.0, starter);
        let mut y = FARMYARD.y as f32 * (1.0 - t) + h * t;
        for pad in [
            COMMERCIAL,
            SILO_PAD,
            INTAKE_PAD,
            MACHINERY_PARK,
            SEED_PAD,
            TRACTOR_PAD,
            ATTACH_PAD,
        ] {
            let u = smoothstep(0.0, 280.0, pad.outside(x, z));
            y = pad.y as f32 * (1.0 - u) + y * u;
        }
        y.round() as i32
    }

    /// Top solid cube of the column (ruts cut in).
    fn ground_top(&self, x: i32, z: i32) -> i32 {
        let h = self.terrain(x, z);
        match self.surface(x, z) {
            Surface::Track { d } if rut_zone(d) == Rut::Floor => h - RUT_DEPTH,
            _ => h,
        }
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Drill-row direction of a field (by its key).
fn plot_rows_x(key: u32) -> bool {
    hash01(key as i32, 0, 0, 90) < 0.5
}

/// Layout key of `(x, z)`: which side of each road / track it is on.
/// Several keys can make up one physical field (see `Fields::canon`).
fn plot_at(x: i32, z: i32) -> u32 {
    let (fx, fz) = (x as f32, z as f32);
    let key: u32 = u32::from(fz > main_road_z(fx))
        | (u32::from(fz > north_belt_z(fx)) << 2)
        | (u32::from(fx > north_road_x(fz)) << 3)
        | (u32::from(fx > west_road_x(fz)) << 4)
        | (u32::from(fx > east_road_x(fz)) << 5)
        | (u32::from(fx > track_a_x(fz)) << 6)
        | (u32::from(fz > track_b_z(fx)) << 7)
        | (u32::from(fx > track_c_x(fz)) << 8)
        | (u32::from(fz > track_d_z(fx)) << 9)
        | (u32::from(fx > drive_x(fz)) << 10)
        | (u32::from(fz > track_e_z(fx)) << 11)
        | (u32::from(fx > track_f_x(fz)) << 12)
        | (u32::from(fz > track_g_z(fx)) << 13);
    key
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rut {
    Crown,
    Floor,
    Shoulder,
}

/// Cross-section of a dirt track by distance from its centreline: grassy
/// crown, two wheel ruts (tractor gauge ~1.8 m), packed shoulders.
fn rut_zone(d: u8) -> Rut {
    match d {
        0..=24 => Rut::Crown,
        25..=47 => Rut::Floor,
        _ => Rut::Shoulder,
    }
}

// ---------------------------------------------------------------------------
// Ground columns (bulk, brick by brick)
// ---------------------------------------------------------------------------

/// One column's cubes: solid ground `[bottom, top]`, then flora above.
#[derive(Debug, Clone, Copy)]
struct Column {
    top: i32,
    bottom: i32,
    surface: u16,
    under: u16,
    /// Non-solid flora: `stem_h` cubes of `stem`, then `head_h` of `head`.
    stem: u16,
    stem_h: i32,
    head: u16,
    head_h: i32,
    /// Omit stem cubes in `top+1 ..= top+hollow_below` (tall crop interiors).
    /// Keeps the visible head height while emptying the field's body so rays
    /// skip empty mid bricks; plot-edge columns leave this at 0.
    hollow_below: i32,
}

impl Column {
    fn highest(&self) -> i32 {
        self.top + self.stem_h + self.head_h
    }

    fn at(&self, y: i32) -> BlockId {
        if y < self.bottom {
            AIR
        } else if y < self.top {
            self.under
        } else if y == self.top {
            self.surface
        } else if y <= self.top + self.stem_h {
            if y <= self.top + self.hollow_below {
                AIR
            } else {
                self.stem
            }
        } else if y <= self.top + self.stem_h + self.head_h {
            self.head
        } else {
            AIR
        }
    }

    fn tuft(&mut self, id: u16, h: i32) {
        self.stem = id;
        self.stem_h = h;
    }

    /// Flower columns keep a short vine so the ground pass stays cheap.
    /// [`plant_flowers`] replaces that stub with a stem, bloom, center and leaves.
    fn flower(&mut self, p: &Palette, stem_h: i32, _pick: f32) {
        self.stem = p.vine;
        self.stem_h = stem_h.max(1);
        self.head = p.vine;
        self.head_h = 0;
    }
}

fn column(f: &Fields, p: &Palette, x: i32, z: i32, top: i32, lowest_neighbour: i32) -> Column {
    // Ground shell just deep enough that no side face shows a gap.
    let bottom = top - (top - lowest_neighbour).clamp(0, 14);
    let mut c = Column {
        top,
        bottom,
        surface: p.grass,
        under: p.dirt,
        stem: AIR,
        stem_h: 0,
        head: AIR,
        head_h: 0,
        hollow_below: 0,
    };
    let h = |salt| hash01(x, 0, z, salt);

    match f.surface(x, z) {
        Surface::Asphalt { paint } => {
            c.surface = if paint { p.house } else { p.asphalt };
            c.under = p.gravel;
        }
        Surface::Verge => {
            c.surface = p.gravel;
            if h(1) < 0.08 {
                c.tuft(p.scrub, 1 + (h(2) * 2.0) as i32);
            }
        }
        Surface::Yard => {
            c.surface = if h(3) < 0.88 { p.gravel } else { p.track };
        }
        Surface::Hub => {
            c.surface = p.asphalt;
            c.under = p.gravel;
        }
        Surface::Track { d } => match rut_zone(d) {
            Rut::Floor => {
                // Dark, wet-looking wheel rut; its walls show dirt.
                c.surface = if h(4) < 0.75 { p.dirt } else { p.track };
            }
            Rut::Shoulder => {
                c.surface = p.track;
                if h(5) < 0.12 + 0.02 * (d as f32 - 48.0) {
                    c.tuft(p.scrub, 1 + (h(6) * 3.0) as i32);
                }
            }
            Rut::Crown => {
                if h(7) < 0.7 {
                    let id = if h(8) < 0.5 { p.scrub } else { p.vine };
                    c.tuft(id, 1 + (h(9) * 4.0) as i32);
                }
            }
        },
        Surface::Wood => {
            if h(10) < 0.18 {
                c.tuft(p.vine, 1 + (h(11) * 4.0) as i32);
            } else if h(10) < 0.182 {
                c.flower(p, 2 + (h(12) * 4.0) as i32, h(13));
            }
        }
        Surface::Margin => {
            // Wildflower strip: long grass and plenty of blooms.
            let r = h(14);
            if r < 0.007 {
                c.flower(p, 3 + (h(15) * 7.0) as i32, h(16));
            } else if r < 0.3 {
                let id = if h(17) < 0.55 { p.scrub } else { p.vine };
                c.tuft(id, 2 + (h(18) * 5.0) as i32);
            }
        }
        Surface::Plot {
            crop,
            stage,
            edge,
            rows_x,
            plot_id: _,
        } => {
            // Drill rows every 7 cubes that wander gently (perfectly straight
            // furrows alias into lines when a view ray runs along one).
            let (along, other) = if rows_x { (z, x) } else { (x, z) };
            let along = along + (2.0 * (other as f32 * 0.013).sin()).round() as i32;
            let furrow = along.rem_euclid(7) == 0;
            c.surface = if furrow { p.dirt } else { p.soil };
            // Plants are stamped later from [`PlantRecipe`], spaced so the
            // soil stays visible. The ground pass only paints the seedbed.
            let _ = (crop, stage, edge);
        }
    }
    c
}

/// Worker threads for the parallel build passes.
pub(crate) fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 32)
}

/// Encodes the ground bricks of one brick column into `out`.
fn ground_column_bricks(
    f: &Fields,
    p: &Palette,
    bx: i32,
    bz: i32,
    cells: &mut Vec<[BlockId; BRICK_VOXELS]>,
    out: &mut Vec<(BrickPos, voxel_bricks::Brick)>,
) {
    const APRON: usize = 10;
    let mut tops = [[0i32; APRON]; APRON];
    let mut cols = [[None::<Column>; 8]; 8];
    let x0 = bx * CELL;
    let z0 = bz * CELL;
    for (iz, row) in tops.iter_mut().enumerate() {
        for (ix, t) in row.iter_mut().enumerate() {
            *t = f.ground_top(x0 + ix as i32 - 1, z0 + iz as i32 - 1);
        }
    }
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    for lz in 0..8usize {
        for lx in 0..8usize {
            let top = tops[lz + 1][lx + 1];
            let lowest = top
                .min(tops[lz][lx + 1])
                .min(tops[lz + 2][lx + 1])
                .min(tops[lz + 1][lx])
                .min(tops[lz + 1][lx + 2]);
            let c = column(f, p, x0 + lx as i32, z0 + lz as i32, top, lowest);
            lo = lo.min(c.bottom);
            hi = hi.max(c.highest());
            cols[lz][lx] = Some(c);
        }
    }
    let by0 = lo.div_euclid(CELL);
    let by1 = hi.div_euclid(CELL);
    cells.clear();
    cells.resize((by1 - by0 + 1) as usize, [AIR; BRICK_VOXELS]);
    for (lz, row) in cols.iter().enumerate() {
        for (lx, col) in row.iter().enumerate() {
            let c = col.expect("column");
            for y in c.bottom..=c.highest() {
                let id = c.at(y);
                if id == AIR {
                    continue;
                }
                let by = y.div_euclid(CELL);
                let ly = y.rem_euclid(CELL) as u32;
                let index = voxel_bricks::voxel_index_in_brick([lx as u32, ly, lz as u32]);
                cells[(by - by0) as usize][index] = id;
            }
        }
    }
    for (i, brick) in cells.iter().enumerate() {
        // All-air mid stacks (hollow crop interiors) are dropped — no empty
        // atlas slots.
        if let Some(b) = voxel_bricks::Brick::from_cells(brick) {
            out.push((BrickPos::new(bx, by0 + i as i32, bz), b));
        }
    }
}

/// Builds every ground brick of the map. Worker threads lay and encode
/// brick columns in parallel; this thread inserts them (the map itself is
/// single-writer) as chunks arrive.
fn lay_ground(
    world: &mut BrickMap,
    f: &Fields,
    p: &Palette,
    region: &MapRegion,
    progress: &mut dyn FnMut(f32),
) {
    const CHUNK: usize = 2048;
    let columns = region.brick_columns();
    let total = columns.len().max(1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (tx, rx) =
        std::sync::mpsc::sync_channel::<Vec<(BrickPos, voxel_bricks::Brick)>>(worker_count() * 2);
    world.reserve(columns.len() * 3);
    std::thread::scope(|scope| {
        for _ in 0..worker_count() {
            let tx = tx.clone();
            let (next, columns) = (&next, &columns);
            scope.spawn(move || {
                let mut cells = Vec::new();
                loop {
                    let start = next.fetch_add(CHUNK, std::sync::atomic::Ordering::Relaxed);
                    if start >= columns.len() {
                        break;
                    }
                    let end = (start + CHUNK).min(columns.len());
                    let mut out = Vec::with_capacity((end - start) * 3);
                    for &(bx, bz) in &columns[start..end] {
                        ground_column_bricks(f, p, bx, bz, &mut cells, &mut out);
                    }
                    if tx.send(out).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut done_cols = 0usize;
        for chunk in rx {
            for (pos, brick) in chunk {
                world.insert_brick(pos, brick);
            }
            done_cols += CHUNK;
            progress((done_cols as f32 / total as f32).min(1.0));
        }
    });
}

// ---------------------------------------------------------------------------
// Buildings
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
/// Gable roof (ridge along X) over `x0..x1` × `z0..z1`, eaves at `y`.
fn gable_roof(
    world: &mut BrickMap,
    x0: i32,
    x1: i32,
    z0: i32,
    z1: i32,
    y: i32,
    rise: i32,
    roof: u16,
    gable: u16,
) {
    let over = 14;
    let half = (z1 - z0) / 2;
    let strip = ((half + over) / rise.max(1)).max(2) + 2;
    for step in 0..=rise {
        let inset = step * (half + over) / rise.max(1);
        let za = z0 - over + inset;
        let zb = z1 + over - inset;
        let yy = y + step;
        if zb - za <= 2 * strip {
            fill(
                world,
                [x0 - over, yy, za],
                [x1 - x0 + 2 * over, 4, (zb - za).max(2)],
                roof,
            );
            break;
        }
        fill(
            world,
            [x0 - over, yy, za],
            [x1 - x0 + 2 * over, 4, strip],
            roof,
        );
        fill(
            world,
            [x0 - over, yy, zb - strip],
            [x1 - x0 + 2 * over, 4, strip],
            roof,
        );
        // Gable-end walls under the roof.
        let gz0 = (za + strip).max(z0);
        let gz1 = (zb - strip).min(z1);
        if gz1 > gz0 {
            fill(world, [x0, yy, gz0], [4, 1, gz1 - gz0], gable);
            fill(world, [x1 - 4, yy, gz0], [4, 1, gz1 - gz0], gable);
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Four walls `thick` cubes thick from `y0` up `h` cubes.
fn shell(
    world: &mut BrickMap,
    x0: i32,
    x1: i32,
    z0: i32,
    z1: i32,
    y0: i32,
    h: i32,
    thick: i32,
    id: u16,
) {
    fill(world, [x0, y0, z0], [x1 - x0, h, thick], id);
    fill(world, [x0, y0, z1 - thick], [x1 - x0, h, thick], id);
    fill(world, [x0, y0, z0], [thick, h, z1 - z0], id);
    fill(world, [x1 - thick, y0, z0], [thick, h, z1 - z0], id);
}

#[allow(clippy::too_many_arguments)]
/// Window in a wall on the ±Z face at `face_z` (glass recessed, cream frame).
fn window_z(
    world: &mut BrickMap,
    p: &Palette,
    x: i32,
    y: i32,
    face_z: i32,
    inward: i32,
    w: i32,
    h: i32,
) {
    fill(world, [x - 3, y - 3, face_z], [w + 6, h + 6, 1], p.house);
    fill(world, [x, y, face_z], [w, h, 1], AIR);
    fill(world, [x, y, face_z + inward], [w, h, 1], p.glass);
    // Glazing bars.
    fill(
        world,
        [x + w / 2 - 1, y, face_z + inward],
        [2, h, 1],
        p.house,
    );
    fill(
        world,
        [x, y + h / 2 - 1, face_z + inward],
        [w, 2, 1],
        p.house,
    );
    // Sill.
    fill(
        world,
        [x - 5, y - 5, face_z - inward.signum()],
        [w + 10, 3, 1],
        p.house,
    );
}

/// Two-storey cream farmhouse, red tile roof, windows, porch and chimney.
fn build_farmhouse(world: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = (HOUSE.0, HOUSE.1, HOUSE.2, HOUSE.3);
    let h = 220;
    fill(
        world,
        [x0 - 10, y0 - 6, z0 - 10],
        [x1 - x0 + 20, 7, z1 - z0 + 20],
        p.stone,
    );
    shell(world, x0, x1, z0, z1, y0 + 1, h, 4, p.house);
    // Storey band.
    fill(
        world,
        [x0 - 1, y0 + 108, z0 - 1],
        [x1 - x0 + 2, 4, z1 - z0 + 2],
        p.house,
    );
    for &(face, inward) in &[(z0, 1), (z1 - 1, -1)] {
        for i in 0..5 {
            let wx = x0 + 30 + i * 66;
            window_z(world, p, wx, y0 + 40, face, inward, 34, 50);
            window_z(world, p, wx, y0 + 140, face, inward, 34, 50);
        }
    }
    // Front door + porch roof (north side faces the yard).
    let door_x = x0 + 165;
    fill(world, [door_x - 4, y0 + 1, z1 - 1], [44, 96, 1], p.house);
    fill(world, [door_x, y0 + 1, z1 - 4], [36, 88, 4], AIR);
    fill(world, [door_x, y0 + 1, z1 - 4], [36, 88, 1], p.plank);
    fill(world, [door_x - 30, y0 + 100, z1], [96, 5, 50], p.roof);
    fill(world, [door_x - 28, y0 + 1, z1 + 44], [5, 100, 5], p.plank);
    fill(world, [door_x + 59, y0 + 1, z1 + 44], [5, 100, 5], p.plank);
    fill(world, [door_x - 30, y0 - 2, z1], [96, 3, 50], p.stone);
    // Floor, roof, chimney.
    fill(
        world,
        [x0 + 4, y0 + 1, z0 + 4],
        [x1 - x0 - 8, 1, z1 - z0 - 8],
        p.plank,
    );
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 150, p.roof, p.house);
    fill(
        world,
        [x1 - 80, y0 + 1 + h + 60, z0 + 70],
        [26, 130, 26],
        p.stone,
    );
    fill(
        world,
        [x1 - 84, y0 + 1 + h + 186, z0 + 66],
        [34, 6, 34],
        p.stone,
    );
    VoxelPos::new(x0, y0 + 50, z0 + 100)
}

/// Big plank barn with battens, open west gates and a red roof. Deeper
/// than the first spawn barn so the tutorial attachments park inside.
fn build_barn(world: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = (BARN.0, BARN.1, BARN.2, BARN.3);
    let h = 250;
    fill(world, [x0, y0, z0], [x1 - x0, 1, z1 - z0], p.concrete);
    shell(world, x0, x1, z0, z1, y0 + 1, h, 4, p.plank);
    for x in (x0 + 8..x1 - 8).step_by(16) {
        fill(world, [x, y0 + 1, z0 - 1], [3, h, 1], p.fence);
        fill(world, [x, y0 + 1, z1], [3, h, 1], p.fence);
    }
    for z in (z0 + 8..z1 - 8).step_by(16) {
        fill(world, [x0 - 1, y0 + 1, z], [1, h, 3], p.fence);
        fill(world, [x1, y0 + 1, z], [1, h, 3], p.fence);
    }
    // Big west gates facing the yard: cream trim, leaves swung open
    // along the inner side walls so a tractor can drive in.
    let (dz0, dz1) = (z0 + 120, z1 - 120);
    let dh = 190;
    fill(
        world,
        [x0 - 2, y0 + 1, dz0 - 6],
        [3, dh + 6, dz1 - dz0 + 12],
        p.house,
    );
    fill(world, [x0 - 2, y0 + 1, dz0], [8, dh, dz1 - dz0], AIR);
    let mid = (dz0 + dz1) / 2;
    let leaf = (dz1 - dz0) / 2;
    // South leaf swung inward along the south jamb.
    fill(world, [x0 + 4, y0 + 1, dz0], [leaf, dh, 3], p.plank);
    fill(world, [x0 + 4, y0 + 1, dz0], [leaf, 4, 3], p.house);
    fill(world, [x0 + 4, y0 + dh - 3, dz0], [leaf, 4, 3], p.house);
    // North leaf swung inward along the north jamb.
    fill(world, [x0 + 4, y0 + 1, dz1 - 3], [leaf, dh, 3], p.plank);
    fill(world, [x0 + 4, y0 + 1, dz1 - 3], [leaf, 4, 3], p.house);
    fill(world, [x0 + 4, y0 + dh - 3, dz1 - 3], [leaf, 4, 3], p.house);
    // Hay-loft door + vent.
    fill(world, [x0 - 1, y0 + 210, mid - 30], [2, 34, 60], p.house);
    fill(world, [x0 - 1, y0 + 214, mid - 26], [2, 26, 52], p.fence);
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 170, p.roof, p.plank);
    VoxelPos::new(x1 - 2, y0 + 60, z0 + 40)
}

// ---------------------------------------------------------------------------
// Trees
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
enum TreeKind {
    Birch,
    Oak,
    Conifer,
}

/// Radii + leaf ids for [`solid_crown`] (keeps the helper under clippy's arg limit).
struct SolidCrownSpec {
    /// Horizontal X, vertical Y, horizontal Z radii in cubes.
    radii: [i32; 3],
    ids: [u16; 2],
    seed: i32,
}

/// Solid ellipsoid crown (Minecraft / classic voxel tree): every horizontal
/// slice is a filled disc with continuous Y steps — opaque, no pancake gaps,
/// no bubble scatter.
fn solid_crown(world: &mut BrickMap, center: [i32; 3], spec: SolidCrownSpec) {
    let [cx, cy, cz] = center;
    let rx = spec.radii[0].max(4) as f32;
    let ry = spec.radii[1].max(4) as f32;
    let rz = spec.radii[2].max(4) as f32;
    let seed = spec.seed;
    let ids = spec.ids;
    let y0 = -ry as i32;
    let y1 = ry as i32;
    for dy in y0..=y1 {
        let t = dy as f32 / ry;
        // Keep poles fat enough that a trunk tip cannot poke through.
        let slice = (1.0 - t * t).max(0.0).sqrt().max(0.32);
        let j = 0.94 + 0.12 * hash01(cx, dy, cz, seed as u32);
        let wx = (rx * slice * j).round().max(3.0) as i32;
        let wz = (rz * slice * j).round().max(3.0) as i32;
        let id = if hash01(cx, dy, cz, (seed as u32).wrapping_add(1)) < 0.55 {
            ids[0]
        } else {
            ids[1]
        };
        fill(world, [cx - wx, cy + dy, cz - wz], [2 * wx, 1, 2 * wz], id);
    }
}

/// Dense leaf ball used on oak tip clusters (solid discs).
fn leaf_cluster(
    world: &mut BrickMap,
    cx: i32,
    cy: i32,
    cz: i32,
    radius: i32,
    ids: [u16; 2],
    seed: i32,
) {
    let r = radius.max(4);
    solid_crown(
        world,
        [cx, cy, cz],
        SolidCrownSpec {
            radii: [r, r, r],
            ids,
            seed,
        },
    );
}

/// Irregular solid leaf clump for birch (reference-style): stamped cubes in a
/// rough ellipsoid — opaque and jagged, without pancake disc stripes.
fn birch_clump(
    world: &mut BrickMap,
    cx: i32,
    cy: i32,
    cz: i32,
    radius: i32,
    ids: [u16; 2],
    seed: i32,
) {
    let r = radius.max(6) as f32;
    let rx = r * (0.9 + 0.2 * hash01(cx, 0, cz, seed as u32));
    let ry = r * (0.75 + 0.3 * hash01(cx, 1, cz, seed as u32));
    let rz = r * (0.9 + 0.2 * hash01(cx, 2, cz, seed as u32));
    // Dense cube stamps — solid mass with a ragged edge (not layered discs).
    let n = ((r * r * 1.8) as i32).clamp(40, 220);
    for i in 0..n {
        let u = hash01(cx, i, cz, (seed as u32).wrapping_add(3));
        let v = hash01(cx, i, cz, (seed as u32).wrapping_add(4));
        let w = hash01(cx, i, cz, (seed as u32).wrapping_add(5));
        let a = u * std::f32::consts::TAU;
        let cos_t = v * 2.0 - 1.0;
        let sin_t = (1.0 - cos_t * cos_t).sqrt();
        // Angular radius wobble so the shell isn't a clean ellipsoid.
        let lobe = 0.78 + 0.28 * hash01(cx, (a * 8.0) as i32, cz, (seed as u32).wrapping_add(8));
        let rad = (w.powf(0.4) * lobe).min(0.98);
        let px = cx + (a.cos() * sin_t * rad * rx) as i32;
        let py = cy + (cos_t * rad * ry) as i32;
        let pz = cz + (a.sin() * sin_t * rad * rz) as i32;
        let s = 4 + (hash01(cx, i, cz, (seed as u32).wrapping_add(6)) * 5.0) as i32;
        let id = if hash01(cx, i, cz, (seed as u32).wrapping_add(7)) < 0.55 {
            ids[0]
        } else {
            ids[1]
        };
        fill(world, [px - s / 2, py - s / 2, pz - s / 2], [s, s, s], id);
    }
    // Random surface cut-ins — big AIR bites so the bubble silhouette breaks up.
    let cuts = 5 + (hash01(cx, 9, cz, (seed as u32).wrapping_add(20)) * 4.0) as i32; // 5..8
    for c in 0..cuts {
        let a = hash01(cx, c, cz, (seed as u32).wrapping_add(21)) * std::f32::consts::TAU;
        let elev = (hash01(cx, c, cz, (seed as u32).wrapping_add(22)) - 0.5) * 1.6;
        let cos_e = (1.0 - elev * elev).max(0.0).sqrt();
        // Bite from the outer shell inward so the outline gets real notches.
        let depth = 0.55 + 0.35 * hash01(cx, c, cz, (seed as u32).wrapping_add(26));
        let px = cx + (a.cos() * cos_e * rx * depth) as i32;
        let py = cy + (elev * ry * depth) as i32;
        let pz = cz + (a.sin() * cos_e * rz * depth) as i32;
        let bite = (r * (0.35 + 0.35 * hash01(cx, c, cz, (seed as u32).wrapping_add(23))))
            .round()
            .max(8.0) as i32;
        let sy = (bite as f32 * (0.55 + 0.5 * hash01(cx, c, cz, (seed as u32).wrapping_add(24))))
            .round()
            .max(6.0) as i32;
        fill(
            world,
            [px - bite / 2, py - sy / 2, pz - bite / 2],
            [bite, sy, bite],
            AIR,
        );
    }
}

/// Leaf puffs (3–5 cube clumps) scattered through an ellipsoid crown (oak fill).
#[allow(clippy::too_many_arguments)]
fn crown(
    world: &mut BrickMap,
    cx: i32,
    cy: i32,
    cz: i32,
    rx: f32,
    ry: f32,
    puffs: i32,
    ids: [u16; 2],
    seed: i32,
    droop: f32,
) {
    for i in 0..puffs {
        let u = hash01(cx, i, cz, seed as u32);
        let v = hash01(cx, i, cz, (seed as u32).wrapping_add(1));
        let w = hash01(cx, i, cz, (seed as u32).wrapping_add(2));
        let a = u * std::f32::consts::TAU;
        let cos_t = v * 2.0 - 1.0;
        let sin_t = (1.0 - cos_t * cos_t).sqrt();
        let r = w.powf(0.35).min(0.90);
        let px = cx + (a.cos() * sin_t * r * rx) as i32;
        let pz = cz + (a.sin() * sin_t * r * rx) as i32;
        let side = (sin_t * r).powi(2);
        let py = cy + (cos_t * r * ry) as i32 - (side * droop) as i32;
        let s = 3 + (hash01(cx, i, cz, (seed as u32).wrapping_add(3)) * 3.0) as i32;
        let leaf = if hash01(cx, i, cz, (seed as u32).wrapping_add(4)) < 0.55 {
            ids[0]
        } else {
            ids[1]
        };
        fill(world, [px - s / 2, py - s / 2, pz - s / 2], [s, s, s], leaf);
    }
}

fn branch(world: &mut BrickMap, from: [i32; 3], to: [i32; 3], thick: i32, id: u16) {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let n = d.iter().map(|v| v.abs()).max().unwrap_or(1).max(1);
    for i in (0..=n).step_by(2) {
        let t = i as f32 / n as f32;
        let p = [
            from[0] + (d[0] as f32 * t) as i32,
            from[1] + (d[1] as f32 * t) as i32,
            from[2] + (d[2] as f32 * t) as i32,
        ];
        fill(
            world,
            [p[0] - thick / 2, p[1], p[2] - thick / 2],
            [thick, 3, thick],
            id,
        );
    }
}

fn plant_tree(
    world: &mut BrickMap,
    p: &Palette,
    kind: TreeKind,
    x: i32,
    base: i32,
    z: i32,
    scale: f32,
) {
    let sc = |v: f32| (v * scale) as i32;
    match kind {
        TreeKind::Birch => {
            // Reference-style birch (Junopii-like): slender white skeleton with
            // upward forks, then solid irregular leaf clumps on the tips —
            // intentional gaps so wood reads; never a lollipop blob.
            let trunk_h = sc(220.0);
            let ids = [p.leaves, p.vine];
            // Segmented trunk with slight lean (organic, not a perfect post).
            let mut tx = x;
            let mut tz = z;
            let mut y = base - 4;
            let seg = sc(18.0).max(8);
            while y < base + trunk_h {
                let h = (base + trunk_h - y).min(seg);
                fill(world, [tx - 4, y, tz - 4], [8, h, 8], p.birch);
                if y < base + trunk_h * 45 / 100 && hash01(tx, y, tz, 31) < 0.7 {
                    let (min, size) = match (hash01(tx, y, tz, 32) * 4.0) as i32 {
                        0 => ([tx - 4, y + 2, tz - 2], [1, 2, 4]),
                        1 => ([tx + 3, y + 2, tz - 2], [1, 2, 4]),
                        2 => ([tx - 2, y + 2, tz - 4], [4, 2, 1]),
                        _ => ([tx - 2, y + 2, tz + 3], [4, 2, 1]),
                    };
                    fill(world, min, size, p.log);
                }
                tx += ((hash01(x, y, z, 33) - 0.5) * 3.0) as i32;
                tz += ((hash01(x, y, z, 34) - 0.5) * 3.0) as i32;
                y += h;
            }
            let top = [tx, base + trunk_h, tz];
            // Primary upward forks from mid-trunk; tips carry leaf clumps.
            let fork_n = 6;
            for b in 0..fork_n {
                let a =
                    b as f32 / fork_n as f32 * std::f32::consts::TAU + hash01(x, b, z, 40) * 0.7;
                let rise = 0.55 + 0.35 * hash01(x, b, z, 41);
                let out = sc(55.0) as f32 * (0.55 + 0.45 * hash01(x, b, z, 42));
                let y0 = base + trunk_h * 48 / 100 + b * sc(10.0);
                let from = [
                    x + ((hash01(x, b, z, 43) - 0.5) * 6.0) as i32,
                    y0.min(base + trunk_h - sc(20.0)),
                    z + ((hash01(x, b, z, 44) - 0.5) * 6.0) as i32,
                ];
                let tip = [
                    from[0] + (a.cos() * out) as i32,
                    from[1] + (out * rise) as i32,
                    from[2] + (a.sin() * out) as i32,
                ];
                branch(world, from, tip, 5, p.birch);
                // Secondary twig for a wider skeleton (still intentional wood).
                let a2 = a + (hash01(x, b, z, 45) - 0.5) * 1.2;
                let tip2 = [
                    tip[0] + (a2.cos() * sc(28.0) as f32) as i32,
                    tip[1] + sc(18.0) - (hash01(x, b, z, 46) * sc(22.0) as f32) as i32,
                    tip[2] + (a2.sin() * sc(28.0) as f32) as i32,
                ];
                branch(world, tip, tip2, 3, p.birch);
                // Solid irregular clumps on tips (dense masses, not scatter).
                let cr = sc(22.0) + (hash01(x, b, z, 47) * sc(10.0) as f32) as i32;
                birch_clump(
                    world,
                    tip[0],
                    tip[1] + sc(4.0),
                    tip[2],
                    cr,
                    ids,
                    x ^ (z + b),
                );
                let cr2 = sc(18.0) + (hash01(x, b, z, 48) * sc(8.0) as f32) as i32;
                // Slight droop on outer clump — weeping birch feel from the ref.
                birch_clump(
                    world,
                    tip2[0],
                    tip2[1] - sc(6.0),
                    tip2[2],
                    cr2,
                    ids,
                    x ^ (z * 3 + b),
                );
            }
            // Apex clump on the main leader so the tip isn't a bare pole.
            birch_clump(
                world,
                top[0],
                top[1] + sc(8.0),
                top[2],
                sc(26.0),
                ids,
                x ^ z,
            );
            branch(
                world,
                [x, base + trunk_h * 70 / 100, z],
                [top[0], top[1] + sc(6.0), top[2]],
                4,
                p.birch,
            );
        }
        TreeKind::Oak => {
            let h = sc(150.0);
            fill(world, [x - 10, base - 4, z - 10], [20, h, 20], p.log);
            let cy = base + h + sc(50.0);
            let ids = [p.vine, p.leaves];
            for b in 0..6 {
                let a = b as f32 / 6.0 * std::f32::consts::TAU + hash01(x, b, z, 34);
                let r = sc(70.0) as f32;
                let tip = [
                    x + (a.cos() * r) as i32,
                    cy + sc(4.0),
                    z + (a.sin() * r) as i32,
                ];
                branch(world, [x, base + h - sc(20.0), z], tip, 8, p.log);
                // Tip cluster so oak limbs don't poke through the canopy.
                let cr = sc(30.0) + (hash01(x, b, z, 41) * sc(10.0) as f32) as i32;
                leaf_cluster(world, tip[0], tip[1], tip[2], cr, ids, x ^ (z + b * 9));
            }
            leaf_cluster(world, x, cy, z, sc(40.0), ids, x ^ (z * 3));
            // Light puff fill between clusters (kept under the tip balls).
            crown(
                world,
                x,
                cy,
                z,
                sc(100.0) as f32,
                sc(70.0) as f32,
                sc(1800.0),
                ids,
                x ^ (z * 3),
                8.0,
            );
        }
        TreeKind::Conifer => {
            let h = sc(460.0);
            fill(world, [x - 7, base - 4, z - 7], [14, h * 9 / 10, 14], p.log);
            let skirt = base + sc(70.0);
            let mut y = skirt;
            while y < base + h {
                let t = (y - skirt) as f32 / (base + h - skirt) as f32;
                // Layered tiers: each whorl flares out then steps back in.
                let whorl =
                    1.0 - ((y - skirt) % sc(46.0).max(1)) as f32 / sc(46.0).max(1) as f32 * 0.35;
                let r = (sc(82.0) as f32 * (1.0 - t) * whorl) as i32 + 4;
                let core = r * 7 / 10;
                if core > 2 {
                    fill(
                        world,
                        [x - core, y, z - core],
                        [2 * core, 5, 2 * core],
                        p.vine,
                    );
                }
                // Spikes hug the tier rim (no floating outer needles).
                for i in 0..(r) {
                    let a = hash01(x, y + i, z, 51) * std::f32::consts::TAU;
                    let rr = (0.62 + 0.28 * hash01(x, y + i, z, 52)) * r as f32;
                    let px = x + (a.cos() * rr) as i32;
                    let pz = z + (a.sin() * rr) as i32;
                    let id = if hash01(x, y + i, z, 53) < 0.8 {
                        p.vine
                    } else {
                        p.scrub
                    };
                    let droop = (rr / r as f32 * 3.0) as i32;
                    fill(world, [px - 2, y - droop, pz - 2], [4, 4, 4], id);
                }
                y += 5;
            }
        }
    }
}

/// Open-fronted machine shed (metal cladding, red roof, concrete floor).
fn build_machine_shed(world: &mut BrickMap, p: &Palette, y0: i32) {
    let (x0, x1, z0, z1) = SHED;
    let h = 200;
    fill(world, [x0, y0, z0], [x1 - x0, 1, z1 - z0], p.concrete);
    // Back and side walls; the north face (toward the yard) stays open.
    fill(world, [x0, y0 + 1, z0], [x1 - x0, h, 4], p.shed_metal);
    fill(world, [x0, y0 + 1, z0], [4, h, z1 - z0], p.shed_metal);
    fill(world, [x1 - 4, y0 + 1, z0], [4, h, z1 - z0], p.shed_metal);
    // Cladding ribs.
    for x in (x0 + 10..x1 - 10).step_by(14) {
        fill(world, [x, y0 + 1, z0 - 1], [3, h, 1], p.metal);
    }
    // Front posts.
    for x in (x0..x1).step_by(130) {
        fill(world, [x, y0 + 1, z1 - 8], [8, h, 8], p.metal);
    }
    fill(world, [x1 - 8, y0 + 1, z1 - 8], [8, h, 8], p.metal);
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 70, p.roof, p.shed_metal);
}

/// Small red-roof field shed on a plot.
fn build_field_shed(world: &mut BrickMap, p: &Palette, x0: i32, z0: i32, y0: i32) {
    let (w, d, h) = (180, 140, 110);
    fill(world, [x0, y0, z0], [w, 1, d], p.concrete);
    shell(world, x0, x0 + w, z0, z0 + d, y0 + 1, h, 3, p.shed_metal);
    fill(world, [x0 + 50, y0 + 1, z0 + d - 3], [80, 80, 3], AIR);
    gable_roof(
        world,
        x0,
        x0 + w,
        z0,
        z0 + d,
        y0 + 1 + h,
        40,
        p.roof,
        p.shed_metal,
    );
}

/// Extra barn on a large plot.
fn build_plot_barn(world: &mut BrickMap, p: &Palette, x0: i32, z0: i32, y0: i32) {
    let (w, d, h) = (280, 200, 180);
    fill(world, [x0, y0, z0], [w, 1, d], p.concrete);
    shell(world, x0, x0 + w, z0, z0 + d, y0 + 1, h, 4, p.plank);
    fill(world, [x0 + 80, y0 + 1, z0], [120, 140, 4], AIR);
    gable_roof(
        world,
        x0,
        x0 + w,
        z0,
        z0 + d,
        y0 + 1 + h,
        90,
        p.roof,
        p.plank,
    );
}

/// Vertical silo tank, dump grate, and a short bunker lip.
fn build_silo_tank(world: &mut BrickMap, f: &Fields, p: &Palette) -> VoxelPos {
    let cx = (SILO_PAD.x0 + SILO_PAD.x1) / 2;
    let cz = (SILO_PAD.z0 + SILO_PAD.z1) / 2 + 40;
    let y0 = f.ground_top(cx, cz);
    let r = 90;
    let h = 280;
    for y in 0..h {
        for dz in -r..=r {
            for dx in -r..=r {
                let d2 = dx * dx + dz * dz;
                if d2 > r * r || d2 < (r - 8) * (r - 8) {
                    continue;
                }
                region::set(
                    world,
                    VoxelPos::new(cx + dx, y0 + 1 + y, cz + dz),
                    p.concrete,
                );
            }
        }
    }
    // Cap.
    for dz in -r..=r {
        for dx in -r..=r {
            if dx * dx + dz * dz <= r * r {
                region::set(world, VoxelPos::new(cx + dx, y0 + 1 + h, cz + dz), p.metal);
            }
        }
    }
    // Floor grate south of the tank: bars with gaps so the pit reads.
    let gx0 = cx - 70;
    let gz0 = cz - r - 90;
    fill(world, [gx0, y0, gz0], [140, 1, 80], p.concrete);
    for x in (gx0..gx0 + 140).step_by(8) {
        fill(world, [x, y0 + 1, gz0], [3, 2, 80], p.grate);
    }
    for z in (gz0..gz0 + 80).step_by(8) {
        fill(world, [gx0, y0 + 1, z], [140, 2, 3], p.grate);
    }
    VoxelPos::new(cx, y0 + 2, gz0 + 40)
}

/// Mechanic garage with a shutter on the south face.
fn build_garage(world: &mut BrickMap, p: &Palette, y0: i32) -> GarageDoorSpec {
    let (x0, x1, z0, z1) = GARAGE;
    let h = 180;
    fill(world, [x0, y0, z0], [x1 - x0, 1, z1 - z0], p.concrete);
    shell(world, x0, x1, z0, z1, y0 + 1, h, 4, p.shed_metal);
    let door_w = 220;
    let dx0 = (x0 + x1) / 2 - door_w / 2;
    let spec = GarageDoorSpec {
        x0: dx0,
        x1: dx0 + door_w,
        z: z0,
        y0: y0 + 1,
        height: 140,
        panel: p.metal,
        spring: p.shed_metal,
    };
    // Opening, then closed shutter.
    fill(
        world,
        [spec.x0, spec.y0, z0],
        [spec.x1 - spec.x0, spec.height, 4],
        AIR,
    );
    apply_garage_door(world, spec, 0.0);
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 50, p.roof, p.shed_metal);
    spec
}

/// Seeds and fertilizer shop: cream walls, red roof, open south door toward
/// the main road, seed bags and fertilizer bins on the asphalt apron.
fn build_seed_shop(world: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = SEED_SHOP;
    let h = 150;
    fill(world, [x0, y0, z0], [x1 - x0, 1, z1 - z0], p.concrete);
    shell(world, x0, x1, z0, z1, y0 + 1, h, 4, p.house);
    let door_w = 140;
    let dx0 = (x0 + x1) / 2 - door_w / 2;
    fill(world, [dx0, y0 + 1, z0], [door_w, 110, 4], AIR);
    fill(
        world,
        [dx0 - 6, y0 + 111, z0 - 1],
        [door_w + 12, 8, 2],
        p.roof,
    );
    // Seed sacks (hay) and fertilizer drums (concrete) beside the door.
    for (i, id) in [
        (0, p.hay),
        (1, p.hay_ripe),
        (2, p.concrete),
        (3, p.concrete),
    ] {
        let sx = x0 + 24 + i * 36;
        fill(world, [sx, y0 + 1, z0 - 28], [22, 18 + i * 2, 18], id);
    }
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 55, p.roof, p.house);
    VoxelPos::new(x0, y0 + 40, (z0 + z1) / 2)
}

/// Tractor shop: long metal hall, tractor-width east door facing the west road.
fn build_tractor_shop(world: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = TRACTOR_SHOP;
    let h = 190;
    fill(world, [x0, y0, z0], [x1 - x0, 1, z1 - z0], p.concrete);
    shell(world, x0, x1, z0, z1, y0 + 1, h, 4, p.shed_metal);
    let door_w = 200;
    let dz0 = (z0 + z1) / 2 - door_w / 2;
    fill(world, [x1 - 4, y0 + 1, dz0], [4, 150, door_w], AIR);
    fill(world, [x1, y0 + 151, dz0 - 8], [3, 10, door_w + 16], p.roof);
    for x in (x0 + 16..x1 - 16).step_by(18) {
        fill(world, [x, y0 + 1, z0 - 1], [3, h, 1], p.metal);
    }
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 60, p.roof, p.shed_metal);
    VoxelPos::new((x0 + x1) / 2, y0 + 50, z0)
}

/// Attachment shop: plank warehouse, wide east bay, implement racks on the apron.
fn build_attachment_shop(world: &mut BrickMap, p: &Palette, y0: i32) -> VoxelPos {
    let (x0, x1, z0, z1) = ATTACH_SHOP;
    let h = 170;
    fill(world, [x0, y0, z0], [x1 - x0, 1, z1 - z0], p.concrete);
    shell(world, x0, x1, z0, z1, y0 + 1, h, 4, p.plank);
    let door_w = 180;
    let dz0 = (z0 + z1) / 2 - door_w / 2;
    fill(world, [x1 - 4, y0 + 1, dz0], [4, 130, door_w], AIR);
    fill(
        world,
        [x1 - 2, y0 + 131, dz0 - 6],
        [6, 8, door_w + 12],
        p.house,
    );
    // Rack posts and a horizontal beam outside the bay.
    for z in (z0 + 20..z1 - 20).step_by(40) {
        fill(world, [x1 + 28, y0 + 1, z], [4, 90, 4], p.fence);
    }
    fill(
        world,
        [x1 + 28, y0 + 86, z0 + 20],
        [4, 4, z1 - z0 - 40],
        p.fence,
    );
    gable_roof(world, x0, x1, z0, z1, y0 + 1 + h, 50, p.roof, p.plank);
    VoxelPos::new((x0 + x1) / 2, y0 + 40, z0)
}

/// True when this column rolled a wildflower in [`column`].
fn flower_roll(f: &Fields, x: i32, z: i32) -> bool {
    let h = |salt| hash01(x, 0, z, salt);
    match f.surface(x, z) {
        Surface::Wood => h(10) >= 0.18 && h(10) < 0.182,
        Surface::Margin => h(14) < 0.007,
        _ => false,
    }
}

fn put_flora(world: &mut BrickMap, x: i32, y: i32, z: i32, id: BlockId) {
    let pos = VoxelPos::new(x, y, z);
    if world.is_solid_at(pos) {
        return;
    }
    region::set(world, pos, id);
}

/// A side leaf may replace a grass blade, but never ground, crops, or a bloom.
fn put_leaf(world: &mut BrickMap, x: i32, y: i32, z: i32, id: BlockId) {
    let pos = VoxelPos::new(x, y, z);
    let here = world.get(pos);
    if here != AIR && here != id {
        let table = voxel_blocks::BlockTable::builtin();
        let vine = table.by_name("vine_green").map(|b| b.id);
        let scrub = table.by_name("scrub").map(|b| b.id);
        if Some(here) != vine && Some(here) != scrub {
            return;
        }
    }
    region::set(world, pos, id);
}

/// Stamp spaced crop plants. Each site grows one [`PlantRecipe`]: stem,
/// leaves and a head or root hint, with soil left visible between plants.
fn plant_crops(world: &mut BrickMap, f: &Fields, p: &Palette, region: &MapRegion) {
    let blocks = p.crops();
    // Tall crops come in a few variants; build each shape once.
    let mut tall = std::collections::HashMap::new();
    for &[x0, z0, x1, z1] in region.rects() {
        // Origins can sit one pitch outside the written rect and still
        // drop a leaf inside it, so the scan starts a little early.
        let pad = TALL_REACH;
        for z in (z0 - pad)..(z1 + pad) {
            for x in (x0 - pad)..(x1 + pad) {
                let Surface::Plot {
                    crop,
                    stage,
                    edge,
                    plot_id,
                    ..
                } = f.surface(x, z)
                else {
                    continue;
                };
                let recipe = if is_tall_crop(crop) {
                    let cell = tall_cell(crop);
                    let site = tall_site(crop, x.div_euclid(cell), z.div_euclid(cell));
                    if (site.x, site.z) != (x, z) {
                        continue;
                    }
                    *tall
                        .entry((crop, stage, site.variant, site.face))
                        .or_insert_with(|| {
                            PlantRecipe::build(
                                crop,
                                stage,
                                blocks,
                                tall_wobble(site.variant),
                                u32::from(site.face),
                            )
                        })
                } else {
                    if !scattered_site(f, x, z, crop, plot_id) {
                        continue;
                    }
                    let wobble = hash01(x, 4, z, 80);
                    let face = (hash01(x, 5, z, 81) * 4.0) as u32;
                    PlantRecipe::build(crop, stage, blocks, wobble, face)
                };
                // Scatter radii are tuned to this crop's previous plant count.
                if !(recipe.density > 0.0 && recipe.density < 1.0) {
                    continue;
                }
                // Keep the full stalk. Skipping the stem inside a spaced field
                // leaves floating heads and lets the view see straight through.
                let _ = edge;
                for cube in &recipe.cubes[..recipe.len as usize] {
                    let dy = i32::from(cube.dy);
                    // Sunflower heads are wider than the old pitch. Keep the
                    // guard above that head so petals are not clipped.
                    let reach = recipe.spacing.max(TALL_REACH);
                    if i32::from(cube.dx).abs().max(i32::from(cube.dz).abs()) > reach {
                        continue;
                    }
                    let px = x + i32::from(cube.dx);
                    let pz = z + i32::from(cube.dz);
                    if !matches!(f.surface(px, pz), Surface::Plot { .. }) {
                        continue;
                    }
                    let py_ground = f.ground_top(px, pz);
                    let pos = VoxelPos::new(px, py_ground + dy, pz);
                    if world.get(pos) == AIR {
                        region::set(world, pos, cube.id);
                    }
                }
            }
        }
    }
}

/// Exclusion radius in cubes. Chosen so a scattered field keeps about the
/// same plant count, and a similar gap, as the old pitch cells.
fn scatter_radius(crop: CropKind) -> f32 {
    match crop {
        CropKind::Wheat => 2.3,
        CropKind::Carrot => 3.1,
        CropKind::HayGrass => 3.2,
        CropKind::Sugarcane => 4.2,
        CropKind::Potato => 4.5,
        CropKind::Sunflower => 6.5,
    }
}

fn plant_priority(seed: u64, plot_id: u32, x: i32, z: i32) -> u32 {
    let salt = 91u32 ^ (seed as u32) ^ (seed >> 32) as u32 ^ plot_id.wrapping_mul(0x9E37_79B9);
    (hash01(x, plot_id as i32, z, salt) * 65535.0) as u32
}

/// True when `(x, z)` is a scattered plant site.
///
/// A site wins when no other column of the same plot, closer than the crop's
/// exclusion radius, has a higher priority. Priorities come from the world
/// seed, so the scatter is stable and is not locked to a pitch grid.
fn scattered_site(f: &Fields, x: i32, z: i32, crop: CropKind, plot_id: u32) -> bool {
    let radius = scatter_radius(crop);
    let radius_sq = radius * radius;
    let reach = radius.ceil() as i32;
    let mine = plant_priority(f.seed, plot_id, x, z);
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            if dx == 0 && dz == 0 {
                continue;
            }
            let dist_sq = (dx * dx + dz * dz) as f32;
            if dist_sq >= radius_sq {
                continue;
            }
            let nx = x + dx;
            let nz = z + dz;
            let Surface::Plot {
                plot_id: other,
                crop: other_crop,
                ..
            } = f.surface(nx, nz)
            else {
                continue;
            };
            if other != plot_id || other_crop != crop {
                continue;
            }
            let theirs = plant_priority(f.seed, plot_id, nx, nz);
            if theirs > mine || (theirs == mine && (nx, nz) < (x, z)) {
                return false;
            }
        }
    }
    true
}

/// Old one-plant-per-cell rule, kept so tests can compare plant counts.
#[cfg(test)]
fn jittered_cell_site(x: i32, z: i32, spacing: i32) -> bool {
    let spacing = spacing.max(2);
    let cx = x.div_euclid(spacing);
    let cz = z.div_euclid(spacing);
    let ox = cx * spacing + (hash01(cx, 0, cz, 71) * spacing as f32) as i32;
    let oz = cz * spacing + (hash01(cx, 1, cz, 72) * spacing as f32) as i32;
    x == ox && z == oz
}

/// Minecraft-like wildflowers: varied stem, a small bloom, a visible center,
/// and one or two leaves. Sparse enough to scatter on the 3060.
fn plant_flowers(world: &mut BrickMap, f: &Fields, p: &Palette, region: &MapRegion) {
    for &[x0, z0, x1, z1] in region.rects() {
        for z in z0..z1 {
            for x in x0..x1 {
                if !flower_roll(f, x, z) {
                    continue;
                }
                let top = f.ground_top(x, z);
                // Clear the cheap vine stub left by the ground pass.
                for y in (top + 1)..=(top + 12) {
                    let pos = VoxelPos::new(x, y, z);
                    let id = world.get(pos);
                    if id == p.vine
                        || id == p.flower_red
                        || id == p.flower_blue
                        || id == p.wheat_head
                    {
                        region::set(world, pos, AIR);
                    }
                }
                let pick = hash01(x, 1, z, 16);
                let shape = hash01(x, 2, z, 31);
                // Stems clear the margin grass (tufts reach about 6 cubes) so
                // the bloom, center and leaves stay visible above the lawn.
                let (petal, center, stem_h, leaves) = if pick < 0.34 {
                    // Short poppy.
                    (p.flower_red, p.flower_yellow, 6 + (shape * 3.0) as i32, 1)
                } else if pick < 0.62 {
                    // Taller cornflower.
                    (p.flower_blue, p.flower_white, 9 + (shape * 4.0) as i32, 2)
                } else if pick < 0.82 {
                    // Buttercup, just above the grass.
                    (p.flower_yellow, p.flower_red, 5 + (shape * 2.0) as i32, 1)
                } else {
                    // Daisy.
                    (p.flower_white, p.flower_yellow, 7 + (shape * 3.0) as i32, 2)
                };
                for i in 1..=stem_h {
                    put_flora(world, x, top + i, z, p.vine);
                }
                let bloom_y = top + stem_h + 1;
                // Small plus bloom with a contrasting center on top.
                put_flora(world, x, bloom_y, z, petal);
                if shape > 0.35 {
                    put_flora(world, x + 1, bloom_y, z, petal);
                    put_flora(world, x - 1, bloom_y, z, petal);
                }
                if shape > 0.7 {
                    put_flora(world, x, bloom_y, z + 1, petal);
                }
                put_flora(world, x, bloom_y + 1, z, center);

                // Leaves sit above the trimmed fringe, below the bloom, in the
                // brighter leaf green. Each leaf is a short blade with a droop
                // at the tip so it reads as a leaf, not another grass cube.
                let leaf_y = top + (stem_h / 2).max(4);
                let dir = if hash01(x, 3, z, 32) < 0.5 { 1 } else { -1 };
                put_leaf(world, x + dir, leaf_y, z, p.leaves);
                put_leaf(world, x + dir * 2, leaf_y, z, p.leaves);
                put_leaf(world, x + dir * 2, leaf_y - 1, z, p.leaves);
                if leaves > 1 {
                    put_leaf(world, x, leaf_y + 1, z - dir, p.leaves);
                    put_leaf(world, x, leaf_y + 1, z - dir * 2, p.leaves);
                    put_leaf(world, x, leaf_y, z - dir * 2, p.leaves);
                }
                // Clear blades out to the leaf tips so the leaves sit in open
                // air. Ground tops stay.
                trim_blades_beside_flower(world, f, p, x, z);
            }
        }
    }
}

/// Cut neighboring grass blades down to two cubes so a flower stem and its
/// leaves read above the lawn. Does not change the ground block.
fn trim_blades_beside_flower(world: &mut BrickMap, f: &Fields, p: &Palette, x: i32, z: i32) {
    for dz in -2..=2 {
        for dx in -2..=2 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let nx = x + dx;
            let nz = z + dz;
            if flower_roll(f, nx, nz) {
                continue;
            }
            let top = f.ground_top(nx, nz);
            // Leave a two-cube fringe. Anything taller hides a leaf tip.
            for y in (top + 3)..=(top + 14) {
                let pos = VoxelPos::new(nx, y, nz);
                let id = world.get(pos);
                if id == p.vine || id == p.scrub {
                    region::set(world, pos, AIR);
                }
            }
        }
    }
}

/// Sparse stones on the verge. Does not touch road, plot, or yard ground.
fn scatter_verge_pebbles(world: &mut BrickMap, f: &Fields, p: &Palette, region: &MapRegion) {
    for &[x0, z0, x1, z1] in region.rects() {
        for z in (z0..z1).step_by(3) {
            for x in (x0..x1).step_by(3) {
                if !matches!(f.surface(x, z), Surface::Verge) {
                    continue;
                }
                if hash01(x, 4, z, 140) > 0.045 {
                    continue;
                }
                let y = f.ground_top(x, z) + 1;
                let pos = VoxelPos::new(x, y, z);
                if world.get(pos) == AIR {
                    region::set(world, pos, p.stone);
                }
            }
        }
    }
}

/// A small woodpile beside the machine shed. Yard gravel and buildings stay.
fn place_yard_woodpile(world: &mut BrickMap, p: &Palette, y0: i32) {
    let x0 = SHED.0 - 28;
    let z0 = SHED.2 + 18;
    for row in 0..3 {
        for col in 0..5 {
            let h = 3 - row;
            for dy in 0..h {
                let pos = VoxelPos::new(x0 + col * 4, y0 + 1 + dy + row, z0 + row * 3);
                if !world.is_solid_at(pos) {
                    region::set(world, pos, p.log);
                }
            }
        }
    }
}

/// Sparse noclipped bushes on margins and woodland edges.
fn plant_bushes(world: &mut BrickMap, f: &Fields, p: &Palette) {
    let step = 220;
    for gz in (0..MAP_D).step_by(step as usize) {
        for gx in (0..MAP_W).step_by(step as usize) {
            let x = X0 + gx + (hash01(gx, 8, gz, 120) * step as f32) as i32;
            let z = Z0 + gz + (hash01(gx, 9, gz, 121) * step as f32) as i32;
            let ok = matches!(
                f.surface(x, z),
                Surface::Margin | Surface::Wood | Surface::Verge
            );
            if !ok || hash01(x, 1, z, 122) > 0.18 {
                continue;
            }
            if f.road_d(x, z) < 140 || f.drive_d(x, z) < 120 {
                continue;
            }
            let base = f.ground_top(x, z) + 1;
            let r = 10 + (hash01(x, 2, z, 123) * 8.0) as i32;
            for dy in 0..r {
                let slice = (r - dy / 2).max(2);
                for bz in (z - slice)..(z + slice) {
                    for bx in (x - slice)..(x + slice) {
                        let y = base + dy;
                        // Never overwrite solid ground on a neighbouring slope.
                        if world.is_solid_at(VoxelPos::new(bx, y, bz)) {
                            continue;
                        }
                        region::set(world, VoxelPos::new(bx, y, bz), p.bush);
                    }
                }
            }
        }
    }
}

/// Sheds on some mid plots and barns on large plots, away from the starter.
fn place_plot_buildings(world: &mut BrickMap, f: &Fields, p: &Palette) {
    let mut seen = Vec::new();
    let step = 400;
    for gz in (BORDER..MAP_D - BORDER).step_by(step as usize) {
        for gx in (BORDER..MAP_W - BORDER).step_by(step as usize) {
            let x = X0 + gx;
            let z = Z0 + gz;
            let Surface::Plot { plot_id, edge, .. } = f.surface(x, z) else {
                continue;
            };
            if edge < 80 || seen.contains(&plot_id) {
                continue;
            }
            if FARMYARD.outside(x, z) < 400.0
                || MACHINERY_PARK.outside(x, z) < 400.0
                || tutorial_outside(x, z) < 400.0
                || shop_outside(x, z) < 200.0
            {
                continue;
            }
            seen.push(plot_id);
            let y0 = f.ground_top(x, z);
            let roll = hash01(plot_id as i32, 0, 0, 140);
            if roll < 0.22 {
                build_plot_barn(world, p, x, z, y0);
            } else if roll < 0.55 {
                build_field_shed(world, p, x, z, y0);
            }
        }
    }
}

/// Trees: a woodland belt round the edge, birch avenues beside the main roads
/// and a few lone oaks in the pastures. Never on carriageways, tracks or in
/// the yard. Returns one trunk cube (test probe).
fn plant_trees(world: &mut BrickMap, f: &Fields, p: &Palette) -> VoxelPos {
    let mut placed: Vec<(i32, i32, i32)> = Vec::new();
    let mut first = None;
    let mut any = None;
    let clear = |x: i32, z: i32, from_road: u8| {
        f.road_d(x, z) >= from_road
            && f.drive_d(x, z) >= 120
            && f.track_d(x, z) >= 110
            && FARMYARD.outside(x, z) > 150.0
            && MACHINERY_PARK.outside(x, z) > 80.0
            && tutorial_outside(x, z) > 80.0
            && COMMERCIAL.outside(x, z) > 80.0
            && SILO_PAD.outside(x, z) > 80.0
            && INTAKE_PAD.outside(x, z) > 80.0
            && shop_outside(x, z) > 80.0
            && Fields::border(x, z) > -BORDER + 60
    };
    let mut try_plant =
        |world: &mut BrickMap, kind: TreeKind, x: i32, z: i32, spacing: i32, scale: f32| {
            if placed
                .iter()
                .any(|&(px, pz, s)| (px - x).pow(2) + (pz - z).pow(2) < ((s + spacing) / 2).pow(2))
            {
                return;
            }
            let base = f.ground_top(x, z) + 1;
            plant_tree(world, p, kind, x, base, z, scale);
            placed.push((x, z, spacing));
            // Probe: prefer the first trunk this build actually writes.
            let trunk = VoxelPos::new(x, base + 10, z);
            any.get_or_insert(trunk);
            if region::touches(x, z, x + 1, z + 1) {
                first.get_or_insert(trunk);
            }
        };

    // Avenue birches along both sides of the main road (~9 m apart).
    let mut x = X0 as f32 + BORDER as f32 + 100.0;
    while x < (X0 + MAP_W - BORDER) as f32 {
        let zc = main_road_z(x);
        let slope = main_road_z(x + 1.0) - zc;
        let n = (1.0 + slope * slope).sqrt();
        for side in [-1.0f32, 1.0] {
            // In the grass strip just past the gravel verge (not in the field).
            let off = 140.0 * side;
            let tx = (x - slope / n * off) as i32;
            let tz = (zc + off / n) as i32;
            if clear(tx, tz, 125) {
                let scale = 0.85 + hash01(tx, 1, tz, 85) * 0.25;
                try_plant(world, TreeKind::Birch, tx, tz, 140, scale);
            }
        }
        x += 350.0;
    }

    // Woodland belt (dense) + lone trees in pastures / meadows.
    let step = 72;
    for gz in (0..MAP_D).step_by(step as usize) {
        for gx in (0..MAP_W).step_by(step as usize) {
            let x = X0 + gx + (hash01(gx, 1, gz, 81) * step as f32) as i32;
            let z = Z0 + gz + (hash01(gx, 2, gz, 81) * step as f32) as i32;
            let chance = match f.surface(x, z) {
                // Only the inner half of the belt: the outer half is hidden behind it.
                Surface::Wood if Fields::border(x, z) > -BORDER / 2 => 0.75,
                Surface::Plot {
                    crop: CropKind::HayGrass,
                    edge,
                    ..
                } if edge > 120 => 0.012,
                _ => 0.0,
            };
            if hash01(x, 3, z, 82) >= chance || !clear(x, z, 200) {
                continue;
            }
            let r = hash01(x, 4, z, 83);
            let kind = if matches!(f.surface(x, z), Surface::Plot { .. }) {
                TreeKind::Oak
            } else if r < 0.35 {
                TreeKind::Birch
            } else if r < 0.6 {
                TreeKind::Oak
            } else {
                TreeKind::Conifer
            };
            let spacing = match kind {
                TreeKind::Oak => 280,
                _ => 210,
            };
            let scale = 0.85 + hash01(x, 5, z, 84) * 0.45;
            try_plant(world, kind, x, z, spacing, scale);
        }
    }
    first.or(any).expect("at least one tree")
}

// ---------------------------------------------------------------------------
// Map
// ---------------------------------------------------------------------------

/// Broad phases of [`build_walkable_map_with_progress`] (loading screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStage {
    Surveying,
    Terrain,
    Farmyard,
    Vehicles,
    Trees,
}

impl BuildStage {
    pub const ALL: [Self; 5] = [
        Self::Surveying,
        Self::Terrain,
        Self::Farmyard,
        Self::Vehicles,
        Self::Trees,
    ];

    /// Player-facing description.
    pub fn label(self) -> &'static str {
        match self {
            Self::Surveying => "Surveying roads and plots",
            Self::Terrain => "Laying terrain and fields",
            Self::Farmyard => "Building the farmyard",
            Self::Vehicles => "Loading vehicles",
            Self::Trees => "Growing trees",
        }
    }
}

/// Movement solidity for the farm: blocks are solid except walk-through
/// flora (grass tufts, flowers, crops, leaves). World caches rebuild their
/// [`BrickMap`] with this table.
pub fn walkable_solid_table() -> SolidTable {
    let table = BlockTable::builtin();
    let p = Palette::load(table);
    let mut solid = SolidTable::from_block_table(table);
    for id in p.flora() {
        solid.set_solid(id, false);
    }
    solid
}

/// Builds the walkable farm map. `seed` rolls plot crops and stages.
pub fn build_walkable_map(seed: u64) -> WalkableMap {
    build_walkable_map_with_progress(seed, |_, _| {})
}

/// [`build_walkable_map`] reporting `(stage, fraction 0..=1 within stage)`.
pub fn build_walkable_map_with_progress(
    seed: u64,
    progress: impl FnMut(BuildStage, f32),
) -> WalkableMap {
    build_region(seed, MapRegion::full(), progress)
}

/// Builds only the cubes inside `region` (see [`MapRegion`]). Layout, crop
/// rolls, buildings and trees are decided for the whole map, so every cube
/// inside the region matches [`build_walkable_map`]; the rest stays empty.
///
/// Meant for tests, captures and tools: the full farm needs about 2.5 GB of
/// RAM, a few small rectangles a fraction of that. `meta` is the full map's,
/// except `landmarks.crop_sample`, which is searched inside the region.
pub fn build_walkable_map_region(seed: u64, region: MapRegion) -> WalkableMap {
    build_region(seed, region, |_, _| {})
}

fn build_region(
    seed: u64,
    region: MapRegion,
    mut progress: impl FnMut(BuildStage, f32),
) -> WalkableMap {
    let _clip = ClipGuard::new(&region);
    let table = BlockTable::builtin();
    let p = Palette::load(table);
    let mut world = BrickMap::with_solid(walkable_solid_table());

    progress(BuildStage::Surveying, 0.0);
    let f = Fields::build(seed);
    progress(BuildStage::Terrain, 0.0);
    lay_ground(&mut world, &f, &p, &region, &mut |t| {
        progress(BuildStage::Terrain, t)
    });

    progress(BuildStage::Farmyard, 0.0);
    let y0 = FARMYARD.y;
    let house_wall = build_farmhouse(&mut world, &p, y0);
    let barn_wall = build_barn(&mut world, &p, y0);
    build_machine_shed(&mut world, &p, y0);
    place_plot_buildings(&mut world, &f, &p);
    let silo_grate = build_silo_tank(&mut world, &f, &p);
    let garage_door = build_garage(&mut world, &p, COMMERCIAL.y);
    let seed_shop_wall = build_seed_shop(&mut world, &p, SEED_PAD.y);
    let tractor_shop_wall = build_tractor_shop(&mut world, &p, TRACTOR_PAD.y);
    let attachment_shop_wall = build_attachment_shop(&mut world, &p, ATTACH_PAD.y);
    progress(BuildStage::Vehicles, 0.0);
    // The tractor is a drivable vehicle (`voxel-vehicle`), not baked
    // cubes: record where it parks — in front of the barn doors, nose
    // (+X) toward the barn, rear axle on the yard.
    let tractor_spawn = SpawnPose {
        position_voxels: [3340.0, (y0 + 1) as f32, -2430.0],
        yaw_radians: std::f32::consts::FRAC_PI_2,
    };
    let tractor_body = VoxelPos::new(3420, y0 + 60, -2430);
    let park = |x: f32, z: f32| SpawnPose {
        position_voxels: [x, (y0 + 1) as f32, z],
        yaw_radians: 0.0,
    };
    let implement_spawns = [
        park(2480.0, -2560.0),
        park(2610.0, -2470.0),
        park(2740.0, -2460.0),
    ];
    // Tutorial attachments park inside the open barn, hitch toward the
    // west gates. Poses stay empty until the mower / collector / trailer
    // models land.
    let barn_bay = |x: f32, z: f32| SpawnPose {
        position_voxels: [x, (y0 + 1) as f32, z],
        yaw_radians: -std::f32::consts::FRAC_PI_2,
    };
    let tutorial_attachment_spawns = [
        barn_bay(3760.0, -2320.0),
        barn_bay(3920.0, -2430.0),
        barn_bay(4060.0, -2540.0),
    ];
    progress(BuildStage::Trees, 0.0);
    let tree_trunk = plant_trees(&mut world, &f, &p);
    plant_bushes(&mut world, &f, &p);
    plant_crops(&mut world, &f, &p, &region);
    plant_flowers(&mut world, &f, &p, &region);
    scatter_verge_pebbles(&mut world, &f, &p, &region);
    place_yard_woodpile(&mut world, &p, y0);
    progress(BuildStage::Trees, 1.0);

    // Probes for tests: the main road's carriageway (off the centre dashes)
    // and the first rut floor found.
    let road_x = ROAD_PROBE_X;
    let road_z = main_road_z(road_x as f32).round() as i32 + 30;
    let road_surface = VoxelPos::new(road_x, f.ground_top(road_x, road_z), road_z);
    // Prefer a rut inside the region; fall back to the map's first rut.
    let mut track_rut = None;
    let mut any_rut = None;
    'probe: for z in (Z0..Z0 + MAP_D).step_by(4) {
        for x in (X0..X0 + MAP_W).step_by(4) {
            if (any_rut.is_none() || region.contains(x, z))
                && matches!(f.surface(x, z), Surface::Track { d } if rut_zone(d) == Rut::Floor)
            {
                let rut = VoxelPos::new(x, f.ground_top(x, z), z);
                any_rut.get_or_insert(rut);
                if region.contains(x, z) {
                    track_rut = Some(rut);
                    break 'probe;
                }
            }
        }
    }
    let track_rut = track_rut.or(any_rut);

    // Spawn in the yard just north of the farmhouse, facing the road and
    // the fields beyond it.
    let spawn_x = FARMYARD.x0 + 150;
    let spawn_z = FARMYARD.z1 - 50;
    let spawn_y = f.ground_top(spawn_x, spawn_z) + 1;
    let spawn = SpawnPose {
        position_voxels: [spawn_x as f32 + 0.5, spawn_y as f32, spawn_z as f32 + 0.5],
        yaw_radians: 0.0,
    };

    // The stock map ships resident via `batch_all_bricks`; don't also replay
    // every generated brick through the per-frame edit queue.
    let _ = world.drain_dirty();

    let bounds = VoxelBox::new(
        VoxelPos::from_array(MAP_BOUNDS_MIN),
        VoxelPos::from_array(MAP_BOUNDS_MAX),
    );
    let landmarks = Landmarks {
        spawn_air: VoxelPos::new(spawn_x, spawn_y, spawn_z),
        spawn_solid_under: VoxelPos::new(spawn_x, spawn_y - 1, spawn_z),
        house_wall,
        barn_wall,
        tractor_body,
        road_surface,
        track_rut: track_rut.expect("map has tracks"),
        tree_trunk,
        silo_grate,
        garage_shutter: VoxelPos::new(
            (garage_door.x0 + garage_door.x1) / 2,
            garage_door.y0 + 20,
            garage_door.z + 1,
        ),
        seed_shop_wall,
        tractor_shop_wall,
        attachment_shop_wall,
        crop_sample: {
            let mut found = VoxelPos::new(spawn_x, spawn_y + 4, spawn_z + 200);
            'crop: for z in (Z0 + BORDER..Z0 + MAP_D - BORDER).step_by(16) {
                for x in (X0 + BORDER..X0 + MAP_W - BORDER).step_by(16) {
                    if matches!(f.surface(x, z), Surface::Plot { .. }) {
                        let top = f.ground_top(x, z);
                        // Spaced plants leave gaps, so search a small patch.
                        for dz in 0..8 {
                            for dx in 0..8 {
                                for y in (top + 1)..=(top + 36) {
                                    let id = world.get(VoxelPos::new(x + dx, y, z + dz));
                                    if id != AIR {
                                        found = VoxelPos::new(x + dx, y, z + dz);
                                        break 'crop;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            found
        },
    };

    let plots = build_plot_layout(|x, z| match f.surface(x, z) {
        Surface::Plot {
            plot_id,
            crop,
            stage,
            ..
        } => Some(PlotSample {
            key: plot_id,
            crop,
            stage,
        }),
        _ => None,
    });

    let mut plot_crops = Vec::new();
    let mut seen = Vec::new();
    for z in (Z0 + BORDER..Z0 + MAP_D - BORDER).step_by(64) {
        for x in (X0 + BORDER..X0 + MAP_W - BORDER).step_by(64) {
            if let Surface::Plot {
                plot_id,
                crop,
                stage,
                ..
            } = f.surface(x, z)
                && !seen.contains(&plot_id)
            {
                seen.push(plot_id);
                if TUTORIAL_FIELDS
                    .iter()
                    .any(|&(_, _, _, _, key)| key == plot_id)
                {
                    plot_crops.push(PlotCrop {
                        plot_id,
                        crop,
                        stage,
                    });
                } else {
                    plot_crops.push(assign_plot(plot_id, seed));
                }
            }
        }
    }
    for &(_, _, _, _, plot_id) in &TUTORIAL_FIELDS {
        if !seen.contains(&plot_id) {
            plot_crops.push(PlotCrop {
                plot_id,
                crop: CropKind::HayGrass,
                stage: GrowthStage::Ripe,
            });
        }
    }

    WalkableMap {
        world,
        meta: WalkableMapMeta {
            stock_map_id: STOCK_MAP_ID,
            bounds,
            spawn,
            landmarks,
            world_seed: seed,
            plot_crops,
            garage_door,
            plots,
            tractor_spawn,
            implement_spawns,
            tutorial_attachment_spawns,
        },
    }
}

impl MapRegion {
    /// Adds both starter fields and their margins.
    fn with_starter_fields(self) -> Self {
        starter_field_rects()
            .into_iter()
            .fold(self, |region, (_, [x0, z0, x1, z1])| {
                region.with(MapRegion::rect(
                    x0 - MARGIN,
                    z0 - MARGIN,
                    x1 + MARGIN,
                    z1 + MARGIN,
                ))
            })
    }

    /// Small rectangles that hold every landmark the map tests probe: the
    /// starter farmyard with its fields, road and track, the mechanic
    /// garage pad, the silo pad with its grate, the three roadside shops,
    /// and a stretch of the main road lined with birches.
    pub fn landmarks() -> Self {
        let road_x = ROAD_PROBE_X;
        let road_z = main_road_z(road_x as f32).round() as i32;
        let pad = |y: Yard, m: i32| MapRegion::rect(y.x0 - m, y.z0 - m, y.x1 + m, y.z1 + m);
        MapRegion::rect(
            MACHINERY_PARK.x0 - 80,
            FARMYARD.z0 - 80,
            FARMYARD.x1 + 160,
            FARMYARD.z1 + 1160,
        )
        .with(pad(COMMERCIAL, 120))
        .with(pad(SILO_PAD, 120))
        .with(pad(SEED_PAD, 80))
        .with(pad(TRACTOR_PAD, 80))
        .with(pad(ATTACH_PAD, 80))
        .with(MapRegion::around(road_x, road_z, 360))
        .with_starter_fields()
    }
}

/// X of the main-road probe in [`Landmarks::road_surface`].
const ROAD_PROBE_X: i32 = -1200;

/// Map size along X / Z in metres.
pub const PLAYFIELD_SIZE_METERS: [f32; 2] = [
    MAP_W as f32 * voxel_bricks::VOXEL_SIZE_M,
    MAP_D as f32 * voxel_bricks::VOXEL_SIZE_M,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stock field is one crop: touching field columns always share
    /// the field key (so crop, stage and row direction), even where a
    /// road or track's line runs on across the field.
    #[test]
    fn touching_field_columns_share_one_crop() {
        let f = Fields::build(0);
        let step = 8;
        let mut pairs = 0;
        let mut joined = 0;
        for z in (Z0 + BORDER..Z0 + MAP_D - BORDER).step_by(step) {
            for x in (X0 + BORDER..X0 + MAP_W - BORDER).step_by(step) {
                let Surface::Plot { plot_id, crop, .. } = f.surface(x, z) else {
                    continue;
                };
                for (nx, nz) in [(x + step as i32, z), (x, z + step as i32)] {
                    if let Surface::Plot {
                        plot_id: other,
                        crop: other_crop,
                        ..
                    } = f.surface(nx, nz)
                    {
                        pairs += 1;
                        assert_eq!(plot_id, other, "field split at ({x}, {z})");
                        assert_eq!(crop, other_crop);
                        if plot_at(x, z) != plot_at(nx, nz) {
                            joined += 1;
                        }
                    }
                }
            }
        }
        assert!(pairs > 10_000);
        // The stock layout does have line extensions across fields.
        assert!(joined > 0, "no split fields were joined");
    }

    #[test]
    fn starter_fields_are_a_fifth_of_a_hectare_and_clear() {
        let f = Fields::build(0);
        // Short of the full margin: the distance fields are chamfered.
        const RING: i32 = MARGIN - 16;
        for (id, [x0, z0, x1, z1]) in starter_field_rects() {
            let m = voxel_bricks::VOXEL_SIZE_M;
            let ha = (x1 - x0) as f32 * m * (z1 - z0) as f32 * m / 10_000.0;
            assert!((0.19..0.21).contains(&ha), "field {id:#x} is {ha} ha");
            for z in (z0 - RING..z1 + RING).step_by(4) {
                for x in (x0 - RING..x1 + RING).step_by(4) {
                    let inside = (x0..x1).contains(&x) && (z0..z1).contains(&z);
                    match f.surface(x, z) {
                        Surface::Plot { plot_id, .. } if inside => assert_eq!(plot_id, id),
                        Surface::Margin if !inside => {}
                        other => panic!("({x}, {z}) of field {id:#x} is {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn crop_sites_are_scattered_with_similar_gaps() {
        let f = Fields::build(0);
        let mut origin = None;
        'find: for z in (Z0 + 200..Z0 + MAP_D - 200).step_by(16) {
            for x in (X0 + 200..X0 + MAP_W - 200).step_by(16) {
                if let Surface::Plot { edge, .. } = f.surface(x, z)
                    && edge > 48
                {
                    origin = Some((x, z));
                    break 'find;
                }
            }
        }
        let (x0, z0) = origin.expect("a field interior");
        let Surface::Plot { crop, plot_id, .. } = f.surface(x0, z0) else {
            panic!("interior left the plot");
        };
        let span = 72;
        let mut old = Vec::new();
        let mut new = Vec::new();
        let spacing = PlantRecipe::spacing(crop);
        let density = PlantRecipe::density(crop);
        for z in z0..z0 + span {
            for x in x0..x0 + span {
                let Surface::Plot {
                    plot_id: here,
                    crop: here_crop,
                    ..
                } = f.surface(x, z)
                else {
                    continue;
                };
                if here != plot_id || here_crop != crop {
                    continue;
                }
                if jittered_cell_site(x, z, spacing) {
                    let cx = x.div_euclid(spacing.max(2));
                    let cz = z.div_euclid(spacing.max(2));
                    if hash01(cx, 2, cz, 73) < density {
                        old.push((x, z));
                    }
                }
                if scattered_site(&f, x, z, crop, plot_id) {
                    new.push((x, z));
                }
            }
        }
        assert!(old.len() > 20, "old placement too sparse: {}", old.len());
        let ratio = new.len() as f32 / old.len() as f32;
        assert!(
            (0.7..1.35).contains(&ratio),
            "scatter count {} vs old {} ratio {ratio}",
            new.len(),
            old.len()
        );
        let mut doubled = 0;
        let mut seen = std::collections::HashSet::new();
        for &(x, z) in &new {
            let cell = (x.div_euclid(spacing), z.div_euclid(spacing));
            if !seen.insert(cell) {
                doubled += 1;
            }
        }
        assert!(doubled > 0, "scattered sites still sit one per pitch cell");
        assert_eq!(new, {
            let mut again = Vec::new();
            for z in z0..z0 + span {
                for x in x0..x0 + span {
                    if matches!(f.surface(x, z), Surface::Plot { plot_id: here, .. } if here == plot_id)
                        && scattered_site(&f, x, z, crop, plot_id)
                    {
                        again.push((x, z));
                    }
                }
            }
            again
        });
    }

    #[test]
    fn shop_stands_face_the_three_roadside_doors() {
        let stands = shop_stands();
        assert_eq!(stands[0].id, "seeds");
        assert_eq!(stands[1].id, "tractors");
        assert_eq!(stands[2].id, "attachments");
        assert!(SEED_PAD.contains(stands[0].feet[0] as i32, stands[0].feet[2] as i32));
        assert!(TRACTOR_PAD.contains(stands[1].feet[0] as i32, stands[1].feet[2] as i32));
        assert!(ATTACH_PAD.contains(stands[2].feet[0] as i32, stands[2].feet[2] as i32));
        assert_eq!(shop_stand("seeds").map(|s| s.id), Some("seeds"));
        assert!(shop_stand("mechanic").is_none());
    }
}
