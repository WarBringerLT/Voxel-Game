use voxel_blocks::BlockId;
use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

use crate::collision::move_and_collide;
use crate::{PlayerConfig, PlayerController, PlayerInput, is_grounded, move_horizontal_with_step};

const FLOOR_ID: BlockId = 1;

fn solid_floor(map: &mut BrickMap, min: [i32; 3], max: [i32; 3]) {
    let region = VoxelBox::new(VoxelPos::from_array(min), VoxelPos::from_array(max));
    map.fill(region, FLOOR_ID).expect("test fill");
}

fn tick(player: &mut PlayerController, map: &BrickMap, input: PlayerInput, steps: u32) {
    let dt = 1.0 / 60.0;
    for _ in 0..steps {
        player.fixed_update(dt, &input, map);
    }
}

#[test]
fn gravity_falls_and_lands_on_floor() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-32, 0, -32], [32, 1, 32]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 20.0, 0.0], 0.0, config);
    assert!(!player.is_grounded());

    tick(&mut player, &map, PlayerInput::default(), 240);
    assert!(player.is_grounded());
    assert!(player.velocity()[1].abs() < 0.01);
    assert!(
        player.feet_position()[1] >= 1.0 - 0.05 && player.feet_position()[1] <= 1.0 + 0.05,
        "feet y = {}",
        player.feet_position()[1]
    );
    assert!(
        !map.box_hits_solid(config.body_aabb(player.feet_position(), true)),
        "body still overlaps solid after landing"
    );
}

#[test]
fn stay_grounded_on_flat_for_many_ticks() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-40, 0, -40], [40, 1, 40]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, 0.0], 0.0, config);
    player.snap_to_world(&map);
    assert!(player.is_grounded());

    for i in 0..600 {
        player.fixed_update(1.0 / 60.0, &PlayerInput::default(), &map);
        let y = player.feet_position()[1];
        assert!(
            player.is_grounded(),
            "lost grounded at tick {i}, feet y={y}"
        );
        assert!((y - 1.0).abs() <= 0.05, "sank/rose at tick {i}: feet y={y}");
        assert!(
            y >= 1.0 - 1e-3,
            "fell through floor at tick {i}: feet y={y}"
        );
    }
}

#[test]
fn walk_into_wall_stops_before_penetration() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-20, 0, -20], [20, 1, 20]);
    solid_floor(&mut map, [-5, 0, 20], [5, 128, 21]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, -30.0], 0.0, config);
    player.snap_to_world(&map);

    for _ in 0..120 {
        player.fixed_update(
            1.0 / 60.0,
            &PlayerInput {
                move_z: 1.0,
                ..Default::default()
            },
            &map,
        );
    }

    let max_feet_z = 20.0 - config.capsule_radius;
    assert!(
        player.feet_position()[2] < max_feet_z + 0.05,
        "feet z {} expected <= {}",
        player.feet_position()[2],
        max_feet_z
    );
    assert!(!map.box_hits_solid(config.collider_at_feet(player.feet_position())));
    assert!(
        player.is_grounded(),
        "walking into wall should stay grounded"
    );
}

#[test]
fn does_not_fall_through_thin_floor() {
    let mut map = BrickMap::new();
    // Single-cube-thick floor high above the void.
    solid_floor(&mut map, [-16, 40, -16], [16, 41, 16]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 55.0, 0.0], 0.0, config);

    tick(&mut player, &map, PlayerInput::default(), 300);
    assert!(player.is_grounded(), "should land on thin floor");
    let y = player.feet_position()[1];
    assert!(
        (y - 41.0).abs() <= 0.05,
        "expected feet on thin floor top (41), got {y}"
    );
    assert!(y >= 41.0 - 0.05, "fell through thin floor: y={y}");

    // Keep standing — must not tunnel on later ticks either.
    tick(&mut player, &map, PlayerInput::default(), 120);
    assert!(player.is_grounded());
    assert!((player.feet_position()[1] - 41.0).abs() <= 0.05);
}

#[test]
fn downward_sweep_stops_on_or_above_floor() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-5, 0, -5], [5, 1, 5]);
    let config = PlayerConfig::realistic_scale();

    let mut feet = [0.0, 1.5, 0.0];
    let result = move_and_collide(&mut feet, &config, &map, [0.0, -1.2, 0.0]);
    assert!(result.hit_floor || result.grounded);
    assert!(
        feet[1] >= 1.0 - 1e-3,
        "downward sweep penetrated floor: feet y={}",
        feet[1]
    );
    assert!(
        !map.box_hits_solid(config.body_aabb(feet, true)),
        "body overlaps solid after sweep"
    );
}

#[test]
fn auto_step_climbs_one_cube() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-10, 0, -10], [10, 1, 10]);
    solid_floor(&mut map, [-4, 1, 2], [4, 2, 10]);

    let config = PlayerConfig::realistic_scale();
    let mut feet = [0.0, 1.0, 0.5];
    assert!(is_grounded(&feet, &config, &map));
    let stepped = move_horizontal_with_step(&mut feet, &config, &map, 0.0, 2.5);
    assert!(stepped, "step onto 1-cube ledge");
    assert!(feet[1] >= 2.0 - 0.05, "feet y = {}", feet[1]);
    assert!(feet[2] >= 2.0, "feet z = {}", feet[2]);
}

#[test]
fn jump_hits_low_ceiling_and_stops_rising() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-10, 0, -10], [10, 1, 10]);
    let config = PlayerConfig::realistic_scale();
    let clearance = 4.0f32;
    let ceiling_base = (1.0 + config.capsule_height + clearance).ceil() as i32;
    solid_floor(
        &mut map,
        [-10, ceiling_base, -10],
        [10, ceiling_base + 1, 10],
    );

    let mut player = PlayerController::new([0.0, 1.0, 0.0], 0.0, config);
    player.snap_to_world(&map);

    tick(&mut player, &map, PlayerInput::default(), 5);
    assert!(player.is_grounded());

    let peak_before = player.feet_position()[1];
    player.fixed_update(
        1.0 / 60.0,
        &PlayerInput {
            jump: true,
            ..Default::default()
        },
        &map,
    );
    let mut peak = player.feet_position()[1];
    for _ in 0..29 {
        player.fixed_update(1.0 / 60.0, &PlayerInput::default(), &map);
        peak = peak.max(player.feet_position()[1]);
    }
    assert!(peak > peak_before + 1.0);
    let max_feet = ceiling_base as f32 - config.capsule_height - 0.1;
    assert!(
        peak <= max_feet + 0.5,
        "peak feet {peak} should stay under ceiling (max ~{max_feet})"
    );

    tick(&mut player, &map, PlayerInput::default(), 60);
    assert!(player.velocity()[1] <= 0.0);
}

#[test]
fn jump_reaches_configured_clearance_on_open_ground() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-30, 0, -30], [30, 1, 30]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, 0.0], 0.0, config);
    player.snap_to_world(&map);

    tick(&mut player, &map, PlayerInput::default(), 3);
    let base = player.feet_position()[1];
    player.fixed_update(
        1.0 / 60.0,
        &PlayerInput {
            jump: true,
            ..Default::default()
        },
        &map,
    );
    let mut apex = player.feet_position()[1] - base;
    for _ in 0..50 {
        player.fixed_update(1.0 / 60.0, &PlayerInput::default(), &map);
        apex = apex.max(player.feet_position()[1] - base);
    }
    let expected = config.capsule_height * 0.5;
    assert!(
        (apex - expected).abs() < 1.5,
        "apex {apex} expected half player height ~{expected}"
    );
    assert!(
        (config.jump_height - expected).abs() < 0.05,
        "authored jump height {} should be half the capsule {}",
        config.jump_height,
        config.capsule_height
    );
}

#[test]
fn holding_jump_does_not_rejump_after_landing() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-20, 0, -20], [20, 1, 20]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, 0.0], 0.0, config);
    player.snap_to_world(&map);
    tick(&mut player, &map, PlayerInput::default(), 3);
    assert!(player.is_grounded());

    let held = PlayerInput {
        jump: true,
        ..Default::default()
    };
    let mut launches = 0u32;
    let mut was_grounded = true;
    for _ in 0..180 {
        player.fixed_update(1.0 / 60.0, &held, &map);
        if was_grounded && !player.is_grounded() {
            launches += 1;
        }
        was_grounded = player.is_grounded();
    }
    assert_eq!(launches, 1, "holding jump launched {launches} times");
    assert!(
        player.is_grounded(),
        "should stay landed while jump is held"
    );
    assert!(player.velocity()[1].abs() < 0.05);
}

#[test]
fn fall_from_standing_height_follows_gravity() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-20, 0, -20], [20, 1, 20]);

    let config = PlayerConfig::realistic_scale();
    let drop = config.capsule_height;
    let mut player = PlayerController::new([0.0, 1.0 + drop, 0.0], 0.0, config);
    assert!(!player.is_grounded());

    let dt = 1.0 / 60.0;
    let mut ticks = 0u32;
    while !player.is_grounded() && ticks < 180 {
        player.fixed_update(dt, &PlayerInput::default(), &map);
        ticks += 1;
    }
    assert!(player.is_grounded(), "did not land after {ticks} ticks");

    let drop_m = voxel_bricks::voxels_to_meters(drop);
    let expected_s = (2.0 * drop_m / 9.81).sqrt();
    let expected_ticks = expected_s / dt;
    assert!(
        (ticks as f32 - expected_ticks).abs() < 8.0,
        "fall took {ticks} ticks, gravity drop should take ~{expected_ticks:.1}"
    );
}

#[test]
fn negative_coordinates_fall_and_walk() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-40, -8, -60], [10, -7, 20]);

    let config = PlayerConfig::realistic_scale();
    let mut player =
        PlayerController::new([-12.0, 0.0, -30.0], std::f32::consts::FRAC_PI_2, config);

    tick(&mut player, &map, PlayerInput::default(), 300);
    assert!(player.is_grounded());
    assert!(
        player.feet_position()[1] >= -7.0 - 0.1,
        "feet y = {}",
        player.feet_position()[1]
    );

    let start_x = player.feet_position()[0];
    tick(
        &mut player,
        &map,
        PlayerInput {
            move_z: 1.0,
            ..Default::default()
        },
        60,
    );
    assert!(player.feet_position()[0] > start_x + 1.0);
}

#[test]
fn camera_pose_uses_eye_height() {
    let config = PlayerConfig::realistic_scale();
    let player = PlayerController::new([1.0, 5.0, -2.0], 0.5, config);
    let pose = player.camera_pose();
    assert_eq!(pose.eye[0], 1.0);
    assert_eq!(pose.eye[2], -2.0);
    assert!((pose.eye[1] - (5.0 + config.eye_height)).abs() < f32::EPSILON);
    assert_eq!(pose.yaw, 0.5);
    // D29: eye_height is inch-voxels; ~1.6 m standing eye, not ~64 m.
    let eye_m = voxel_bricks::voxels_to_meters(config.eye_height);
    assert!(
        (1.55..1.65).contains(&eye_m),
        "realistic standing eye should be ~1.6 m, got {eye_m} m"
    );
}

#[test]
fn walkable_map_spawn_stays_grounded() {
    use voxel_walkable_map::{MapRegion, build_walkable_map_region};

    // The full farm needs ~2.5 GB; the yard around the spawn point is the same
    // cubes (MapRegion) and is all this test stands on.
    let map = build_walkable_map_region(0, MapRegion::around(3820, -1610, 256));
    let config = PlayerConfig::realistic_scale();
    let spawn = map.meta.spawn.position_voxels;
    assert!(
        map.world.is_solid_at(map.meta.landmarks.spawn_solid_under),
        "spawn must have solid under feet"
    );
    assert!(
        !map.world.is_solid_at(map.meta.landmarks.spawn_air),
        "spawn voxel must be air"
    );

    let mut player = PlayerController::new(spawn, map.meta.spawn.yaw_radians, config);
    player.snap_to_world(&map.world);
    assert!(player.is_grounded());
    let ground = spawn[1];
    assert!((player.feet_position()[1] - ground).abs() <= 0.05);

    for i in 0..180 {
        player.fixed_update(1.0 / 60.0, &PlayerInput::default(), &map.world);
        let y = player.feet_position()[1];
        assert!(
            player.is_grounded() && y >= ground - 0.05,
            "walkable fall-through at tick {i}: grounded={} y={y}",
            player.is_grounded()
        );
    }
}

/// Ramp rising `rise` cubes every `run` cubes along +Z (solid underneath).
fn ramp(map: &mut BrickMap, rise: i32, run: i32, len: i32) {
    solid_floor(map, [-400, 0, -400], [400, 1, 0]);
    let mut z = 0;
    let mut y = 1;
    while z < len {
        solid_floor(map, [-400, 0, z], [400, y, z + run]);
        z += run;
        y += rise;
    }
    // Plateau at the top.
    solid_floor(map, [-400, 0, len], [400, y - rise, len + 400]);
}

fn walk_forward(player: &mut PlayerController, map: &BrickMap, yaw: f32, ticks: u32) {
    let input = PlayerInput {
        move_z: 1.0,
        ..PlayerInput::default()
    };
    player.set_look(yaw, 0.0);
    tick(player, map, input, ticks);
}

#[test]
fn walks_up_a_45_degree_voxel_slope() {
    let mut map = BrickMap::new();
    ramp(&mut map, 1, 1, 60);
    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, -30.0], 0.0, config);
    player.snap_to_world(&map);
    walk_forward(&mut player, &map, 0.0, 60);
    let [_, y, z] = player.feet_position();
    assert!(z > 40.0, "stalled on the slope at z={z} (hit a wall)");
    assert!(y > 30.0, "did not climb: feet y={y}");
}

#[test]
fn walks_up_two_cube_terraces_and_diagonally() {
    let mut map = BrickMap::new();
    // 2-cube risers every 2 cubes (the old soft-hill terrace profile).
    ramp(&mut map, 2, 2, 60);
    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, -30.0], 0.0, config);
    player.snap_to_world(&map);
    // Diagonal (NE) stride hits X and Z faces in the same tick.
    walk_forward(&mut player, &map, std::f32::consts::FRAC_PI_4, 90);
    let [_, y, z] = player.feet_position();
    assert!(z > 40.0, "stalled on terraces at z={z}");
    assert!(y > 40.0, "did not climb terraces: feet y={y}");
}

#[test]
fn stays_grounded_walking_down_a_slope() {
    let mut map = BrickMap::new();
    ramp(&mut map, 1, 1, 60);
    let config = PlayerConfig::realistic_scale();
    // Start on the plateau, walk south (downhill).
    let mut player = PlayerController::new([0.0, 61.0, 90.0], std::f32::consts::PI, config);
    player.snap_to_world(&map);
    let input = PlayerInput {
        move_z: 1.0,
        ..PlayerInput::default()
    };
    let mut airborne = 0;
    for _ in 0..90 {
        player.fixed_update(1.0 / 60.0, &input, &map);
        if !player.is_grounded() {
            airborne += 1;
        }
    }
    assert!(
        player.feet_position()[2] < 10.0,
        "did not get down the slope"
    );
    assert!(airborne < 10, "bounced off the slope for {airborne} ticks");
}
