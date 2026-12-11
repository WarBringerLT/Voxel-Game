//! Terrain and landmark placement for [`super::STOCK_MAP_ID`].

use voxel_blocks::BlockTable;
use voxel_bricks::{AIR, BrickMap, SolidTable, VoxelBox, VoxelPos};

use crate::{MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, PLAYFIELD_HALF_VOXELS, STOCK_MAP_ID};

/// World volume plus metadata for I01 / P00.
#[derive(Debug, Clone)]
pub struct WalkableMap {
    pub world: BrickMap,
    pub meta: WalkableMapMeta,
}

/// Spawn pose and axis-aligned bounds in voxel units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WalkableMapMeta {
    pub stock_map_id: &'static str,
    pub bounds: VoxelBox,
    pub spawn: SpawnPose,
    pub landmarks: Landmarks,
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
    pub stair_top: VoxelPos,
    pub hill_crest: VoxelPos,
    pub wall_stone: VoxelPos,
    pub overhang_solid: VoxelPos,
    pub overhang_air_below: VoxelPos,
}

/// Builds the walkable test map. `seed` offsets the dirt track / gravel layout.
pub fn build_walkable_map(seed: u64) -> WalkableMap {
    let table = BlockTable::builtin();
    let id = |name: &str| table.by_name(name).unwrap_or_else(|| panic!("{name}")).id;
    let p = Palette {
        dirt: id("dirt"),
        grass: id("grass_top"),
        scrub: id("scrub"),
        stone: id("stone"),
        gravel: id("gravel"),
        marker: id("marker_yellow"),
        track: id("dirt_track"),
        soil: id("soil_tilled"),
        wheat_head: id("crop_wheat_ripe"),
        wheat_stem: id("crop_gold"),
        flower_red: id("flower_red"),
        flower_blue: id("flower_blue"),
        vine: id("vine_green"),
        leaves: id("leaves"),
        log: id("wood_log"),
        birch: id("birch_bark"),
        house: id("house_cream"),
        roof: id("roof_tile_red"),
        plank: id("barn_plank"),
        fence: id("fence_wood"),
        glass: id("metal_store"),
        tractor: id("tractor_red"),
        tyre: id("asphalt"),
        metal: id("metal_gray"),
    };

    let solid = SolidTable::from_block_table(table);
    let mut world = BrickMap::with_solid(solid);

    let bounds = VoxelBox::new(
        VoxelPos::from_array(MAP_BOUNDS_MIN),
        VoxelPos::from_array(MAP_BOUNDS_MAX),
    );

    // Flat grass skin; smooth hills are solid columns with grass on every
    // exposed face (no brown terrace stripes).
    lay_base_crust(&mut world, bounds, p.grass);
    place_soft_hills(&mut world, &p);
    lay_dirt_track(&mut world, &p, seed);
    build_staircase(&mut world, p.dirt, p.grass, p.stone, p.marker);
    build_stone_wall(&mut world, p.stone);
    build_overhang(&mut world, p.stone);
    plant_wheat_field(&mut world, &p);
    build_farmhouse(&mut world, &p);
    build_barn(&mut world, &p);
    park_tractor(&mut world, &p);
    plant_trees(&mut world, &p);

    let spawn = SpawnPose {
        position_voxels: [0.0, 1.0, -20.0],
        yaw_radians: 0.0,
    };

    // Crest ≈ 1.2 m (48 inch-voxels) — readable from standing eye (~1.6 m).
    let landmarks = Landmarks {
        spawn_air: VoxelPos::new(0, 1, -20),
        spawn_solid_under: VoxelPos::new(0, 0, -20),
        stair_top: VoxelPos::new(-114, 13, -7),
        hill_crest: VoxelPos::new(40, 48, 160),
        wall_stone: VoxelPos::new(200, 20, 0),
        // Far west lip — kept clear of soft-hill footprints.
        overhang_solid: VoxelPos::new(-321, 40, 40),
        overhang_air_below: VoxelPos::new(-321, 30, 40),
    };

    WalkableMap {
        world,
        meta: WalkableMapMeta {
            stock_map_id: STOCK_MAP_ID,
            bounds,
            spawn,
            landmarks,
        },
    }
}

/// Block ids used by the generator (resolved once from `blocks.toml`).
struct Palette {
    dirt: u16,
    grass: u16,
    scrub: u16,
    stone: u16,
    gravel: u16,
    marker: u16,
    track: u16,
    soil: u16,
    wheat_head: u16,
    wheat_stem: u16,
    flower_red: u16,
    flower_blue: u16,
    vine: u16,
    leaves: u16,
    log: u16,
    birch: u16,
    house: u16,
    roof: u16,
    plank: u16,
    fence: u16,
    glass: u16,
    tractor: u16,
    tyre: u16,
    metal: u16,
}

/// Deterministic per-cell hash in `0..1` (layout is seed-independent).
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

fn fill(world: &mut BrickMap, min: [i32; 3], size: [i32; 3], id: u16, what: &str) {
    if size.iter().any(|&s| s <= 0) {
        return;
    }
    world
        .fill(VoxelBox::from_min_size(VoxelPos::from_array(min), size), id)
        .unwrap_or_else(|e| panic!("{what}: {e:?}"));
}

fn in_pad(x: i32, z: i32) -> bool {
    let half = PLAYFIELD_HALF_VOXELS;
    (-half..half).contains(&x) && (-half..half).contains(&z)
}

fn lay_base_crust(world: &mut BrickMap, bounds: VoxelBox, grass: u16) {
    // Single grass skin on brick Y=0 for the flat pad (keeps ~4× area inside the
    // Stage 1 atlas). Hills add solid-filled columns under raised tops.
    let surface = VoxelBox::new(
        VoxelPos::new(bounds.min.x, 0, bounds.min.z),
        VoxelPos::new(bounds.max.x, 1, bounds.max.z),
    );
    world
        .fill(surface, grass)
        .expect("ground grass fits budget");
}

struct Mound {
    cx: i32,
    cz: i32,
    radius: i32,
    peak: i32,
}

impl Mound {
    /// Raised surface Y at (x, z): smooth cosine bell, ≤ 1 cube rise per column
    /// for these radii/peaks, so the player (step height 1) can walk up it.
    fn top(&self, x: i32, z: i32) -> i32 {
        let dx = (x - self.cx) as f32;
        let dz = (z - self.cz) as f32;
        let d = (dx * dx + dz * dz).sqrt() / self.radius as f32;
        if d >= 1.0 {
            return 0;
        }
        let bell = 0.5 + 0.5 * (std::f32::consts::PI * d).cos();
        (self.peak as f32 * bell).round() as i32
    }
}

const MOUNDS: [Mound; 3] = [
    // Hill dead ahead of spawn (+Z) so pitch-0 demo sees rising ground / sides.
    Mound {
        cx: 40,
        cz: 160,
        radius: 85,
        peak: 48,
    },
    Mound {
        cx: 220,
        cz: 230,
        radius: 100,
        peak: 56,
    },
    Mound {
        cx: -200,
        cz: 200,
        radius: 80,
        peak: 40,
    },
];

fn terrain_top(x: i32, z: i32) -> i32 {
    MOUNDS.iter().map(|m| m.top(x, z)).max().unwrap_or(0)
}

/// Smooth soft hills: one solid column per (x, z). Grass covers every voxel
/// that can be seen from the side (down to the lowest neighbour), dirt below.
fn place_soft_hills(world: &mut BrickMap, p: &Palette) {
    for m in &MOUNDS {
        let half = PLAYFIELD_HALF_VOXELS;
        let x0 = (m.cx - m.radius).max(-half);
        let x1 = (m.cx + m.radius).min(half);
        let z0 = (m.cz - m.radius).max(-half);
        let z1 = (m.cz + m.radius).min(half);
        for z in z0..z1 {
            for x in x0..x1 {
                let top = terrain_top(x, z);
                if top <= 0 || m.top(x, z) < top {
                    // Flat pad, or another mound owns this column.
                    continue;
                }
                let lowest = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .map(|(ox, oz)| terrain_top(x + ox, z + oz))
                    .min()
                    .unwrap_or(0);
                let skin = (top - lowest).clamp(1, 6);
                fill(world, [x, 1, z], [1, top - skin, 1], p.dirt, "hill dirt");
                fill(
                    world,
                    [x, 1 + top - skin, z],
                    [1, skin, 1],
                    p.grass,
                    "hill grass",
                );
            }
        }
    }

    // Weathered stone outcrop on the east flank of the spawn hill.
    fill(
        world,
        [96, 1, 142],
        [12, 30, 22],
        p.stone,
        "hill stone face",
    );
    fill(world, [100, 31, 146], [6, 4, 12], p.stone, "outcrop cap");
}

/// Farm double-track: two worn dirt ruts with a grassy crown between them and
/// tufted shoulders, following the terrain surface (FS-style dirt tracks).
///
/// Only adds or recolours solids — removing a top voxel forces a full column
/// rescan in `BrickMap`, which made this pass dominate build time.
fn lay_dirt_track(world: &mut BrickMap, p: &Palette, seed: u64) {
    let offset = if seed == 0 {
        0
    } else {
        ((seed % 40) as i32) - 20
    };
    let path = |i: i32| -> (f32, f32) {
        let t = i as f32 / 520.0;
        let x = -280.0 + offset as f32 + i as f32 * 1.05 + (t * std::f32::consts::PI).sin() * 18.0;
        let z = -300.0 + i as f32 * 1.15 + (t * 2.1).cos() * 22.0;
        (x, z)
    };
    let mut done = std::collections::HashSet::new();
    for i in 0..560_i32 {
        let (x, z) = path(i);
        let (nx, nz) = path(i + 1);
        let (dx, dz) = (nx - x, nz - z);
        let len = (dx * dx + dz * dz).sqrt().max(1e-3);
        // Perpendicular to the path.
        let (px, pz) = (-dz / len, dx / len);
        for o in -27_i32..=27 {
            let cx = (x + px * o as f32).round() as i32;
            let cz = (z + pz * o as f32).round() as i32;
            if !in_pad(cx, cz) || !done.insert((cx, cz)) {
                continue;
            }
            let Some(y) = world.max_solid_y(cx, cz) else {
                continue;
            };
            let a = o.abs();
            // Keep the spawn pad flat: the player capsule (~14 cubes radius)
            // must settle on the crust, not on a crown tuft.
            let near_spawn = (cx * cx + (cz + 20) * (cz + 20)) < 40 * 40;
            if (16..=24).contains(&a) {
                world.set(VoxelPos::new(cx, y, cz), p.track);
            } else if near_spawn {
                continue;
            } else if a <= 15 {
                if hash01(cx, y, cz, 61) < 0.22 {
                    world.set(VoxelPos::new(cx, y + 1, cz), p.grass);
                }
            } else if hash01(cx, y, cz, 62) < 0.3 {
                let tuft = if hash01(cx, y, cz, 63) < 0.6 {
                    p.grass
                } else {
                    p.scrub
                };
                world.set(VoxelPos::new(cx, y + 1, cz), tuft);
            }
        }
    }
    // Seed-0 decorative gravel pad (bulk fill on the flat pad — fast path).
    if seed == 0 {
        fill(world, [-40, 0, 30], [24, 1, 20], p.gravel, "gravel pad");
    }
}

/// Ripe wheat carpet on tilled soil, with a wildflower margin (ART_DIRECTION
/// golden field). Stalks are single cubes wide; heads are the top few cubes.
fn plant_wheat_field(world: &mut BrickMap, p: &Palette) {
    const X0: i32 = -20;
    const X1: i32 = 196;
    const Z0: i32 = -372;
    const Z1: i32 = -190;
    const MARGIN: i32 = 10;

    // Tilled soil under the crop.
    fill(
        world,
        [X0, 0, Z0],
        [X1 - X0, 1, Z1 - Z0],
        p.soil,
        "field soil",
    );
    for z in Z0..Z1 {
        for x in X0..X1 {
            if hash01(x, 0, z, 11) > 0.86 {
                continue; // gaps let soil / shadow read between stalks
            }
            // Gentle wind-swept undulation + per-stalk jitter.
            let wave = ((x as f32) * 0.045 + (z as f32) * 0.03).sin() * 2.5
                + ((x as f32) * 0.013 - (z as f32) * 0.05).sin() * 2.0;
            let h = (26.0 + wave + hash01(x, 1, z, 12) * 5.0).round() as i32;
            let head = 4 + (hash01(x, 2, z, 13) * 3.0) as i32;
            let head_id = if hash01(x, 3, z, 14) < 0.4 {
                p.wheat_head
            } else {
                p.wheat_stem
            };
            fill(
                world,
                [x, 1, z],
                [1, h - head, 1],
                p.wheat_stem,
                "wheat stem",
            );
            fill(
                world,
                [x, 1 + h - head, z],
                [1, head, 1],
                head_id,
                "wheat head",
            );
        }
    }

    // Wildflower / long-grass margin around the field.
    for z in (Z0 - MARGIN)..(Z1 + MARGIN) {
        for x in (X0 - MARGIN)..(X1 + MARGIN) {
            let inside = (X0..X1).contains(&x) && (Z0..Z1).contains(&z);
            if inside || !in_pad(x, z) || hash01(x, 4, z, 21) > 0.7 {
                continue;
            }
            let h = 2 + (hash01(x, 5, z, 22) * 9.0) as i32;
            let r = hash01(x, 6, z, 23);
            let blade = if r < 0.5 {
                p.grass
            } else if r < 0.8 {
                p.scrub
            } else {
                p.vine
            };
            fill(world, [x, 1, z], [1, h, 1], blade, "margin grass");
            let f = hash01(x, 7, z, 24);
            if f < 0.14 {
                let flower = if f < 0.09 {
                    p.flower_red
                } else {
                    p.flower_blue
                };
                fill(world, [x, 1 + h, z], [1, 2, 1], flower, "margin flower");
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Gable roof along X: `x0..x1` × `z0..z1`, eaves at `y`, `rise` cubes tall.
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
    let over = 8;
    let half = (z1 - z0) / 2;
    for step in 0..=rise {
        // Two roof strips per level, stepping toward the ridge.
        let inset = step * (half + over) / rise.max(1);
        let za = z0 - over + inset;
        let zb = z1 + over - inset;
        let yy = y + step;
        if zb - za <= 2 {
            fill(
                world,
                [x0 - over, yy, za],
                [x1 - x0 + 2 * over, 3, (zb - za).max(2)],
                roof,
                "ridge",
            );
            break;
        }
        let strip = ((half + over) / rise.max(1)).max(2) + 1;
        fill(
            world,
            [x0 - over, yy, za],
            [x1 - x0 + 2 * over, 3, strip],
            roof,
            "roof south",
        );
        fill(
            world,
            [x0 - over, yy, zb - strip],
            [x1 - x0 + 2 * over, 3, strip],
            roof,
            "roof north",
        );
        // Gable-end walls under the roof.
        let gz0 = (za + strip).max(z0);
        let gz1 = (zb - strip).min(z1);
        if gz1 > gz0 {
            fill(world, [x0, yy, gz0], [3, 1, gz1 - gz0], gable, "gable west");
            fill(
                world,
                [x1 - 3, yy, gz0],
                [3, 1, gz1 - gz0],
                gable,
                "gable east",
            );
        }
    }
}

/// Four walls `thick` cubes thick, `x0..x1` × `z0..z1`, from y=1 up `h` cubes.
#[allow(clippy::too_many_arguments)]
fn shell(world: &mut BrickMap, x0: i32, x1: i32, z0: i32, z1: i32, h: i32, thick: i32, id: u16) {
    fill(world, [x0, 1, z0], [x1 - x0, h, thick], id, "wall s");
    fill(
        world,
        [x0, 1, z1 - thick],
        [x1 - x0, h, thick],
        id,
        "wall n",
    );
    fill(world, [x0, 1, z0], [thick, h, z1 - z0], id, "wall w");
    fill(
        world,
        [x1 - thick, 1, z0],
        [thick, h, z1 - z0],
        id,
        "wall e",
    );
}

/// Cream farmhouse with a red tile gable roof, windows and a door (SE).
fn build_farmhouse(world: &mut BrickMap, p: &Palette) {
    let (x0, x1, z0, z1) = (236, 372, -336, -218);
    let h = 96;
    fill(
        world,
        [x0 - 4, 0, z0 - 4],
        [x1 - x0 + 8, 1, z1 - z0 + 8],
        p.gravel,
        "house apron",
    );
    shell(world, x0, x1, z0, z1, h, 3, p.house);
    // Windows on the long (north / south) walls: glass set one cube in, with
    // cream sills; the frame stays cream.
    for &wz in &[z0, z1 - 3] {
        let face = if wz == z0 { z0 } else { z1 - 1 };
        for wx in [x0 + 18, x0 + 58, x1 - 46] {
            fill(world, [wx, 34, face], [26, 34, 1], AIR, "window cut");
            let inner = if wz == z0 { z0 + 1 } else { z1 - 2 };
            fill(world, [wx, 34, inner], [26, 34, 1], p.glass, "window glass");
            fill(world, [wx - 2, 32, face], [30, 2, 1], p.house, "sill");
        }
    }
    // Front door (north side, toward the yard).
    fill(world, [x0 + 100, 1, z1 - 3], [20, 66, 3], p.plank, "door");
    // Floor + roof.
    fill(
        world,
        [x0 + 3, 1, z0 + 3],
        [x1 - x0 - 6, 1, z1 - z0 - 6],
        p.plank,
        "house floor",
    );
    gable_roof(world, x0, x1, z0, z1, 1 + h, 58, p.roof, p.house);
    // Chimney.
    fill(
        world,
        [x1 - 34, 1 + h + 20, z0 + 30],
        [12, 52, 12],
        p.roof,
        "chimney",
    );
}

/// Brown plank barn with a big front door and red roof (east of the field).
fn build_barn(world: &mut BrickMap, p: &Palette) {
    let (x0, x1, z0, z1) = (228, 376, -158, -40);
    let h = 104;
    shell(world, x0, x1, z0, z1, h, 3, p.plank);
    // Vertical board battens on the long walls.
    for x in (x0 + 6..x1 - 6).step_by(12) {
        fill(world, [x, 1, z0 - 1], [2, h, 1], p.fence, "batten s");
        fill(world, [x, 1, z1], [2, h, 1], p.fence, "batten n");
    }
    // Big west door (faces the field) with an X brace.
    let (dz0, dz1) = (z0 + 26, z1 - 26);
    fill(
        world,
        [x0, 1, dz0],
        [3, 80, dz1 - dz0],
        AIR,
        "barn door cut",
    );
    fill(
        world,
        [x0 + 2, 1, dz0],
        [1, 80, dz1 - dz0],
        p.fence,
        "barn door",
    );
    for i in 0..80 {
        let t = i as f32 / 80.0;
        let za = dz0 + (t * (dz1 - dz0 - 3) as f32) as i32;
        let zb = dz1 - 3 - (t * (dz1 - dz0 - 3) as f32) as i32;
        fill(world, [x0 + 1, 1 + i, za], [1, 1, 3], p.house, "brace a");
        fill(world, [x0 + 1, 1 + i, zb], [1, 1, 3], p.house, "brace b");
    }
    fill(
        world,
        [x0 + 1, 80, dz0 - 3],
        [2, 4, dz1 - dz0 + 6],
        p.house,
        "door lintel",
    );
    gable_roof(world, x0, x1, z0, z1, 1 + h, 62, p.roof, p.plank);
}

/// Small red tractor parked by the barn door.
fn park_tractor(world: &mut BrickMap, p: &Palette) {
    let (x, z) = (110, -120); // body min corner; faces +X toward the barn
    // Rear wheels (big) and front wheels (small), as chunky square tyres.
    for &(wx, wz, r) in &[
        (x + 6, z - 8, 20),
        (x + 6, z + 44, 20),
        (x + 70, z - 6, 12),
        (x + 70, z + 44, 12),
    ] {
        fill(world, [wx - r, 1, wz], [2 * r, 2 * r, 8], p.tyre, "tyre");
        fill(
            world,
            [wx - r / 3, r - r / 3, wz - 1],
            [2 * (r / 3), 2 * (r / 3), 10],
            p.metal,
            "hub",
        );
    }
    // Body / bonnet.
    fill(world, [x - 10, 16, z + 4], [96, 22, 36], p.tractor, "body");
    fill(
        world,
        [x + 40, 38, z + 8],
        [46, 10, 28],
        p.tractor,
        "bonnet",
    );
    // Cab: corner posts + glass + roof.
    fill(
        world,
        [x - 10, 38, z + 4],
        [44, 40, 36],
        p.glass,
        "cab glass",
    );
    fill(
        world,
        [x - 12, 78, z + 2],
        [48, 4, 40],
        p.tractor,
        "cab roof",
    );
    fill(world, [x + 76, 48, z + 18], [4, 16, 4], p.metal, "exhaust");
}

/// A few birches along the track and two dark conifers behind the field.
fn plant_trees(world: &mut BrickMap, p: &Palette) {
    for &(x, z, h) in &[
        (-70, -150, 150),
        (-150, -270, 165),
        (-250, 60, 140),
        (-60, 90, 155),
        (320, 120, 170),
    ] {
        birch(world, p, x, z, h);
    }
    for &(x, z, h) in &[(-330, -330, 200), (-260, -360, 170)] {
        conifer(world, p, x, z, h);
    }
}

fn birch(world: &mut BrickMap, p: &Palette, x: i32, z: i32, h: i32) {
    let base = terrain_top(x, z) + 1;
    fill(
        world,
        [x - 3, base, z - 3],
        [6, h, 6],
        p.birch,
        "birch trunk",
    );
    // Dark bark marks.
    for y in (base..base + h).step_by(7) {
        if hash01(x, y, z, 31) < 0.6 {
            // A 3-wide, 2-tall dark lenticel on one of the four trunk faces.
            let (min, size) = match (hash01(x, y, z, 32) * 4.0) as i32 {
                0 => ([x - 3, y, z - 1], [1, 2, 3]),
                1 => ([x + 2, y, z - 1], [1, 2, 3]),
                2 => ([x - 1, y, z - 3], [3, 2, 1]),
                _ => ([x - 1, y, z + 2], [3, 2, 1]),
            };
            fill(world, min, size, p.log, "bark mark");
        }
    }
    // Leaf clumps: small 3³–4³ puffs scattered in a drooping crown.
    let crown_y = base + h * 45 / 100;
    for i in 0..420 {
        let a = hash01(x, i, z, 41) * std::f32::consts::TAU;
        let r = hash01(x, i, z, 42).sqrt() * 38.0;
        let t = hash01(x, i, z, 43);
        let yy = crown_y + (t * (h as f32 * 0.62)) as i32;
        // Narrow toward the top, droop at the sides.
        let taper = 1.0 - t * 0.55;
        let px = x + (a.cos() * r * taper) as i32;
        let pz = z + (a.sin() * r * taper) as i32;
        let droop = ((r * taper) / 38.0 * 10.0) as i32;
        let s = 3 + (hash01(x, i, z, 44) * 2.0) as i32;
        let leaf = if hash01(x, i, z, 45) < 0.45 {
            p.leaves
        } else {
            p.vine
        };
        fill(
            world,
            [px - s / 2, yy - droop, pz - s / 2],
            [s, s, s],
            leaf,
            "birch leaves",
        );
    }
    // A few thin branches out to the crown.
    for b in 0..6 {
        let a = b as f32 / 6.0 * std::f32::consts::TAU + hash01(x, b, z, 46);
        let y0 = crown_y + b * h / 14;
        for k in 0..22 {
            let bx = x + (a.cos() * k as f32) as i32;
            let bz = z + (a.sin() * k as f32) as i32;
            fill(world, [bx, y0 + k / 3, bz], [2, 2, 2], p.birch, "branch");
        }
    }
}

fn conifer(world: &mut BrickMap, p: &Palette, x: i32, z: i32, h: i32) {
    let base = terrain_top(x, z) + 1;
    fill(
        world,
        [x - 4, base, z - 4],
        [8, h * 3 / 10, 8],
        p.log,
        "conifer trunk",
    );
    // Stacked tiers of needles, widest at the bottom.
    let skirt = base + h / 6;
    let mut y = skirt;
    while y < base + h {
        let t = (y - skirt) as f32 / (base + h - skirt) as f32;
        let r = (42.0 * (1.0 - t)) as i32 + 3;
        let ring = 3 + (y / 4 % 3);
        for i in 0..(r * 3) {
            let a = hash01(x, y + i, z, 51) * std::f32::consts::TAU;
            let rr = hash01(x, y + i, z, 52).sqrt() * r as f32;
            let px = x + (a.cos() * rr) as i32;
            let pz = z + (a.sin() * rr) as i32;
            let id = if hash01(x, y + i, z, 53) < 0.8 {
                p.vine
            } else {
                p.scrub
            };
            fill(world, [px - 2, y, pz - 2], [4, ring, 4], id, "needles");
        }
        y += 4;
    }
}

fn build_staircase(world: &mut BrickMap, dirt: u16, grass: u16, stone: u16, marker: u16) {
    let base_x = -120;
    let base_z = -40;
    let step_depth = 3;
    let step_width = 12;
    for step in 0..12_i32 {
        let y = step + 1;
        let z0 = base_z + step * step_depth;
        let core =
            VoxelBox::from_min_size(VoxelPos::new(base_x, y, z0), [step_width, 1, step_depth]);
        world.fill(core, dirt).expect("stair dirt");
        world
            .fill(
                VoxelBox::from_min_size(
                    VoxelPos::new(base_x, y + 1, z0),
                    [step_width, 1, step_depth],
                ),
                grass,
            )
            .expect("stair grass");
        world.set(VoxelPos::new(base_x + step_width / 2, y, z0 - 1), stone);
    }
    world.set(
        VoxelPos::new(base_x + step_width / 2, 14, base_z + 12 * step_depth - 1),
        marker,
    );
}

fn build_stone_wall(world: &mut BrickMap, stone: u16) {
    // ~1 m tall landmark wall (was 8 voxels / 20 cm — invisible as height).
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(200, 1, -20), [4, 40, 140]),
            stone,
        )
        .expect("wall");
}

fn build_overhang(world: &mut BrickMap, stone: u16) {
    // Parked on the west edge so soft hills never backfill the air pocket.
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(-330, 1, 32), [4, 40, 4]),
            stone,
        )
        .expect("overhang pillar");
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(-360, 40, 24), [40, 4, 28]),
            stone,
        )
        .expect("overhang ceiling");
}

/// Metres along X/Z for [`PLAYFIELD_HALF_VOXELS`].
pub const PLAYFIELD_HALF_METERS: f32 = PLAYFIELD_HALF_VOXELS as f32 * voxel_bricks::VOXEL_SIZE_M;
