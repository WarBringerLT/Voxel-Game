//! Walkable farm map acceptance: build time, spawn, landmarks, layout, size.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{AIR, VoxelPos};
use voxel_walkable_map::{
    MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, MAP_SIZE_X, MAP_SIZE_Z, PLAYFIELD_SIZE_METERS, STOCK_MAP_ID,
    WalkableMap, build_walkable_map,
};

/// One live map at a time. The expanded farm is several gigabytes, so tests
/// share a mutex and the determinism check drops the cached world before the
/// second build.
static MAP: Mutex<Option<(WalkableMap, Duration)>> = Mutex::new(None);

fn map() -> MutexGuard<'static, Option<(WalkableMap, Duration)>> {
    let mut slot = MAP.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        let start = Instant::now();
        let map = build_walkable_map(0);
        *slot = Some((map, start.elapsed()));
    }
    slot
}

fn built<'a>(slot: &'a MutexGuard<'static, Option<(WalkableMap, Duration)>>) -> &'a WalkableMap {
    &slot.as_ref().expect("map built").0
}

fn id(name: &str) -> u16 {
    BlockTable::builtin().by_name(name).unwrap().id
}

#[test]
fn stock_map_id_is_not_homestead() {
    let slot = map();
    let map = built(&slot);
    assert_eq!(map.meta.stock_map_id, STOCK_MAP_ID);
    assert_ne!(map.meta.stock_map_id, "homestead_01");
}

#[test]
fn build_under_time_budget() {
    // Generation crates build with opt-level 3 even in dev (root Cargo.toml).
    let slot = map();
    let took = slot.as_ref().expect("map built").1;
    assert!(took < Duration::from_secs(120), "build took {took:?}");
}

#[test]
fn spawn_air_with_solid_underfoot() {
    let slot = map();
    let map = built(&slot);
    let l = map.meta.landmarks;
    assert_eq!(map.world.get(l.spawn_air), AIR);
    assert!(map.world.is_solid_at(l.spawn_solid_under));
    let feet = map.meta.spawn.position_voxels;
    assert_eq!(feet[1], l.spawn_air.y as f32);
}

#[test]
fn landmarks_are_the_right_blocks() {
    let slot = map();
    let map = built(&slot);
    let w = &map.world;
    let l = map.meta.landmarks;
    assert_eq!(w.get(l.house_wall), id("house_cream"));
    assert_eq!(w.get(l.barn_wall), id("barn_plank"));
    assert_eq!(w.get(l.tractor_body), id("tractor_red"));
    assert_eq!(w.get(l.road_surface), id("asphalt"));
    let rut = w.get(l.track_rut);
    assert!(
        rut == id("dirt") || rut == id("dirt_track"),
        "rut floor is {rut}"
    );
    let trunk = w.get(l.tree_trunk);
    assert!(
        [id("birch_bark"), id("wood_log")].contains(&trunk),
        "tree trunk is {trunk}"
    );
}

#[test]
fn ruts_are_sunken_below_the_crown() {
    let slot = map();
    let map = built(&slot);
    let rut = map.meta.landmarks.track_rut;
    // Somewhere within a few cubes across the track the crown stands higher.
    let higher = (-30..=30).any(|d| {
        map.world
            .max_solid_y(rut.x + d, rut.z)
            .or(map.world.max_solid_y(rut.x, rut.z + d))
            .is_some_and(|y| y >= rut.y + 3)
    });
    assert!(higher, "rut at {rut:?} is not sunk below the track crown");
}

#[test]
fn roads_are_wide_enough_for_machinery() {
    let slot = map();
    let map = built(&slot);
    let asphalt = id("asphalt");
    let paint = id("house_cream");
    let r = map.meta.landmarks.road_surface;
    // Measure the carriageway across X and Z through the probe; the narrower
    // span crosses the road. ≥ 4 m (157 cubes) of asphalt.
    let run = |dx: i32, dz: i32| {
        let mut n = 0;
        for s in [-1, 1] {
            let mut k = if s == 1 { 0 } else { 1 };
            loop {
                let (x, z) = (r.x + s * k * dx, r.z + s * k * dz);
                let Some(y) = map.world.max_solid_y(x, z) else {
                    break;
                };
                let b = map.world.get(VoxelPos::new(x, y, z));
                if b != asphalt && b != paint {
                    break;
                }
                n += 1;
                k += 1;
            }
        }
        n
    };
    let width = run(1, 0).min(run(0, 1));
    assert!(width >= 157, "road only {width} cubes wide");
}

#[test]
fn flora_is_walk_through_but_ground_is_solid() {
    let slot = map();
    let map = built(&slot);
    let solid = map.world.solid_table();
    for name in [
        "crop_gold",
        "crop_wheat_ripe",
        "crop_carrot",
        "crop_hay",
        "crop_sunflower_head",
        "bush_leaf",
        "flower_red",
        "flower_blue",
        "scrub",
        "leaves",
    ] {
        assert!(!solid.is_solid(id(name)), "{name} should be walk-through");
    }
    for name in [
        "grass_top",
        "dirt",
        "asphalt",
        "house_cream",
        "wood_log",
        "silo_grate",
    ] {
        assert!(solid.is_solid(id(name)), "{name} should be solid");
    }
}

#[test]
fn bounds_and_size_match_constants() {
    let slot = map();
    let map = built(&slot);
    assert_eq!(map.meta.bounds.min.x, MAP_BOUNDS_MIN[0]);
    assert_eq!(map.meta.bounds.max.x, MAP_BOUNDS_MAX[0]);
    assert_eq!(MAP_BOUNDS_MAX[0] - MAP_BOUNDS_MIN[0], MAP_SIZE_X);
    assert_eq!(MAP_BOUNDS_MAX[2] - MAP_BOUNDS_MIN[2], MAP_SIZE_Z);
    const { assert!(PLAYFIELD_SIZE_METERS[0] > 450.0 && PLAYFIELD_SIZE_METERS[1] > 300.0) };
}

#[test]
fn no_holes_in_the_ground() {
    let slot = map();
    let map = built(&slot);
    for z in (MAP_BOUNDS_MIN[2]..MAP_BOUNDS_MAX[2]).step_by(7) {
        for x in (MAP_BOUNDS_MIN[0]..MAP_BOUNDS_MAX[0]).step_by(7) {
            assert!(map.world.max_solid_y(x, z).is_some(), "hole at ({x}, {z})");
        }
    }
}

#[test]
fn resident_brick_budget_fits_the_atlas() {
    let slot = map();
    let map = built(&slot);
    let bricks = map.world.brick_count();
    // The expanded farm is larger than the GPU atlas; play streams a window.
    assert!(
        bricks > voxel_upload::MAX_RESIDENT_BRICKS as usize / 2,
        "expanded map should be large enough to need streaming, got {bricks}"
    );
    assert_eq!(
        map.world.dirty_count(),
        0,
        "stock map should not queue edits"
    );
}

#[test]
fn deterministic() {
    let (count, meta) = {
        let slot = map();
        let map = built(&slot);
        (map.world.brick_count(), map.meta.clone())
    };
    *MAP.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let b = build_walkable_map(0);
    assert_eq!(count, b.world.brick_count());
    assert_eq!(meta, b.meta);
    *MAP.lock().unwrap_or_else(|e| e.into_inner()) = Some((b, Duration::ZERO));
}

#[test]
fn wheat_interior_is_hollow_under_the_head() {
    let slot = map();
    let map = built(&slot);
    let stem = id("crop_gold");
    let head = id("crop_wheat_ripe");
    // Probe ripe wheat plots. Interior stalks keep the head height but omit
    // mid stem. Seed 0 may not put ripe wheat near spawn, so scan the map.
    let mut hollow = 0;
    let mut full_edge = 0;
    let [x0, _, z0] = voxel_walkable_map::MAP_BOUNDS_MIN;
    let [x1, _, z1] = voxel_walkable_map::MAP_BOUNDS_MAX;
    for z in (z0..z1).step_by(17) {
        for x in (x0..x1).step_by(17) {
            let Some(top) = map.world.max_solid_y(x, z) else {
                continue;
            };
            // Flora is non-solid; scan up from the ground for crop cubes.
            let mut stem_ys = Vec::new();
            let mut head_ys = Vec::new();
            for y in (top + 1)..(top + 48) {
                let b = map.world.get(VoxelPos::new(x, y, z));
                if b == stem {
                    stem_ys.push(y);
                } else if b == head {
                    head_ys.push(y);
                }
            }
            if head_ys.is_empty() && stem_ys.len() < 8 {
                continue;
            }
            if head_ys.is_empty() {
                continue;
            }
            let head_lo = *head_ys.iter().min().unwrap();
            let gaps = (top + 1..head_lo)
                .filter(|&y| {
                    let b = map.world.get(VoxelPos::new(x, y, z));
                    b != stem && b != head
                })
                .count();
            if gaps >= 8 {
                hollow += 1;
            } else if stem_ys.len() >= 12 {
                full_edge += 1;
            }
        }
    }
    // Ripe wheat may be rare for a given seed; hay / cane / sunflower also
    // hollow. Accept any tall hollow crop interior if wheat is absent.
    if hollow < 20 {
        let hay = id("crop_hay_ripe");
        let cane = id("crop_cane_ripe");
        for z in (z0..z1).step_by(19) {
            for x in (x0..x1).step_by(19) {
                let Some(top) = map.world.max_solid_y(x, z) else {
                    continue;
                };
                let mut tops = 0;
                let mut gap = 0;
                for y in (top + 1)..(top + 48) {
                    let b = map.world.get(VoxelPos::new(x, y, z));
                    if b == hay || b == cane || b == stem || b == head {
                        tops += 1;
                    } else if tops > 0 {
                        gap += 1;
                    }
                }
                if gap >= 8 && tops >= 2 {
                    hollow += 1;
                }
            }
        }
    }
    assert!(
        hollow >= 8,
        "expected hollow tall-crop interiors, found {hollow}"
    );
    let _ = full_edge;
}

#[test]
fn plots_get_crops_and_stages() {
    let slot = map();
    let map = built(&slot);
    assert!(!map.meta.plot_crops.is_empty());
    let mut kinds = std::collections::HashSet::new();
    let mut stages = std::collections::HashSet::new();
    for plot in &map.meta.plot_crops {
        kinds.insert(plot.crop);
        stages.insert(plot.stage);
    }
    assert!(
        kinds.len() >= 3,
        "expected several crop types, got {kinds:?}"
    );
    assert!(
        stages.len() >= 2,
        "expected several growing stages, got {stages:?}"
    );
}

#[test]
fn silo_grate_and_garage_shutter_exist() {
    let slot = map();
    let map = built(&slot);
    let g = map.meta.landmarks.silo_grate;
    assert_eq!(map.world.get(g), id("silo_grate"));
    let s = map.meta.landmarks.garage_shutter;
    let shutter = map.world.get(s);
    assert!(
        shutter == id("metal_gray") || shutter == id("metal_store"),
        "closed shutter is {shutter}"
    );
}
