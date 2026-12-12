//! `--play-shots <DIR>`: a scripted tour of play for unattended checks.
//!
//! After the farm loads it captures, in order: the spawn view, the tractor
//! up close (with the F prompt), the cab view while driving, the chase
//! camera, the full map with a plot selected, then exits. Timing is in
//! simulation seconds, so slow software renderers produce the same shots.

use std::sync::OnceLock;

use voxel_engine::app::StepContext;
use voxel_vehicle::DriveInput;

use crate::drive::{Tractor, VehicleCamera};
use crate::map_ui::{MapView, world_to_map};

/// Output folder for the scripted shots (set from the CLI).
pub static PLAY_SHOTS: OnceLock<String> = OnceLock::new();

/// One step of the tour; returns true while it drives the tractor itself.
#[allow(clippy::too_many_arguments)]
pub fn tick(
    step: &StepContext<'_>,
    t: f32,
    player: &mut voxel_player::PlayerController,
    tractor: &mut Tractor,
    world: &voxel_bricks::BrickMap,
    map: &mut MapView,
    map_data: &crate::map_ui::MapData,
) -> bool {
    let Some(dir) = PLAY_SHOTS.get() else {
        return false;
    };
    let dt = step.dt;
    let at = |s: f32| t >= s && t - dt < s;
    let shot = |name: &str| {
        let path = format!("{dir}/{name}.ppm");
        log::info!("play shot → {path}");
        step.app.capture_next_frame(path);
    };
    if at(1.0) {
        shot("1_spawn");
    }
    if at(1.5) {
        // Stand beside the cab, looking at it.
        let p = tractor.state.to_world([-170.0, 0.0, 50.0]);
        let target = tractor.state.to_world([0.0, 70.0, 50.0]);
        *player = voxel_player::PlayerController::with_default_config(
            [p[0], tractor.state.pos[1] + 1.0, p[2]],
            0.0,
        );
        player.snap_to_world(world);
        let eye = player.camera_pose().eye;
        let d = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
        let yaw = d[0].atan2(d[2]);
        let pitch = (d[1] / (d[0] * d[0] + d[2] * d[2]).sqrt()).atan();
        player.set_look(yaw, pitch);
    }
    if at(3.0) {
        shot("2_tractor");
    }
    if at(3.5) {
        tractor.enter();
        tractor.state.yaw = 0.0;
        tractor.state.engine_on = true;
    }
    let driving = (3.5..8.6).contains(&t) && tractor.occupied;
    if driving {
        let input = DriveInput {
            forward: t < 7.5,
            brake: t >= 7.5,
            right: (5.2..5.8).contains(&t),
            ..DriveInput::default()
        };
        tractor.state.step(&tractor.spec, &input, dt, world);
        tractor.beacon_t += dt;
        if tractor.state.bumped {
            log::warn!(
                "play shots: tractor blocked at {:?} (hits {})",
                tractor.state.pos,
                tractor.state.body_hits(&tractor.spec, world)
            );
        }
    }
    if at(6.0) {
        shot("3_cab");
    }
    if at(6.5) {
        tractor.camera = VehicleCamera::Chase;
        tractor.look_yaw = -0.6;
    }
    if at(8.0) {
        shot("4_chase");
    }
    if at(8.5) {
        let p = tractor.state.pos;
        map.toggle(world_to_map(p[0], p[2]));
        map.zoom = 1.6;
        map.selected = map_data
            .plot_id_at(world_to_map(p[0] - 600.0, p[2] + 900.0))
            .max(1);
    }
    if at(10.0) {
        shot("5_map");
    }
    if at(10.5) {
        map.open = false;
        map.zoom = 6.0;
    }
    if at(11.0) {
        tractor.camera = VehicleCamera::Cab;
        *player = tractor.exit(world, 1.0);
    }
    if at(12.0) {
        shot("6_exit");
    }
    if t > 13.0 {
        step.app.request_exit();
    }
    driving
}
