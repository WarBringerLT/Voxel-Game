//! The tractor drives on the real farm: out of the yard along its parking
//! heading, and in through the open barn gates up to the back wall.

use voxel_vehicle::{
    DriveInput, ImplementKind, ImplementState, VehicleState, implement, tractor_spec,
};
use voxel_walkable_map::{MapRegion, build_walkable_map_region};

#[test]
fn tractor_leaves_the_yard_and_stops_inside_the_barn() {
    let map = build_walkable_map_region(0, MapRegion::landmarks());
    let spec = tractor_spec();
    let spawn = map.meta.tractor_spawn;
    let start = VehicleState::parked(&spec, spawn.position_voxels, spawn.yaw_radians);
    assert_eq!(
        start.body_hits(&spec, &map.world),
        0,
        "parks clear of walls"
    );
    let go = DriveInput {
        forward: true,
        ..DriveInput::default()
    };

    // Settled, then driven west from where it parks: up to the barn.
    let mut s = start;
    for _ in 0..200 {
        s.step(&spec, &DriveInput::default(), 1.0 / 60.0, &map.world);
    }
    assert!(
        (s.pos[0] - spawn.position_voxels[0]).abs() < 8.0,
        "stays put while parked: {:?}",
        s.pos
    );

    // Lined up with the gates, nose west: in and up to the back wall.
    // Rear-axle centre; the nose is `front_overhang` ahead.
    let mut s = VehicleState::parked(
        &spec,
        [3300.0, spawn.position_voxels[1], -1350.0],
        spawn.yaw_radians,
    );
    s.engine_on = true;
    for _ in 0..(60 * 8) {
        s.step(&spec, &go, 1.0 / 60.0, &map.world);
    }
    assert!(
        s.pos[0] < 2800.0,
        "drove through the open barn gates: {:?}",
        s.pos
    );
    assert!(
        s.pos[0] - spec.front_overhang > 2320.0,
        "stopped before the barn back wall: {:?}",
        s.pos
    );
}

#[test]
fn parked_implements_stand_clear_of_the_farm() {
    let map = build_walkable_map_region(0, MapRegion::landmarks());
    let poses = map
        .meta
        .implement_spawns
        .iter()
        .chain(&map.meta.tutorial_attachment_spawns);
    for (kind, pose) in ImplementKind::ALL.iter().zip(poses) {
        let (parts, _) = implement(*kind);
        let state = ImplementState::parked(*kind, pose.position_voxels, pose.yaw_radians);
        assert_eq!(state.body_hits(&parts, &map.world), 0, "{kind:?} clips");
    }
}
