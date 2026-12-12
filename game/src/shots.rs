//! `--play-shots <DIR>`: a scripted tour of play for unattended checks.
//!
//! After the farm loads it captures, in order: the spawn view, the
//! machinery park (plough, seed drill and sprayer folded), the tractor
//! hitched to the plough, the plough unfolding and open, ploughing, sowing
//! and fertilizing a strip of field, the worked strip from the side and up
//! close, then exits. Timing is in simulation seconds, so slow software
//! renderers produce the same shots.

use std::sync::OnceLock;

use voxel_engine::app::StepContext;
use voxel_field::{Cover, FieldMap};
use voxel_vehicle::DriveInput;

use crate::drive::VehicleCamera;
use crate::machinery::Machinery;
use crate::map_ui::MapView;

/// Output folder for the scripted shots (set from the CLI).
pub static PLAY_SHOTS: OnceLock<String> = OnceLock::new();

/// Start of the worked strip: (x, z) of the tractor's first pass.
static STRIP: OnceLock<Option<(f32, f32)>> = OnceLock::new();

/// Tour clock (sim seconds); it stops while a shot waits for its frame,
/// so slow renderers never skip or blur shots.
static TOUR_T: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);

/// Where the tractor parked when the tour began.
static TRACTOR0: OnceLock<([f32; 3], f32)> = OnceLock::new();

/// Chase-camera look offset during the tour: from behind-left, so the
/// implement is in view.
const CHASE_LOOK: f32 = 0.85;

/// Worked area seen by the tour: [min x, min z, max x, max z].
static WORKED: std::sync::Mutex<[f32; 4]> =
    std::sync::Mutex::new([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);

/// Strip length the passes need (cubes, along +z).
const STRIP_LEN: i32 = 600;

/// Finds a field area at least ~9 m wide and [`STRIP_LEN`] long.
fn find_strip(fields: &FieldMap, near: [f32; 3]) -> Option<(f32, f32)> {
    let field = |x: i32, z: i32| {
        matches!(
            fields.cover(x, z),
            Some(Cover::Growing | Cover::Harvested | Cover::Harrowed)
        )
    };
    let mut bb = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    let mut n = 0usize;
    for ((x, z), _) in fields.iter_cells() {
        n += 1;
        bb = [bb[0].min(x), bb[1].min(z), bb[2].max(x), bb[3].max(z)];
    }
    log::info!("play shots: {n} field columns in {bb:?}, tractor near {near:?}");
    let mut best: Option<(f32, (f32, f32))> = None;
    for gx in -60..60 {
        for gz in 0..60 {
            let x = near[0] as i32 + gx * 40;
            let z = near[2] as i32 + gz * 40;
            let ok = (0..=STRIP_LEN)
                .step_by(50)
                .all(|dz| (-140..=380).step_by(40).all(|dx| field(x + dx, z + dz)));
            if ok {
                let d = ((x as f32 - near[0]).powi(2) + (z as f32 - near[2]).powi(2)).sqrt();
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, (x as f32, z as f32)));
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// Stands the player at `from` (feet) looking at `target`.
fn stand_and_look(
    player: &mut voxel_player::PlayerController,
    world: &voxel_bricks::BrickMap,
    from: [f32; 3],
    target: [f32; 3],
) {
    *player = voxel_player::PlayerController::with_default_config(from, 0.0);
    player.snap_to_world(world);
    let eye = player.camera_pose().eye;
    let d = [target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]];
    let yaw = d[0].atan2(d[2]);
    let pitch = (d[1] / (d[0] * d[0] + d[2] * d[2]).sqrt()).atan();
    player.set_look(yaw, pitch);
}

/// Puts the tractor on the ground under it.
fn drop_to_ground(s: &mut voxel_vehicle::VehicleState, world: &voxel_bricks::BrickMap) {
    if let Some(y) = voxel_vehicle::ground_under(world, s.pos[0], s.pos[2], s.pos[1] + 60.0, 60.0) {
        s.pos[1] = y;
    }
}

/// Puts the tractor at the strip start (offset `dx`), heading +z, with
/// implement `k` hitched and unfolded.
fn line_up(
    m: &mut Machinery,
    world: &voxel_bricks::BrickMap,
    start: (f32, f32),
    dx: f32,
    k: usize,
) {
    let t = &mut m.tractor;
    t.state.pos = [start.0 + dx, t.state.pos[1], start.1 + 330.0];
    t.state.yaw = 0.0;
    t.state.speed = 0.0;
    t.state.steer = 0.0;
    t.state.engine_on = true;
    drop_to_ground(&mut t.state, world);
    for j in 0..m.implements.len() {
        if j != k {
            m.park(j);
        }
    }
    m.hitch_in_place(k, 1.0);
}

/// One step of the tour; returns true while it drives the machinery itself.
#[allow(clippy::too_many_arguments)]
pub fn tick(
    step: &StepContext<'_>,
    _play_time: f32,
    player: &mut voxel_player::PlayerController,
    m: &mut Machinery,
    world: &voxel_bricks::BrickMap,
    fields: &mut FieldMap,
    map: &mut MapView,
    _map_data: &crate::map_ui::MapData,
) -> bool {
    let Some(dir) = PLAY_SHOTS.get() else {
        return false;
    };
    if step.app.capture_pending() {
        // Freeze the scene until the render thread takes the shot.
        return true;
    }
    let dt = step.dt;
    let t = {
        let mut g = TOUR_T.lock().unwrap_or_else(|e| e.into_inner());
        *g += dt;
        *g
    };
    let at = |s: f32| t >= s && t - dt < s;
    let shot = |name: &str| {
        let path = format!("{dir}/{name}.ppm");
        log::info!("play shot → {path}");
        step.app.capture_next_frame(path);
    };
    map.open = false;
    let home = *TRACTOR0.get_or_init(|| (m.tractor.state.pos, m.tractor.state.yaw));
    if at(1.0) {
        shot("01_spawn");
    }
    let start = *STRIP.get_or_init(|| {
        let s = find_strip(fields, home.0);
        log::info!("play shots: field strip at {s:?}");
        s
    });

    // Showroom: each implement folded and unfolded on the yard, seen from
    // the front-left (drawbar side), the tractor parked out of the way.
    const NAMES: [&str; 3] = ["plough", "seed_drill", "sprayer"];
    for (k, name) in NAMES.iter().enumerate() {
        for f in 0..2 {
            let t0 = 1.5 + (k * 2 + f) as f32 * 1.3;
            if at(t0) {
                for j in 0..3 {
                    m.park(j);
                }
                // Out in the open: the middle of the tour's field, or the
                // gravel north of the machinery park.
                let mut at_pos = m.parks[1].position_voxels;
                match start {
                    Some(st) => {
                        at_pos[0] = st.0 + 120.0;
                        at_pos[2] = st.1 + 300.0;
                        at_pos[1] = home.0[1] + 30.0;
                    }
                    None => at_pos[2] += 330.0,
                }
                at_pos[1] += 4.0;
                let i = &mut m.implements[k];
                i.state.pos = at_pos;
                i.state.yaw = 0.0;
                i.state.fold = f as f32;
                i.state.fold_target = f as f32;
                for _ in 0..30 {
                    i.state.settle(&i.spec, None, world, 0.1);
                }
                // (angle from the front, distance) per implement.
                let (a, d): (f32, f32) = match (k, f) {
                    (0, _) => (1.25, 470.0),
                    (1, _) => (0.75, 430.0),
                    (_, 0) => (0.9, 430.0),
                    _ => (2.5, 560.0),
                };
                let p = i.state.pos;
                stand_and_look(
                    player,
                    world,
                    [p[0] - d * a.sin(), p[1] + 1.0, p[2] + d * a.cos() - 60.0],
                    [p[0], p[1] + 25.0, p[2] - 60.0],
                );
            }
            if at(t0 + 1.0) {
                shot(&format!(
                    "{:02}_{}_{}",
                    2 + k * 2 + f,
                    name,
                    if f == 0 { "folded" } else { "open" }
                ));
            }
        }
    }
    if at(9.4) {
        // Back the tractor onto the plough's drawbar and hitch it.
        for j in 0..3 {
            m.park(j);
        }
        let p = m.implements[0].state.clone();
        let eye = p.eye_world(&m.implements[0].spec);
        let tr = &mut m.tractor;
        tr.state.yaw = p.yaw;
        let (s, c) = p.yaw.sin_cos();
        let h = voxel_vehicle::tractor_hitch();
        tr.state.pos = [eye[0] - h[2] * s, eye[1] + 10.0, eye[2] - h[2] * c];
        drop_to_ground(&mut tr.state, world);
        tr.enter();
        tr.state.engine_on = true;
        tr.camera = VehicleCamera::Chase;
        tr.look_yaw = CHASE_LOOK;
        tr.look_pitch = -0.35;
        m.hitch_in_place(0, 0.0);
    }
    if at(10.4) {
        shot("08_plough_hitched");
    }
    if at(10.7) {
        m.implements[0].state.toggle_fold();
    }
    if at(12.3) {
        shot("09_plough_unfolding");
    }
    if at(15.0) {
        shot("10_plough_unfolded");
    }
    let Some(start) = start else {
        if t > 15.5 {
            log::warn!("play shots: no field strip found; ending tour");
            step.app.request_exit();
        }
        m.tractor.script = None;
        if m.tractor.occupied {
            m.tick(None, world, fields, dt);
        }
        return m.tractor.occupied;
    };
    // Passes: (start, end, dx offset, implement).
    // The tractor drives until it nears the far end of the field.
    let passes: [(f32, f32, f32, usize); 4] = [
        (15.3, 23.3, 0.0, 0),
        (23.3, 31.3, 160.0, 0),
        (31.3, 37.3, 80.0, 1),
        (37.3, 42.3, 80.0, 2),
    ];
    let end_z = start.1 + STRIP_LEN as f32 + 20.0;
    let mut script = None;
    for &(t0, t1, dx, k) in &passes {
        if at(t0) {
            line_up(m, world, start, dx, k);
            m.tractor.look_yaw = CHASE_LOOK;
            m.tractor.look_pitch = -0.35;
        }
        if (t0..t1).contains(&t) {
            let go = t < t1 - 1.0 && m.tractor.state.pos[2] < end_z;
            script = Some(DriveInput {
                forward: go,
                brake: !go,
                ..DriveInput::default()
            });
        }
    }
    m.tractor.script = script;
    if let Some(k) = m.hitched()
        && let Some(bar) = m.implements[k].state.last_bar
    {
        let mut w = WORKED.lock().unwrap_or_else(|e| e.into_inner());
        for p in bar {
            *w = [
                w[0].min(p[0]),
                w[1].min(p[1]),
                w[2].max(p[0]),
                w[3].max(p[1]),
            ];
        }
    }
    if at(19.3) {
        shot("11_ploughing");
    }
    if at(35.3) {
        shot("12_sowing");
    }
    if at(40.3) {
        shot("13_fertilizing");
    }
    if at(42.4) {
        m.tractor.script = None;
        m.tractor.state.speed = 0.0;
        *player = m.tractor.exit(world, 1.0);
        for k in 0..3 {
            m.park(k);
        }
        m.tractor.state.pos = home.0;
        m.tractor.state.yaw = home.1;
        let w = *WORKED.lock().unwrap_or_else(|e| e.into_inner());
        log::info!("play shots: worked area {w:?}");
        let y = player.feet_position()[1];
        let cx = (w[0] + w[2]) * 0.5;
        let cz = (w[1] + w[3]) * 0.5;
        stand_and_look(
            player,
            world,
            [w[0] - 260.0, y + 1.0, cz - 260.0],
            [cx, y - 40.0, cz + 40.0],
        );
    }
    if at(43.7) {
        shot("14_strip_side");
    }
    if at(44.0) {
        let w = *WORKED.lock().unwrap_or_else(|e| e.into_inner());
        let y = player.feet_position()[1];
        let cx = (w[0] + w[2]) * 0.5;
        stand_and_look(
            player,
            world,
            [cx - 40.0, y + 1.0, w[1] - 70.0],
            [cx, y - 50.0, w[1] + 90.0],
        );
    }
    if at(45.2) {
        shot("15_strip_close");
    }
    if t > 46.0 {
        step.app.request_exit();
    }
    let driving = m.tractor.occupied;
    if driving {
        if let Some(p) = m.tick(None, world, fields, dt) {
            log::debug!("tour prompt: {p}");
        }
        if m.tractor.state.bumped {
            log::warn!(
                "play shots: tractor blocked at {:?} (hits {})",
                m.tractor.state.pos,
                m.tractor.state.body_hits(&m.tractor.spec, world)
            );
        }
    }
    driving
}
