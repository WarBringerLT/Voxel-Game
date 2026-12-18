//! The combine harvester in play: drive, header and auger keys, camera,
//! headers standing in the world and the save. The model, drive sim and
//! grain tank are `voxel_vehicle::Harvester`; cutting and unloading happen
//! in [`crate::machinery::Machinery::tick`].
//!
//! | Key (default) | Driving |
//! |---|---|
//! | `H` | attach / detach the header |
//! | `L` | header down / up |
//! | `R` | header on / off |
//! | `T` | unloading auger out / in |
//! | `U` | dump the tank through the auger |
//! | `E`, `V`, `F`, WASD, Space | as in the tractor |

use serde::{Deserialize, Serialize};
use voxel_bricks::{BrickMap, VOXEL_SIZE_M};
use voxel_economy::Produce;
use voxel_engine::app::StepContext;
use voxel_field::CropKind;
use voxel_march::CameraSnapshot;
use voxel_player::PlayerController;
use voxel_vehicle::{
    AttachError, DetachedHeader, DriveInput, HEADERS, Harvester, HeaderSpec, STARTER_HEADER_ID,
    harvester_spec, header_spec,
};
use voxel_walkable_map::starter_field_rects;

use crate::condition;
use crate::drive::{
    VehicleCamera, VehicleHud, drive_input, exit_vehicle, free_look, vehicle_camera, vehicle_hud,
};
use crate::hud::{StatusBox, StatusStack, Tone};
use crate::machinery::Machinery;
use crate::settings::{BindAction, ControlBinds, key_label};
use crate::theme::Icon;

/// A header this close (cubes) to the combine is offered to the driver.
const HEADER_GUIDE: f32 = 500.0;

/// What `progress.json` keeps of the harvester.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombineSave {
    pos: [f32; 3],
    yaw: f32,
    fuel_l: f32,
    tank_l: f32,
    /// Fitted header id, empty for none. Saves from before modular headers
    /// lack it and get the starter header.
    #[serde(default = "starter_header_id")]
    header: String,
    #[serde(default)]
    lowered: bool,
    /// [`CropKind`] in the tank.
    #[serde(default)]
    crop: Option<u8>,
}

fn starter_header_id() -> String {
    STARTER_HEADER_ID.into()
}

/// What `progress.json` keeps of a header standing in the world.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HeaderSave {
    id: String,
    pos: [f32; 3],
    yaw: f32,
}

/// A header standing in the world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldHeader {
    pub header: DetachedHeader,
    /// Spawned from the F8 developer menu (never saved).
    pub dev: bool,
}

/// What the trailer under the auger holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailerHud {
    pub produce: Option<Produce>,
    pub litres: f32,
    pub capacity_l: f32,
    pub bags: u32,
    pub status: &'static str,
}

/// The farm's harvester and who is driving it.
#[derive(Debug, Clone)]
pub struct Combine {
    pub h: Harvester,
    pub occupied: bool,
    /// Set while a trailer is under the open auger.
    pub trailer: Option<TrailerHud>,
    /// Sampled fuel use and the age of the sample.
    l_per_km: f32,
    fuel_age: f32,
    /// Spawned from the F8 developer menu without owning one (never saved).
    pub dev: bool,
    /// The fitted header came from the developer menu.
    pub(crate) header_dev: bool,
    camera: VehicleCamera,
    look_yaw: f32,
    look_pitch: f32,
    pub(crate) beacon_t: f32,
    /// Seconds until another impact counts.
    impact_cd: f32,
    /// Entering is refused with this notice (set by `vehicle_net`).
    pub blocked: Option<String>,
    /// A refused entry waiting to be shown as a notice.
    pub refused: Option<String>,
}

impl Combine {
    /// Parked, engine on, auger out and pouring.
    #[cfg(test)]
    pub(crate) fn test_dumping(tank_l: f32) -> Self {
        let mut h = Harvester::parked([0.0; 3], 0.0);
        h.state.engine_on = true;
        h.tank_l = tank_l;
        h.crop = Some(CropKind::Wheat);
        h.toggle_auger();
        h.auger = 1.0;
        h.dumping = true;
        Self::new(h)
    }

    fn new(h: Harvester) -> Self {
        Self {
            h,
            occupied: false,
            trailer: None,
            l_per_km: 0.0,
            fuel_age: 0.0,
            dev: false,
            header_dev: false,
            camera: VehicleCamera::Cab,
            look_yaw: 0.0,
            look_pitch: -0.08,
            beacon_t: 0.0,
            impact_cd: 0.0,
            blocked: None,
            refused: None,
        }
    }

    /// A harvester parked at `pos` (roster / farm spawns).
    pub(crate) fn spawn_at(pos: [f32; 3], yaw: f32) -> Self {
        Self::new(Harvester::parked(pos, yaw))
    }

    /// A newly delivered harvester without its header: full tank of fuel, at
    /// the south-west corner of field 1 (no road or building lies inside a
    /// starter field), facing north up the crop.
    pub fn delivered(world: &BrickMap) -> Self {
        let [x0, z0, _, _] = starter_field_rects()[0].1;
        let pos = on_ground(world, x0 + 120, z0 + 100);
        Self::new(Harvester::parked(pos, 0.0))
    }

    pub fn restore(save: CombineSave) -> Self {
        let mut h = Harvester::parked(save.pos, save.yaw);
        h.state.fuel_l = save.fuel_l.clamp(0.0, harvester_spec().fuel_capacity_l);
        h.tank_l = save.tank_l.clamp(0.0, h.spec.tank_l);
        h.crop = save.crop.and_then(CropKind::from_u8);
        if let Some(spec) = header_spec(&save.header)
            && h.fit_header(spec).is_ok()
            && save.lowered
        {
            h.toggle_lower();
            h.lower = 1.0;
        }
        Self::new(h)
    }

    pub fn save(&self) -> CombineSave {
        let header = self.h.header().filter(|_| !self.header_dev);
        CombineSave {
            pos: self.h.state.pos,
            yaw: self.h.state.yaw,
            fuel_l: self.h.state.fuel_l,
            tank_l: self.h.tank_l,
            header: header.map_or_else(String::new, |spec| spec.id.into()),
            lowered: self.h.header_down,
            crop: self.h.crop.map(|c| c as u8),
        }
    }

    pub fn enter(&mut self) {
        if let Some(why) = &self.blocked {
            self.refused = Some(why.clone());
            return;
        }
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
    /// Returns a message for the driver.
    pub fn tick(
        &mut self,
        controls: Option<(&StepContext<'_>, &ControlBinds, f32)>,
        world: &BrickMap,
        dt: f32,
    ) -> Option<String> {
        let mut input = DriveInput::default();
        let mut note = None;
        if let Some((step, binds, sensitivity)) = controls.filter(|_| self.occupied) {
            input = drive_input(step, binds);
            let pressed = |action| step.input.key_pressed(binds.key(action));
            if pressed(BindAction::VehicleCamera) {
                self.camera = self.camera.toggled();
            }
            let header_broken =
                self.h.header().is_some() && condition::broken(self.h.header_condition);
            if pressed(BindAction::Header) {
                note = self.need_header();
                if header_broken && !self.h.header_on {
                    note = Some("The header is broken down: repair it at the garage".into());
                } else if !self.h.toggle_header() && note.is_none() {
                    note = Some("Please lower the harvester attachment first".into());
                }
            }
            if pressed(BindAction::LowerHeader) {
                note = self.need_header();
                if header_broken && !self.h.header_down {
                    note = Some("The header is broken down: repair it at the garage".into());
                } else {
                    self.h.toggle_lower();
                }
            }
            if pressed(BindAction::Auger) {
                self.h.toggle_auger();
            }
            if pressed(BindAction::Dump) {
                note = self.toggle_dump(binds);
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
        self.h.step(&input, dt, &crate::walls::Walled(world));
        if self.h.state.engine_on {
            self.beacon_t += dt;
        }
        // The fuel readout refreshes once a second; engine off zeroes it.
        self.fuel_age += dt;
        if !self.h.state.engine_on {
            self.l_per_km = 0.0;
            self.fuel_age = 1.0;
        } else if self.fuel_age >= 1.0 {
            self.fuel_age = 0.0;
            self.l_per_km = self.h.litres_per_km();
        }
        note
    }

    fn need_header(&self) -> Option<String> {
        self.h
            .header()
            .is_none()
            .then(|| "No header attached".to_string())
    }

    /// Switches pouring; says why when it does not start.
    fn toggle_dump(&mut self, binds: &ControlBinds) -> Option<String> {
        let was = self.h.dumping;
        if self.h.toggle_dump() || was {
            return None;
        }
        Some(if !self.h.auger_open() {
            let key = key_label(binds.key(BindAction::Auger));
            format!("Extend the auger first ({key})")
        } else if !self.h.state.engine_on {
            "Start the engine to dump".to_string()
        } else {
            "The tank is empty".to_string()
        })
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

    /// Normal wear (distance, engine hours, cutting) and impact damage
    /// after a tick that started at `before`. Returns a message on a hit
    /// or a breakdown.
    pub fn wear(&mut self, before: &voxel_vehicle::VehicleState, dt: f32) -> Option<String> {
        self.impact_cd = (self.impact_cd - dt).max(0.0);
        let s = &mut self.h.state;
        let km = (s.odometer_m - before.odometer_m).abs() / 1000.0;
        let mut worn = km * condition::VEHICLE_WEAR_PER_KM;
        if s.engine_on {
            worn += condition::VEHICLE_WEAR_PER_ENGINE_HOUR * dt / 3600.0;
        }
        condition::wear(&mut s.condition, worn);
        let mut note = None;
        if self.h.cutting() && self.h.state.speed > 0.05 {
            condition::wear(
                &mut self.h.header_condition,
                condition::WORK_WEAR_PER_SEC * dt,
            );
        }
        if self.h.header().is_some() && condition::broken(self.h.header_condition) {
            if self.h.header_on || self.h.header_down {
                note = Some("The header broke down: take it to the garage for repair".into());
            }
            self.h.header_on = false;
            self.h.header_down = false;
        }
        // The invisible world edge and kerbs too tall to climb don't wear it.
        if self.h.state.bumped && self.h.state.impact.damages() && self.impact_cd <= 0.0 {
            let damage = condition::impact_damage(before.speed);
            if damage > 0.0 {
                self.impact_cd = condition::IMPACT_COOLDOWN;
                condition::wear(&mut self.h.state.condition, damage);
                if self.h.header().is_some() {
                    condition::wear(&mut self.h.header_condition, damage * 0.5);
                }
                note = Some(format!(
                    "Impact at {:.0} km/h: −{:.0}% condition",
                    before.speed.abs() * 3.6,
                    damage * 100.0
                ));
            }
        }
        note
    }

    pub fn beacon_phase(&self) -> f32 {
        (self.beacon_t * 1.6).fract()
    }
}

/// Standing position on the ground of column `(x, z)`.
fn on_ground(world: &BrickMap, x: i32, z: i32) -> [f32; 3] {
    let y = world.max_solid_y(x, z).map_or(26.0, |y| y as f32 + 1.0);
    [x as f32, y, z as f32]
}

/// Where a bought or leased header waits: three to a line in field 1, east
/// of the combine's delivery spot, in catalog order.
fn header_park(world: &BrickMap, spec: &HeaderSpec) -> DetachedHeader {
    let row = HEADERS.iter().position(|h| h.id == spec.id).unwrap_or(0) as i32;
    let [x0, z0, _, _] = starter_field_rects()[0].1;
    let pos = on_ground(world, x0 + 440 + row % 3 * 300, z0 + 320 + row / 3 * 400);
    DetachedHeader::new(&HEADERS[row as usize], pos, 0.0)
}

impl Machinery {
    /// Brings the combine and headers in line with what the farm owns or
    /// leases. `has` is the combine (with its starter header), `bought` the
    /// headers bought or leased on their own.
    pub fn sync_harvester(&mut self, has: bool, bought: &[&'static HeaderSpec], world: &BrickMap) {
        let entitled =
            |id: &str| (has && id == STARTER_HEADER_ID) || bought.iter().any(|spec| spec.id == id);
        match &mut self.combine {
            None if has => self.combine = Some(Combine::delivered(world)),
            Some(c) if has => c.dev = false,
            Some(c) if !c.dev && !c.occupied => {
                // A header the farm keeps stays where the combine stood.
                let dev = c.header_dev;
                if c.h.header().is_some_and(|spec| dev || entitled(spec.id))
                    && let Some(header) = c.h.detach(world)
                {
                    self.headers.push(WorldHeader { header, dev });
                }
                self.combine = None;
            }
            _ => {}
        }
        self.headers.retain(|w| w.dev || entitled(w.header.spec.id));
        if let Some(c) = &mut self.combine
            && !c.header_dev
            && c.h.header().is_some_and(|spec| !entitled(spec.id))
        {
            c.h.detach(world);
        }
        let starter = header_spec(STARTER_HEADER_ID).filter(|_| has);
        for spec in starter.into_iter().chain(bought.iter().copied()) {
            let standing = self
                .headers
                .iter()
                .any(|w| !w.dev && w.header.spec.id == spec.id);
            let fitted = self
                .combine
                .as_ref()
                .is_some_and(|c| !c.header_dev && c.h.header().is_some_and(|h| h.id == spec.id));
            if standing || fitted {
                continue;
            }
            // The starter header arrives on the combine.
            if spec.id == STARTER_HEADER_ID
                && let Some(c) = &mut self.combine
                && c.h.fit_header(spec).is_ok()
            {
                c.header_dev = false;
                continue;
            }
            self.headers.push(WorldHeader {
                header: header_park(world, spec),
                dev: false,
            });
        }
    }

    /// The hitch key in the combine: drops the fitted header, else picks up
    /// the one in front. Returns the message.
    pub(crate) fn hitch_header(&mut self, c: &mut Combine, world: &BrickMap) -> String {
        if let Some(spec) = c.h.header() {
            if c.h.state.speed.abs() >= 0.5 {
                return "Stop before detaching".into();
            }
            if let Some(header) = c.h.detach(world) {
                self.headers.push(WorldHeader {
                    header,
                    dev: c.header_dev,
                });
            }
            return format!("{} detached", spec.name);
        }
        if c.h.state.speed.abs() >= 1.0 {
            return "Stop before attaching".into();
        }
        let Some(k) = self.header_target(&c.h) else {
            return "No header nearby".into();
        };
        let w = self.headers[k];
        match c.h.attach(&w.header) {
            Ok(()) => {
                c.header_dev = w.dev;
                self.headers.remove(k);
                format!("{} attached", w.header.spec.name)
            }
            Err(error) => error.to_string(),
        }
    }

    /// The header to offer: one lined up, else the nearest within reach.
    fn header_target(&self, h: &Harvester) -> Option<usize> {
        let distance = |w: &WorldHeader| {
            (w.header.pos[0] - h.state.pos[0]).hypot(w.header.pos[2] - h.state.pos[2])
        };
        self.headers
            .iter()
            .enumerate()
            .filter(|(_, w)| distance(w) <= HEADER_GUIDE)
            .min_by(|(_, a), (_, b)| {
                (!h.lined_up(&a.header), distance(a))
                    .partial_cmp(&(!h.lined_up(&b.header), distance(b)))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(k, _)| k)
    }

    /// What the driver should know now. `blocked` is set while the trailer
    /// under the auger cannot take the tank's crop.
    pub(crate) fn combine_prompt(
        &self,
        c: &Combine,
        binds: &ControlBinds,
        blocked: bool,
    ) -> Option<String> {
        let key = |a| key_label(binds.key(a));
        if blocked {
            return Some("The trailer is full or holds something else: empty it first".into());
        }
        let Some(header) = c.h.header() else {
            let w = self.headers[self.header_target(&c.h)?];
            let name = w.header.spec.name;
            // A trial run reports the power limit from any distance.
            return Some(match c.h.clone().attach(&w.header) {
                Ok(()) => format!("Press {} to attach the {name}", key(BindAction::Hitch)),
                Err(AttachError::NotLinedUp) => {
                    let d = (w.header.pos[0] - c.h.state.pos[0])
                        .hypot(w.header.pos[2] - c.h.state.pos[2]);
                    format!(
                        "Line the feeder up with the {name}: {:.1} m",
                        d * VOXEL_SIZE_M
                    )
                }
                Err(error) => error.to_string(),
            });
        };
        if let Some(crop) = c.h.tank_crop()
            && c.h.header_on
            && !header.crops.contains(&crop)
        {
            return Some(format!(
                "The tank holds {}: empty it before cutting with this header",
                crop.label().to_lowercase()
            ));
        }
        (c.h.tank_room_l() < 1.0 && !c.h.dumping).then(|| {
            format!(
                "Tank full: auger out ({}), then dump ({}) into the trailer",
                key(BindAction::Auger),
                key(BindAction::Dump)
            )
        })
    }

    /// Status boxes while driving the combine: the harvester, its header
    /// (when fitted) and the trailer under the auger (when there is one).
    pub(crate) fn combine_stack(&self, c: &Combine, binds: &ControlBinds) -> StatusStack {
        let key = |a| key_label(binds.key(a));
        let h = &c.h;
        let s = &h.state;
        let full = h.tank_l >= h.spec.tank_l - 1.0;
        let auger = if h.auger_target > 0.5 && h.auger < 0.999 {
            ("Extending", Tone::Warn)
        } else if h.auger_target < 0.5 && h.auger > 0.001 {
            ("Collapsing", Tone::Warn)
        } else if h.dumping {
            ("Dumping", Tone::Good)
        } else if h.auger_open() {
            ("Extended", Tone::Ink)
        } else {
            ("Collapsed", Tone::Dim)
        };
        let fuel_capacity = harvester_spec().fuel_capacity_l;
        let rows = vec![
            (
                "Fuel".to_string(),
                format!(
                    "{:.0} / {:.0} L  ({:.1} L/km)",
                    s.fuel_l, fuel_capacity, c.l_per_km
                ),
                if s.fuel_l < fuel_capacity * 0.15 {
                    Tone::Warn
                } else {
                    Tone::Ink
                },
            ),
            ("Auger".to_string(), auger.0.to_string(), auger.1),
            (
                "Tank".to_string(),
                format!("{:.0} / {:.0} L", h.tank_l, h.spec.tank_l),
                if full { Tone::Warn } else { Tone::Ink },
            ),
            (
                "Crop".to_string(),
                h.tank_crop().map_or("Empty", CropKind::label).to_string(),
                Tone::Ink,
            ),
        ];
        let mut keys = vec![(
            key(BindAction::Engine),
            if s.engine_on {
                "Stop engine"
            } else {
                "Start engine"
            }
            .to_string(),
        )];
        keys.push((
            key(BindAction::Auger),
            if h.auger_target > 0.5 {
                "Collapse auger"
            } else {
                "Extend auger"
            }
            .to_string(),
        ));
        if h.dumping {
            keys.push((key(BindAction::Dump), "Stop dumping".to_string()));
        } else if h.auger_open() && h.tank_l > 0.0 {
            keys.push((key(BindAction::Dump), "Dump".to_string()));
        }
        if h.header().is_none() && self.header_target(h).is_some() {
            keys.push((key(BindAction::Hitch), "Attach header".to_string()));
        }
        keys.push((key(BindAction::VehicleCamera), "Camera".to_string()));
        keys.push((key(BindAction::Interact), "Get out".to_string()));
        let vehicle = StatusBox {
            icon: Icon::Harvester,
            title: h.spec.name.to_string(),
            status: Some(if s.engine_on {
                ("Engine on".to_string(), Tone::Good)
            } else if s.fuel_l <= 0.0 {
                ("Out of fuel".to_string(), Tone::Bad)
            } else {
                ("Engine off".to_string(), Tone::Dim)
            }),
            condition: Some(s.condition),
            yield_pct: None,
            rows,
            keys,
            alert: condition::alert(s.condition)
                .map(|_| "Worn out: drive it to the garage for repair".to_string()),
        };
        let mut attachments = Vec::new();
        if let Some(spec) = h.header() {
            let worn = h.header_condition;
            let broken = condition::broken(worn);
            let status = if broken {
                ("Broken down", Tone::Bad)
            } else if h.cutting() && s.speed > 0.05 {
                ("Cutting", Tone::Good)
            } else if h.header_running() {
                ("Running", Tone::Good)
            } else if h.header_down && h.lower < 0.999 {
                ("Lowering", Tone::Warn)
            } else if !h.header_down && h.lower > 0.001 {
                ("Raising", Tone::Warn)
            } else if h.lowered() {
                ("Lowered", Tone::Ink)
            } else {
                ("Raised", Tone::Dim)
            };
            let crops: Vec<&str> = spec.crops.iter().map(|c| c.label()).collect();
            let rows = vec![
                (
                    "Working width".to_string(),
                    format!("{:.1} m", spec.width_m),
                    Tone::Ink,
                ),
                ("Crops".to_string(), crops.join(", "), Tone::Ink),
                (
                    "Power need".to_string(),
                    format!("{:.0} kW", spec.required_kw),
                    Tone::Dim,
                ),
            ];
            let mut keys = Vec::new();
            if h.header_on {
                keys.push((key(BindAction::Header), "Turn off".to_string()));
            } else if h.lowered() && !broken {
                keys.push((key(BindAction::Header), "Turn on".to_string()));
            }
            if h.header_down {
                keys.push((key(BindAction::LowerHeader), "Raise".to_string()));
            } else if !broken {
                keys.push((key(BindAction::LowerHeader), "Lower".to_string()));
            }
            keys.push((key(BindAction::Hitch), "Detach".to_string()));
            attachments.push(StatusBox {
                icon: Icon::Wheat,
                title: spec.name.to_string(),
                status: Some((status.0.to_string(), status.1)),
                condition: Some(worn),
                yield_pct: Some(condition::yield_factor(worn) * 100.0),
                rows,
                keys,
                alert: condition::alert(worn),
            });
        }
        if let Some(t) = &c.trailer {
            let holds = match t.produce {
                Some(Produce::Grass) => "Grass",
                Some(Produce::Wheat) => "Wheat",
                Some(Produce::Sunflower) => "Sunflower",
                None if t.bags > 0 => "Bags",
                None => "Empty",
            };
            let tone = match t.status {
                "Filling" => Tone::Good,
                "Ready to fill" => Tone::Ink,
                _ => Tone::Warn,
            };
            attachments.push(StatusBox {
                icon: Icon::Cart,
                title: "Trailer under the auger".to_string(),
                status: Some((t.status.to_string(), tone)),
                condition: None,
                yield_pct: None,
                rows: vec![
                    ("Holds".to_string(), holds.to_string(), Tone::Ink),
                    (
                        "Load".to_string(),
                        format!("{:.0} / {:.0} L", t.litres, t.capacity_l),
                        Tone::Ink,
                    ),
                ],
                keys: Vec::new(),
                alert: None,
            });
        }
        StatusStack {
            vehicle: Some(vehicle),
            attachments,
        }
    }

    /// Developer menu: brings the combine to `pos`, spawning one with the
    /// starter header if there is none.
    pub fn spawn_dev_combine(&mut self, pos: [f32; 3], yaw: f32) -> String {
        if let Some(c) = &mut self.combine {
            if c.occupied {
                return "Get out of the combine first".into();
            }
            let (fuel_l, worn) = (c.h.state.fuel_l, c.h.state.condition);
            c.h.state = Harvester::parked(pos, yaw).state;
            c.h.state.fuel_l = fuel_l;
            c.h.state.condition = worn;
            return "Combine moved to you".into();
        }
        let mut c = Combine::new(Harvester::parked(pos, yaw));
        c.dev = true;
        c.header_dev = header_spec(STARTER_HEADER_ID).is_some_and(|s| c.h.fit_header(s).is_ok());
        self.combine = Some(c);
        "Harvester spawned".into()
    }

    /// Developer menu: a header standing at `pos`.
    pub fn spawn_dev_header(&mut self, spec: &'static HeaderSpec, pos: [f32; 3], yaw: f32) {
        self.headers.push(WorldHeader {
            header: DetachedHeader::new(spec, pos, yaw),
            dev: true,
        });
    }

    /// Developer-spawned headers and combine.
    pub(crate) fn dev_combine_count(&self) -> usize {
        let fitted = self
            .combine
            .as_ref()
            .is_some_and(|c| c.header_dev && !c.dev);
        self.headers.iter().filter(|w| w.dev).count()
            + usize::from(self.combine.as_ref().is_some_and(|c| c.dev))
            + usize::from(fitted)
    }

    /// Removes developer-spawned headers, and the combine if it is one and
    /// nobody is in it. Returns how many went.
    pub(crate) fn despawn_dev_combine(&mut self) -> usize {
        let before = self.headers.len();
        self.headers.retain(|w| !w.dev);
        let mut removed = before - self.headers.len();
        if self.combine.as_ref().is_some_and(|c| c.dev && !c.occupied) {
            self.combine = None;
            removed += 1;
        } else if let Some(c) = &mut self.combine
            && c.header_dev
            && !c.dev
        {
            // Swapped for a bare one; `sync_harvester` refits the farm's.
            let mut bare = Harvester::parked(c.h.state.pos, c.h.state.yaw);
            bare.state = c.h.state.clone();
            bare.tank_l = c.h.tank_l;
            bare.crop = c.h.crop;
            c.h = bare;
            c.header_dev = false;
            removed += 1;
        }
        removed
    }

    /// Headers standing in the world, for the save.
    pub fn saved_headers(&self) -> Vec<HeaderSave> {
        self.headers
            .iter()
            .filter(|w| !w.dev)
            .map(|w| HeaderSave {
                id: w.header.spec.id.into(),
                pos: w.header.pos,
                yaw: w.header.yaw,
            })
            .collect()
    }

    pub fn restore_headers(&mut self, saved: &[HeaderSave]) {
        self.headers = saved
            .iter()
            .filter_map(|s| {
                Some(WorldHeader {
                    header: DetachedHeader::new(header_spec(&s.id)?, s.pos, s.yaw),
                    dev: false,
                })
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_economy::Produce;
    use voxel_vehicle::ImplementKind;
    use voxel_walkable_map::SpawnPose;

    fn farm() -> Machinery {
        let pose = SpawnPose {
            position_voxels: [0.0, 26.0, 0.0],
            yaw_radians: 0.0,
        };
        Machinery::new(pose, &[pose; 3], &[pose; 3])
    }

    fn spec(id: &str) -> &'static HeaderSpec {
        header_spec(id).unwrap()
    }

    fn fitted(m: &Machinery) -> Option<&'static str> {
        m.combine.as_ref()?.h.header().map(|h| h.id)
    }

    fn standing(m: &Machinery) -> Vec<&'static str> {
        m.headers.iter().map(|w| w.header.spec.id).collect()
    }

    #[test]
    fn an_old_save_gets_the_starter_header() {
        let old = r#"{"pos":[0,26,0],"yaw":0,"fuel_l":100,"tank_l":50}"#;
        let c = Combine::restore(serde_json::from_str(old).unwrap());
        assert_eq!(c.h.header().map(|h| h.id), Some(STARTER_HEADER_ID));
        assert_eq!(c.h.tank_crop(), Some(CropKind::Wheat));
    }

    #[test]
    fn a_save_keeps_header_lowering_and_crop() {
        let mut c = Combine::new(Harvester::parked([0.0, 26.0, 0.0], 0.0));
        c.h.fit_header(spec("sunflower_4m")).unwrap();
        c.h.toggle_lower();
        c.h.tank_l = 75.0;
        c.h.crop = Some(CropKind::Sunflower);
        let text = serde_json::to_string(&c.save()).unwrap();
        let back = Combine::restore(serde_json::from_str(&text).unwrap());
        assert_eq!(back.h.header().map(|h| h.id), Some("sunflower_4m"));
        assert!(back.h.lowered());
        assert_eq!(back.h.tank_crop(), Some(CropKind::Sunflower));
    }

    #[test]
    fn headers_follow_what_the_farm_holds() {
        let world = BrickMap::new();
        let mut m = farm();
        let bought = [spec("sunflower_4m")];
        m.sync_harvester(true, &bought, &world);
        assert_eq!(fitted(&m), Some(STARTER_HEADER_ID));
        assert_eq!(standing(&m), ["sunflower_4m"]);

        // Detach, save, load: it is still standing and not doubled.
        let mut c = m.combine.take().unwrap();
        m.hitch_header(&mut c, &world);
        m.combine = Some(c);
        let saved = m.saved_headers();
        m.restore_headers(&saved);
        m.sync_harvester(true, &bought, &world);
        assert_eq!(fitted(&m), None);
        assert_eq!(standing(&m).len(), 2);

        // Returning the combine takes its header, returning the rest theirs.
        m.sync_harvester(false, &bought, &world);
        assert!(m.combine.is_none());
        assert_eq!(standing(&m), ["sunflower_4m"]);
        m.sync_harvester(false, &[], &world);
        assert!(m.headers.is_empty());
    }

    #[test]
    fn dev_spawns_stay_out_of_the_farm_and_despawn() {
        let world = BrickMap::new();
        let mut m = farm();
        m.spawn_dev_combine([0.0, 26.0, 0.0], 0.0);
        m.spawn_dev_header(spec("grain_7m"), [900.0, 26.0, 0.0], 0.0);
        m.sync_harvester(false, &[], &world);
        assert_eq!(m.dev_spawned_count(), 2);
        assert!(m.saved_headers().is_empty());
        assert_eq!(m.despawn_dev(), 2);
        assert!(m.combine.is_none() && m.headers.is_empty());
    }

    #[test]
    fn the_trailer_never_mixes_produce() {
        let mut m = farm();
        assert_eq!(m.load_trailer(Produce::Sunflower, 100.0), 100.0);
        assert_eq!(m.load_trailer(Produce::Wheat, 100.0), 0.0);
        assert!(m.trailer_room(Produce::Grass) <= 0.0);
        assert_eq!(m.take_trailer_load(), Some((Produce::Sunflower, 100.0)));
        assert!(m.farm_unit(ImplementKind::GrassTrailer).is_some());
    }
}
