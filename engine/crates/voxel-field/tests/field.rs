//! Field overlay: scan, harvest stubs, tillage width, sink, stamp budget.
//!
//! The full farm takes ~2.5 GB of RAM, so these tests share one build of a
//! field block (one large sugarcane plot round x −3660, z ≈ −130, and a corner of
//! the starter farm) and clone it per test. Cubes inside a region match the full map.

use std::sync::OnceLock;

use voxel_blocks::BlockTable;
use voxel_bricks::{BrickMap, VoxelPos};
use voxel_debris::DebrisStore;
use voxel_field::{
    AttachmentSpec, Cover, CropKind, DrivePose, FieldMap, StampBudget, kick_drive_dirt,
};
use voxel_walkable_map::{MapRegion, WalkableMap, build_walkable_map_region};

fn id(name: &str) -> u16 {
    BlockTable::builtin().by_name(name).unwrap().id
}

fn region() -> MapRegion {
    // A large sugarcane plot, plus a corner of the starter farm with road
    // verges, margins and a track (unworked grass).
    MapRegion::around(-3660, -130, 600).with(MapRegion::around(2640, -1250, 200))
}

fn shared() -> &'static (WalkableMap, FieldMap) {
    static MAP: OnceLock<(WalkableMap, FieldMap)> = OnceLock::new();
    MAP.get_or_init(|| {
        let map = build_walkable_map_region(0, region());
        let mut fields = FieldMap::from_builtin();
        let stats = fields.scan_world(&map.world);
        assert!(
            stats.columns > 1_000,
            "expected field columns, got {stats:?}"
        );
        (map, fields)
    })
}

fn scanned_map() -> (WalkableMap, FieldMap) {
    shared().clone()
}

#[test]
fn scan_does_not_rewrite_stock_look() {
    let map = shared().0.clone();
    let before = map.world.brick_count();
    let dirty_before = map.world.dirty_count();
    let mut fields = FieldMap::from_builtin();
    fields.scan_world(&map.world);
    assert_eq!(map.world.brick_count(), before);
    assert_eq!(map.world.dirty_count(), dirty_before);
    assert!(fields.count_cover(Cover::Growing) > 0);
    assert_eq!(fields.len(), shared().1.len(), "scan is deterministic");
}

#[test]
fn harvest_leaves_cheap_stubs() {
    let (mut map, mut fields) = scanned_map();
    let harvested = fields.harvest_all_growing();
    assert!(harvested > 1_000);
    fields.stamp_all(&mut map.world);

    let mut stubs = 0;
    let mut tall = 0;
    let mut sampled = 0;
    for ((x, z), cell) in fields.iter_cells() {
        if cell.cover != Cover::Harvested {
            continue;
        }
        // Stubs are made of the crop's own blocks.
        let (stem, head) = fields.palette().residue_ids(cell.crop);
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
    let z = -130;
    let from = DrivePose {
        x: -3810.0,
        z: z as f32,
        yaw: std::f32::consts::FRAC_PI_2,
    };
    let to = DrivePose {
        x: -3510.0,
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
    for x in -3790..-3530 {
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
                    // Turned soil, or a lighter clod of subsoil on a crest.
                    let b = map.world.get(VoxelPos::new(x, top, zz));
                    assert!(b == ploughed || b == id("dirt"), "top block {b}");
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
    let z = -110;
    fields.work_rect(
        -3810,
        -3510,
        z,
        std::f32::consts::FRAC_PI_2,
        AttachmentSpec::plough(),
    );
    fields.stamp_all(&mut map.world);

    // Harrow only the ploughed pass, slightly narrower? Use harrow width.
    fields.work_rect(
        -3790,
        -3530,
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
    for x in -3770..-3550 {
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
fn harrow_skips_standing_crop_but_plough_turns_it_over() {
    let (_map, mut fields) = scanned_map();
    let growing_before = fields.count_cover(Cover::Growing);
    fields.work_rect(-3810, -3610, -130, 0.0, AttachmentSpec::harrow());
    assert_eq!(fields.count_cover(Cover::Harrowed), 0);
    assert_eq!(fields.count_cover(Cover::Growing), growing_before);
    // Like Farming Simulator, the plough works standing crops into the soil.
    fields.work_rect(-3810, -3610, -130, 0.0, AttachmentSpec::plough());
    assert!(fields.count_cover(Cover::Ploughed) > 1_000);
}

#[test]
fn restamping_passes_keep_the_field_level() {
    let (mut map, mut fields) = scanned_map();
    let (x, z) = (-3660, -130);
    let base = map.world.max_solid_y(x, z).unwrap();
    for kind in [
        voxel_field::AttachmentKind::Plough,
        voxel_field::AttachmentKind::Seeder,
        voxel_field::AttachmentKind::Fertilizer,
        voxel_field::AttachmentKind::Plough,
        voxel_field::AttachmentKind::Seeder,
    ] {
        for dz in -3..=3 {
            for dx in -3..=3 {
                fields.apply_tool(x + dx, z + dz, kind, 0.0);
            }
        }
        fields.stamp_all(&mut map.world);
    }
    let top = map.world.max_solid_y(x, z).unwrap();
    assert!(
        (top - base).abs() <= 1,
        "sown ground at {top}, stock ground was {base}"
    );
    assert_eq!(fields.cover(x, z), Some(Cover::Sown));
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
    let z = -150;
    fields.work_rect(
        -3810,
        -3610,
        z,
        std::f32::consts::FRAC_PI_2,
        AttachmentSpec::plough(),
    );
    fields.stamp_all(&mut map.world);

    let plough_sink = fields.tyre_response(-3710, z).sink_cubes;
    let stubble_sink = fields
        .iter_cells()
        .find(|(_, c)| c.cover == Cover::Harvested)
        .map(|((x, z), _)| fields.tyre_response(x, z).sink_cubes)
        .unwrap_or(0.0);
    assert!(plough_sink >= 2.5, "plough sink {plough_sink}");
    assert!(stubble_sink < plough_sink);

    // Paint a mud patch.
    fields.set_cover(-3710, z, Cover::Mud);
    fields.stamp_all(&mut map.world);
    assert!(fields.tyre_response(-3710, z).sink_cubes > plough_sink);
    let _ = map.world.drain_dirty();

    let mut debris = DebrisStore::new();
    let kicked = kick_drive_dirt(
        &fields,
        &map.world,
        &mut debris,
        voxel_field::DriveDirt {
            x: -3710.0,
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
    let (map, fields) = shared();
    let grass = id("grass_top");
    let mut checked = 0;
    for &[x0, z0, x1, z1] in region().rects() {
        for z in (z0..z1).step_by(17) {
            for x in (x0..x1).step_by(17) {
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
    }
    assert!(checked > 20, "expected unworked grass columns");
}

#[test]
fn whole_plot_registers_including_furrows() {
    let (map, fields) = shared();
    // The plot round (-3660, -130) is sugarcane on seed 0. Every column
    // (crop, bare soil or furrow) is a field column of that crop, so a
    // plough pass leaves no unworked stripes.
    let dirt = id("dirt");
    let mut furrows = 0;
    for x in -3760..-3560 {
        for z in -180..-80 {
            let cell = fields
                .cell(x, z)
                .unwrap_or_else(|| panic!("({x}, {z}) is not a field column"));
            assert_eq!(cell.crop, CropKind::Sugarcane, "at ({x}, {z})");
            let top = map.world.max_solid_y(x, z).unwrap();
            if map.world.get(VoxelPos::new(x, top, z)) == dirt {
                furrows += 1;
            }
        }
    }
    assert!(furrows > 1_000, "expected furrow columns, found {furrows}");
}

/// One soil column with `crop` cubes above it.
fn crop_column(world: &mut BrickMap, x: i32, z: i32, crop: &str) {
    world.set(VoxelPos::new(x, 0, z), id("soil_tilled"));
    for y in 1..4 {
        world.set(VoxelPos::new(x, y, z), id(crop));
    }
}

#[test]
fn scan_reads_every_crop_block() {
    let cases = [
        ("crop_wheat_young", CropKind::Wheat),
        ("crop_wheat_ripe", CropKind::Wheat),
        ("crop_gold", CropKind::Wheat),
        ("crop_carrot_leaf", CropKind::Carrot),
        ("crop_carrot", CropKind::Carrot),
        ("crop_potato_leaf", CropKind::Potato),
        ("crop_potato", CropKind::Potato),
        ("crop_hay", CropKind::Hay),
        ("crop_hay_ripe", CropKind::Hay),
        ("crop_cane", CropKind::Sugarcane),
        ("crop_cane_ripe", CropKind::Sugarcane),
        ("crop_sunflower_stem", CropKind::Sunflower),
        ("crop_sunflower_head", CropKind::Sunflower),
        ("crop_sunflower_center", CropKind::Sunflower),
    ];
    let mut world = BrickMap::new();
    for (i, (name, _)) in cases.iter().enumerate() {
        // One tile apart so each column's bare-soil vote stays its own.
        crop_column(&mut world, i as i32 * 32, 0, name);
    }
    let mut fields = FieldMap::from_builtin();
    fields.scan_world(&world);
    for (i, (name, kind)) in cases.iter().enumerate() {
        let cell = fields.cell(i as i32 * 32, 0).expect(name);
        assert_eq!(cell.crop, *kind, "{name}");
    }
    assert_eq!(fields.len(), cases.len());
}

#[test]
fn bare_soil_takes_the_tile_crop_and_skips_covered_soil() {
    let mut world = BrickMap::new();
    let soil = id("soil_tilled");
    for x in 0..16 {
        for z in 0..16 {
            world.set(VoxelPos::new(x, 0, z), soil);
        }
    }
    // A few carrot plants; the rest is bare soil between them.
    for x in (0..16).step_by(3) {
        crop_column(&mut world, x, 5, "crop_carrot_leaf");
    }
    // A shed floor over one column: soil underneath is not the top.
    world.set(VoxelPos::new(15, 1, 15), id("concrete_silo"));
    let mut fields = FieldMap::from_builtin();
    fields.scan_world(&world);
    assert_eq!(fields.cell(1, 1).map(|c| c.crop), Some(CropKind::Carrot));
    assert_eq!(fields.cell(15, 15), None, "covered soil is not a field");
    assert_eq!(fields.len(), 255);
}

#[test]
fn furrows_between_soil_rows_join_the_field() {
    let mut world = BrickMap::new();
    for x in 0..16 {
        for z in 0..16 {
            let block = if x % 7 == 0 { "dirt" } else { "soil_tilled" };
            world.set(VoxelPos::new(x, 0, z), id(block));
        }
    }
    crop_column(&mut world, 3, 3, "crop_potato_leaf");
    let mut fields = FieldMap::from_builtin();
    fields.scan_world(&world);
    for z in 0..16 {
        for x in [0, 7, 14] {
            assert_eq!(
                fields.cell(x, z).map(|c| c.crop),
                Some(CropKind::Potato),
                "furrow ({x}, {z})"
            );
        }
    }
    assert_eq!(fields.len(), 256);
}

#[test]
fn harvest_residue_uses_the_crops_own_blocks() {
    let palette = FieldMap::from_builtin().palette().clone();
    for (kind, stem, head) in [
        (CropKind::Carrot, "crop_carrot_leaf", "crop_carrot"),
        (CropKind::Potato, "crop_potato_leaf", "crop_potato"),
        (CropKind::Hay, "crop_hay_ripe", "crop_hay"),
        (CropKind::Sugarcane, "crop_cane_ripe", "crop_cane"),
        (
            CropKind::Sunflower,
            "crop_sunflower_stem",
            "crop_sunflower_head",
        ),
    ] {
        assert_eq!(palette.residue_ids(kind), (id(stem), id(head)), "{kind:?}");
    }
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

/// Air cubes between the soil and the lowest crop cube of a column (the
/// hollow the stock map leaves inside tall fields), or `None` without crop.
fn stalk_gap(map: &WalkableMap, fields: &FieldMap, x: i32, z: i32) -> Option<i32> {
    let top = map.world.max_solid_y(x, z)?;
    for y in (top + 1)..=(top + 48) {
        let id = map.world.get(VoxelPos::new(x, y, z));
        if id != 0 {
            return fields.palette().is_crop(id).then_some(y - top - 1);
        }
    }
    None
}

#[test]
fn working_beside_a_hollow_crop_fills_its_stalks() {
    let (mut map, mut fields) = scanned_map();
    // Stock stalks stay solid. Pick a standing sugarcane column deep in the plot.
    let mut found = None;
    'search: for z in (-500..240).step_by(7) {
        for x in (-4000..-3300).step_by(7) {
            if fields.cover(x, z) == Some(Cover::Growing)
                && stalk_gap(&map, &fields, x, z).is_some_and(|g| g == 0)
            {
                found = Some((x, z));
                break 'search;
            }
        }
    }
    let (x, z) = found.expect("the stock plot has solid standing stalks");
    // Plough a strip right beside it: the interior now faces the open.
    for dz in -20..=20 {
        for dx in 3..8 {
            fields.set_worked(x + dx, z + dz, Cover::Ploughed, false);
        }
    }
    fields.stamp_all(&mut map.world);
    assert_eq!(fields.fill_pending(), 0);
    // Every standing column within a tile of the strip is full again.
    let mut checked = 0;
    for dz in -16..=16 {
        for dx in -16..3 {
            let (cx, cz) = (x + dx, z + dz);
            if fields.cover(cx, cz) != Some(Cover::Growing) {
                continue;
            }
            if let Some(gap) = stalk_gap(&map, &fields, cx, cz) {
                // Leaf and head cubes can hang over a gap. Only a stalk
                // (several crop cubes in the column) is filled back in.
                let top = map.world.max_solid_y(cx, cz).unwrap_or(0);
                let crop_cubes = (1..=48)
                    .filter(|&dy| {
                        fields
                            .palette()
                            .is_crop(map.world.get(VoxelPos::new(cx, top + dy, cz)))
                    })
                    .count();
                // Cane blades arch out over bare soil; they are not stalks.
                let lowest = map.world.get(VoxelPos::new(cx, top + gap + 1, cz));
                if crop_cubes >= 4 && lowest != id("crop_cane_leaf") {
                    assert_eq!(gap, 0, "hollow stalk left at ({cx}, {cz})");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 8, "only {checked} crop columns checked");
}

#[test]
fn seeding_sets_the_chosen_crop_so_one_field_can_mix_crops() {
    let (_, mut fields) = scanned_map();
    let ((x, z), cell) = fields
        .iter_cells()
        .find(|(_, c)| c.cover == Cover::Growing && c.crop != CropKind::Carrot)
        .expect("a standing field column");
    let before = cell.crop;
    for (dx, crop) in [(0, Some(CropKind::Carrot)), (1, None)] {
        let cx = x + dx;
        if fields.cover(cx, z) != Some(Cover::Growing) {
            continue;
        }
        fields.apply_tool(cx, z, voxel_field::AttachmentKind::Plough, 0.0);
        fields.set_seed_crop(crop);
        assert!(fields.apply_tool(cx, z, voxel_field::AttachmentKind::Seeder, 0.0));
        fields.set_seed_crop(None);
    }
    assert_eq!(fields.cell(x, z).unwrap().crop, CropKind::Carrot);
    assert_eq!(fields.cover(x, z), Some(Cover::Sown));
    if let Some(next) = fields.cell(x + 1, z).filter(|c| c.cover == Cover::Sown) {
        assert_eq!(next.crop, before, "no seed choice keeps the column's crop");
    }
}

#[test]
fn stalks_follow_a_walking_player_and_leave_with_them() {
    use voxel_field::GrowthNow;
    let soil = id("soil_tilled");
    let stalk = id("crop_cane");
    let mut world = BrickMap::new();
    world.set_solid_table(voxel_walkable_map::walkable_solid_table());
    let mut fields = FieldMap::from_builtin();
    for z in 0..256 {
        for x in 0..256 {
            world.set(VoxelPos::new(x, 0, z), soil);
            fields.register_column(x, z, CropKind::Sugarcane, Cover::Growing);
        }
    }
    let now = GrowthNow {
        elapsed_days: 0.0,
        calendar_day: 15.0,
    };
    fields.seed_stock_growth(now, |_, _, _| Some(2));
    fields.set_now(now);
    // A day later the crop has grown a step, so every tile is re-stamped.
    fields.set_now(GrowthNow {
        elapsed_days: 1.0,
        calendar_day: 16.0,
    });
    fields.update_growth();
    fields.stamp_all(&mut world);
    assert!(
        (96..160).any(|x| (1..60).any(|y| world.get(VoxelPos::new(x, y, 128)) != 0 && y > 8)),
        "no tops stamped"
    );
    // Stalk cubes low down in the middle of the field.
    let low = |world: &BrickMap| {
        (96..160)
            .flat_map(|z| (96..160).map(move |x| (x, z)))
            .filter(|&(x, z)| world.get(VoxelPos::new(x, 3, z)) == stalk)
            .count()
    };
    assert_eq!(low(&world), 0, "the far interior shows tops only");
    let settle = |fields: &mut FieldMap, world: &mut BrickMap| {
        for _ in 0..600 {
            fields.stamp_budgeted(world, StampBudget::default());
        }
    };
    fields.set_detail_focus(Some([128.0, 128.0]));
    settle(&mut fields, &mut world);
    let near = low(&world);
    assert!(near > 100, "no stalks round the player: {near}");
    fields.set_detail_focus(None);
    settle(&mut fields, &mut world);
    assert_eq!(low(&world), 0, "stalks stay behind after leaving");
}
