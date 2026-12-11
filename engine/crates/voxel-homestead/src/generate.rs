//! Terrain and landmark placement for [`crate::STOCK_MAP_ID`].
//!
//! Coordinates are authored in **metres** (origin = map centre, +X east, +Z
//! north) then converted to voxel cells via [`meters_to_voxels`]. Layout follows
//! map-v1 SE campus (house + one barn) with the A★ props called out in
//! STAGE1_ASTAR_HANDOFF §4.

use voxel_blocks::BlockTable;
use voxel_bricks::{
    AIR, BrickMap, SolidTable, VoxelBox, VoxelPos, meters_to_voxels, voxels_to_meters,
};

use crate::{ENVELOPE_HALF_METERS, STOCK_CONTENT_VERSION, STOCK_MAP_ID};

/// World volume plus metadata for stock load / Stage 2 New Game.
#[derive(Debug, Clone)]
pub struct HomesteadMap {
    pub world: BrickMap,
    pub meta: HomesteadMeta,
}

/// Envelope, residency, spawn, and landmark probes.
#[derive(Debug, Clone, PartialEq)]
pub struct HomesteadMeta {
    pub stock_map_id: &'static str,
    pub content_version: u32,
    /// Half-extent on X/Z in metres (full playable = `2 ×` this).
    pub envelope_half_meters: f32,
    /// Axis-aligned Stage 1 resident campus window (metres).
    pub residency: ResidencyWindow,
    pub spawn: SpawnPose,
    pub landmarks: Landmarks,
}

/// Inclusive-min / exclusive-max residency AABB in **metres** (XZ), plus Y band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResidencyWindow {
    pub min_xz_m: [f32; 2],
    pub max_xz_m: [f32; 2],
    pub min_y_m: f32,
    pub max_y_m: f32,
}

/// Player start: feet on the top face of the surface voxel, facing +Z north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnPose {
    /// Capsule / feet origin in **voxel units**.
    pub position_voxels: [f32; 3],
    /// Yaw about +Y; `0` = look toward +Z (field / silo).
    pub yaw_radians: f32,
}

/// Integer voxels tests (and later G*) can probe for each authored feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landmarks {
    pub spawn_air: VoxelPos,
    pub spawn_solid_under: VoxelPos,
    pub house_wall: VoxelPos,
    pub house_roof: VoxelPos,
    pub barn_wall: VoxelPos,
    pub barn_roof: VoxelPos,
    pub field_grass: VoxelPos,
    pub bunker_wall: VoxelPos,
    pub bunker_interior_air: VoxelPos,
    pub dump_apron: VoxelPos,
    pub mower_pad: VoxelPos,
    pub asphalt_stub: VoxelPos,
    pub hill_crest: VoxelPos,
}

/// Builds the Stage 1 `homestead_01` fixture (SE+N campus residency only).
pub fn build_homestead_01() -> HomesteadMap {
    let table = BlockTable::builtin();
    let dirt = table.by_name("dirt").expect("dirt").id;
    let grass = table.by_name("grass_top").expect("grass_top").id;
    let house = table.by_name("house_cream").expect("house_cream").id;
    let roof = table.by_name("roof_tile_red").expect("roof_tile_red").id;
    let barn = table.by_name("barn_plank").expect("barn_plank").id;
    let asphalt = table.by_name("asphalt").expect("asphalt").id;
    let concrete = table.by_name("concrete_silo").expect("concrete_silo").id;
    let metal = table.by_name("metal_gray").expect("metal_gray").id;
    let gravel = table.by_name("gravel").expect("gravel").id;

    let solid = SolidTable::from_block_table(table);
    let mut world = BrickMap::with_solid(solid);

    // --- Layout (metres, absolute). SE campus, origin = map centre. ---
    const HOUSE_X0: f32 = 502.0;
    const HOUSE_Z0: f32 = -528.0;
    const HOUSE_W: f32 = 10.0;
    const HOUSE_D: f32 = 10.0;

    const BARN_X0: f32 = 518.0;
    const BARN_Z0: f32 = -526.0;
    const BARN_W: f32 = 16.0;
    const BARN_D: f32 = 12.0;

    // Compact Stage 1 campus: enough for A★ landmarks without filling a 256 m window.
    const FIELD_X0: f32 = 472.0;
    const FIELD_Z0: f32 = -502.0;
    const FIELD_W: f32 = 32.0;
    const FIELD_D: f32 = 18.0;

    const SILO_X0: f32 = 480.0;
    const SILO_Z0: f32 = -470.0;
    const SILO_W: f32 = 20.0;
    const SILO_D: f32 = 8.0;

    const MOWER_X0: f32 = 492.0;
    const MOWER_Z0: f32 = -516.0;
    const MOWER_W: f32 = 8.0;
    const MOWER_D: f32 = 6.0;

    fill_ground_rect(
        &mut world,
        GroundRect {
            x0_m: 492.0,
            z0_m: -530.0,
            w_m: 40.0,
            d_m: 18.0,
            surface_y: 0,
        },
        dirt,
        gravel,
    );

    fill_ground_rect(
        &mut world,
        GroundRect {
            x0_m: FIELD_X0,
            z0_m: FIELD_Z0,
            w_m: FIELD_W,
            d_m: FIELD_D,
            surface_y: 0,
        },
        dirt,
        grass,
    );

    for tier in 0..3_i32 {
        let rise = tier + 1;
        let inset = tier as f32 * 2.5;
        fill_ground_rect(
            &mut world,
            GroundRect {
                x0_m: 474.0 + inset,
                z0_m: -458.0 + inset,
                w_m: 24.0 - inset * 2.0,
                d_m: 10.0 - inset,
                surface_y: rise,
            },
            dirt,
            grass,
        );
    }

    place_house(
        &mut world,
        Footprint {
            x0_m: HOUSE_X0,
            z0_m: HOUSE_Z0,
            w_m: HOUSE_W,
            d_m: HOUSE_D,
        },
        house,
        roof,
    );
    place_barn(
        &mut world,
        Footprint {
            x0_m: BARN_X0,
            z0_m: BARN_Z0,
            w_m: BARN_W,
            d_m: BARN_D,
        },
        barn,
        roof,
    );
    place_mower_pad(
        &mut world,
        Footprint {
            x0_m: MOWER_X0,
            z0_m: MOWER_Z0,
            w_m: MOWER_W,
            d_m: MOWER_D,
        },
        metal,
    );
    place_bunker_silo(
        &mut world,
        Footprint {
            x0_m: SILO_X0,
            z0_m: SILO_Z0,
            w_m: SILO_W,
            d_m: SILO_D,
        },
        concrete,
        asphalt,
    );
    place_asphalt_stub(&mut world, asphalt);

    let spawn_x_m = HOUSE_X0 + HOUSE_W * 0.5;
    let spawn_z_m = HOUSE_Z0 + HOUSE_D + 1.5;
    let spawn_vx = m(spawn_x_m);
    let spawn_vz = m(spawn_z_m);
    let surface_y = 0;
    let spawn = SpawnPose {
        position_voxels: [
            spawn_vx as f32 + 0.5,
            (surface_y + 1) as f32,
            spawn_vz as f32 + 0.5,
        ],
        yaw_radians: 0.0,
    };

    let landmarks = Landmarks {
        spawn_air: VoxelPos::new(spawn_vx, surface_y + 1, spawn_vz),
        spawn_solid_under: VoxelPos::new(spawn_vx, surface_y, spawn_vz),
        house_wall: VoxelPos::new(m(HOUSE_X0), 2, m(HOUSE_Z0 + HOUSE_D * 0.5)),
        house_roof: VoxelPos::new(
            m(HOUSE_X0 + HOUSE_W * 0.5),
            2 + m(2.0).max(16) + m(0.4),
            m(HOUSE_Z0 + HOUSE_D * 0.5),
        ),
        barn_wall: VoxelPos::new(m(BARN_X0), 2, m(BARN_Z0 + 2.0)),
        barn_roof: VoxelPos::new(
            m(BARN_X0 + BARN_W * 0.5),
            2 + m(2.4).max(16) + m(0.5),
            m(BARN_Z0 + BARN_D * 0.5),
        ),
        field_grass: VoxelPos::new(m(FIELD_X0 + FIELD_W * 0.5), 0, m(FIELD_Z0 + FIELD_D * 0.5)),
        bunker_wall: VoxelPos::new(m(SILO_X0), 2, m(SILO_Z0 + SILO_D * 0.5)),
        bunker_interior_air: VoxelPos::new(m(SILO_X0 + SILO_W * 0.5), 2, m(SILO_Z0 + SILO_D * 0.5)),
        dump_apron: VoxelPos::new(m(SILO_X0 + SILO_W * 0.5), 0, m(SILO_Z0 - 3.0)),
        mower_pad: VoxelPos::new(m(MOWER_X0 + MOWER_W * 0.5), 0, m(MOWER_Z0 + MOWER_D * 0.5)),
        asphalt_stub: VoxelPos::new(m(460.0), 0, m(-538.0)),
        hill_crest: VoxelPos::new(m(486.0), 3, m(-450.0)),
    };

    let residency = ResidencyWindow {
        min_xz_m: [430.0, -555.0],
        max_xz_m: [545.0, -430.0],
        min_y_m: voxels_to_meters(-2.0),
        max_y_m: 8.0,
    };

    HomesteadMap {
        world,
        meta: HomesteadMeta {
            stock_map_id: STOCK_MAP_ID,
            content_version: STOCK_CONTENT_VERSION,
            envelope_half_meters: ENVELOPE_HALF_METERS,
            residency,
            spawn,
            landmarks,
        },
    }
}

fn m(meters: f32) -> i32 {
    meters_to_voxels(meters).round() as i32
}

struct GroundRect {
    x0_m: f32,
    z0_m: f32,
    w_m: f32,
    d_m: f32,
    surface_y: i32,
}

struct Footprint {
    x0_m: f32,
    z0_m: f32,
    w_m: f32,
    d_m: f32,
}

fn fill_ground_rect(world: &mut BrickMap, rect: GroundRect, dirt: u16, surface: u16) {
    let x0 = m(rect.x0_m);
    let z0 = m(rect.z0_m);
    let sx = (m(rect.x0_m + rect.w_m) - x0).max(1);
    let sz = (m(rect.z0_m + rect.d_m) - z0).max(1);
    let surface_y = rect.surface_y;

    if surface_y > 0 {
        world
            .fill(
                VoxelBox::from_min_size(VoxelPos::new(x0, 0, z0), [sx, surface_y, sz]),
                dirt,
            )
            .expect("hill core");
    } else {
        world
            .fill(
                VoxelBox::from_min_size(VoxelPos::new(x0, -1, z0), [sx, 1, sz]),
                dirt,
            )
            .expect("ground dirt");
    }
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(x0, surface_y, z0), [sx, 1, sz]),
            surface,
        )
        .expect("ground surface");
}

fn place_house(world: &mut BrickMap, fp: Footprint, wall: u16, roof: u16) {
    let x0 = m(fp.x0_m);
    let z0 = m(fp.z0_m);
    let x1 = m(fp.x0_m + fp.w_m);
    let z1 = m(fp.z0_m + fp.d_m);
    let wall_h = m(2.0).max(16);
    let thick = 4;

    world
        .fill(
            VoxelBox::new(VoxelPos::new(x0, 1, z0), VoxelPos::new(x1, 2, z1)),
            wall,
        )
        .expect("house floor");

    fill_wall_x(
        world,
        WallX {
            x0,
            x1,
            y0: 2,
            y1: 2 + wall_h,
            z0,
            thick,
        },
        wall,
    );
    fill_wall_x(
        world,
        WallX {
            x0,
            x1,
            y0: 2,
            y1: 2 + wall_h,
            z0: z1 - thick,
            thick,
        },
        wall,
    );
    fill_wall_z(
        world,
        WallZ {
            z0,
            z1,
            y0: 2,
            y1: 2 + wall_h,
            x0,
            thick,
        },
        wall,
    );
    fill_wall_z(
        world,
        WallZ {
            z0,
            z1,
            y0: 2,
            y1: 2 + wall_h,
            x0: x1 - thick,
            thick,
        },
        wall,
    );

    let door_x0 = m(fp.x0_m + fp.w_m * 0.5 - 0.6);
    let door_x1 = m(fp.x0_m + fp.w_m * 0.5 + 0.6);
    world
        .fill(
            VoxelBox::new(
                VoxelPos::new(door_x0, 2, z1 - thick),
                VoxelPos::new(door_x1, 2 + m(1.8), z1),
            ),
            AIR,
        )
        .expect("house door");

    place_gable_roof(
        world,
        RoofSpec {
            x0,
            x1,
            z0,
            z1,
            ridge_y: 2 + wall_h,
            thick,
            rise: m(0.8).max(8),
        },
        roof,
    );
}

fn place_barn(world: &mut BrickMap, fp: Footprint, wall: u16, roof: u16) {
    let x0 = m(fp.x0_m);
    let z0 = m(fp.z0_m);
    let x1 = m(fp.x0_m + fp.w_m);
    let z1 = m(fp.z0_m + fp.d_m);
    let wall_h = m(2.4).max(16);
    let thick = 4;

    world
        .fill(
            VoxelBox::new(VoxelPos::new(x0, 1, z0), VoxelPos::new(x1, 2, z1)),
            wall,
        )
        .expect("barn floor");

    fill_wall_x(
        world,
        WallX {
            x0,
            x1,
            y0: 2,
            y1: 2 + wall_h,
            z0,
            thick,
        },
        wall,
    );
    fill_wall_x(
        world,
        WallX {
            x0,
            x1,
            y0: 2,
            y1: 2 + wall_h,
            z0: z1 - thick,
            thick,
        },
        wall,
    );
    fill_wall_z(
        world,
        WallZ {
            z0,
            z1,
            y0: 2,
            y1: 2 + wall_h,
            x0,
            thick,
        },
        wall,
    );
    fill_wall_z(
        world,
        WallZ {
            z0,
            z1,
            y0: 2,
            y1: 2 + wall_h,
            x0: x1 - thick,
            thick,
        },
        wall,
    );

    let door_z0 = m(fp.z0_m + fp.d_m * 0.5 - 1.2);
    let door_z1 = m(fp.z0_m + fp.d_m * 0.5 + 1.2);
    world
        .fill(
            VoxelBox::new(
                VoxelPos::new(x0, 2, door_z0),
                VoxelPos::new(x0 + thick, 2 + m(2.0), door_z1),
            ),
            AIR,
        )
        .expect("barn door");

    place_gable_roof(
        world,
        RoofSpec {
            x0,
            x1,
            z0,
            z1,
            ridge_y: 2 + wall_h,
            thick,
            rise: m(1.0).max(8),
        },
        roof,
    );
}

fn place_mower_pad(world: &mut BrickMap, fp: Footprint, pad: u16) {
    let x0 = m(fp.x0_m);
    let z0 = m(fp.z0_m);
    let sx = (m(fp.x0_m + fp.w_m) - x0).max(1);
    let sz = (m(fp.z0_m + fp.d_m) - z0).max(1);
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(x0, 0, z0), [sx, 1, sz]),
            pad,
        )
        .expect("mower pad");
}

fn place_bunker_silo(world: &mut BrickMap, fp: Footprint, concrete: u16, apron: u16) {
    let x0 = m(fp.x0_m);
    let z0 = m(fp.z0_m);
    let x1 = m(fp.x0_m + fp.w_m);
    let z1 = m(fp.z0_m + fp.d_m);
    let wall_h = m(2.0).max(8);
    let thick = 6;

    world
        .fill(
            VoxelBox::new(VoxelPos::new(x0, 0, z0), VoxelPos::new(x1, 1, z1)),
            concrete,
        )
        .expect("silo floor");

    fill_wall_x(
        world,
        WallX {
            x0,
            x1,
            y0: 1,
            y1: 1 + wall_h,
            z0: z1 - thick,
            thick,
        },
        concrete,
    );
    fill_wall_z(
        world,
        WallZ {
            z0,
            z1,
            y0: 1,
            y1: 1 + wall_h,
            x0,
            thick,
        },
        concrete,
    );
    fill_wall_z(
        world,
        WallZ {
            z0,
            z1,
            y0: 1,
            y1: 1 + wall_h,
            x0: x1 - thick,
            thick,
        },
        concrete,
    );

    let apron_z0 = m(fp.z0_m - 6.0);
    let apron_x0 = m(fp.x0_m + 4.0);
    let apron_x1 = m(fp.x0_m + fp.w_m - 4.0);
    world
        .fill(
            VoxelBox::new(
                VoxelPos::new(apron_x0, 0, apron_z0),
                VoxelPos::new(apron_x1, 1, z0),
            ),
            apron,
        )
        .expect("dump apron");
}

fn place_asphalt_stub(world: &mut BrickMap, asphalt: u16) {
    let road_w = m(4.0).max(8);
    let pads_m: [[f32; 2]; 8] = [
        [500.0, -522.0],
        [492.0, -525.0],
        [484.0, -528.0],
        [476.0, -531.0],
        [468.0, -534.0],
        [460.0, -538.0],
        [452.0, -542.0],
        [444.0, -546.0],
    ];
    for &[x_m, z_m] in &pads_m {
        let x = m(x_m) - road_w / 2;
        let z = m(z_m) - road_w / 2;
        world
            .fill(
                VoxelBox::from_min_size(VoxelPos::new(x, 0, z), [road_w, 1, road_w]),
                asphalt,
            )
            .expect("asphalt stub pad");
    }
}

struct RoofSpec {
    x0: i32,
    x1: i32,
    z0: i32,
    z1: i32,
    ridge_y: i32,
    thick: i32,
    rise: i32,
}

fn place_gable_roof(world: &mut BrickMap, spec: RoofSpec, roof: u16) {
    let mid_z = (spec.z0 + spec.z1) / 2;
    let half = ((spec.z1 - spec.z0) / 2).max(1);
    let mut z = spec.z0;
    while z < spec.z1 {
        let dist = (z - mid_z).unsigned_abs() as i32;
        let h = (spec.rise * (half - dist).max(0) / half).max(1);
        let mut z_end = z + 1;
        while z_end < spec.z1 {
            let d2 = (z_end - mid_z).unsigned_abs() as i32;
            let h2 = (spec.rise * (half - d2).max(0) / half).max(1);
            if h2 != h {
                break;
            }
            z_end += 1;
        }
        world
            .fill(
                VoxelBox::new(
                    VoxelPos::new(spec.x0 - spec.thick, spec.ridge_y, z),
                    VoxelPos::new(spec.x1 + spec.thick, spec.ridge_y + h, z_end),
                ),
                roof,
            )
            .expect("gable roof span");
        z = z_end;
    }
}

struct WallX {
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    z0: i32,
    thick: i32,
}

struct WallZ {
    z0: i32,
    z1: i32,
    y0: i32,
    y1: i32,
    x0: i32,
    thick: i32,
}

fn fill_wall_x(world: &mut BrickMap, wall: WallX, id: u16) {
    world
        .fill(
            VoxelBox::new(
                VoxelPos::new(wall.x0, wall.y0, wall.z0),
                VoxelPos::new(wall.x1, wall.y1, wall.z0 + wall.thick),
            ),
            id,
        )
        .expect("wall x");
}

fn fill_wall_z(world: &mut BrickMap, wall: WallZ, id: u16) {
    world
        .fill(
            VoxelBox::new(
                VoxelPos::new(wall.x0, wall.y0, wall.z0),
                VoxelPos::new(wall.x0 + wall.thick, wall.y1, wall.z1),
            ),
            id,
        )
        .expect("wall z");
}
