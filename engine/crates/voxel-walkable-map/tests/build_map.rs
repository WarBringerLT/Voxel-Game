//! WP-C06 acceptance: timing, spawn, landmarks, block variety.

use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{AIR, BrickMap, VoxelPos};
use voxel_walkable_map::{
    MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, PLAYFIELD_HALF_VOXELS, STOCK_MAP_ID, build_walkable_map,
};

#[test]
fn stock_map_id_is_not_homestead() {
    let map = build_walkable_map(0);
    assert_eq!(map.meta.stock_map_id, STOCK_MAP_ID);
    assert_ne!(map.meta.stock_map_id, "homestead_01");
}

#[test]
fn build_under_time_budget() {
    let start = Instant::now();
    let _ = build_walkable_map(0);
    assert!(
        start.elapsed() < Duration::from_millis(200),
        "debug build took {:?}",
        start.elapsed()
    );
}

#[test]
fn spawn_air_with_solid_underfoot() {
    let map = build_walkable_map(0);
    let l = map.meta.landmarks;
    assert_eq!(map.world.get(l.spawn_air), AIR);
    assert!(map.world.is_solid_at(l.spawn_solid_under));
    assert_ne!(map.world.get(l.spawn_solid_under), AIR);
}

#[test]
fn landmarks_cover_required_features() {
    let table = BlockTable::builtin();
    let stone = table.by_name("stone").unwrap().id;
    let marker = table.by_name("marker_yellow").unwrap().id;
    let grass = table.by_name("grass_top").unwrap().id;

    let map = build_walkable_map(0);
    let w = &map.world;
    let l = map.meta.landmarks;

    assert_eq!(w.get(l.wall_stone), stone);
    assert_eq!(w.get(l.overhang_solid), stone);
    assert_eq!(w.get(l.overhang_air_below), AIR);
    assert_eq!(w.get(l.stair_top), grass);
    assert_eq!(w.get(l.hill_crest), grass);
    assert!(w.is_solid_at(l.wall_stone));

    // Marker blocks (stair top post + hill crest marker placed in generator).
    assert_eq!(w.get(VoxelPos::new(-55, 14, base_z_top())), marker);
    assert!(w.get(l.spawn_solid_under) == grass || w.get(l.spawn_solid_under) != AIR);
}

fn base_z_top() -> i32 {
    -40 + 12 * 3 - 1
}

#[test]
fn uses_at_least_three_block_types() {
    let table = BlockTable::builtin();
    let map = build_walkable_map(0);
    let dirt = table.by_name("dirt").unwrap().id;
    let grass = table.by_name("grass_top").unwrap().id;
    let stone = table.by_name("stone").unwrap().id;

    let mut seen = [false; 4];
    probe_type(&map.world, VoxelPos::new(0, -1, 0), dirt, &mut seen, 0);
    probe_type(
        &map.world,
        map.meta.landmarks.spawn_solid_under,
        grass,
        &mut seen,
        1,
    );
    probe_type(
        &map.world,
        map.meta.landmarks.wall_stone,
        stone,
        &mut seen,
        2,
    );
    probe_type(
        &map.world,
        VoxelPos::new(-20, 0, 15),
        table.by_name("gravel").unwrap().id,
        &mut seen,
        3,
    );
    assert!(
        seen.iter().all(|&b| b),
        "expected dirt, grass, stone, gravel"
    );
}

fn probe_type(map: &BrickMap, pos: VoxelPos, id: u16, seen: &mut [bool; 4], idx: usize) {
    assert_eq!(map.get(pos), id);
    seen[idx] = true;
}

#[test]
fn bounds_match_constants() {
    let map = build_walkable_map(0);
    assert_eq!(map.meta.bounds.min.x, MAP_BOUNDS_MIN[0]);
    assert_eq!(map.meta.bounds.max.x, MAP_BOUNDS_MAX[0]);
    assert_eq!(PLAYFIELD_HALF_VOXELS, 192);
}

#[test]
fn deterministic_seed_only_moves_gravel() {
    let table = BlockTable::builtin();
    let gravel = table.by_name("gravel").unwrap().id;
    let grass = table.by_name("grass_top").unwrap().id;

    let a = build_walkable_map(0);
    let b = build_walkable_map(0);
    assert_eq!(a.world.brick_count(), b.world.brick_count());

    let seeded = build_walkable_map(99);
    let probe = VoxelPos::new(-30, 0, 10);
    assert_eq!(a.world.get(probe), gravel);
    assert_eq!(seeded.world.get(probe), grass);
    assert_eq!(
        a.world.get(a.meta.landmarks.wall_stone),
        seeded.world.get(seeded.meta.landmarks.wall_stone)
    );
}

#[test]
#[ignore = "manual timing sample; run with --release --ignored"]
fn release_build_timing_sample() {
    let start = Instant::now();
    let map = build_walkable_map(0);
    let elapsed = start.elapsed();
    eprintln!(
        "release build: {:?}, bricks={}",
        elapsed,
        map.world.brick_count()
    );
}
