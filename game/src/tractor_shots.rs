//! `--tractor-shots <DIR>`: park each new tractor in the yard and capture it.
//!
//! The stock mid tractor stays the play vehicle. This tour only swaps the
//! drawn model and the camera for the captures, then exits. Map generation
//! is not involved.

use std::sync::{Mutex, OnceLock};

use voxel_engine::app::StepContext;
use voxel_march::CameraSnapshot;
use voxel_vehicle::TractorKind;

use crate::machinery::Machinery;

/// Output folder (set from the CLI).
pub static TRACTOR_SHOTS: OnceLock<String> = OnceLock::new();

struct Tour {
    item: usize,
    phase: Phase,
    since_frame: u64,
    home: Option<([f32; 3], f32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Warmup,
    Settle,
    Shot,
    Done,
}

static TOUR: Mutex<Option<Tour>> = Mutex::new(None);
static SUBJECT: Mutex<Option<TractorKind>> = Mutex::new(None);
static CAMERA: Mutex<Option<CameraSnapshot>> = Mutex::new(None);

/// Shots in order: each catalog tractor from the front-left, then the
/// classic's front three-point up close.
const SHOTS: [(&str, TractorKind, bool); 5] = [
    ("tractor-mid-compact", TractorKind::MidCompact, false),
    ("tractor-mid-pro", TractorKind::MidPro, false),
    ("tractor-classic", TractorKind::Classic, false),
    ("tractor-classic-front-hitch", TractorKind::Classic, true),
    ("tractor-titan", TractorKind::Titan, false),
];

const WARMUP_FRAMES: u64 = 8;
const SETTLE_FRAMES: u64 = 6;

/// Tractor the renderer should draw instead of the stock mid model.
pub fn subject() -> Option<TractorKind> {
    *SUBJECT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Camera for the current tractor shot, if the tour is running.
pub fn camera_override() -> Option<CameraSnapshot> {
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner())
}

fn look_at(eye: [f32; 3], target: [f32; 3]) -> CameraSnapshot {
    let d = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
    let yaw = d[0].atan2(d[2]);
    let horiz = (d[0] * d[0] + d[2] * d[2]).sqrt().max(1e-3);
    let pitch = (d[1] / horiz).atan();
    CameraSnapshot::from_pose(eye, yaw, pitch)
}

fn frame_camera(
    kind: TractorKind,
    state: &voxel_vehicle::VehicleState,
    close_front: bool,
) -> CameraSnapshot {
    let spec = voxel_vehicle::spec_of(kind);
    // Front-left three-quarter. Distance follows the tractor's length so the
    // field tractor is not cropped and the utility tractor is not tiny.
    // This side of the yard spawn is open; the other side meets the house.
    let reach = spec.front_overhang + 36.0;
    let wide = [-reach * 0.62, 72.0, reach * 0.78];
    if close_front {
        let hitch = voxel_vehicle::front_hitch(kind);
        // Stay on the same open sight line as the three-quarter shot, closer
        // to the pin, so the camera is not inside the house or the tractor.
        let eye_local = [
            wide[0] + (hitch[0] - wide[0]) * 0.28,
            wide[1] + (hitch[1] + 20.0 - wide[1]) * 0.28,
            wide[2] + (hitch[2] - wide[2]) * 0.22,
        ];
        return look_at(state.to_world(eye_local), state.to_world(hitch));
    }
    let eye = state.to_world(wide);
    let target = state.to_world([0.0, 52.0, spec.wheelbase * 0.35]);
    look_at(eye, target)
}

/// One sim tick of the tour. No-op without `--tractor-shots`.
pub fn tick(step: &StepContext<'_>, machinery: &mut Machinery, world: &voxel_bricks::BrickMap) {
    let Some(dir) = TRACTOR_SHOTS.get() else {
        return;
    };
    if step.app.capture_pending() {
        return;
    }
    let frames = step.app.frame_stats().frames;
    let mut guard = TOUR.lock().unwrap_or_else(|e| e.into_inner());
    let tour = guard.get_or_insert(Tour {
        item: 0,
        phase: Phase::Warmup,
        since_frame: frames,
        home: None,
    });
    if tour.home.is_none() {
        tour.home = Some((machinery.tractor.state.pos, machinery.tractor.state.yaw));
    }
    let (home_pos, home_yaw) = tour.home.unwrap();

    // Keep the stock implements out of the shot. They stay in the session
    // only; the map itself is unchanged.
    for implement in &mut machinery.implements {
        implement.state.pos[0] = home_pos[0] + 2400.0;
        implement.state.attached = false;
    }

    if tour.item >= SHOTS.len() {
        tour.phase = Phase::Done;
        step.app.request_exit();
        return;
    }
    let (name, kind, close) = SHOTS[tour.item];
    *SUBJECT.lock().unwrap_or_else(|e| e.into_inner()) = Some(kind);

    let spec = voxel_vehicle::spec_of(kind);
    machinery.tractor.spec = spec;
    machinery.tractor.kind = kind;
    machinery.tractor.state.pos = home_pos;
    machinery.tractor.state.yaw = home_yaw;
    machinery.tractor.state.speed = 0.0;
    machinery.tractor.state.steer = 0.0;
    machinery.tractor.state.engine_on = true;
    if let Some(y) = voxel_vehicle::ground_under(
        world,
        machinery.tractor.state.pos[0],
        machinery.tractor.state.pos[2],
        machinery.tractor.state.pos[1] + 80.0,
        80.0,
    ) {
        machinery.tractor.state.pos[1] = y;
    }
    *CAMERA.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(frame_camera(kind, &machinery.tractor.state, close));

    match tour.phase {
        Phase::Warmup => {
            if frames >= tour.since_frame + WARMUP_FRAMES {
                tour.phase = Phase::Settle;
                tour.since_frame = frames;
            }
        }
        Phase::Settle => {
            if frames >= tour.since_frame + SETTLE_FRAMES {
                let path = format!("{dir}/{name}.ppm");
                let cam = frame_camera(kind, &machinery.tractor.state, close);
                log::info!(
                    "tractor shot → {path} kind={} pos={:?} yaw={:.2} eye={:?} hitch={:?}",
                    kind.id(),
                    machinery.tractor.state.pos,
                    machinery.tractor.state.yaw,
                    cam.eye,
                    machinery
                        .tractor
                        .state
                        .to_world(voxel_vehicle::front_hitch(kind))
                );
                step.app.capture_next_frame(path);
                tour.phase = Phase::Shot;
            }
        }
        Phase::Shot => {
            tour.item += 1;
            tour.phase = Phase::Settle;
            tour.since_frame = frames;
            if tour.item >= SHOTS.len() {
                tour.phase = Phase::Done;
                *SUBJECT.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *CAMERA.lock().unwrap_or_else(|e| e.into_inner()) = None;
                step.app.request_exit();
            }
        }
        Phase::Done => step.app.request_exit(),
    }
}
