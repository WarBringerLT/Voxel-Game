//! WP-C02 acceptance: stock id load, envelope, spawn, landmarks.

use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{AIR, meters_to_voxels, voxels_to_meters};
use voxel_homestead::{
    ENVELOPE_HALF_METERS, STOCK_CONTENT_VERSION, STOCK_MAP_ID, StockMapError, build_homestead_01,
    load_stock_map,
};

#[test]
fn load_by_stock_id_homestead_01() {
    let map = load_stock_map(STOCK_MAP_ID).expect("homestead_01");
    assert_eq!(map.meta.stock_map_id, STOCK_MAP_ID);
    assert_eq!(map.meta.content_version, STOCK_CONTENT_VERSION);
    assert_eq!(map.meta.envelope_half_meters, ENVELOPE_HALF_METERS);
    assert_eq!(ENVELOPE_HALF_METERS * 2.0, 1280.0);
}

#[test]
fn unknown_stock_id_rejected() {
    let err = load_stock_map("walkable_test_01").unwrap_err();
    assert_eq!(
        err,
        StockMapError::UnknownStockMap {
            id: "walkable_test_01".into()
        }
    );
}

#[test]
fn envelope_contract_unchanged() {
    let map = build_homestead_01();
    assert_eq!(map.meta.envelope_half_meters, 640.0);
    // Residency is a SE+N campus window, not the full 1280² fill.
    let r = map.meta.residency;
    let span_x = r.max_xz_m[0] - r.min_xz_m[0];
    let span_z = r.max_xz_m[1] - r.min_xz_m[1];
    assert!(
        span_x > 100.0 && span_x < 400.0,
        "residency x span {span_x}"
    );
    assert!(
        span_z > 100.0 && span_z < 400.0,
        "residency z span {span_z}"
    );
    assert!(r.min_xz_m[0] > 0.0, "campus stays in +X (east/SE)");
    assert!(
        r.max_xz_m[1] < 0.0,
        "campus stays in −Z (south/SE) plus N window"
    );
}

#[test]
fn spawn_air_with_solid_underfoot() {
    let map = build_homestead_01();
    let l = map.meta.landmarks;
    assert_eq!(map.world.get(l.spawn_air), AIR);
    assert!(map.world.is_solid_at(l.spawn_solid_under));
    assert_ne!(map.world.get(l.spawn_solid_under), AIR);

    let [sx, sy, sz] = map.meta.spawn.position_voxels;
    assert!((sy - (l.spawn_solid_under.y as f32 + 1.0)).abs() < 0.01);
    assert!((sx - (l.spawn_air.x as f32 + 0.5)).abs() < 0.01);
    assert!((sz - (l.spawn_air.z as f32 + 0.5)).abs() < 0.01);
    assert_eq!(map.meta.spawn.yaw_radians, 0.0);
}

#[test]
fn landmarks_cover_required_features() {
    let table = BlockTable::builtin();
    let house = table.by_name("house_cream").unwrap().id;
    let roof = table.by_name("roof_tile_red").unwrap().id;
    let barn = table.by_name("barn_plank").unwrap().id;
    let grass = table.by_name("grass_top").unwrap().id;
    let concrete = table.by_name("concrete_silo").unwrap().id;
    let asphalt = table.by_name("asphalt").unwrap().id;
    let metal = table.by_name("metal_gray").unwrap().id;

    let map = build_homestead_01();
    let w = &map.world;
    let l = map.meta.landmarks;

    assert_eq!(w.get(l.house_wall), house);
    assert_eq!(w.get(l.house_roof), roof);
    assert_eq!(w.get(l.barn_wall), barn);
    assert_eq!(w.get(l.barn_roof), roof);
    assert_eq!(w.get(l.field_grass), grass);
    assert_eq!(w.get(l.bunker_wall), concrete);
    assert_eq!(w.get(l.bunker_interior_air), AIR);
    assert_eq!(w.get(l.dump_apron), asphalt);
    assert_eq!(w.get(l.mower_pad), metal);
    assert_eq!(w.get(l.asphalt_stub), asphalt);
    assert!(w.is_solid_at(l.hill_crest));

    // SE campus: house/barn east of map centre, south of field/silo.
    assert!(l.house_wall.x > 0 && l.barn_wall.x > l.house_wall.x);
    assert!(l.field_grass.z > l.house_wall.z);
    assert!(l.bunker_wall.z > l.field_grass.z);
    assert!(l.asphalt_stub.x < l.house_wall.x);
    assert!(l.asphalt_stub.z < l.mower_pad.z || l.asphalt_stub.x < l.mower_pad.x);
}

#[test]
fn residency_contains_landmarks_in_meters() {
    let map = build_homestead_01();
    let r = map.meta.residency;
    let l = map.meta.landmarks;
    for (label, pos) in [
        ("house", l.house_wall),
        ("barn", l.barn_wall),
        ("field", l.field_grass),
        ("silo", l.bunker_wall),
        ("mower", l.mower_pad),
        ("asphalt", l.asphalt_stub),
        ("hill", l.hill_crest),
        ("spawn", l.spawn_solid_under),
    ] {
        let x_m = voxels_to_meters(pos.x as f32);
        let z_m = voxels_to_meters(pos.z as f32);
        assert!(
            x_m >= r.min_xz_m[0] && x_m < r.max_xz_m[0],
            "{label} x {x_m} outside residency"
        );
        assert!(
            z_m >= r.min_xz_m[1] && z_m < r.max_xz_m[1],
            "{label} z {z_m} outside residency"
        );
    }
}

#[test]
fn build_under_time_budget() {
    // Debug fills of inch-scale campus pads are heavy; CI runners need headroom.
    // Release timing is sampled separately via `release_build_timing_sample`.
    let start = Instant::now();
    let map = build_homestead_01();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(20),
        "debug build took {:?}, bricks={}",
        elapsed,
        map.world.brick_count()
    );
    assert!(map.world.brick_count() > 1_000);
    assert!(
        map.world.brick_count() < 80_000,
        "fixture denser than Stage 1 campus budget: {}",
        map.world.brick_count()
    );
}

#[test]
fn meter_voxel_roundtrip_helpers_match_engine() {
    assert!((meters_to_voxels(1.0) - (1.0 / 0.0254)).abs() < 1e-4);
    assert!((voxels_to_meters(meters_to_voxels(640.0)) - 640.0).abs() < 1e-3);
}

#[test]
#[ignore = "manual timing sample; run with --release --ignored"]
fn release_build_timing_sample() {
    let start = Instant::now();
    let map = build_homestead_01();
    eprintln!(
        "release homestead_01: {:?}, bricks={}",
        start.elapsed(),
        map.world.brick_count()
    );
}
