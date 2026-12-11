use voxel_blocks::BlockId;
use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

use crate::{PlayerConfig, PlayerController, PlayerInput, move_horizontal_with_step};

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
        player.feet_position()[1] >= 1.0 - 0.05 && player.feet_position()[1] <= 1.0 + 0.2,
        "feet y = {}",
        player.feet_position()[1]
    );
}

#[test]
fn walk_into_wall_stops_before_penetration() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-20, 0, -20], [20, 1, 20]);
    solid_floor(&mut map, [-5, 0, 20], [5, 128, 21]);

    let config = PlayerConfig::realistic_scale();
    let mut player = PlayerController::new([0.0, 1.0, -30.0], 0.0, config);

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
}

#[test]
fn auto_step_climbs_one_cube() {
    let mut map = BrickMap::new();
    solid_floor(&mut map, [-10, 0, -10], [10, 1, 10]);
    solid_floor(&mut map, [-4, 1, 2], [4, 2, 10]);

    let config = PlayerConfig::realistic_scale();
    let mut feet = [0.0, 1.0, 0.5];
    assert!(is_grounded_for_test(&feet, &config, &map));
    let stepped = move_horizontal_with_step(&mut feet, &config, &map, 0.0, 2.5);
    assert!(stepped, "step onto 1-cube ledge");
    assert!(feet[1] >= 2.0 - 0.05, "feet y = {}", feet[1]);
    assert!(feet[2] >= 2.0, "feet z = {}", feet[2]);
}

fn is_grounded_for_test(feet: &[f32; 3], config: &PlayerConfig, map: &BrickMap) -> bool {
    crate::is_grounded(feet, config, map)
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

    tick(&mut player, &map, PlayerInput::default(), 5);
    assert!(player.is_grounded());

    let peak_before = player.feet_position()[1];
    tick(
        &mut player,
        &map,
        PlayerInput {
            jump: true,
            ..Default::default()
        },
        30,
    );
    let peak = player.feet_position()[1];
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

    let mut config = PlayerConfig::realistic_scale();
    config.jump_height = 10.0;
    config.gravity = 100.0;
    let mut player = PlayerController::new([0.0, 1.0, 0.0], 0.0, config);

    tick(&mut player, &map, PlayerInput::default(), 3);
    let base = player.feet_position()[1];
    let mut apex = 0.0f32;
    let dt = 1.0 / 60.0;
    for _ in 0..40 {
        player.fixed_update(
            dt,
            &PlayerInput {
                jump: true,
                ..Default::default()
            },
            &map,
        );
        apex = apex.max(player.feet_position()[1] - base);
    }
    let expected = config.jump_height;
    assert!(
        (apex - expected).abs() < 0.75,
        "apex {apex} expected ~{expected}"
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
}
