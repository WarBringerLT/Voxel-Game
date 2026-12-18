//! The drivable tractor in play: enter / exit, controls, cameras.
//!
//! | Key | On foot | Driving |
//! |---|---|---|
//! | `F` | enter when looking at the tractor up close | get out |
//! | `E` | — | engine on / off |
//! | `W` / `S` | walk | throttle / gentle brake, then reverse |
//! | `A` / `D` | strafe | steer |
//! | Space | jump | hard brake |
//! | `V` | — | cab view ↔ chase camera |

use voxel_bricks::BrickMap;
use voxel_engine::app::StepContext;
use voxel_march::CameraSnapshot;
use voxel_player::{PlayerController, SolidWorld};
use voxel_vehicle::{
    DriveInput, DriveSpec, TractorKind, VehicleState, WithVehicles, YawBox, spec_of, vehicle_boxes,
};
use voxel_walkable_map::SpawnPose;

use crate::settings::{BindAction, ControlBinds};
use crate::walls::Walled;

/// How far the player can reach to get in (cubes, ≈ 3.5 m).
pub const ENTER_REACH: f32 = 138.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VehicleCamera {
    Cab,
    Chase,
}

/// The tractor and who is driving it.
#[derive(Debug, Clone)]
pub struct Tractor {
    /// Catalog model being driven (mesh, hitch points, handling).
    pub kind: TractorKind,
    pub spec: DriveSpec,
    pub state: VehicleState,
    pub occupied: bool,
    pub camera: VehicleCamera,
    /// Free look relative to the heading while driving (radians).
    pub look_yaw: f32,
    pub look_pitch: f32,
    /// Seconds since the engine started (beacon flash).
    pub beacon_t: f32,
    /// Pedals for scripted runs (`--play-shots`); used when nobody drives.
    pub script: Option<DriveInput>,
    /// Entering is refused with this notice (another farm's / driven by
    /// another player). Set by `vehicle_net`.
    pub blocked: Option<String>,
    /// A refused entry waiting to be shown as a notice.
    pub refused: Option<String>,
}

/// What the driver sees on the HUD.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleHud {
    pub speed_kmh: f32,
    pub max_kmh: f32,
    pub rpm: f32,
    pub max_rpm: f32,
    pub fuel_frac: f32,
    pub fuel_l: f32,
    pub engine_on: bool,
    pub gear: &'static str,
    pub chase: bool,
}

impl Tractor {
    pub fn new(spawn: SpawnPose) -> Self {
        let spec = spec_of(TractorKind::Mid);
        let state = VehicleState::parked(&spec, spawn.position_voxels, spawn.yaw_radians);
        Self::with_kind(TractorKind::Mid, state)
    }

    /// A drivable tractor of `kind` in `state` (nobody in it).
    pub fn with_kind(kind: TractorKind, state: VehicleState) -> Self {
        Self {
            kind,
            spec: spec_of(kind),
            state,
            occupied: false,
            camera: VehicleCamera::Cab,
            look_yaw: 0.0,
            look_pitch: -0.08,
            beacon_t: 0.0,
            script: None,
            blocked: None,
            refused: None,
        }
    }

    pub fn boxes(&self) -> [YawBox; 2] {
        vehicle_boxes(&self.spec, &self.state)
    }

    /// True when the player at `eye` looking along `dir` can get in.
    pub fn in_reach(&self, eye: [f32; 3], dir: [f32; 3]) -> bool {
        !self.occupied
            && self
                .state
                .ray_hit(&self.spec, eye, dir, ENTER_REACH)
                .is_some()
    }

    pub fn enter(&mut self) {
        if let Some(why) = &self.blocked {
            self.refused = Some(why.clone());
            return;
        }
        self.occupied = true;
        self.look_yaw = 0.0;
        self.look_pitch = -0.08;
        log::info!(
            "entered the {} (F exits, E engine, V camera)",
            self.kind.name()
        );
    }

    /// Gets out on the driver's side (or the other side / behind when that
    /// is blocked). Returns the new player.
    pub fn exit(&mut self, world: &BrickMap, sensitivity: f32) -> PlayerController {
        self.occupied = false;
        let player = exit_vehicle(
            world,
            &self.state,
            &self.spec,
            &self.boxes(),
            self.look_yaw,
            sensitivity,
        );
        log::info!("left the tractor at {:?}", player.feet_position());
        player
    }

    /// One tick while driving (`step` input) or parked (no input).
    pub fn tick(
        &mut self,
        step: Option<(&StepContext<'_>, &ControlBinds, f32)>,
        world: &BrickMap,
        dt: f32,
        load: &voxel_vehicle::TowLoad,
    ) {
        let mut input = DriveInput::default();
        if let Some((step, binds, sensitivity)) = step {
            input = drive_input(step, binds);
            if step.input.key_pressed(binds.key(BindAction::VehicleCamera)) {
                self.camera = self.camera.toggled();
            }
            free_look(
                step,
                sensitivity,
                self.state.speed,
                dt,
                &mut self.look_yaw,
                &mut self.look_pitch,
            );
        }
        if step.is_none()
            && let Some(script) = self.script
        {
            input = script;
        }
        let was_on = self.state.engine_on;
        self.state
            .step_towing(&self.spec, &input, dt, &Walled(world), load);
        if self.state.engine_on != was_on {
            log::info!(
                "tractor engine {} (fuel {:.1} L)",
                if self.state.engine_on {
                    "started"
                } else {
                    "stopped"
                },
                self.state.fuel_l
            );
        }
        if self.state.engine_on {
            self.beacon_t += dt;
        }
    }

    /// Camera while driving.
    pub fn camera(&self, world: &BrickMap) -> CameraSnapshot {
        vehicle_camera(
            world,
            &self.state,
            &self.spec,
            self.camera,
            self.look_yaw,
            self.look_pitch,
        )
    }

    pub fn hud(&self) -> VehicleHud {
        vehicle_hud(&self.state, &self.spec, self.camera)
    }

    /// Beacon flash phase 0..1.
    pub fn beacon_phase(&self) -> f32 {
        (self.beacon_t * 1.6).fract()
    }
}

impl VehicleCamera {
    pub fn toggled(self) -> Self {
        match self {
            Self::Cab => Self::Chase,
            Self::Chase => Self::Cab,
        }
    }
}

/// Pedals and engine key this tick.
pub(crate) fn drive_input(step: &StepContext<'_>, binds: &ControlBinds) -> DriveInput {
    let key = |a: BindAction| step.input.key_down(binds.key(a));
    let pad = step.input.device();
    let forward = key(BindAction::MoveForward);
    let back = key(BindAction::MoveBack);
    DriveInput {
        // Keyboard remains full travel; analog works with no direction key.
        pedal: (forward || back || pad.throttle > 0.0).then_some(if forward || back {
            1.0
        } else {
            pad.throttle.clamp(0.0, 1.0)
        }),
        wheel: (pad.steer.abs() > 0.01).then_some(
            (pad.steer + f32::from(u8::from(key(BindAction::MoveRight)))
                - f32::from(u8::from(key(BindAction::MoveLeft))))
            .clamp(-1.0, 1.0),
        ),
        analog_brake: pad.brake,
        forward,
        back,
        left: key(BindAction::MoveLeft),
        right: key(BindAction::MoveRight),
        brake: key(BindAction::Jump),
        toggle_engine: step.input.key_pressed(binds.key(BindAction::Engine)),
    }
}

/// Mouse free look relative to the heading.
pub(crate) fn free_look(
    step: &StepContext<'_>,
    sensitivity: f32,
    speed: f32,
    dt: f32,
    look_yaw: &mut f32,
    look_pitch: &mut f32,
) {
    let (dx, dy) = step.input.mouse_delta();
    let k = 0.0025 * sensitivity;
    *look_yaw = (*look_yaw + dx * k).clamp(-2.6, 2.6);
    *look_pitch = (*look_pitch - dy * k).clamp(-1.2, 1.1);
    // Without mouse input the view eases back toward the road.
    if dx == 0.0 && speed.abs() > 2.0 {
        *look_yaw *= 1.0 - (dt * 0.6).min(1.0);
    }
}

/// Where a driver getting out stands: the driver's side, else the other
/// side, behind, or ahead; on the roof when all are blocked.
pub(crate) fn exit_vehicle(
    world: &BrickMap,
    state: &VehicleState,
    spec: &DriveSpec,
    boxes: &[YawBox],
    look_yaw: f32,
    sensitivity: f32,
) -> PlayerController {
    let world = &Walled(world);
    let solid = WithVehicles { world, boxes };
    let o = spec.exit_offset;
    let candidates = [
        o,
        [-o[0], o[1], o[2]],
        [0.0, 0.0, -spec.rear_overhang - 30.0],
        [0.0, 0.0, spec.front_overhang + 30.0],
    ];
    let mut chosen = None;
    for c in candidates {
        let mut feet = state.to_world(c);
        feet[1] = state.pos[1] + 2.0;
        let player = PlayerController::with_default_config(feet, state.yaw);
        let aabb = player.config().collider_at_feet(feet);
        if !solid.box_hits_solid(aabb) {
            chosen = Some(player);
            break;
        }
    }
    let mut player = chosen.unwrap_or_else(|| {
        let mut feet = state.to_world(o);
        feet[1] = state.pos[1] + spec.height + 4.0;
        PlayerController::with_default_config(feet, state.yaw)
    });
    player.set_mouse_sensitivity_scale(sensitivity);
    player.snap_to_world(&solid);
    player.set_look(state.yaw + look_yaw, 0.0);
    player
}

/// Cab view or chase camera behind `state`.
pub(crate) fn vehicle_camera(
    world: &BrickMap,
    state: &VehicleState,
    spec: &DriveSpec,
    mode: VehicleCamera,
    look_yaw: f32,
    look_pitch: f32,
) -> CameraSnapshot {
    let yaw = state.yaw + look_yaw;
    match mode {
        VehicleCamera::Cab => {
            let eye = state.eye(spec);
            CameraSnapshot::new(eye, yaw, look_pitch + state.pitch * look_yaw.cos())
        }
        VehicleCamera::Chase => {
            let target = state.to_world([0.0, 110.0, 60.0]);
            let pitch = (look_pitch - 0.22).clamp(-1.2, 0.6);
            let (sy, cy) = yaw.sin_cos();
            let (sp, cp) = pitch.sin_cos();
            let dir = [sy * cp, sp, cy * cp];
            let mut dist = 560.0f32;
            // Pull in when terrain or buildings are in the way.
            let mut t = 170.0;
            while t < dist {
                let p = [
                    target[0] - dir[0] * t,
                    target[1] - dir[1] * t,
                    target[2] - dir[2] * t,
                ];
                // Keep ~25 cm of clearance so the near plane never
                // slices into eaves, walls or the ground.
                let blocked = [
                    [0.0, 0.0, 0.0],
                    [10.0, 0.0, 0.0],
                    [-10.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, -10.0, 0.0],
                    [0.0, 0.0, 10.0],
                    [0.0, 0.0, -10.0],
                ]
                .iter()
                .any(|o| {
                    world.is_solid_at(voxel_bricks::VoxelPos::new(
                        (p[0] + o[0]).floor() as i32,
                        (p[1] + o[1]).floor() as i32,
                        (p[2] + o[2]).floor() as i32,
                    ))
                });
                if blocked {
                    dist = (t - 20.0).max(150.0);
                    break;
                }
                t += 3.0;
            }
            let eye = [
                target[0] - dir[0] * dist,
                target[1] - dir[1] * dist,
                target[2] - dir[2] * dist,
            ];
            CameraSnapshot::new(eye, yaw, pitch)
        }
    }
}

pub(crate) fn vehicle_hud(
    state: &VehicleState,
    spec: &DriveSpec,
    mode: VehicleCamera,
) -> VehicleHud {
    VehicleHud {
        speed_kmh: state.speed_kmh(),
        max_kmh: spec.max_forward_ms * 3.6,
        rpm: state.rpm,
        max_rpm: spec.max_rpm,
        fuel_frac: state.fuel_fraction(spec),
        fuel_l: state.fuel_l,
        engine_on: state.engine_on,
        gear: state.gear.label(),
        chase: mode == VehicleCamera::Chase,
    }
}

/// Interpolates two vehicle poses for drawing between sim ticks.
pub fn lerp_state(a: &VehicleState, b: &VehicleState, t: f32) -> VehicleState {
    let l = |x: f32, y: f32| x + (y - x) * t;
    VehicleState {
        pos: [
            l(a.pos[0], b.pos[0]),
            l(a.pos[1], b.pos[1]),
            l(a.pos[2], b.pos[2]),
        ],
        yaw: l(a.yaw, b.yaw),
        pitch: l(a.pitch, b.pitch),
        roll: l(a.roll, b.roll),
        steer: l(a.steer, b.steer),
        rolled: l(a.rolled, b.rolled),
        ..b.clone()
    }
}

/// Interpolates two implement poses for drawing between sim ticks.
pub fn lerp_implement(
    a: &voxel_vehicle::ImplementState,
    b: &voxel_vehicle::ImplementState,
    t: f32,
) -> voxel_vehicle::ImplementState {
    let l = |x: f32, y: f32| x + (y - x) * t;
    let mut dyaw = b.yaw - a.yaw;
    if dyaw > std::f32::consts::PI {
        dyaw -= std::f32::consts::TAU;
    } else if dyaw < -std::f32::consts::PI {
        dyaw += std::f32::consts::TAU;
    }
    voxel_vehicle::ImplementState {
        pos: [
            l(a.pos[0], b.pos[0]),
            l(a.pos[1], b.pos[1]),
            l(a.pos[2], b.pos[2]),
        ],
        yaw: a.yaw + dyaw * t,
        pitch: l(a.pitch, b.pitch),
        roll: l(a.roll, b.roll),
        fold: l(a.fold, b.fold),
        unload: l(a.unload, b.unload),
        rolled: l(a.rolled, b.rolled),
        ..b.clone()
    }
}
