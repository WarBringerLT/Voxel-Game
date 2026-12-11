//! Terrain and landmark placement for [`super::STOCK_MAP_ID`].

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMap, SolidTable, VoxelBox, VoxelPos};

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
    let dirt = table.by_name("dirt").expect("dirt").id;
    let grass = table.by_name("grass_top").expect("grass_top").id;
    let stone = table.by_name("stone").expect("stone").id;
    let gravel = table.by_name("gravel").expect("gravel").id;
    let marker = table.by_name("marker_yellow").expect("marker_yellow").id;

    let solid = SolidTable::from_block_table(table);
    let mut world = BrickMap::with_solid(solid);

    let bounds = VoxelBox::new(
        VoxelPos::from_array(MAP_BOUNDS_MIN),
        VoxelPos::from_array(MAP_BOUNDS_MAX),
    );

    // Flat grass skin; soft hills add solid-filled dirt columns under raised tops.
    lay_base_crust(&mut world, bounds, grass);
    place_soft_hills(&mut world, dirt, grass, stone);
    lay_dirt_track(&mut world, gravel, seed);
    build_staircase(&mut world, dirt, grass, stone, marker);
    build_stone_wall(&mut world, stone);
    build_overhang(&mut world, stone);

    let spawn = SpawnPose {
        position_voxels: [0.0, 1.0, -20.0],
        yaw_radians: 0.0,
    };

    // Crest ≈ 1.4 m (56 inch-voxels) — readable from standing eye (~1.6 m).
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

fn lay_base_crust(world: &mut BrickMap, bounds: VoxelBox, grass: u16) {
    // Single grass skin on brick Y=0 for the flat pad (keeps ~4× area inside the
    // Stage 1 atlas). Soft hills add solid-filled dirt columns under raised tops.
    let surface = VoxelBox::new(
        VoxelPos::new(bounds.min.x, 0, bounds.min.z),
        VoxelPos::new(bounds.max.x, 1, bounds.max.z),
    );
    world
        .fill(surface, grass)
        .expect("ground grass fits budget");
}

/// Soft hills via concentric filled tiers (solid columns; grass only on exposed tops).
///
/// Peaks are **metre-scale in inch voxels** (≈40–56 ≈ 1.0–1.4 m). The VG-47 first
/// pass used peaks of 4–12 (≤30 cm), which read as a flat floor from standing eye.
fn place_soft_hills(world: &mut BrickMap, dirt: u16, grass: u16, stone: u16) {
    // Hill dead ahead of spawn (+Z) so pitch-0 demo sees rising ground / sides.
    place_mound(
        world,
        Mound {
            cx: 40,
            cz: 160,
            radius: 85,
            peak: 48,
        },
        dirt,
        grass,
    );
    place_mound(
        world,
        Mound {
            cx: 220,
            cz: 220,
            radius: 90,
            peak: 56,
        },
        dirt,
        grass,
    );
    place_mound(
        world,
        Mound {
            cx: -200,
            cz: 200,
            radius: 75,
            peak: 40,
        },
        dirt,
        grass,
    );
    place_mound(
        world,
        Mound {
            cx: 140,
            cz: -220,
            radius: 70,
            peak: 36,
        },
        dirt,
        grass,
    );

    // Exposed stone cliff on the north hill face (readable side voxels).
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(10, 1, 130), [10, 36, 40]),
            stone,
        )
        .expect("hill stone face");
}

struct Mound {
    cx: i32,
    cz: i32,
    radius: i32,
    peak: i32,
}

fn mound_radius(m: &Mound, tier: i32) -> i32 {
    let t = (tier as f32 / m.peak as f32).clamp(0.0, 0.999);
    ((m.radius as f32) * (1.0 - t).sqrt()).round() as i32
}

fn clamp_mound_rect(m: &Mound, r: i32) -> Option<(i32, i32, i32, i32)> {
    let half = PLAYFIELD_HALF_VOXELS;
    let x0 = (m.cx - r).max(-half);
    let z0 = (m.cz - r).max(-half);
    let x1 = (m.cx + r).min(half);
    let z1 = (m.cz + r).min(half);
    if x1 <= x0 || z1 <= z0 {
        None
    } else {
        Some((x0, z0, x1, z1))
    }
}

fn place_mound(world: &mut BrickMap, m: Mound, dirt: u16, grass: u16) {
    // Y slabs of 2: fewer fill calls, still solid-filled columns. Soft falloff
    // ≈ (1 − d²) via concentric rects; grass only on exposed frames / crest.
    const Y_STEP: i32 = 2;
    let mut tier = 0;
    while tier < m.peak {
        let r = mound_radius(&m, tier);
        if r <= 0 {
            break;
        }
        let Some((x0, z0, x1, z1)) = clamp_mound_rect(&m, r) else {
            tier += Y_STEP;
            continue;
        };
        let y0 = tier + 1;
        let y1 = (tier + Y_STEP).min(m.peak) + 1;
        let region = VoxelBox::new(VoxelPos::new(x0, y0, z0), VoxelPos::new(x1, y1, z1));
        world.fill(region, dirt).expect("mound dirt");

        let top_y = y1 - 1;
        let next_tier = tier + Y_STEP;
        let r_inner = if next_tier < m.peak {
            mound_radius(&m, next_tier).max(0)
        } else {
            0
        };
        if r_inner <= 0 {
            let top = VoxelBox::new(
                VoxelPos::new(x0, top_y, z0),
                VoxelPos::new(x1, top_y + 1, z1),
            );
            world.fill(top, grass).expect("mound crest grass");
        } else if let Some((ix0, iz0, ix1, iz1)) = clamp_mound_rect(&m, r_inner) {
            if iz0 > z0 {
                world
                    .fill(
                        VoxelBox::new(
                            VoxelPos::new(x0, top_y, z0),
                            VoxelPos::new(x1, top_y + 1, iz0),
                        ),
                        grass,
                    )
                    .expect("mound grass S");
            }
            if z1 > iz1 {
                world
                    .fill(
                        VoxelBox::new(
                            VoxelPos::new(x0, top_y, iz1),
                            VoxelPos::new(x1, top_y + 1, z1),
                        ),
                        grass,
                    )
                    .expect("mound grass N");
            }
            if ix0 > x0 {
                world
                    .fill(
                        VoxelBox::new(
                            VoxelPos::new(x0, top_y, iz0),
                            VoxelPos::new(ix0, top_y + 1, iz1),
                        ),
                        grass,
                    )
                    .expect("mound grass W");
            }
            if x1 > ix1 {
                world
                    .fill(
                        VoxelBox::new(
                            VoxelPos::new(ix1, top_y, iz0),
                            VoxelPos::new(x1, top_y + 1, iz1),
                        ),
                        grass,
                    )
                    .expect("mound grass E");
            }
        }
        tier += Y_STEP;
    }
}

/// Dirt track that follows the soft-hill surface (not a coplanar brown patch).
fn lay_dirt_track(world: &mut BrickMap, gravel: u16, seed: u64) {
    let offset = if seed == 0 {
        0
    } else {
        ((seed % 40) as i32) - 20
    };
    // Double-rut path from SW toward NE, weaving past spawn (stride 2 for build time).
    for i in (0..520_i32).step_by(2) {
        let t = i as f32 / 520.0;
        let x = -280
            + offset
            + (i as f32 * 1.05) as i32
            + ((t * std::f32::consts::PI).sin() * 18.0) as i32;
        let z = -300 + (i as f32 * 1.15) as i32 + ((t * 2.1).cos() * 22.0) as i32;
        for rut in [-2_i32, 2] {
            stamp_track_column(world, x + rut, z, gravel);
            stamp_track_column(world, x + rut + 1, z, gravel);
        }
        stamp_track_column(world, x, z, gravel);
    }
    // Seed-0 decorative gravel pad (bulk fill on the flat pad — fast path).
    if seed == 0 {
        world
            .fill(
                VoxelBox::from_min_size(VoxelPos::new(-40, 0, 30), [24, 1, 20]),
                gravel,
            )
            .expect("gravel pad");
    }
}

fn stamp_track_column(world: &mut BrickMap, x: i32, z: i32, gravel: u16) {
    let half = PLAYFIELD_HALF_VOXELS;
    if x < -half || x >= half || z < -half || z >= half {
        return;
    }
    let Some(y) = world.max_solid_y(x, z) else {
        return;
    };
    world.set(VoxelPos::new(x, y, z), gravel);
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
            VoxelBox::from_min_size(VoxelPos::new(200, 1, -160), [4, 40, 280]),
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
