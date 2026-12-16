//! The combine harvester: drive, modular headers, grain tank and unloading
//! auger.
//!
//! Same scale as the tractors (1 cell = 1 inch) and the same drive sim,
//! with rear-wheel steering like a real combine. Everything is authored in
//! the vehicle frame (x right, y up, z forward) with the origin at the
//! rear-axle centre on the ground.
//!
//! The harvester does not touch fields itself. The game passes a closure to
//! [`Harvester::harvest`] that cuts the swept header bar, and adds what
//! [`Harvester::unload`] returns to the trailer.

mod body;
mod header;
mod spec;
#[cfg(test)]
mod tests;

use crate::sim::FUEL_GAME_SCALE;
use std::f32::consts::{PI, TAU};

use glam::{Mat4, Vec3};
use voxel_field::CropKind;
use voxel_player::SolidWorld;

use crate::articulated::{Articulated, PoseInput};
use crate::collide::YawBox;
use crate::draw::{MeshId, VehicleInstance, articulated_instances};
use crate::implements::{ImplementKind, ImplementState, TRAILER_HALF};
use crate::sim::{
    DriveInput, DriveSpec, Impact, SampleHit, TerrainTest, TowLoad, VehicleState, classify_sample,
    ground_under,
};

pub use body::harvester_parts;
use body::{FEEDER_HINGE, MOUNT_Z, SPOUT, WHEELBASE};
use header::KNIFE_Z;
pub use header::{DetachedHeader, header_parts};
pub use spec::{
    CombineSpec, HEADERS, HeaderSpec, HeaderStyle, STARTER_COMBINE, STARTER_HEADER_ID, header_spec,
};

/// UI / catalog name.
pub const HARVESTER_NAME: &str = "Harvester";
/// Grain tank capacity of the starter combine (litres).
pub const HARVESTER_TANK_L: f32 = 5000.0;
/// Auger pour rate (litres per second).
pub const HARVESTER_UNLOAD_LPS: f32 = 25.0;
/// Speed cap while cutting (km/h).
pub const HARVESTER_CUT_KMH: f32 = 8.0;
/// Extra engine load while the header runs (share of the rev range).
const HEADER_REV_LOAD: f32 = 0.25;

/// Seconds for the auger to swing fully out or back.
const AUGER_SECS: f32 = 2.5;
/// Seconds to lower or raise the header.
const LIFT_SECS: f32 = 1.2;
/// How far a raised header hangs above the ground (cubes).
const HEADER_LIFT: f32 = 16.0;
/// Reel speed (radians per second); the trough auger turns three times that.
const REEL_RAD_S: f32 = 4.0;
/// How far the grain surface rises from empty to full (cubes).
const GRAIN_RISE: f32 = 32.0;
/// How close (cubes) and how well aligned (radians) to pick a header up.
const ATTACH_REACH: f32 = 60.0;
const ATTACH_YAW: f32 = 0.6;

/// Why a header cannot go on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AttachError {
    /// Detach the current header first.
    AlreadyFitted,
    Underpowered {
        required_kw: f32,
        engine_kw: f32,
    },
    /// Not close enough to, or not facing, the header.
    NotLinedUp,
}

impl std::fmt::Display for AttachError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyFitted => f.write_str("Detach the current header first"),
            Self::Underpowered {
                required_kw,
                engine_kw,
            } => write!(
                f,
                "Header needs {required_kw:.0} kW, this combine has {engine_kw:.0} kW"
            ),
            Self::NotLinedUp => f.write_str("Line the feeder up with the header"),
        }
    }
}

impl std::error::Error for AttachError {}

/// Drive characteristics of the harvester.
pub fn harvester_spec() -> DriveSpec {
    DriveSpec {
        wheelbase: WHEELBASE,
        rear_track: 92.0,
        front_track: 118.0,
        half_width: 62.0,
        rear_overhang: 28.0,
        // Body only: the header is collided and boxed separately.
        front_overhang: 172.0,
        height: 134.0,
        max_forward_ms: 6.9, // 25 km/h
        max_reverse_ms: 2.8, // 10 km/h
        accel_ms2: 1.4,
        gentle_brake_ms2: 2.0,
        hard_brake_ms2: 5.5,
        rolling_ms2: 0.35,
        engine_brake_ms2: 0.9,
        max_steer_rad: 0.55,
        steer_rate_rad_s: 1.1,
        fuel_capacity_l: 400.0,
        fuel_idle_lph: 5.0,
        fuel_full_lph: 40.0,
        idle_rpm: 850.0,
        max_rpm: 2100.0,
        mass_kg: 9500.0,
        max_step: 14.0,
        seat_eye: [0.0, 116.0, 134.0],
        exit_offset: [-100.0, 0.0, 90.0],
    }
}

/// Live state of one harvester.
#[derive(Debug, Clone, PartialEq)]
pub struct Harvester {
    pub spec: &'static CombineSpec,
    pub state: VehicleState,
    /// Crop in the tank (litres).
    pub tank_l: f32,
    /// Last crop that went in; read it through [`Self::tank_crop`].
    pub crop: Option<CropKind>,
    header: Option<&'static HeaderSpec>,
    /// Header switched on; it spins while the engine also runs.
    /// Tank drain right now, litres per real hour.
    pub fuel_lph: f32,
    pub header_on: bool,
    /// Wear 0..1 of the fitted header.
    pub header_condition: f32,
    /// Where the header is heading: down to cut, or up.
    pub header_down: bool,
    /// Header position: 0 = raised, 1 = lowered.
    pub lower: f32,
    /// Auger position: 0 = folded back, 1 = out over the left side.
    pub auger: f32,
    /// Where the auger is heading.
    pub auger_target: f32,
    /// Pouring is switched on.
    pub dumping: bool,
    /// Reel rotation (radians).
    reel: f32,
    last_bar: Option<[[f32; 2]; 2]>,
}

impl Harvester {
    /// A parked starter combine without a header: engine off, tank empty,
    /// auger folded. Restore a save with [`Self::fit_header`], `tank_l`,
    /// `crop` and `state.fuel_l`.
    pub fn parked(pos: [f32; 3], yaw: f32) -> Self {
        Self {
            spec: &STARTER_COMBINE,
            state: VehicleState::parked(&harvester_spec(), pos, yaw),
            tank_l: 0.0,
            crop: None,
            header: None,
            fuel_lph: 0.0,
            header_on: false,
            header_condition: 1.0,
            header_down: false,
            lower: 0.0,
            auger: 0.0,
            auger_target: 0.0,
            dumping: false,
            reel: 0.0,
            last_bar: None,
        }
    }

    pub fn header(&self) -> Option<&'static HeaderSpec> {
        self.header
    }

    /// Puts a header straight on, raised (delivery, shop, save restore).
    pub fn fit_header(&mut self, header: &'static HeaderSpec) -> Result<(), AttachError> {
        if self.header.is_some() {
            return Err(AttachError::AlreadyFitted);
        }
        if header.required_kw > self.spec.engine_kw {
            return Err(AttachError::Underpowered {
                required_kw: header.required_kw,
                engine_kw: self.spec.engine_kw,
            });
        }
        self.header = Some(header);
        self.header_condition = 1.0;
        self.header_on = false;
        self.header_down = false;
        self.lower = 0.0;
        self.last_bar = None;
        Ok(())
    }

    /// Picks up a header the combine has driven up to. On `Ok` the caller
    /// removes `header` from the world.
    pub fn attach(&mut self, header: &DetachedHeader) -> Result<(), AttachError> {
        // Power and occupancy are reported even from a distance.
        let mut next = self.clone();
        next.fit_header(header.spec)?;
        next.header_condition = header.condition;
        if !self.lined_up(header) {
            return Err(AttachError::NotLinedUp);
        }
        // It starts on the ground and lifts.
        next.lower = 1.0;
        *self = next;
        Ok(())
    }

    /// True when the feeder is close enough to `header` and facing it.
    pub fn lined_up(&self, header: &DetachedHeader) -> bool {
        let m = self.state.to_world([0.0, 0.0, MOUNT_Z]);
        let turn = (header.yaw - self.state.yaw + PI).rem_euclid(TAU) - PI;
        (m[0] - header.pos[0]).hypot(m[2] - header.pos[2]) <= ATTACH_REACH
            && (m[1] - header.pos[1]).abs() <= 30.0
            && turn.abs() <= ATTACH_YAW
    }

    /// Drops the header where it is, on the ground.
    pub fn detach(&mut self, world: &impl SolidWorld) -> Option<DetachedHeader> {
        let spec = self.header.take()?;
        let mut pos = self.state.to_world([0.0, 0.0, MOUNT_Z]);
        pos[1] = ground_under(world, pos[0], pos[2], self.state.pos[1], 14.0)
            .unwrap_or(self.state.pos[1]);
        self.header_on = false;
        self.header_down = false;
        self.lower = 0.0;
        self.last_bar = None;
        let mut out = DetachedHeader::new(spec, pos, self.state.yaw);
        out.condition = self.header_condition;
        Some(out)
    }

    /// Lowers or raises the fitted header.
    /// Raising also switches it off.
    pub fn toggle_lower(&mut self) {
        self.header_down = self.header.is_some() && !self.header_down;
        self.header_on &= self.header_down;
    }

    /// Fully down.
    pub fn lowered(&self) -> bool {
        self.header.is_some() && self.lower >= 0.999
    }

    /// The header is spinning.
    pub fn header_running(&self) -> bool {
        self.header.is_some() && self.header_on && self.state.engine_on
    }

    /// Running and on the ground, so driving forward cuts.
    pub fn cutting(&self) -> bool {
        self.header_running() && self.lowered()
    }

    /// Switches the header. It only starts once fully lowered; returns
    /// `false` when a start was refused.
    pub fn toggle_header(&mut self) -> bool {
        let start = !self.header_on;
        self.header_on = start && self.header_down && self.lowered();
        self.header_on == start
    }

    /// Extends or retracts the unloading auger.
    pub fn toggle_auger(&mut self) {
        self.auger_target = if self.auger_target > 0.5 { 0.0 } else { 1.0 };
        if self.auger_target < 0.5 {
            self.dumping = false;
        }
    }

    pub fn auger_open(&self) -> bool {
        self.auger >= 0.999 && self.auger_target > 0.5
    }

    /// Switches pouring. It only starts with the auger out, the engine on
    /// and something in the tank. Returns whether it is now on.
    pub fn toggle_dump(&mut self) -> bool {
        self.dumping = !self.dumping && self.can_dump();
        self.dumping
    }

    fn can_dump(&self) -> bool {
        self.auger_open() && self.state.engine_on && self.tank_l > 0.0
    }

    /// Crop in the tank, `None` when empty. Grain of unrecorded kind (old
    /// saves) counts as wheat.
    pub fn tank_crop(&self) -> Option<CropKind> {
        (self.tank_l > 1e-3).then(|| self.crop.unwrap_or(CropKind::Wheat))
    }

    /// Room left in the grain tank (litres).
    pub fn tank_room_l(&self) -> f32 {
        (self.spec.tank_l - self.tank_l).max(0.0)
    }

    /// Advances one fixed tick: drive, header lift and spin, auger swing.
    pub fn step(&mut self, input: &DriveInput, dt: f32, world: &impl SolidWorld) {
        let spec = harvester_spec();
        let load = if self.header_on && self.header_down {
            TowLoad {
                mass_kg: 0.0,
                max_speed_ms: HARVESTER_CUT_KMH / 3.6,
                draft_ms2: 0.2,
            }
        } else {
            TowLoad::NONE
        };
        let before = self.state.clone();
        self.state.step_towing(&spec, input, dt, world, &load);

        // The shared sim pivots about the rear axle (front steer). Shift so
        // the front axle tracks instead and the tail swings: rear steer.
        let [ox, oz] = before.forward_xz();
        let [nx, nz] = self.state.forward_xz();
        self.state.pos[0] += spec.wheelbase * (ox - nx);
        self.state.pos[2] += spec.wheelbase * (oz - nz);

        // A rescue (lifted out of the ground) always stands.
        let (body_now, body_edge_now) = self.state.body_scan(&spec, world);
        let (body_was, body_edge_was) = before.body_scan(&spec, world);
        let (head_now, head_edge_now) = self.header_hits(&self.state, world);
        let (head_was, head_edge_was) = self.header_hits(&before, world);
        let blocked = !self.state.rescued && (body_now > body_was || head_now > head_was);
        // Only new world-edge samples: the invisible wall (no damage).
        let real_now = (body_now - body_edge_now) + (head_now - head_edge_now);
        let real_was = (body_was - body_edge_was) + (head_was - head_edge_was);
        let kind = if real_now > real_was {
            Impact::Obstacle
        } else {
            Impact::WorldEdge
        };
        if blocked {
            let (fuel_l, engine_on, rpm, v) = (
                self.state.fuel_l,
                self.state.engine_on,
                self.state.rpm,
                self.state.speed,
            );
            // Bounce off like the shared sim, unless already recoiling.
            let bounce = v.abs() >= 0.4 && before.recoil_s <= 0.0;
            self.state = VehicleState {
                fuel_l,
                engine_on,
                rpm,
                speed: if bounce {
                    -v.signum() * (v.abs() * crate::sim::RESTITUTION).clamp(0.0, 2.5)
                } else {
                    0.0
                },
                recoil_s: if bounce { 0.35 } else { 0.0 },
                last_impact_ms: if bounce { v.abs() } else { 0.0 },
                bumped: true,
                impact: kind,
                ..before
            };
        }

        self.burn_fuel(&before, input, dt);
        self.header_on &= self.header_down;
        if self.header_running() {
            self.reel = (self.reel + REEL_RAD_S * dt).rem_euclid(TAU);
        }
        let down = if self.header_down { 1.0 } else { 0.0 };
        self.lower = approach(self.lower, down, dt / LIFT_SECS);
        self.auger = approach(self.auger, self.auger_target, dt / AUGER_SECS);
        self.dumping &= self.can_dump();
    }

    /// The combine's own fuel curve, replacing the shared linear one:
    /// burn rises with the cube of engine speed, so fast driving costs more
    /// per km as well as per hour.
    fn burn_fuel(&mut self, before: &VehicleState, input: &DriveInput, dt: f32) {
        let spec = harvester_spec();
        let running = self.state.engine_on || (before.engine_on && !input.toggle_engine);
        if !running {
            self.fuel_lph = 0.0;
            return;
        }
        let revs = (self.state.rpm - spec.idle_rpm) / (spec.max_rpm - spec.idle_rpm);
        let header = if self.header_on { HEADER_REV_LOAD } else { 0.0 };
        let load = (revs.clamp(0.0, 1.0) + header).min(1.0);
        let lph = spec.fuel_idle_lph + (spec.fuel_full_lph - spec.fuel_idle_lph) * load.powi(3);
        self.fuel_lph = lph * FUEL_GAME_SCALE;
        self.state.fuel_l = (before.fuel_l - self.fuel_lph * dt / 3600.0).max(0.0);
        self.state.engine_on = self.state.fuel_l > 0.0;
    }

    /// Tank litres drained per km at the present speed; 0 when the engine
    /// is off or the combine is standing.
    pub fn litres_per_km(&self) -> f32 {
        let kmh = self.state.speed.abs() * 3.6;
        if !self.state.engine_on || kmh < 1.0 {
            0.0
        } else {
            self.fuel_lph / kmh
        }
    }

    /// How far the header is off the ground (cubes).
    fn lift(&self) -> f32 {
        let p = self.lower.clamp(0.0, 1.0);
        (1.0 - p * p * (3.0 - 2.0 * p)) * HEADER_LIFT
    }

    /// Header sample points inside solid cubes (the header is wider than
    /// the body the drive sim tests).
    /// `(blocking header samples, of which past the world edge)`. Banks and
    /// rising ground under the header are terrain, not walls.
    fn header_hits(&self, state: &VehicleState, world: &impl SolidWorld) -> (usize, usize) {
        let Some(header) = self.header else {
            return (0, 0);
        };
        let edge = header.half_width() as f32 - 1.0;
        let gaps = (edge * 2.0 / 28.0).ceil() as i32;
        // Toward the machine: rising ground under the header is terrain.
        let [fx, fz] = state.forward_xz();
        let inward = [-fx, -fz];
        let (mut hits, mut edges) = (0, 0);
        for k in 0..=gaps {
            let x = -edge + k as f32 * edge * 2.0 / gaps as f32;
            for y in [24.0, 40.0] {
                for z in [MOUNT_Z + 2.0, header.front_z() - 2.0] {
                    let w = state.to_world([x, y + self.lift(), z]);
                    let t = TerrainTest {
                        plane_y: state.to_world([x, 0.0, z])[1],
                        climb: 22.0,
                        reach: 16.0,
                    };
                    match classify_sample(world, w, inward, &t) {
                        SampleHit::Obstacle => hits += 1,
                        SampleHit::Edge => {
                            hits += 1;
                            edges += 1;
                        }
                        SampleHit::Free | SampleHit::Terrain => {}
                    }
                }
            }
        }
        (hits, edges)
    }

    /// Cutter bar ends (world XZ), left then right. `None` without a header.
    pub fn header_bar(&self) -> Option<[[f32; 2]; 2]> {
        let half = self.header?.half_width() as f32;
        let a = self.state.to_world([-half, 0.0, KNIFE_Z]);
        let b = self.state.to_world([half, 0.0, KNIFE_Z]);
        Some([[a[0], a[2]], [b[0], b[2]]])
    }

    /// Call once per tick after [`Self::step`]. While [`Self::cutting`], the
    /// machine rolls forward and the tank has room, calls
    /// `cut(previous_bar, bar, heading_yaw, room_l, crops)`, which harvests
    /// the swept ground and returns the crop and litres taken. `crops` is
    /// what may go in: the header's crops, narrowed to the one already in
    /// the tank. Returns the litres added.
    pub fn harvest(
        &mut self,
        cut: impl FnOnce([[f32; 2]; 2], [[f32; 2]; 2], f32, f32, &[CropKind]) -> Option<(CropKind, f32)>,
    ) -> f32 {
        let room = self.tank_room_l();
        let (Some(header), Some(bar)) = (self.header, self.header_bar()) else {
            return 0.0;
        };
        if !self.cutting() || self.state.speed <= 0.05 || room <= 0.0 {
            self.last_bar = None;
            return 0.0;
        }
        let Some(last) = self.last_bar.replace(bar) else {
            return 0.0;
        };
        let held = self.tank_crop();
        let one = held.map(|c| [c]);
        let crops: &[CropKind] = match &one {
            Some(c) if header.crops.contains(&c[0]) => c,
            Some(_) => return 0.0,
            None => header.crops,
        };
        let Some((crop, litres)) = cut(last, bar, self.state.yaw, room, crops) else {
            return 0.0;
        };
        let added = litres.clamp(0.0, room);
        if added > 0.0 {
            self.tank_l += added;
            self.crop = Some(crop);
        }
        added
    }

    /// Spout mouth in world space with the auger fully open.
    pub fn spout_world(&self) -> [f32; 3] {
        self.state.to_world(SPOUT)
    }

    /// True when the open spout position is above `trailer`'s box.
    pub fn spout_over(&self, trailer: &ImplementState) -> bool {
        if trailer.kind != ImplementKind::GrassTrailer {
            return false;
        }
        let p = trailer
            .matrix()
            .inverse()
            .transform_point3(Vec3::from(self.spout_world()));
        // A little slack past the rim: the mouth is wider than a point.
        p.x.abs() <= (TRAILER_HALF + 8) as f32
            && (-86.0..=80.0).contains(&p.z)
            && (60.0..=150.0).contains(&p.y)
    }

    /// Pours into `trailer` (with `room_l` litres free) for one tick while
    /// [`Self::dumping`] and the spout is over the box. Returns the litres
    /// moved out of the tank (of [`Self::crop`]); the caller adds them to
    /// the trailer.
    pub fn unload(&mut self, trailer: &ImplementState, room_l: f32, dt: f32) -> f32 {
        if !self.dumping || !self.can_dump() || !self.spout_over(trailer) {
            return 0.0;
        }
        let moved = (HARVESTER_UNLOAD_LPS * dt)
            .min(self.tank_l)
            .min(room_l)
            .max(0.0);
        self.tank_l -= moved;
        moved
    }

    /// True when a player at `eye` looking along `dir` is within `reach`.
    pub fn in_reach(&self, eye: [f32; 3], dir: [f32; 3], reach: f32) -> bool {
        self.state
            .ray_hit(&harvester_spec(), eye, dir, reach)
            .is_some()
    }

    /// Player collision boxes: rear body, front body with cab, auger tube
    /// and the header when one is fitted.
    pub fn boxes(&self) -> Vec<YawBox> {
        let boxed = |x, y, z| yaw_box(self.state.pos, self.state.yaw, x, y, z);
        let auger = if self.auger > 0.5 {
            boxed([-158.0, -46.0], [104.0, 126.0], [80.0, 92.0])
        } else {
            boxed([-64.0, -40.0], [104.0, 126.0], [28.0, 92.0])
        };
        let mut out = vec![
            boxed([-54.0, 54.0], [0.0, 126.0], [-28.0, 94.0]),
            boxed([-72.0, 72.0], [0.0, 134.0], [94.0, 170.0]),
            auger,
        ];
        if let Some(header) = self.header {
            let half = header.half_width() as f32;
            let lift = self.lift();
            out.push(boxed(
                [-half, half],
                [lift, 48.0 + lift],
                [MOUNT_Z, header.front_z()],
            ));
        }
        out
    }

    /// Pose for drawing: `fold` swings the auger, rear wheels counter-steer.
    fn pose(&self) -> PoseInput {
        PoseInput {
            fold: self.auger,
            rolled: self.state.rolled,
            steer: -self.state.steer,
            aux: 0.0,
        }
    }

    /// Per body part: drive-frame matrix, with the feeder angle and crop
    /// level applied. `parts` comes from [`harvester_parts`].
    pub fn part_matrices(&self, parts: &Articulated) -> Vec<Mat4> {
        let mut out = parts.part_matrices(self.pose());
        for (m, part) in out.iter_mut().zip(&parts.parts) {
            *m *= self.extra(part.name);
        }
        out
    }

    /// Per header part: drive-frame matrix, lifted and spinning. `parts`
    /// comes from [`header_parts`] for the fitted header.
    pub fn header_matrices(&self, parts: &Articulated) -> Vec<Mat4> {
        let lift = Mat4::from_translation(Vec3::new(0.0, self.lift(), 0.0));
        let mut out = parts.part_matrices(PoseInput::default());
        for (m, part) in out.iter_mut().zip(&parts.parts) {
            *m = lift * *m * self.extra(part.name);
        }
        out
    }

    /// Motion of a part about its own hinge, on top of the pose.
    fn extra(&self, part: &str) -> Mat4 {
        match part {
            "reel" => Mat4::from_rotation_x(self.reel),
            "trough_auger" => Mat4::from_rotation_x(self.reel * 3.0),
            "feeder" => {
                let run = MOUNT_Z - FEEDER_HINGE[2];
                Mat4::from_rotation_x(-(self.lift() / run).atan())
            }
            "grain" | "seed" => {
                let shown = (self.crop == Some(CropKind::Sunflower)) == (part == "seed");
                let fill = (self.tank_l / self.spec.tank_l).clamp(0.0, 1.0);
                // The other surface stays buried in the body.
                let y = if shown { fill * GRAIN_RISE } else { -20.0 };
                Mat4::from_translation(Vec3::new(0.0, y, 0.0))
            }
            _ => Mat4::IDENTITY,
        }
    }

    /// Draw instances of the combine without its header; `meshes` come from
    /// `VehicleDrawer::add_articulated` on the same `parts`.
    pub fn instances(
        &self,
        parts: &Articulated,
        meshes: &[MeshId],
        lamps_on: bool,
        beacon_phase: f32,
    ) -> Vec<VehicleInstance> {
        let world = Mat4::from_cols_array_2d(&self.state.model_matrix());
        let mut out =
            articulated_instances(parts, meshes, world, self.pose(), lamps_on, beacon_phase);
        for (instance, part) in out.iter_mut().zip(&parts.parts) {
            let m = Mat4::from_cols_array_2d(&instance.model) * self.extra(part.name);
            instance.model = m.to_cols_array_2d();
        }
        out
    }

    /// Draw instances of the fitted header; empty without one. `parts` and
    /// `meshes` must be those of [`Self::header`].
    pub fn header_instances(
        &self,
        parts: &Articulated,
        meshes: &[MeshId],
        lamps_on: bool,
    ) -> Vec<VehicleInstance> {
        if self.header.is_none() {
            return Vec::new();
        }
        let world = Mat4::from_cols_array_2d(&self.state.model_matrix());
        let mut out =
            articulated_instances(parts, meshes, world, PoseInput::default(), lamps_on, 0.0);
        for (instance, m) in out.iter_mut().zip(self.header_matrices(parts)) {
            instance.model = (world * m).to_cols_array_2d();
        }
        out
    }
}

fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

/// A box in a frame at `pos` heading `yaw`, from its local extents.
fn yaw_box(pos: [f32; 3], yaw: f32, x: [f32; 2], y: [f32; 2], z: [f32; 2]) -> YawBox {
    let (fx, fz) = yaw.sin_cos();
    let (cx, cz) = ((x[0] + x[1]) * 0.5, (z[0] + z[1]) * 0.5);
    YawBox {
        center: [pos[0] + fz * cx + fx * cz, pos[2] - fx * cx + fz * cz],
        fwd: [fx, fz],
        right: [fz, -fx],
        half: [(x[1] - x[0]) * 0.5, (z[1] - z[0]) * 0.5],
        y0: pos[1] + y[0],
        y1: pos[1] + y[1],
    }
}
