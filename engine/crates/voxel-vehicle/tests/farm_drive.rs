//! The parked tractor drives on the real farm: out of the yard and up the
//! drive, then through the open barn gates and up to the back wall.

use voxel_vehicle::{DriveInput, VehicleState, tractor_spec};
use voxel_walkable_map::{MapRegion, build_walkable_map_region};

#[test]
fn tractor_leaves_the_yard_north_and_stops_at_the_barn() {
    let map = build_walkable_map_region(0, MapRegion::landmarks());
    let spec = tractor_spec();
    let spawn = map.meta.tractor_spawn;
    let start = VehicleState::parked(&spec, spawn.position_voxels, spawn.yaw_radians);
    assert_eq!(
        start.body_hits(&spec, &map.world),
        0,
        "parks clear of walls"
    );

    // Parked for a while (settles on its wheels), then turned north.
    let mut s = start.clone();
    for _ in 0..200 {
        s.step(&spec, &DriveInput::default(), 1.0 / 60.0, &map.world);
    }
    eprintln!("settled: {:?} pitch {} roll {}", s.pos, s.pitch, s.roll);
    s.yaw = 0.0;
    s.engine_on = true;
    let go = DriveInput {
        forward: true,
        ..DriveInput::default()
    };
    let mut bumps = Vec::new();
    for i in 0..(60 * 6) {
        s.step(&spec, &go, 1.0 / 60.0, &map.world);
        if s.bumped {
            bumps.push((i, s.pos));
        }
    }
    assert!(
        s.pos[2] > spawn.position_voxels[2] + 900.0,
        "drove north out of the yard: {:?} bumps {:?}",
        s.pos,
        &bumps[..bumps.len().min(5)]
    );

    // As parked (nose east toward the open barn gates): it drives in and
    // stops at the back wall. Rear-axle centre; nose is `front_overhang`
    // ahead.
    let mut s = start;
    s.engine_on = true;
    for _ in 0..(60 * 8) {
        s.step(&spec, &go, 1.0 / 60.0, &map.world);
    }
    assert!(
        s.pos[0] > 3540.0,
        "drove through the open barn gates: {:?}",
        s.pos
    );
    assert!(
        s.pos[0] + spec.front_overhang < 4140.0,
        "stopped before the barn back wall: {:?}",
        s.pos
    );
}
