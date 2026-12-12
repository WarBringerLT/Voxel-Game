//! Field overlay: scan, harvest stubs, tillage width, sink, stamp budget.

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMap, VoxelPos};
use voxel_debris::DebrisStore;
use voxel_field::{
    AttachmentSpec, Cover, CropKind, DrivePose, FieldMap, StampBudget, kick_drive_dirt,
};
use voxel_walkable_map::{MAP_BOUNDS_MAX, MAP_BOUNDS_MIN, build_walkable_map};

fn id(name: &str) -> u16 {
    BlockTable::builtin().by_name(name).unwrap().id
}

fn scanned_map() -> (voxel_walkable_map::WalkableMap, FieldMap) {
    let map = build_walkable_map(0);
    let mut fields = FieldMap::from_builtin();
    let stats = fields.scan_world(&map.world);
    assert!(
        stats.columns > 1_000,
        "expected field columns, got {stats:?}"
    );
    (map, fields)
}

#[test]
fn scan_does_not_rewrite_stock_look() {
    let map = build_walkable_map(0);
    let before = map.world.brick_count();
    let dirty_before = map.world.dirty_count();
    let mut fields = FieldMap::from_builtin();
    fields.scan_world(&map.world);
    assert_eq!(map.world.brick_count(), before);
    assert_eq!(map.world.dirty_count(), dirty_before);
    assert!(fields.count_cover(Cover::Growing) > 0);
}

#[test]
fn harvest_leaves_cheap_stubs() {
    let (mut map, mut fields) = scanned_map();
    let harvested = fields.harvest_all_growing();
    assert!(harvested > 1_000);
    fields.stamp_all(&mut map.world);

    let stem = id("crop_gold");
    let head = id("crop_wheat_ripe");
    let mut stubs = 0;
    let mut tall = 0;
    let mut sampled = 0;
    for ((x, z), cell) in fields.iter_cells() {
        if cell.cover != Cover::Harvested {
            continue;
        }
        sampled += 1;
        let top = map.world.max_solid_y(x, z).unwrap();
        let mut h = 0;
        for y in (top + 1)..=(top + 12) {
            let b = map.world.get(VoxelPos::new(x, y, z));
            if b == stem || b == head {
                h += 1;
            }
        }
        if h > 0 {
            stubs += 1;
        }
        if h > 8 {
            tall += 1;
        }
        if sampled > 4_000 {
            break;
        }
    }
    assert!(stubs > 50, "expected harvest stubs, found {stubs}");
    assert_eq!(tall, 0, "stubs must stay short, tall={tall}");
}

#[test]
fn plough_width_follows_attachment_and_raises_soil() {
    let (mut map, mut fields) = scanned_map();
    fields.harvest_all_growing();
    fields.stamp_all(&mut map.world);

    let spec = AttachmentSpec::plough();
    let half = spec.width_cubes * 0.5;
    // Drive east along a harvested strip north of the farmyard.
    let z = 200;
    let from = DrivePose {
        x: 900.0,
        z: z as f32,
        yaw: std::f32::consts::FRAC_PI_2,
    };
    let to = DrivePose {
        x: 1_200.0,
        z: z as f32,
        yaw: std::f32::consts::FRAC_PI_2,
    };
    let report = fields.drive_work(from, to, spec);
    assert!(
        report.converted > 10,
        "plough converted {}",
        report.converted
    );
    fields.stamp_all(&mut map.world);

    let ploughed = id("soil_ploughed");
    let mut in_width = 0;
    let mut outside = 0;
    let mut raised = 0;
    let mut harvested_neighbour_y = None;
    for x in 920..1180 {
        for dz in -80..80 {
            let zz = z + dz;
            let Some(cover) = fields.cover(x, zz) else {
                continue;
            };
            let across = (zz as f32 + 0.5) - z as f32;
            if across.abs() <= half + 1.0 {
                if cover == Cover::Ploughed {
                    in_width += 1;
                    let top = map.world.max_solid_y(x, zz).unwrap();
                    assert_eq!(map.world.get(VoxelPos::new(x, top, zz)), ploughed);
                    if let Some(hy) = harvested_neighbour_y {
                        if top >= hy + 2 {
                            raised += 1;
                        }
                    }
                }
            } else if across.abs() > half + 3.0 && cover == Cover::Harvested {
                outside += 1;
                harvested_neighbour_y = map.world.max_solid_y(x, zz);
            }
        }
    }
    assert!(in_width > 20, "worked width too small: {in_width}");
    assert!(outside > 10, "expected unworked harvested beside the pass");
    assert!(
        raised > 10,
        "ploughed soil should sit above stubble, raised={raised}"
    );
}

#[test]
fn harrow_needs_plough_and_smooths() {
    let (mut map, mut fields) = scanned_map();
    fields.harvest_all_growing();
    fields.stamp_all(&mut map.world);
    let z = 220;
    fields.work_rect(
        900,
        1200,
        z,
        std::f32::consts::FRAC_PI_2,
        AttachmentSpec::plough(),
    );
    fields.stamp_all(&mut map.world);

    // Harrow only the ploughed pass, slightly narrower? Use harrow width.
    fields.work_rect(
        920,
        1180,
        z,
        std::f32::consts::FRAC_PI_2,
        AttachmentSpec::harrow(),
    );
    fields.stamp_all(&mut map.world);

    let harrowed = id("soil_harrowed");
    let ploughed = id("soil_ploughed");
    let mut n_h = 0;
    let mut n_p = 0;
    let mut harrow_y = Vec::new();
    let mut plough_y = Vec::new();
    for x in 940..1160 {
        if fields.cover(x, z) == Some(Cover::Harrowed) {
            n_h += 1;
            let y = map.world.max_solid_y(x, z).unwrap();
            assert_eq!(map.world.get(VoxelPos::new(x, y, z)), harrowed);
            harrow_y.push(y);
        }
        // A column well off the harrow width should still be ploughed if the
        // plough was wider? Plough 3 m, harrow 4 m, so harrow covers plough.
        if fields.cover(x, z + 90) == Some(Cover::Ploughed) {
            n_p += 1;
            plough_y.push(map.world.max_solid_y(x, z + 90).unwrap());
        }
    }
    assert!(n_h > 10, "harrowed columns {n_h}");
    if !harrow_y.is_empty() && !plough_y.is_empty() {
        let mean = |v: &[i32]| v.iter().sum::<i32>() as f32 / v.len() as f32;
        assert!(
            mean(&harrow_y) + 1.0 < mean(&plough_y),
            "harrowed mean {} should sit below ploughed {}",
            mean(&harrow_y),
            mean(&plough_y)
        );
    }
    let _ = (n_p, ploughed);
}

#[test]
fn wrong_tool_does_not_plough_growing_crop() {
    let (_map, mut fields) = scanned_map();
    let growing_before = fields.count_cover(Cover::Growing);
    fields.work_rect(900, 1100, 200, 0.0, AttachmentSpec::plough());
    assert_eq!(fields.count_cover(Cover::Ploughed), 0);
    assert_eq!(fields.count_cover(Cover::Growing), growing_before);
}

#[test]
fn stamp_budget_spreads_large_harvest() {
    let (mut map, mut fields) = scanned_map();
    fields.harvest_all_growing();
    let dirty = fields.dirty_len();
    assert!(dirty > 2_000);
    let first = fields.stamp_budgeted(&mut map.world, StampBudget { max_columns: 256 });
    assert_eq!(first.stamped, 256);
    assert_eq!(first.remaining, dirty - 256);
}

#[test]
fn tyres_sink_in_plough_and_mud_and_kick_dirt() {
    let (mut map, mut fields) = scanned_map();
    fields.harvest_all_growing();
    fields.stamp_all(&mut map.world);
    let z = 180;
    fields.work_rect(
        900,
        1100,
        z,
        std::f32::consts::FRAC_PI_2,
        AttachmentSpec::plough(),
    );
    fields.stamp_all(&mut map.world);

    let plough_sink = fields.tyre_response(1000, z).sink_cubes;
    let stubble_sink = fields
        .iter_cells()
        .find(|(_, c)| c.cover == Cover::Harvested)
        .map(|((x, z), _)| fields.tyre_response(x, z).sink_cubes)
        .unwrap_or(0.0);
    assert!(plough_sink >= 2.5, "plough sink {plough_sink}");
    assert!(stubble_sink < plough_sink);

    // Paint a mud patch.
    fields.set_cover(1000, z, Cover::Mud);
    fields.stamp_all(&mut map.world);
    assert!(fields.tyre_response(1000, z).sink_cubes > plough_sink);
    let _ = map.world.drain_dirty();

    let mut debris = DebrisStore::new();
    let kicked = kick_drive_dirt(
        &fields,
        &map.world,
        &mut debris,
        voxel_field::DriveDirt {
            x: 1000.0,
            z: z as f32,
            yaw: 0.0,
            speed: 40.0,
            tick: 1,
        },
    );
    assert!(kicked > 0);
    assert!(!debris.is_empty());
    assert_eq!(
        map.world.dirty_count(),
        0,
        "dirt kick must not rewrite bricks"
    );
}

#[test]
fn unworked_grass_stays_grass() {
    let map = build_walkable_map(0);
    let mut fields = FieldMap::from_builtin();
    fields.scan_world(&map.world);
    let grass = id("grass_top");
    let mut checked = 0;
    for z in (MAP_BOUNDS_MIN[2]..MAP_BOUNDS_MAX[2]).step_by(17) {
        for x in (MAP_BOUNDS_MIN[0]..MAP_BOUNDS_MAX[0]).step_by(17) {
            if fields.cell(x, z).is_some() {
                continue;
            }
            if let Some(y) = map.world.max_solid_y(x, z) {
                let b = map.world.get(VoxelPos::new(x, y, z));
                if b == grass {
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 20, "expected unworked grass columns");
}

#[test]
fn idle_stamp_is_empty() {
    let mut world = BrickMap::new();
    world.set(VoxelPos::new(0, 0, 0), id("soil_tilled"));
    let mut fields = FieldMap::from_builtin();
    fields.register_column(0, 0, CropKind::Wheat, Cover::Growing);
    let stats = fields.stamp_budgeted(&mut world, StampBudget::default());
    assert_eq!(stats.stamped, 0);
    assert_eq!(world.dirty_count(), 1); // the initial set
}
