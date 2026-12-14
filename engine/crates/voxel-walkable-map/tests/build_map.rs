//! Walkable farm map acceptance: build time, spawn, landmarks, layout, size.
//!
//! The full farm needs about 2.5 GB of RAM and many seconds, so these
//! tests build [`MapRegion::landmarks`] (every cube inside it matches the full
//! build). `full_farm` checks the whole map and is ignored by default: run it
//! on a machine with 16 GB or more with `cargo test -- --ignored`.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use voxel_blocks::BlockTable;
use voxel_bricks::{AIR, VoxelPos};
use voxel_walkable_map::{
    MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, MAP_SIZE_X, MAP_SIZE_Z, MapRegion, PLAYFIELD_SIZE_METERS,
    STOCK_MAP_ID, WalkableMap, build_walkable_map, build_walkable_map_region, starter_field_rects,
};

/// One shared landmarks build per test binary (read-only).
static MAP: OnceLock<(WalkableMap, Duration)> = OnceLock::new();

fn landmarks_map() -> &'static WalkableMap {
    &timed().0
}

fn timed() -> &'static (WalkableMap, Duration) {
    MAP.get_or_init(|| {
        let start = Instant::now();
        let map = build_walkable_map_region(0, MapRegion::landmarks());
        (map, start.elapsed())
    })
}

fn id(name: &str) -> u16 {
    BlockTable::builtin().by_name(name).unwrap().id
}

#[test]
fn stock_map_id_is_not_homestead() {
    let map = landmarks_map();
    assert_eq!(map.meta.stock_map_id, STOCK_MAP_ID);
    assert_ne!(map.meta.stock_map_id, "homestead_01");
}

#[test]
fn build_under_time_budget() {
    // Generation crates build with opt-level 3 even in dev (root Cargo.toml).
    // The landmarks region still lays out the whole map (distance fields,
    // plots, tree placement), so this also bounds the full layout pass.
    let took = timed().1;
    assert!(took < Duration::from_secs(60), "build took {took:?}");
}

#[test]
fn spawn_air_with_solid_underfoot() {
    let map = landmarks_map();
    let l = map.meta.landmarks;
    assert_eq!(map.world.get(l.spawn_air), AIR);
    assert!(map.world.is_solid_at(l.spawn_solid_under));
    let feet = map.meta.spawn.position_voxels;
    assert_eq!(feet[1], l.spawn_air.y as f32);
}

#[test]
fn landmarks_are_the_right_blocks() {
    let map = landmarks_map();
    let w = &map.world;
    let l = map.meta.landmarks;
    assert_eq!(w.get(l.house_wall), id("house_cream"));
    assert_eq!(w.get(l.barn_wall), id("barn_plank"));
    // The tractor is a drivable vehicle now, not baked cubes.
    assert_eq!(w.get(l.tractor_body), AIR);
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
    let map = landmarks_map();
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
    let map = landmarks_map();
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
    let map = landmarks_map();
    let solid = map.world.solid_table();
    for name in [
        "crop_gold",
        "crop_wheat_ripe",
        "crop_carrot",
        "crop_hay",
        "crop_sunflower_head",
        "crop_sunflower_center",
        "bush_leaf",
        "flower_red",
        "flower_blue",
        "flower_yellow",
        "flower_white",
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
    let map = landmarks_map();
    assert_eq!(map.meta.bounds.min.x, MAP_BOUNDS_MIN[0]);
    assert_eq!(map.meta.bounds.max.x, MAP_BOUNDS_MAX[0]);
    assert_eq!(MAP_BOUNDS_MAX[0] - MAP_BOUNDS_MIN[0], MAP_SIZE_X);
    assert_eq!(MAP_BOUNDS_MAX[2] - MAP_BOUNDS_MIN[2], MAP_SIZE_Z);
    const { assert!(PLAYFIELD_SIZE_METERS[0] > 300.0 && PLAYFIELD_SIZE_METERS[1] > 200.0) };
    const { assert!(PLAYFIELD_SIZE_METERS[0] < 310.0 && PLAYFIELD_SIZE_METERS[1] < 204.0) };
}

#[test]
fn no_holes_in_the_ground() {
    let map = landmarks_map();
    for &[x0, z0, x1, z1] in MapRegion::landmarks().rects() {
        for z in (z0..z1).step_by(7) {
            for x in (x0..x1).step_by(7) {
                assert!(map.world.max_solid_y(x, z).is_some(), "hole at ({x}, {z})");
            }
        }
    }
}

#[test]
fn region_matches_a_larger_region_exactly() {
    // A cube inside a region is the same whatever else is built around it.
    let small = MapRegion::around(2640, -1480, 120);
    let a = build_walkable_map_region(0, small.clone());
    let map = landmarks_map();
    assert_eq!(a.meta.spawn, map.meta.spawn);
    assert_eq!(a.meta.garage_door, map.meta.garage_door);
    assert_eq!(a.meta.plot_crops, map.meta.plot_crops);
    let [x0, z0, x1, z1] = small.rects()[0];
    for z in z0..z1 {
        for x in x0..x1 {
            for y in -64..200 {
                let p = VoxelPos::new(x, y, z);
                assert_eq!(a.world.get(p), map.world.get(p), "differs at {p:?}");
            }
        }
    }
    assert!(a.world.brick_count() > 0);
    assert_eq!(a.world.dirty_count(), 0, "stock map should not queue edits");
    // Outside the region nothing is written.
    assert_eq!(a.world.max_solid_y(x1 + 64, z0), None);
}

#[test]
fn deterministic() {
    let b = build_walkable_map_region(0, MapRegion::landmarks());
    let a = landmarks_map();
    assert_eq!(a.world.brick_count(), b.world.brick_count());
    assert_eq!(a.meta, b.meta);
}

/// Whole-map checks. Several GB of RAM: run with
/// `cargo test -p voxel-walkable-map --release -- --ignored full_farm`.
#[test]
#[ignore = "builds the whole farm (several GB RAM); run on demand"]
fn full_farm() {
    let start = Instant::now();
    let map = build_walkable_map(0);
    let took = start.elapsed();
    eprintln!("full farm: {} bricks in {took:?}", map.world.brick_count());
    let bricks = map.world.brick_count();
    // About 30% larger on each axis than the ~2.2 M brick farm, so the
    // count grows with area. The 2.6 M GPU window no longer holds the
    // whole farm; play streams that window (see `game/src/loading.rs`).
    assert!(
        (2_800_000..4_600_000).contains(&bricks),
        "30% larger farm should be a few million bricks, got {bricks}"
    );
    assert_eq!(
        map.world.dirty_count(),
        0,
        "stock map should not queue edits"
    );
    for z in (MAP_BOUNDS_MIN[2]..MAP_BOUNDS_MAX[2]).step_by(7) {
        for x in (MAP_BOUNDS_MIN[0]..MAP_BOUNDS_MAX[0]).step_by(7) {
            assert!(map.world.max_solid_y(x, z).is_some(), "hole at ({x}, {z})");
        }
    }
    let region = landmarks_map();
    assert_eq!(map.meta.spawn, region.meta.spawn);
    assert_eq!(map.meta.plot_crops, region.meta.plot_crops);
    for &[x0, z0, x1, z1] in MapRegion::landmarks().rects() {
        for z in (z0..z1).step_by(5) {
            for x in (x0..x1).step_by(5) {
                for y in -64..200 {
                    let p = VoxelPos::new(x, y, z);
                    assert_eq!(map.world.get(p), region.world.get(p), "differs at {p:?}");
                }
            }
        }
    }
}

#[test]
fn wheat_interior_keeps_a_solid_stalk() {
    let map = landmarks_map();
    let stem = id("crop_gold");
    let head = id("crop_wheat_ripe");
    // Probe ripe wheat plots. Interior stalks keep the head height but omit
    // mid stem. Seed 0 may not put ripe wheat near spawn, so scan the map.
    let mut hollow = 0;
    let mut full_edge = 0;
    // Scan the landmarks region's bounding box (empty outside its rects).
    let rects = MapRegion::landmarks();
    let x0 = rects.rects().iter().map(|r| r[0]).min().unwrap();
    let z0 = rects.rects().iter().map(|r| r[1]).min().unwrap();
    let x1 = rects.rects().iter().map(|r| r[2]).max().unwrap();
    let z1 = rects.rects().iter().map(|r| r[3]).max().unwrap();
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
            // A head cube can sit beside the stalk. Only a column that
            // actually holds stem cubes is a stalk.
            if stem_ys.is_empty() || head_ys.is_empty() {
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
    // Ripe wheat may be rare for a given seed. Count solid hay, cane, and
    // sunflower stalks too. Head-only columns are ignored: wide heads sit
    // beside the stalk.
    if full_edge < 8 {
        let hay = id("crop_hay");
        let hay_ripe = id("crop_hay_ripe");
        let cane = id("crop_cane");
        let cane_ripe = id("crop_cane_ripe");
        let sunflower = id("crop_sunflower_stem");
        for z in (z0..z1).step_by(19) {
            for x in (x0..x1).step_by(19) {
                let Some(top) = map.world.max_solid_y(x, z) else {
                    continue;
                };
                let mut stem_ys = Vec::new();
                for y in (top + 1)..(top + 100) {
                    let b = map.world.get(VoxelPos::new(x, y, z));
                    // Ripe cane keeps green joints, so both cane ids are stalk.
                    if b == hay
                        || b == hay_ripe
                        || b == cane
                        || b == cane_ripe
                        || b == stem
                        || b == sunflower
                    {
                        stem_ys.push(y);
                    }
                }
                if stem_ys.len() < 2 {
                    continue;
                }
                // Sunflower leaves use the stem block, but they start well
                // above the soil. Only a rooted column is a stalk.
                if stem_ys[0] > top + 3 {
                    continue;
                }
                let lo = stem_ys[0];
                let hi = *stem_ys.last().unwrap();
                let missing = (hi - lo + 1) as usize - stem_ys.len();
                if missing >= 8 {
                    hollow += 1;
                } else if stem_ys.len() >= 12 {
                    full_edge += 1;
                }
            }
        }
    }
    assert!(
        hollow < 8,
        "spaced fields should keep solid stalks, found {hollow} hollow interiors"
    );
    assert!(
        full_edge >= 8,
        "expected solid tall-crop stalks, found {full_edge}"
    );
}

#[test]
fn crop_fields_leave_visible_gaps_and_uneven_hay() {
    let map = build_walkable_map_region(0, MapRegion::around(5052, -2548, 420));
    let hay = id("crop_hay");
    let ripe = id("crop_hay_ripe");
    let mut columns = 0usize;
    let mut planted = 0usize;
    let mut heights = Vec::new();
    for z in (-2748..-2348).step_by(2) {
        for x in (4812..5292).step_by(2) {
            let Some(top) = map.world.max_solid_y(x, z) else {
                continue;
            };
            columns += 1;
            let mut high = 0i32;
            for dy in 1..=28 {
                let b = map.world.get(VoxelPos::new(x, top + dy, z));
                if b == hay || b == ripe {
                    high = dy;
                }
            }
            if high > 0 {
                planted += 1;
                heights.push(high);
            }
        }
    }
    assert!(columns > 100, "tutorial hay field was not in the region");
    let frac = planted as f32 / columns as f32;
    assert!(
        frac > 0.08 && frac < 0.62,
        "hay should cover the field without filling every cube, planted {planted}/{columns}"
    );
    let min_h = *heights.iter().min().unwrap();
    let max_h = *heights.iter().max().unwrap();
    assert!(
        max_h >= min_h + 3,
        "hay stalks should vary in height, {min_h}..{max_h}"
    );
}

#[test]
fn plots_get_crops_and_stages() {
    let map = landmarks_map();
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
fn wildflowers_have_a_center_and_a_leaf() {
    // A square north of the starter yard, where field margins hold blooms.
    let map = build_walkable_map_region(0, MapRegion::around(3100, -1500, 420));
    let vine = id("vine_green");
    let leaves = id("leaves");
    let petals = [
        id("flower_red"),
        id("flower_blue"),
        id("flower_yellow"),
        id("flower_white"),
    ];
    let mut blooms = 0;
    let mut with_center = 0;
    let mut with_leaf = 0;
    let mut heights = std::collections::BTreeSet::new();
    for z in -1900..-1100 {
        for x in 2700..3500 {
            let Some(top) = map.world.max_solid_y(x, z) else {
                continue;
            };
            for y in (top + 1)..(top + 16) {
                let b = map.world.get(VoxelPos::new(x, y, z));
                if !petals.contains(&b) {
                    continue;
                }
                blooms += 1;
                heights.insert(y - top);
                let above = map.world.get(VoxelPos::new(x, y + 1, z));
                if petals.contains(&above) && above != b {
                    with_center += 1;
                }
                let leaf = (top + 1..y).any(|ly| {
                    [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dz)| {
                        let n = map.world.get(VoxelPos::new(x + dx, ly, z + dz));
                        n == vine || n == leaves
                    })
                });
                if leaf {
                    with_leaf += 1;
                }
                break;
            }
        }
    }
    assert!(blooms >= 8, "expected scattered flowers, found {blooms}");
    assert!(
        with_center >= 8,
        "blooms should show a center, {with_center}"
    );
    assert!(with_leaf >= 4, "flowers should show a leaf, {with_leaf}");
    assert!(heights.len() >= 2, "flower height should vary, {heights:?}");
}

#[test]
fn spawn_barn_is_deep_with_open_gates() {
    let map = landmarks_map();
    let plank = id("barn_plank");
    let (x0, x1, z0, z1) = (3540, 4140, -2660, -2200);
    assert_eq!(x1 - x0, 600, "barn depth should be 2.5× the old 240 cubes");
    assert_eq!(map.world.get(map.meta.landmarks.barn_wall), plank);
    let y = 24 + 40;
    let mid_z = (z0 + z1) / 2;
    // Gate opening is air so a tractor can drive in.
    assert_eq!(
        map.world.get(VoxelPos::new(x0, y, mid_z)),
        voxel_bricks::AIR
    );
    // Interior well past the old east wall is still barn air over concrete.
    assert_eq!(
        map.world.get(VoxelPos::new(4000, y, mid_z)),
        voxel_bricks::AIR
    );
    assert_eq!(
        map.world.get(VoxelPos::new(4000, 24, mid_z)),
        id("concrete_silo")
    );
    for pose in map.meta.tutorial_attachment_spawns {
        let [x, y, z] = pose.position_voxels;
        assert!(
            (x0 as f32 + 8.0..x1 as f32 - 8.0).contains(&x)
                && (z0 as f32 + 8.0..z1 as f32 - 8.0).contains(&z),
            "tutorial bay {x},{z} is outside the barn"
        );
        assert_eq!(
            map.world
                .get(VoxelPos::new(x as i32, y as i32 + 20, z as i32)),
            voxel_bricks::AIR,
            "tutorial bay should be open air"
        );
    }
    for pose in map.meta.implement_spawns {
        let [x, _, z] = pose.position_voxels;
        let inside = (x0 as f32..x1 as f32).contains(&x) && (z0 as f32..z1 as f32).contains(&z);
        assert!(
            !inside,
            "machinery park pose {x},{z} must stay outside the barn"
        );
    }
}

#[test]
fn two_grown_grass_fields_near_the_yard() {
    let region = MapRegion::around(5052, -2548, 300).with(MapRegion::around(-1720, -2872, 300));
    let map = build_walkable_map_region(0, region);
    let hay = id("crop_hay_ripe");
    let mut grown = [0usize; 2];
    for (i, (_, [x0, z0, x1, z1])) in starter_field_rects().into_iter().enumerate() {
        let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
        for z in (cz - 240..cz + 240).step_by(12) {
            for x in (cx - 240..cx + 240).step_by(12) {
                let Some(top) = map.world.max_solid_y(x, z) else {
                    continue;
                };
                let ripe = (1..=28).any(|dy| {
                    let id_at = map.world.get(VoxelPos::new(x, top + dy, z));
                    id_at == hay || id_at == id("crop_hay")
                });
                if ripe {
                    grown[i] += 1;
                }
            }
        }
        assert!(
            grown[i] >= 20,
            "tutorial field {i} should be grown hay grass, hits {}",
            grown[i]
        );
    }
    let tutorial: Vec<_> = map
        .meta
        .plot_crops
        .iter()
        .filter(|p| p.plot_id == 0x00A0_0001 || p.plot_id == 0x00A0_0002)
        .collect();
    assert_eq!(tutorial.len(), 2);
    for plot in tutorial {
        assert_eq!(plot.crop, voxel_walkable_map::CropKind::HayGrass);
        assert_eq!(plot.stage, voxel_walkable_map::GrowthStage::Ripe);
    }
}

#[test]
fn silo_grate_and_garage_shutter_exist() {
    let map = landmarks_map();
    let g = map.meta.landmarks.silo_grate;
    assert_eq!(map.world.get(g), id("silo_grate"));
    let s = map.meta.landmarks.garage_shutter;
    let shutter = map.world.get(s);
    assert!(
        shutter == id("metal_gray") || shutter == id("metal_store"),
        "closed shutter is {shutter}"
    );
}

#[test]
fn roadside_shops_stand_on_their_aprons() {
    let map = landmarks_map();
    let l = map.meta.landmarks;
    assert_eq!(map.world.get(l.seed_shop_wall), id("house_cream"));
    assert_eq!(map.world.get(l.tractor_shop_wall), id("metal_store"));
    assert_eq!(map.world.get(l.attachment_shop_wall), id("barn_plank"));
    // Each shop door opens onto asphalt within a few metres of the wall.
    let asphalt = id("asphalt");
    for (wall, dx, dz) in [
        (l.seed_shop_wall, 0, -1),
        (l.tractor_shop_wall, 1, 0),
        (l.attachment_shop_wall, 1, 0),
    ] {
        let found = (1..320).any(|step| {
            let x = wall.x + dx * step;
            let z = wall.z + dz * step;
            map.world
                .max_solid_y(x, z)
                .is_some_and(|y| map.world.get(VoxelPos::new(x, y, z)) == asphalt)
        });
        assert!(found, "no asphalt apron beside shop wall {wall:?}");
    }
    // Starter barn probe is unchanged.
    assert_eq!(map.world.get(l.barn_wall), id("barn_plank"));
}
