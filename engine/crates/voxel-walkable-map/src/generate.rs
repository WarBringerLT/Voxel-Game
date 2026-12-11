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

/// Builds the walkable test map. `seed` only toggles a gravel patch layout.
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

    lay_ground(&mut world, bounds, dirt, grass);
    lay_gravel_patch(&mut world, gravel, seed);
    build_terraced_hill(&mut world, dirt, grass, stone);
    build_staircase(&mut world, dirt, grass, stone, marker);
    build_stone_wall(&mut world, stone);
    build_overhang(&mut world, stone);

    let spawn = SpawnPose {
        position_voxels: [0.0, 1.0, -20.0],
        yaw_radians: 0.0,
    };

    let landmarks = Landmarks {
        spawn_air: VoxelPos::new(0, 1, -20),
        spawn_solid_under: VoxelPos::new(0, 0, -20),
        stair_top: VoxelPos::new(-55, 13, -7),
        hill_crest: VoxelPos::new(120, 11, 100),
        wall_stone: VoxelPos::new(100, 4, 0),
        overhang_solid: VoxelPos::new(-120, 10, 80),
        overhang_air_below: VoxelPos::new(-120, 8, 80),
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

fn lay_ground(world: &mut BrickMap, bounds: VoxelBox, dirt: u16, grass: u16) {
    let underground = VoxelBox::new(
        VoxelPos::new(bounds.min.x, bounds.min.y, bounds.min.z),
        VoxelPos::new(bounds.max.x, 0, bounds.max.z),
    );
    let surface = VoxelBox::new(
        VoxelPos::new(bounds.min.x, 0, bounds.min.z),
        VoxelPos::new(bounds.max.x, 1, bounds.max.z),
    );
    world
        .fill(underground, dirt)
        .expect("ground dirt fits budget");
    world
        .fill(surface, grass)
        .expect("ground grass fits budget");
}

fn lay_gravel_patch(world: &mut BrickMap, gravel: u16, seed: u64) {
    let offset = if seed == 0 { 0 } else { (seed % 24) as i32 };
    let patch = VoxelBox::from_min_size(VoxelPos::new(-30 + offset, 0, 10), [20, 1, 16]);
    world.fill(patch, gravel).expect("gravel patch");
}

fn build_terraced_hill(world: &mut BrickMap, dirt: u16, grass: u16, stone: u16) {
    // Six east-facing terraces in the +X / +Z quadrant (slope + hill).
    for tier in 0..6_i32 {
        let rise = tier * 2;
        let inset = tier * 14;
        let box_min = VoxelPos::new(40 + inset, 1, 40 + tier * 8);
        let size = [PLAYFIELD_HALF_VOXELS - box_min.x, rise + 1, 120 - tier * 10];
        if size[0] <= 0 || size[2] <= 0 {
            continue;
        }
        world
            .fill(VoxelBox::from_min_size(box_min, size), dirt)
            .expect("hill dirt");
        let top = VoxelBox::from_min_size(
            VoxelPos::new(box_min.x, rise + 1, box_min.z),
            [size[0], 1, size[2]],
        );
        world.fill(top, grass).expect("hill grass");
    }
    // Exposed stone band on the cliff face.
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(95, 1, 70), [6, 10, 40]),
            stone,
        )
        .expect("hill stone face");
}

fn build_staircase(world: &mut BrickMap, dirt: u16, grass: u16, stone: u16, marker: u16) {
    let base_x = -60;
    let base_z = -40;
    let step_depth = 3;
    let step_width = 10;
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
        // Stone riser on the south face (1-cube steps).
        world.set(VoxelPos::new(base_x + step_width / 2, y, z0 - 1), stone);
    }
    world.set(
        VoxelPos::new(base_x + step_width / 2, 14, base_z + 12 * step_depth - 1),
        marker,
    );
}

fn build_stone_wall(world: &mut BrickMap, stone: u16) {
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(100, 1, -80), [4, 8, 160]),
            stone,
        )
        .expect("wall");
}

fn build_overhang(world: &mut BrickMap, stone: u16) {
    // Pillar and ceiling slab — air pocket remains below the lip.
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(-125, 1, 76), [4, 10, 4]),
            stone,
        )
        .expect("overhang pillar");
    world
        .fill(
            VoxelBox::from_min_size(VoxelPos::new(-140, 10, 72), [28, 2, 20]),
            stone,
        )
        .expect("overhang ceiling");
}

/// Metres along X/Z for [`PLAYFIELD_HALF_VOXELS`].
pub const PLAYFIELD_HALF_METERS: f32 = PLAYFIELD_HALF_VOXELS as f32 * voxel_bricks::VOXEL_SIZE_M;
