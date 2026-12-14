//! The combine harvester in play: drive, header and auger keys, camera and
//! save. The model, drive sim and grain tank are
//! `voxel_vehicle::Harvester`; cutting and unloading happen in
//! [`crate::machinery::Machinery::tick`].
//!
//! | Key (default) | Driving |
//! |---|---|
//! | `R` | header on / off |
//! | `T` | unloading auger open / close |
//! | `E`, `V`, `F`, WASD, Space | as in the tractor |

use serde::{Deserialize, Serialize};
use voxel_bricks::BrickMap;
use voxel_engine::app::StepContext;
use voxel_march::CameraSnapshot;
use voxel_player::PlayerController;
use voxel_vehicle::{DriveInput, HARVESTER_TANK_L, Harvester, harvester_spec};
use voxel_walkable_map::starter_field_rects;

use crate::drive::{
    VehicleCamera, VehicleHud, drive_input, exit_vehicle, free_look, vehicle_camera, vehicle_hud,
};
use crate::settings::{BindAction, ControlBinds, key_label};

/// What `progress.json` keeps of the harvester.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CombineSave {
    pos: [f32; 3],
    yaw: f32,
    fuel_l: f32,
    tank_l: f32,
}

/// Header, auger and tank readout.
#[derive(Debug, Clone, PartialEq)]
pub struct CombineHud {
    pub header_on: bool,
    pub auger_open: bool,
    pub tank_l: f32,
    pub capacity_l: f32,
    pub keys: String,
}

/// The farm's harvester and who is driving it.
#[derive(Debug, Clone)]
pub struct Combine {
    pub h: Harvester,
    pub occupied: bool,
    camera: VehicleCamera,
    look_yaw: f32,
    look_pitch: f32,
    beacon_t: f32,
}

impl Combine {
    fn new(h: Harvester) -> Self {
        Self {
            h,
            occupied: false,
            camera: VehicleCamera::Cab,
            look_yaw: 0.0,
            look_pitch: -0.08,
            beacon_t: 0.0,
        }
    }

    /// A newly delivered harvester: full tank of fuel, at the south-west
    /// corner of field 1 (no road or building lies inside a starter field),
    /// facing north up the crop.
    pub fn delivered(world: &BrickMap) -> Self {
        let [x0, z0, _, _] = starter_field_rects()[0].1;
        let (x, z) = (x0 + 120, z0 + 100);
        let y = world.max_solid_y(x, z).map_or(26.0, |y| y as f32 + 1.0);
        Self::new(Harvester::parked([x as f32, y, z as f32], 0.0))
    }

    pub fn restore(save: CombineSave) -> Self {
        let mut h = Harvester::parked(save.pos, save.yaw);
        h.state.fuel_l = save.fuel_l.clamp(0.0, harvester_spec().fuel_capacity_l);
        h.tank_l = save.tank_l.clamp(0.0, HARVESTER_TANK_L);
        Self::new(h)
    }

    pub fn save(&self) -> CombineSave {
        CombineSave {
            pos: self.h.state.pos,
            yaw: self.h.state.yaw,
            fuel_l: self.h.state.fuel_l,
            tank_l: self.h.tank_l,
        }
    }

    pub fn enter(&mut self) {
        self.occupied = true;
        self.look_yaw = 0.0;
        self.look_pitch = -0.08;
    }

    /// Gets out. Returns the new player.
    pub fn exit(&mut self, world: &BrickMap, sensitivity: f32) -> PlayerController {
        self.occupied = false;
        exit_vehicle(
            world,
            &self.h.state,
            &harvester_spec(),
            &self.h.boxes(),
            self.look_yaw,
            sensitivity,
        )
    }

    /// One tick; `controls` only counts while someone is in the seat.
    pub fn tick(
        &mut self,
        controls: Option<(&StepContext<'_>, &ControlBinds, f32)>,
        world: &BrickMap,
        dt: f32,
    ) {
        let mut input = DriveInput::default();
        if let Some((step, binds, sensitivity)) = controls.filter(|_| self.occupied) {
            input = drive_input(step, binds);
            if step.input.key_pressed(binds.key(BindAction::VehicleCamera)) {
                self.camera = self.camera.toggled();
            }
            if step.input.key_pressed(binds.key(BindAction::Header)) {
                self.h.toggle_header();
            }
            if step.input.key_pressed(binds.key(BindAction::Auger)) {
                self.h.toggle_auger();
            }
            free_look(
                step,
                sensitivity,
                self.h.state.speed,
                dt,
                &mut self.look_yaw,
                &mut self.look_pitch,
            );
        }
        self.h.step(&input, dt, world);
        if self.h.state.engine_on {
            self.beacon_t += dt;
        }
    }

    pub fn camera(&self, world: &BrickMap) -> CameraSnapshot {
        vehicle_camera(
            world,
            &self.h.state,
            &harvester_spec(),
            self.camera,
            self.look_yaw,
            self.look_pitch,
        )
    }

    pub fn vehicle_hud(&self) -> VehicleHud {
        vehicle_hud(&self.h.state, &harvester_spec(), self.camera)
    }

    pub fn hud(&self, binds: &ControlBinds) -> CombineHud {
        let key = |a| key_label(binds.key(a));
        CombineHud {
            header_on: self.h.header_on,
            auger_open: self.h.auger_target > 0.5,
            tank_l: self.h.tank_l,
            capacity_l: HARVESTER_TANK_L,
            keys: format!(
                "{} header    {} auger",
                key(BindAction::Header),
                key(BindAction::Auger)
            ),
        }
    }

    pub fn beacon_phase(&self) -> f32 {
        (self.beacon_t * 1.6).fract()
    }
}
