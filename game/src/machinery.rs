//! Tractor + towed implements in play: hitching (H), folding (X), towing,
//! and working the fields.
//!
//! Fields change only where an unfolded implement is pulled across them:
//! the plough turns any field over (standing crops too, like Farming
//! Simulator), the seed drill sows ploughed or cultivated soil, the sprayer
//! fertilizes. Each tick the implement's tool bar sweeps from where it was
//! to where it is now, and every field column under that sweep changes.

use serde::{Deserialize, Serialize};
use voxel_bricks::{BrickMap, VOXEL_SIZE_M};
use voxel_economy::Produce;
use voxel_engine::app::StepContext;
use voxel_field::{AttachmentKind, FieldMap};
use voxel_prof::{Gauge, Probe, gauge, scope};
use voxel_vehicle::implements::HitchMount;
use voxel_vehicle::{
    Articulated, ImplementKind, ImplementSpec, ImplementState, ToolEffect, TowLoad, YawBox,
    implement, implement_boxes,
};
use voxel_walkable_map::SpawnPose;

use crate::combine::TrailerHud;
use crate::combine::{Combine, WorldHeader};
use crate::drive::Tractor;
use crate::settings::{BindAction, ControlBinds};

/// Drawbar eye within this of the tractor hitch (cubes, ≈ 1.1 m) attaches.
pub const HITCH_REACH: f32 = 44.0;
/// Within this (≈ 6 m) the HUD guides the reverse.
pub const HITCH_GUIDE: f32 = 236.0;

/// Sprayer tank, and what one fertilizer bag puts in it (§6.4: about three
/// bags cover one starter field).
pub const SPRAYER_TANK_L: f32 = 2_500.0;
pub const FERTILIZER_BAG_L: f32 = 500.0;
const FERTILIZER_BAG_M2: f32 = 700.0;
/// Seed drill hopper per crop, what one seed bag puts in it and covers.
pub const DRILL_TANK_L: f32 = 2_500.0;
pub const SEED_BAG_L: f32 = 500.0;
const SEED_BAG_M2: f32 = 700.0;
/// Sprayer / drill this close to the trailer can take its bags (cubes).
const REFILL_GAP: f32 = 400.0;
/// An implement this close to its park spot counts as put away (cubes).
const PARK_REACH: f32 = 400.0;

/// Hopper of [`Implement::seed_l`] and trailer bags that feed `crop`. Only
/// wheat and grass are sown from bags.
fn bag_slot(crop: voxel_field::CropKind) -> Option<usize> {
    match crop {
        voxel_field::CropKind::Wheat => Some(0),
        voxel_field::CropKind::Hay => Some(1),
        _ => None,
    }
}

/// What a trailer carries besides its litres count. Grass, wheat and bags
/// never mix.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cargo {
    /// What [`Implement::hopper_l`] holds in a trailer.
    pub produce: Option<Produce>,
    /// Wheat seed bags.
    pub seed_bags: u32,
    pub grass_bags: u32,
    pub fert_bags: u32,
}

/// Litres of `produce` trailer `t` can take: nothing while it holds another
/// produce or any bags.
fn room_for(t: &Implement, produce: Produce) -> f32 {
    let other = t.cargo.produce.is_some_and(|p| p != produce) && t.hopper_l > 0.0;
    if other || t.cargo.bags() > 0 {
        return 0.0;
    }
    (t.spec.capacity_l - t.hopper_l).max(0.0)
}

impl Cargo {
    pub fn bags(&self) -> u32 {
        self.seed_bags + self.grass_bags + self.fert_bags
    }

    fn seed_bags_mut(&mut self, slot: usize) -> &mut u32 {
        if slot == 0 {
            &mut self.seed_bags
        } else {
            &mut self.grass_bags
        }
    }
}

/// One implement in the world.
#[derive(Debug, Clone)]
pub struct Implement {
    pub spec: ImplementSpec,
    pub state: ImplementState,
    /// Hectares this implement has worked this session.
    pub worked_ha: f32,
    /// Power switch for tools that need one (mower discs). Runtime only.
    pub powered: bool,
    /// Liters in the hopper, trailer or sprayer tank.
    pub hopper_l: f32,
    /// Trailer contents.
    pub cargo: Cargo,
    /// Seed drill hoppers in litres: `[wheat, grass]`.
    pub seed_l: [f32; 2],
    /// Spawned from the F8 developer menu (removed by "Despawn spawned").
    pub dev_spawned: bool,
}

/// Everything with wheels on the farm.
pub struct Machinery {
    pub tractor: Tractor,
    pub implements: Vec<Implement>,
    /// Parts (geometry) per implement — for tool bar positions.
    parts: Vec<Articulated>,
    /// HUD message from the last action (e.g. "Plough attached").
    pub notice: Option<(String, f32)>,
    /// Parking spot of each implement (machinery park).
    pub parks: Vec<SpawnPose>,
    /// What the seed drill sows (G cycles).
    pub seed: voxel_field::CropKind,
    /// Tractors bought at the roadside shop, parked on that apron. Any
    /// parked tractor can be driven: getting in swaps it with
    /// [`Self::tractor`] (see [`Self::take_parked`]).
    pub bought_tractors: Vec<(voxel_vehicle::TractorKind, voxel_vehicle::VehicleState)>,
    /// Parked tractors spawned from the F8 developer menu (drivable like
    /// bought ones).
    pub dev_tractors: Vec<(voxel_vehicle::TractorKind, voxel_vehicle::VehicleState)>,
    /// The active tractor came from the developer menu (despawn removes it).
    active_is_dev: bool,
    /// Farm implements that are neither owned nor leased (cannot be hitched).
    pub locked: Vec<ImplementKind>,
    /// The sprayer needs fertilizer and the drill wheat / grass seed.
    pub uses_supplies: bool,
    /// The farm's combine, while owned or leased.
    pub combine: Option<Combine>,
    /// Combine headers standing in the world.
    pub headers: Vec<WorldHeader>,
}

/// Implement status for the HUD.
#[derive(Debug, Clone, PartialEq)]
pub struct ImplementHud {
    pub name: &'static str,
    pub state: String,
    pub working: bool,
    pub width_m: f32,
    pub limit_kmh: f32,
    pub worked_ha: f32,
    pub effect: &'static str,
    /// Seed drill only: the crop it sows.
    pub seed: Option<&'static str>,
    /// Hopper / trailer fill, when the implement stores grass.
    pub fill_l: Option<(f32, f32)>,
}

impl Machinery {
    pub fn new(
        tractor_spawn: SpawnPose,
        implement_spawns: &[SpawnPose; 3],
        tutorial_attachment_spawns: &[SpawnPose; 3],
    ) -> Self {
        let mut implements = Vec::new();
        let mut parts = Vec::new();
        let mut parks = implement_spawns.to_vec();
        // Barn bays from the map. Envelope, barn size, and shops stay as built.
        parks.extend(tutorial_attachment_spawns.iter().copied());
        for (kind, pose) in ImplementKind::ALL.iter().zip(parks.iter()) {
            let (a, spec) = implement(*kind);
            let state = ImplementState::parked(*kind, pose.position_voxels, pose.yaw_radians);
            implements.push(Implement {
                spec,
                state,
                worked_ha: 0.0,
                powered: false,
                hopper_l: 0.0,
                cargo: Cargo::default(),
                seed_l: [0.0; 2],
                dev_spawned: false,
            });
            parts.push(a);
        }
        Self {
            tractor: Tractor::new(tractor_spawn),
            implements,
            parts,
            notice: None,
            parks,
            seed: voxel_field::CropKind::Wheat,
            bought_tractors: Vec::new(),
            dev_tractors: Vec::new(),
            active_is_dev: false,
            locked: Vec::new(),
            uses_supplies: false,
            combine: None,
            headers: Vec::new(),
        }
    }

    /// Every parked tractor (nobody in it): shop purchases, then developer
    /// menu spawns. The renderer draws these beside the active tractor.
    pub fn parked_tractors(
        &self,
    ) -> Vec<(voxel_vehicle::TractorKind, voxel_vehicle::VehicleState)> {
        self.bought_tractors
            .iter()
            .chain(&self.dev_tractors)
            .cloned()
            .collect()
    }

    /// Developer menu: parks a tractor of `kind` at `pos` (ground already
    /// resolved by the caller).
    pub fn spawn_dev_tractor(&mut self, kind: voxel_vehicle::TractorKind, pos: [f32; 3], yaw: f32) {
        let spec = voxel_vehicle::spec_of(kind);
        self.dev_tractors
            .push((kind, voxel_vehicle::VehicleState::parked(&spec, pos, yaw)));
        self.notice(format!(
            "{} spawned (F to drive)",
            voxel_vehicle::tractor_def(kind).name
        ));
    }

    /// Index (into [`Self::parked_tractors`] order) of the parked tractor the
    /// player at `eye` looking along `dir` can get into, nearest first.
    pub fn parked_in_reach(&self, eye: [f32; 3], dir: [f32; 3]) -> Option<usize> {
        self.bought_tractors
            .iter()
            .chain(&self.dev_tractors)
            .enumerate()
            .filter_map(|(i, (kind, state))| {
                let spec = voxel_vehicle::spec_of(*kind);
                state
                    .ray_hit(&spec, eye, dir, crate::drive::ENTER_REACH)
                    .map(|t| (i, t))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Kind of parked tractor `i` (same order as [`Self::parked_tractors`]).
    pub fn parked_kind(&self, i: usize) -> Option<voxel_vehicle::TractorKind> {
        self.bought_tractors
            .iter()
            .chain(&self.dev_tractors)
            .nth(i)
            .map(|(kind, _)| *kind)
    }

    /// Makes parked tractor `i` the active (drivable) one. The tractor that
    /// was active is parked where it stands with its state kept (engine,
    /// fuel, odometer), and implements are unhitched where they stand so
    /// nothing gets dragged by the other machine. Returns false for a bad
    /// index or while someone is driving.
    pub fn take_parked(&mut self, i: usize) -> bool {
        if self.tractor.occupied {
            return false;
        }
        let n_bought = self.bought_tractors.len();
        let from_dev = i >= n_bought;
        let (kind, state) = if !from_dev {
            self.bought_tractors.remove(i)
        } else if i - n_bought < self.dev_tractors.len() {
            self.dev_tractors.remove(i - n_bought)
        } else {
            return false;
        };
        self.unhitch_all();
        let mut parked = self.tractor.state.clone();
        parked.speed = 0.0;
        let old = (self.tractor.kind, parked);
        if self.active_is_dev {
            self.dev_tractors.push(old);
        } else {
            self.bought_tractors.push(old);
        }
        self.active_is_dev = from_dev;
        self.set_active(kind, state);
        self.notice(format!("Switched to the {}", kind.name()));
        true
    }

    fn set_active(&mut self, kind: voxel_vehicle::TractorKind, state: voxel_vehicle::VehicleState) {
        let script = self.tractor.script;
        self.tractor = crate::drive::Tractor::with_kind(kind, state);
        self.tractor.script = script;
    }

    fn unhitch_all(&mut self) {
        for implement in &mut self.implements {
            implement.state.attached = false;
            implement.powered = false;
            implement.state.last_bar = None;
        }
    }

    /// Developer menu: a new unhitched implement of `kind` at `pos`. Its
    /// park spot is where it was spawned.
    pub fn spawn_dev_implement(&mut self, kind: ImplementKind, pos: [f32; 3], yaw: f32) {
        let (parts, spec) = implement(kind);
        self.implements.push(Implement {
            spec,
            state: ImplementState::parked(kind, pos, yaw),
            worked_ha: 0.0,
            powered: false,
            hopper_l: 0.0,
            cargo: Cargo::default(),
            seed_l: [0.0; 2],
            dev_spawned: true,
        });
        self.parts.push(parts);
        self.parks.push(SpawnPose {
            position_voxels: pos,
            yaw_radians: yaw,
        });
        self.notice(format!("{} spawned", kind.name()));
    }

    /// Developer menu: removes every developer-spawned tractor and
    /// implement (farm and shop machines stay). Returns how many went.
    pub fn despawn_dev(&mut self) -> usize {
        let mut removed = self.dev_tractors.len();
        self.dev_tractors.clear();
        // A developer tractor being driven stays until the player gets out;
        // a parked-but-active one goes, and an owned tractor takes its place.
        if self.active_is_dev
            && !self.tractor.occupied
            && let Some((kind, state)) = self.bought_tractors.pop()
        {
            self.unhitch_all();
            self.set_active(kind, state);
            self.active_is_dev = false;
            removed += 1;
        }
        for k in (0..self.implements.len()).rev() {
            if self.implements[k].dev_spawned {
                self.implements.remove(k);
                self.parts.remove(k);
                self.parks.remove(k);
                removed += 1;
            }
        }
        removed + self.despawn_dev_combine()
    }

    /// Number of developer-spawned machines in the world.
    pub fn dev_spawned_count(&self) -> usize {
        self.dev_tractors.len()
            + usize::from(self.active_is_dev)
            + self.implements.iter().filter(|i| i.dev_spawned).count()
            + self.dev_combine_count()
    }

    /// Developer menu: puts the farm tractor upright and stopped at `pos`
    /// facing `yaw`, engine and fuel kept. Hitched implements are
    /// unhitched where they stand first, so nothing is dragged across the
    /// map.
    pub fn recover_tractor(&mut self, pos: [f32; 3], yaw: f32) {
        self.unhitch_all();
        let old = self.tractor.state.clone();
        let mut state = voxel_vehicle::VehicleState::parked(&self.tractor.spec, pos, yaw);
        state.engine_on = old.engine_on;
        state.fuel_l = old.fuel_l;
        state.odometer_m = old.odometer_m;
        self.tractor.state = state;
        self.notice("Tractor recovered");
    }

    /// Developer menu: moves implement `k` (unhitched, folded) to `pos`.
    pub fn bring_implement(&mut self, k: usize, pos: [f32; 3], yaw: f32) {
        let Some(i) = self.implements.get_mut(k) else {
            return;
        };
        i.state = ImplementState::parked(i.spec.kind, pos, yaw);
        let name = i.spec.kind.name();
        self.notice(format!("{name} moved to you"));
    }

    /// Parks a purchased tractor on the tractor-shop apron, same look as
    /// the catalog models already in play.
    pub fn park_bought_tractor(&mut self, kind: voxel_vehicle::TractorKind) {
        let n = self.bought_tractors.len() as f32;
        let spec = voxel_vehicle::spec_of(kind);
        // East of the hall, nose toward the west road.
        let pos = [-3080.0 + n * 90.0, 26.0, -1420.0 - n * 20.0];
        let yaw = -std::f32::consts::FRAC_PI_2;
        self.bought_tractors
            .push((kind, voxel_vehicle::VehicleState::parked(&spec, pos, yaw)));
        self.notice(format!(
            "{} parked at the tractor shop",
            voxel_vehicle::tractor_def(kind).name
        ));
    }

    /// Drops newly bought machines onto the ground under their park spot.
    pub fn settle_bought(&mut self, world: &BrickMap) {
        for (kind, state) in &mut self.bought_tractors {
            let spec = voxel_vehicle::spec_of(*kind);
            let mut parked = voxel_vehicle::VehicleState::parked(&spec, state.pos, state.yaw);
            if let Some(y) = world.max_solid_y(state.pos[0] as i32, state.pos[2] as i32) {
                parked.pos[1] = y as f32 + 1.0;
            }
            *state = parked;
        }
        for implement in self.implements.iter_mut().skip(6) {
            if let Some(y) =
                world.max_solid_y(implement.state.pos[0] as i32, implement.state.pos[2] as i32)
            {
                implement.state.pos[1] = y as f32 + 1.0;
            }
        }
    }

    /// An extra attachment on the attachment-shop apron (the shop itself
    /// unlocks the farm's own unit).
    #[cfg(test)]
    pub fn park_bought_implement(&mut self, kind: ImplementKind) {
        let (parts, spec) = implement(kind);
        let n = self.implements.len() as f32;
        let pos = [-3080.0, 26.0, -480.0 - n * 50.0];
        let yaw = -std::f32::consts::FRAC_PI_2;
        self.implements.push(Implement {
            spec,
            state: ImplementState::parked(kind, pos, yaw),
            worked_ha: 0.0,
            powered: false,
            hopper_l: 0.0,
            cargo: Cargo::default(),
            seed_l: [0.0; 2],
            dev_spawned: false,
        });
        self.parts.push(parts);
        self.parks.push(SpawnPose {
            position_voxels: pos,
            yaw_radians: yaw,
        });
        self.notice(format!("{} parked at the attachment shop", kind.name()));
    }

    /// Puts implement `k` on the hitch in place (tour / tests): the
    /// implement keeps its fold and is moved so its eye meets the hitch.
    pub fn hitch_in_place(&mut self, k: usize, fold: f32) {
        let mount = self.implements[k].spec.mount;
        let hitch = self.hitch_world_for(mount);
        let yaw = self.tractor.state.yaw;
        for i in &mut self.implements {
            if i.spec.mount == mount {
                i.state.attached = false;
                i.powered = false;
                i.state.last_bar = None;
            }
        }
        let i = &mut self.implements[k];
        let (s, c) = yaw.sin_cos();
        let e = i.spec.hitch;
        // Frame → world: x' = x cos + z sin, z' = -x sin + z cos.
        i.state.yaw = yaw;
        i.state.pos = [
            hitch[0] - (e[0] * c + e[2] * s),
            i.state.pos[1].max(self.tractor.state.pos[1]),
            hitch[2] - (-e[0] * s + e[2] * c),
        ];
        i.state.fold = fold;
        i.state.fold_target = fold.round();
        i.state.attached = true;
    }

    /// Sends implement `k` back to its parking spot, folded.
    pub fn park(&mut self, k: usize) {
        let p = self.parks[k];
        let i = &mut self.implements[k];
        i.state = ImplementState::parked(i.spec.kind, p.position_voxels, p.yaw_radians);
    }

    /// Index of a hitched implement (rear first, else front).
    pub fn hitched(&self) -> Option<usize> {
        self.hitched_on(HitchMount::Rear)
            .or_else(|| self.hitched_on(HitchMount::Front))
    }

    pub fn hitched_on(&self, mount: HitchMount) -> Option<usize> {
        self.implements
            .iter()
            .position(|i| i.state.attached && i.spec.mount == mount)
    }

    pub fn hitch_world_for(&self, mount: HitchMount) -> [f32; 3] {
        let local = match mount {
            HitchMount::Front => voxel_vehicle::front_hitch(self.tractor.kind),
            HitchMount::Rear => voxel_vehicle::rear_hitch(self.tractor.kind),
        };
        self.tractor.state.to_world(local)
    }

    fn hitch_for_implement(&self, k: usize) -> [f32; 3] {
        if self.implements[k].spec.kind == ImplementKind::GrassTrailer
            && let Some(c) = self.collector_index()
            && self.implements[c].state.attached
            && let Some(pin) = self.implements[c]
                .state
                .rear_hitch_world(&self.implements[c].spec)
        {
            return pin;
        }
        self.hitch_world_for(self.implements[k].spec.mount)
    }

    fn collector_index(&self) -> Option<usize> {
        self.implements
            .iter()
            .position(|i| i.spec.kind == ImplementKind::GrassCollector)
    }

    fn trailer_index(&self) -> Option<usize> {
        self.implements
            .iter()
            .position(|i| i.spec.kind == ImplementKind::GrassTrailer)
    }

    /// Nearest unhitched implement's drawbar distance from its hitch pin.
    pub fn nearest_unhitched(&self) -> Option<(usize, f32)> {
        self.implements
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.state.attached)
            .map(|(k, i)| {
                let h = self.hitch_for_implement(k);
                let e = i.state.eye_world(&i.spec);
                let d = ((e[0] - h[0]).powi(2) + (e[2] - h[2]).powi(2)).sqrt();
                let dy = (e[1] - h[1]).abs();
                (k, d + dy.max(0.0) * 0.5)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn mount_taken(&self, k: usize) -> bool {
        let kind = self.implements[k].spec.kind;
        if kind == ImplementKind::GrassTrailer
            && let Some(c) = self.collector_index()
            && self.implements[c].state.attached
        {
            return self
                .trailer_index()
                .is_some_and(|t| self.implements[t].state.attached);
        }
        self.hitched_on(self.implements[k].spec.mount).is_some()
    }

    /// Collision boxes for the player (tractor + implements).
    pub fn boxes(&self) -> Vec<YawBox> {
        let mut out: Vec<YawBox> = self.tractor.boxes().to_vec();
        for (kind, state) in self.bought_tractors.iter().chain(&self.dev_tractors) {
            out.extend(voxel_vehicle::vehicle_boxes(
                &voxel_vehicle::spec_of(*kind),
                state,
            ));
        }
        for (i, parts) in self.implements.iter().zip(&self.parts) {
            out.extend(implement_boxes(parts, &i.state));
        }
        if let Some(c) = &self.combine {
            out.extend(c.h.boxes());
        }
        out.extend(self.headers.iter().flat_map(|w| w.header.boxes()));
        out
    }

    /// The combine, while someone drives it.
    pub fn driven_combine(&self) -> Option<&Combine> {
        self.combine.as_ref().filter(|c| c.occupied)
    }

    /// The vehicle the player is in, if any.
    pub fn driven_state(&self) -> Option<&voxel_vehicle::VehicleState> {
        match self.driven_combine() {
            Some(c) => Some(&c.h.state),
            None => self.tractor.occupied.then_some(&self.tractor.state),
        }
    }

    /// Fuel tank size and contents of the combine if driven, else the tractor.
    pub fn driven_tank(&self) -> (f32, f32) {
        match self.driven_combine() {
            Some(c) => (
                voxel_vehicle::harvester_spec().fuel_capacity_l,
                c.h.state.fuel_l,
            ),
            None => (self.tractor.spec.fuel_capacity_l, self.tractor.state.fuel_l),
        }
    }

    /// Adds fuel to the vehicle [`Self::driven_tank`] describes.
    pub fn refuel_driven(&mut self, litres: f32) {
        let (capacity, fuel) = self.driven_tank();
        let next = (fuel + litres).min(capacity);
        match self.combine.as_mut().filter(|c| c.occupied) {
            Some(c) => c.h.state.fuel_l = next,
            None => self.tractor.state.fuel_l = next,
        }
    }

    /// Grain still in the combine's tank.
    pub fn harvester_loaded(&self) -> bool {
        self.combine.as_ref().is_some_and(|c| c.h.tank_l >= 1.0)
    }

    /// The farm's own unit of `kind` (never a developer-spawned one).
    pub fn farm_unit(&self, kind: ImplementKind) -> Option<&Implement> {
        self.implements
            .iter()
            .find(|i| !i.dev_spawned && i.spec.kind == kind)
    }

    pub fn farm_unit_mut(&mut self, kind: ImplementKind) -> Option<&mut Implement> {
        self.implements
            .iter_mut()
            .find(|i| !i.dev_spawned && i.spec.kind == kind)
    }

    fn is_locked(&self, k: usize) -> bool {
        let i = &self.implements[k];
        !i.dev_spawned && self.locked.contains(&i.spec.kind)
    }

    /// The farm's unit of `kind` stands unhitched at its park spot.
    pub fn is_parked(&self, kind: ImplementKind) -> bool {
        self.implements
            .iter()
            .zip(&self.parks)
            .find(|(i, _)| !i.dev_spawned && i.spec.kind == kind)
            .is_some_and(|(i, park)| {
                let p = park.position_voxels;
                !i.state.attached
                    && (i.state.pos[0] - p[0]).hypot(i.state.pos[2] - p[2]) <= PARK_REACH
            })
    }

    /// The farm's unit of `kind` still carries something that would be lost.
    pub fn is_loaded(&self, kind: ImplementKind) -> bool {
        kind != ImplementKind::Sprayer
            && self
                .farm_unit(kind)
                .is_some_and(|i| i.hopper_l >= 1.0 || i.cargo.bags() > 0)
    }

    /// Sends a returned lease back to its park spot, empty.
    pub fn return_to_park(&mut self, kind: ImplementKind) {
        let Some(k) = self
            .implements
            .iter()
            .position(|i| !i.dev_spawned && i.spec.kind == kind)
        else {
            return;
        };
        // A trailer towed behind a returned collector stays where it is.
        if kind == ImplementKind::GrassCollector
            && let Some(t) = self.trailer_index()
        {
            self.implements[t].state.attached = false;
        }
        self.park(k);
        self.implements[k].hopper_l = 0.0;
        self.implements[k].cargo = Cargo::default();
        self.implements[k].seed_l = [0.0; 2];
    }

    /// Litres of `produce` the farm trailer can take: none while it holds
    /// another produce or bags, or is not leased or owned.
    pub fn trailer_room(&self, produce: Produce) -> f32 {
        if self.locked.contains(&ImplementKind::GrassTrailer) {
            return 0.0;
        }
        self.farm_unit(ImplementKind::GrassTrailer)
            .map_or(0.0, |t| room_for(t, produce))
    }

    /// Puts up to `litres` of `produce` in the farm trailer and returns what
    /// fitted.
    pub fn load_trailer(&mut self, produce: Produce, litres: f32) -> f32 {
        let take = litres.min(self.trailer_room(produce)).max(0.0);
        if take > 0.0
            && let Some(t) = self.farm_unit_mut(ImplementKind::GrassTrailer)
        {
            t.cargo.produce = Some(produce);
            t.hopper_l += take;
        }
        take
    }

    /// Pours the combine's tank into whichever trailer is under the open
    /// auger (the farm's or a developer-spawned one) and fills the HUD box
    /// for it. Returns true when pouring is refused.
    fn unload_combine(&mut self, c: &mut Combine, dt: f32) -> bool {
        c.trailer = None;
        if c.h.auger_target < 0.5 {
            return false;
        }
        let Some(k) = self
            .implements
            .iter()
            .position(|i| i.spec.kind == ImplementKind::GrassTrailer && c.h.spout_over(&i.state))
        else {
            return false;
        };
        let produce = match c.h.tank_crop() {
            Some(voxel_field::CropKind::Sunflower) => Produce::Sunflower,
            _ => Produce::Wheat,
        };
        let locked = self.is_locked(k);
        let t = &mut self.implements[k];
        let room = if locked { 0.0 } else { room_for(t, produce) };
        let moved = c.h.unload(&t.state, room, dt);
        if moved > 0.0 {
            t.cargo.produce = Some(produce);
            t.hopper_l += moved;
        }
        let held = t.cargo.produce.filter(|_| t.hopper_l > 0.0);
        let mixing = c.h.tank_crop().is_some() && held.is_some_and(|p| p != produce);
        let status = if locked {
            "Not yours: lease or buy it first"
        } else if t.cargo.bags() > 0 {
            "Has seed or fertilizer bags aboard"
        } else if mixing {
            "Different crop: cannot mix"
        } else if t.hopper_l >= t.spec.capacity_l - 0.5 {
            "Trailer full"
        } else if moved > 0.0 {
            "Filling"
        } else if c.h.tank_l <= 0.0 {
            "Harvester tank is empty"
        } else {
            "Ready to fill"
        };
        c.trailer = Some(TrailerHud {
            produce: held,
            litres: t.hopper_l,
            capacity_l: t.spec.capacity_l,
            bags: t.cargo.bags(),
            status,
        });
        c.h.dumping && room <= 0.0
    }

    /// Empties the farm trailer of its produce.
    pub fn take_trailer_load(&mut self) -> Option<(Produce, f32)> {
        let t = self.farm_unit_mut(ImplementKind::GrassTrailer)?;
        let produce = t.cargo.produce.take()?;
        Some((produce, std::mem::take(&mut t.hopper_l)))
    }

    /// Bags the sprayer can take from the trailer now, and where it stands.
    pub fn sprayer_refill(&self) -> Option<(u32, [f32; 3])> {
        if self.locked.contains(&ImplementKind::Sprayer) {
            return None;
        }
        let s = self.farm_unit(ImplementKind::Sprayer)?;
        let t = self.farm_unit(ImplementKind::GrassTrailer)?;
        let (a, b) = (s.state.pos, t.state.pos);
        let room = ((SPRAYER_TANK_L - s.hopper_l) / FERTILIZER_BAG_L) as u32;
        let bags = room.min(t.cargo.fert_bags);
        (bags > 0 && (a[0] - b[0]).hypot(a[2] - b[2]) <= REFILL_GAP).then_some((bags, a))
    }

    /// Pours the trailer's fertilizer into the sprayer; returns the bags used.
    pub fn refill_sprayer(&mut self) -> u32 {
        let Some((bags, _)) = self.sprayer_refill() else {
            return 0;
        };
        if let Some(t) = self.farm_unit_mut(ImplementKind::GrassTrailer) {
            t.cargo.fert_bags -= bags;
        }
        if let Some(s) = self.farm_unit_mut(ImplementKind::Sprayer) {
            s.hopper_l += bags as f32 * FERTILIZER_BAG_L;
        }
        bags
    }

    /// Bags the seed drill can take from the trailer now, their crop, and
    /// where the drill stands. The selected seed goes first.
    pub fn drill_refill(&self) -> Option<(u32, voxel_field::CropKind, [f32; 3])> {
        use voxel_field::CropKind;
        if self.locked.contains(&ImplementKind::Seeder) {
            return None;
        }
        let d = self.farm_unit(ImplementKind::Seeder)?;
        let t = self.farm_unit(ImplementKind::GrassTrailer)?;
        let (a, b) = (d.state.pos, t.state.pos);
        if (a[0] - b[0]).hypot(a[2] - b[2]) > REFILL_GAP {
            return None;
        }
        let mut cargo = t.cargo;
        [self.seed, CropKind::Wheat, CropKind::Hay]
            .into_iter()
            .find_map(|crop| {
                let slot = bag_slot(crop)?;
                let room = ((DRILL_TANK_L - d.seed_l[slot]) / SEED_BAG_L) as u32;
                let bags = room.min(*cargo.seed_bags_mut(slot));
                (bags > 0).then_some((bags, crop, a))
            })
    }

    /// Pours the trailer's seed into the drill and selects that crop.
    pub fn refill_drill(&mut self) -> Option<(u32, voxel_field::CropKind)> {
        let (bags, crop, _) = self.drill_refill()?;
        let slot = bag_slot(crop)?;
        if let Some(t) = self.farm_unit_mut(ImplementKind::GrassTrailer) {
            *t.cargo.seed_bags_mut(slot) -= bags;
        }
        if let Some(d) = self.farm_unit_mut(ImplementKind::Seeder) {
            d.seed_l[slot] += bags as f32 * SEED_BAG_L;
        }
        self.seed = crop;
        Some((bags, crop))
    }

    /// Combine: drive, header and auger keys, cut the header's crop into the
    /// tank, and pour into a trailer parked under the open auger. Returns the
    /// prompt for the driver.
    fn tick_combine(
        &mut self,
        controls: Option<(&StepContext<'_>, &ControlBinds, f32)>,
        world: &BrickMap,
        fields: &mut FieldMap,
        dt: f32,
    ) -> Option<String> {
        let mut c = self.combine.take()?;
        if let Some((step, binds, _)) = controls.filter(|_| c.occupied)
            && step.input.key_pressed(binds.key(BindAction::Hitch))
        {
            let note = self.hitch_header(&mut c, world);
            self.notice(note);
        }
        if let Some(note) = c.tick(controls, world, dt) {
            self.notice(note);
        }
        c.h.harvest(|prev, cur, yaw, room, crops| {
            let report = fields.harvest_bar(prev, cur, yaw, room, crops);
            report.crop.map(|crop| (crop, report.liters))
        });
        let blocked = self.unload_combine(&mut c, dt);
        let prompt = controls
            .filter(|_| c.occupied)
            .and_then(|(_, binds, _)| self.combine_prompt(&c, binds, blocked));
        self.combine = Some(c);
        prompt
    }

    pub(crate) fn notice(&mut self, text: impl Into<String>) {
        let text = text.into();
        log::info!("{text}");
        self.notice = Some((text, 3.0));
    }

    /// One tick. `controls` is `Some` while the player drives.
    pub fn tick(
        &mut self,
        controls: Option<(&StepContext<'_>, &ControlBinds, f32)>,
        world: &BrickMap,
        fields: &mut FieldMap,
        dt: f32,
    ) -> Option<String> {
        if let Some((_, t)) = &mut self.notice {
            *t -= dt;
            if *t <= 0.0 {
                self.notice = None;
            }
        }
        let mut prompt = None;
        let driving = controls.is_some() && self.tractor.occupied;
        if let Some((step, binds, _)) = controls.filter(|_| driving) {
            // H: attach / detach.
            if step.input.key_pressed(binds.key(BindAction::Hitch)) {
                if let Some(k) = self.detach_target() {
                    if self.tractor.state.speed.abs() < 0.5 {
                        self.implements[k].state.attached = false;
                        self.implements[k].powered = false;
                        self.implements[k].state.last_bar = None;
                        let name = self.implements[k].spec.kind.name();
                        self.notice(format!("{name} detached"));
                    } else {
                        self.notice("Stop before detaching");
                    }
                } else if let Some((k, d)) = self.nearest_unhitched() {
                    if d <= HITCH_REACH && self.tractor.state.speed.abs() < 1.0 {
                        if self.is_locked(k) {
                            let name = self.implements[k].spec.kind.name().to_lowercase();
                            self.notice(format!(
                                "Lease or buy the {name} at the attachment shop first"
                            ));
                        } else if self.mount_taken(k) {
                            self.notice("That hitch is already in use");
                        } else {
                            self.implements[k].state.attached = true;
                            let name = self.implements[k].spec.kind.name();
                            self.notice(format!("{name} attached — X folds / unfolds"));
                        }
                    } else if self.implements[k].spec.mount == HitchMount::Front {
                        self.notice("Drive the front hitch up to the mower");
                    } else {
                        self.notice("Reverse the hitch up to an implement's drawbar");
                    }
                }
            }
            // X: fold / unfold every hitched working implement.
            if step.input.key_pressed(binds.key(BindAction::Fold)) {
                let mut notes = Vec::new();
                for i in &mut self.implements {
                    if !i.state.attached || i.spec.kind == ImplementKind::GrassTrailer {
                        continue;
                    }
                    let open = i.state.toggle_fold() > 0.5;
                    let power_key = binds.key(BindAction::Header);
                    let power = i.spec.kind.needs_power();
                    notes.push(match (power, open) {
                        (true, true) => format!(
                            "{}: lowering — press {} to start",
                            i.spec.kind.name(),
                            crate::settings::key_label(power_key)
                        ),
                        (true, false) => format!("{}: raising", i.spec.kind.name()),
                        (false, _) => format!(
                            "{}: {}",
                            i.spec.kind.name(),
                            if open { "unfolding" } else { "folding" }
                        ),
                    });
                }
                if notes.is_empty() {
                    self.notice("Nothing attached to fold");
                } else {
                    for n in notes {
                        self.notice(n);
                    }
                }
            }
            // Header Lower / Raise key also lowers / raises powered tools
            // (front mower), like the combine header.
            let lower_key = binds.key(BindAction::LowerHeader);
            if lower_key != binds.key(BindAction::Fold) && step.input.key_pressed(lower_key) {
                let mut notes = Vec::new();
                for i in &mut self.implements {
                    if i.state.attached && i.spec.kind.needs_power() {
                        let down = i.state.toggle_fold() > 0.5;
                        let name = i.spec.kind.name();
                        notes.push(if down {
                            format!(
                                "{name}: lowering — press {} to start",
                                crate::settings::key_label(binds.key(BindAction::Header))
                            )
                        } else {
                            format!("{name}: raising")
                        });
                    }
                }
                for n in notes {
                    self.notice(n);
                }
            }
            // R: power switch of every hitched powered tool (mower discs).
            if step.input.key_pressed(binds.key(BindAction::Header)) {
                let mut notes = Vec::new();
                for i in &mut self.implements {
                    if i.state.attached && i.spec.kind.needs_power() {
                        i.powered = !i.powered;
                        let name = i.spec.kind.name();
                        notes.push(match (i.powered, i.state.working_pose()) {
                            (true, true) => format!("{name} on"),
                            (true, false) => format!("{name} on — lower it to cut"),
                            (false, _) => format!("{name} off"),
                        });
                    }
                }
                for n in notes {
                    self.notice(n);
                }
            }
            // G: seed type, while the seed drill is on.
            if step.input.key_pressed(binds.key(BindAction::SeedType)) {
                match self.hitched() {
                    Some(k) if self.implements[k].spec.kind == ImplementKind::Seeder => {
                        let seeds = voxel_field::CropKind::SEEDS;
                        let at = seeds.iter().position(|&c| c == self.seed).unwrap_or(0);
                        self.seed = seeds[(at + 1) % seeds.len()];
                        let season = match fields.now() {
                            Some(now)
                                if voxel_field::calendar(self.seed)
                                    .sow_factor(now.month())
                                    .is_none() =>
                            {
                                format!(
                                    " — out of season, {}",
                                    crate::crop_growth::sowing_hint(self.seed)
                                )
                            }
                            _ => String::new(),
                        };
                        self.notice(format!("Seed drill: {}{season}", self.seed.label()));
                    }
                    _ => self.notice("Attach the seed drill to choose seed"),
                }
            }
            if let Some((k, d)) = self.nearest_unhitched()
                && !self.mount_taken(k)
                && !self.is_locked(k)
            {
                let name = self.implements[k].spec.kind.name();
                if d <= HITCH_REACH {
                    prompt = Some(format!("Press H to attach the {}", name.to_lowercase()));
                } else if d <= HITCH_GUIDE {
                    let verb = if self.implements[k].spec.mount == HitchMount::Front {
                        "Drive to"
                    } else {
                        "Reverse to"
                    };
                    prompt = Some(format!(
                        "{verb} the {} hitch: {:.1} m",
                        name.to_lowercase(),
                        d * VOXEL_SIZE_M
                    ));
                }
            }
        }

        // Tractor (with every attached implement's load), then the train.
        let mut load = TowLoad::NONE;
        for i in &self.implements {
            if i.state.attached {
                let working = i.state.cutting(i.powered, i.spec.kind.needs_power())
                    && self.tractor.state.speed > 0.1;
                load = load.combine(i.spec.load(i.state.fold, working));
            }
        }
        let tractor_before = self.tractor.state.clone();
        let timer = scope(Probe::Drive);
        self.tractor
            .tick(controls.filter(|_| driving), world, dt, &load);
        drop(timer);
        let timer = (!load_free(&self.implements)).then(|| scope(Probe::Towing));
        let attached: Vec<usize> = self
            .implements
            .iter()
            .enumerate()
            .filter(|(_, i)| i.state.attached)
            .map(|(k, _)| k)
            .collect();
        let mut blocked = false;
        for k in attached {
            let hitch = self.hitch_for_implement(k);
            let yaw = if self.implements[k].spec.kind == ImplementKind::GrassTrailer
                && let Some(c) = self.collector_index()
                && self.implements[c].state.attached
            {
                self.implements[c].state.yaw
            } else {
                self.tractor.state.yaw
            };
            let parts = &self.parts[k];
            let i = &mut self.implements[k];
            let before = i.state.clone();
            let world = &crate::walls::Walled(world);
            let hits = before.body_hits(parts, world);
            i.state.follow(&i.spec, hitch, yaw, world, dt);
            if i.state.body_hits(parts, world) > hits {
                i.state = before;
                blocked = true;
            }
        }
        if blocked {
            // The implement would go into a wall: the whole train bounces
            // back a little (or stops on a light tap), like the tractor.
            let fuel = self.tractor.state.fuel_l;
            let impact = self.tractor.state.speed;
            let recoiling = tractor_before.recoil_s > 0.0;
            self.tractor.state = tractor_before;
            self.tractor.state.fuel_l = fuel;
            if recoiling {
                self.tractor.state.speed = 0.0;
                self.tractor.state.recoil_s = 0.0;
                self.tractor.state.bumped = true;
            } else {
                self.tractor.state.bounce(impact);
            }
        }
        drop(timer);
        // Fold animations and parked implements on their stands.
        let timer = scope(Probe::ImplementAnim);
        for (k, i) in self.implements.iter_mut().enumerate() {
            i.state.animate(&i.spec, dt);
            if !i.state.attached {
                i.state.settle(&i.spec, None, world, dt);
            }
            let _ = k;
        }
        drop(timer);
        // Field work for every attached working tool.
        let moving_forward = self.tractor.state.speed > 0.05;
        let mut refused = None;
        let workers: Vec<usize> = self
            .implements
            .iter()
            .enumerate()
            .filter(|(_, i)| i.state.attached)
            .map(|(k, _)| k)
            .collect();
        let mut working = 0;
        let mut dry = false;
        let mut no_seed = false;
        for k in workers {
            let parts = &self.parts[k];
            let i = &mut self.implements[k];
            if i.state.cutting(i.powered, i.spec.kind.needs_power()) && moving_forward {
                working += 1;
                let _t = match i.spec.kind.effect() {
                    ToolEffect::Mow => Some(scope(Probe::Mowing)),
                    ToolEffect::Collect => Some(scope(Probe::Collecting)),
                    ToolEffect::Plough => Some(scope(Probe::Ploughing)),
                    ToolEffect::Seed => Some(scope(Probe::Seeding)),
                    ToolEffect::Fertilize => Some(scope(Probe::Fertilizing)),
                    ToolEffect::Carry => None,
                };
                let bar = i.state.bar_world(&i.spec, parts);
                if let Some(last) = i.state.last_bar {
                    match i.spec.kind.effect() {
                        ToolEffect::Mow => {
                            let report =
                                fields.work_bar(last, bar, AttachmentKind::Mower, i.state.yaw);
                            i.worked_ha +=
                                report.converted as f32 * VOXEL_SIZE_M * VOXEL_SIZE_M / 10_000.0;
                        }
                        ToolEffect::Collect => {
                            let room = (i.spec.capacity_l - i.hopper_l).max(0.0);
                            let (report, liters) = fields.collect_bar(last, bar, i.state.yaw, room);
                            i.hopper_l = (i.hopper_l + liters).min(i.spec.capacity_l);
                            i.worked_ha +=
                                report.converted as f32 * VOXEL_SIZE_M * VOXEL_SIZE_M / 10_000.0;
                        }
                        ToolEffect::Carry => {}
                        ToolEffect::Fertilize
                            if self.uses_supplies && !i.dev_spawned && i.hopper_l <= 0.0 =>
                        {
                            dry = true;
                        }
                        ToolEffect::Seed
                            if self.uses_supplies
                                && !i.dev_spawned
                                && bag_slot(self.seed).is_some_and(|s| i.seed_l[s] <= 0.0) =>
                        {
                            no_seed = true;
                        }
                        effect => {
                            let kind = match effect {
                                ToolEffect::Plough => AttachmentKind::Plough,
                                ToolEffect::Seed => AttachmentKind::Seeder,
                                ToolEffect::Fertilize => AttachmentKind::Fertilizer,
                                _ => AttachmentKind::None,
                            };
                            let seed = (kind == AttachmentKind::Seeder).then_some(self.seed);
                            fields.set_seed_crop(seed);
                            let report = fields.work_bar(last, bar, kind, i.state.yaw);
                            fields.set_seed_crop(None);
                            refused = refused.or(fields.take_sow_refusal());
                            let m2 = report.converted as f32 * VOXEL_SIZE_M * VOXEL_SIZE_M;
                            i.worked_ha += m2 / 10_000.0;
                            if kind == AttachmentKind::Fertilizer && self.uses_supplies {
                                let used = m2 * FERTILIZER_BAG_L / FERTILIZER_BAG_M2;
                                i.hopper_l = (i.hopper_l - used).max(0.0);
                            }
                            if kind == AttachmentKind::Seeder
                                && self.uses_supplies
                                && let Some(s) = bag_slot(self.seed)
                            {
                                let used = m2 * SEED_BAG_L / SEED_BAG_M2;
                                i.seed_l[s] = (i.seed_l[s] - used).max(0.0);
                            }
                        }
                    }
                }
                i.state.last_bar = Some(bar);
            } else {
                i.state.last_bar = None;
            }
        }
        if let Some((crop, month)) = refused {
            // Out of the sowing window: the drill stays shut (FS style).
            let text = crate::crop_growth::refusal_notice(crop, month);
            match &mut self.notice {
                Some((current, t)) if *current == text => *t = 3.0,
                _ => self.notice(text),
            }
        }
        let empty = "Sprayer empty: refill it from the trailer (F)";
        if dry && self.notice.as_ref().is_none_or(|n| n.0 != empty) {
            self.notice(empty);
        }
        let empty = "Seed drill empty: refill it from the trailer (F)";
        if no_seed && self.notice.as_ref().is_none_or(|n| n.0 != empty) {
            self.notice(empty);
        }
        gauge(Gauge::ActiveImplements, working);
        self.transfer_to_trailer(dt);
        self.tick_combine(controls, world, fields, dt).or(prompt)
    }

    fn detach_target(&self) -> Option<usize> {
        if let Some(t) = self.trailer_index()
            && self.implements[t].state.attached
        {
            return Some(t);
        }
        self.hitched()
    }

    /// Collector pours into a trailer hitched on its rear pin.
    fn transfer_to_trailer(&mut self, dt: f32) {
        let Some(c) = self.collector_index() else {
            return;
        };
        let Some(t) = self.trailer_index() else {
            return;
        };
        if !self.implements[c].state.attached || !self.implements[t].state.attached {
            return;
        }
        let pour = self.implements[c].hopper_l.min(80.0 * dt);
        if pour <= 0.0 {
            return;
        }
        let taken = self.load_trailer(Produce::Grass, pour);
        self.implements[c].hopper_l -= taken;
    }

    /// HUD block for the hitched implement.
    pub fn implement_hud(&self) -> Option<ImplementHud> {
        let k = self.hitched()?;
        let i = &self.implements[k];
        let s = &i.state;
        let state = if s.moving() {
            format!(
                "{} {:.0}%",
                if s.fold_target > 0.5 {
                    "Unfolding"
                } else {
                    "Folding"
                },
                s.fold * 100.0
            )
        } else if i.spec.kind.needs_power() {
            let pos = if s.working_pose() {
                "Lowered"
            } else {
                "Raised"
            };
            format!("{pos} · {}", if i.powered { "On" } else { "Off" })
        } else if s.working_pose() {
            "Unfolded".to_string()
        } else {
            "Folded (transport)".to_string()
        };
        let working =
            s.cutting(i.powered, i.spec.kind.needs_power()) && self.tractor.state.speed > 0.05;
        Some(ImplementHud {
            name: i.spec.kind.name(),
            state,
            working,
            width_m: i.spec.working_width_m(&self.parts[k]),
            limit_kmh: if s.fold > 0.001 {
                i.spec.max_kmh_open
            } else {
                i.spec.max_kmh_closed
            },
            worked_ha: i.worked_ha,
            seed: (i.spec.kind == ImplementKind::Seeder).then(|| self.seed.label()),
            effect: match i.spec.kind.effect() {
                ToolEffect::Plough => "Ploughing",
                ToolEffect::Seed => "Sowing",
                ToolEffect::Fertilize => "Fertilizing",
                ToolEffect::Mow => "Mowing",
                ToolEffect::Collect => "Collecting",
                ToolEffect::Carry => "Hauling",
            },
            fill_l: if i.spec.kind == ImplementKind::Sprayer && self.uses_supplies {
                Some((i.hopper_l, SPRAYER_TANK_L))
            } else if i.spec.kind == ImplementKind::Seeder && self.uses_supplies {
                bag_slot(self.seed).map(|s| (i.seed_l[s], DRILL_TANK_L))
            } else {
                (i.spec.capacity_l > 0.0).then_some((i.hopper_l, i.spec.capacity_l))
            },
        })
    }
}

/// True when nothing is on either hitch.
fn load_free(implements: &[Implement]) -> bool {
    !implements.iter().any(|i| i.state.attached)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose(x: f32) -> SpawnPose {
        SpawnPose {
            position_voxels: [x, 10.0, 0.0],
            yaw_radians: 0.0,
        }
    }

    fn farm() -> Machinery {
        Machinery::new(
            pose(0.0),
            &[pose(100.0), pose(200.0), pose(300.0)],
            &[pose(400.0), pose(500.0), pose(600.0)],
        )
    }

    #[test]
    fn dev_spawns_add_instances_and_despawn_keeps_the_farm_fleet() {
        let mut m = farm();
        let base = m.implements.len();
        m.park_bought_implement(ImplementKind::Plough);
        m.spawn_dev_implement(ImplementKind::Seeder, [1.0, 2.0, 3.0], 0.5);
        m.spawn_dev_tractor(voxel_vehicle::TractorKind::Titan, [4.0, 5.0, 6.0], 1.0);
        m.spawn_dev_implement(ImplementKind::GrassTrailer, [7.0, 8.0, 9.0], 0.0);
        assert_eq!(m.implements.len(), base + 3);
        assert_eq!(m.parked_tractors().len(), 1);
        assert_eq!(m.dev_spawned_count(), 3);
        assert_eq!(m.implements[base + 1].state.pos, [1.0, 2.0, 3.0]);
        // Collision boxes include the spawned tractor.
        let without = farm().boxes().len();
        assert!(m.boxes().len() > without);
        assert_eq!(m.despawn_dev(), 3);
        assert_eq!(m.dev_spawned_count(), 0);
        assert_eq!(m.implements.len(), base + 1, "the shop plough stays");
        assert_eq!(m.parts.len(), m.implements.len());
        assert_eq!(m.parks.len(), m.implements.len());
        assert!(m.parked_tractors().is_empty());
    }

    #[test]
    fn parked_tractors_can_be_taken_and_the_old_one_parks() {
        let mut m = farm();
        m.park_bought_tractor(voxel_vehicle::TractorKind::MidPro);
        m.spawn_dev_tractor(voxel_vehicle::TractorKind::Classic, [9.0, 1.0, 9.0], 0.0);
        m.hitch_in_place(0, 0.0);
        assert!(m.take_parked(1));
        assert_eq!(m.tractor.kind, voxel_vehicle::TractorKind::Classic);
        assert_eq!(
            m.tractor.spec,
            voxel_vehicle::spec_of(voxel_vehicle::TractorKind::Classic)
        );
        assert!(m.implements.iter().all(|i| !i.state.attached));
        assert_eq!(m.parked_tractors().len(), 2);
        assert_eq!(m.parked_kind(1), Some(voxel_vehicle::TractorKind::Mid));
        // Despawning the dev tractor hands back an owned one.
        assert_eq!(m.dev_spawned_count(), 1);
        assert_eq!(m.despawn_dev(), 1);
        assert_ne!(m.tractor.kind, voxel_vehicle::TractorKind::Classic);
        assert_eq!(m.parked_tractors().len(), 1);
        assert!(!m.take_parked(5));
    }

    #[test]
    fn recover_puts_the_tractor_upright_and_unhitches() {
        let mut m = farm();
        m.tractor.state.roll = 2.5;
        m.tractor.state.pitch = 0.4;
        m.tractor.state.speed = 9.0;
        m.tractor.state.engine_on = true;
        m.implements[0].state.attached = true;
        m.recover_tractor([50.0, 20.0, 60.0], 1.0);
        let s = &m.tractor.state;
        assert_eq!(
            (s.pos, s.yaw, s.roll, s.pitch, s.speed),
            ([50.0, 20.0, 60.0], 1.0, 0.0, 0.0, 0.0)
        );
        assert!(s.engine_on, "engine state kept");
        assert!(m.implements.iter().all(|i| !i.state.attached));
        m.bring_implement(2, [70.0, 20.0, 80.0], 0.25);
        assert_eq!(m.implements[2].state.pos, [70.0, 20.0, 80.0]);
        m.bring_implement(99, [0.0; 3], 0.0);
    }

    #[test]
    fn a_spawned_trailer_under_the_auger_fills_and_never_mixes() {
        let mut m = farm();
        let mut c = Combine::test_dumping(1_000.0);
        let under = c.h.spout_world();
        m.spawn_dev_implement(ImplementKind::GrassTrailer, [under[0], 0.0, under[2]], 0.0);
        let k = m.implements.len() - 1;
        m.implements[k].state.pos = [under[0], 0.0, under[2]];
        m.unload_combine(&mut c, 1.0);
        assert_eq!(m.implements[k].hopper_l, 25.0);
        m.implements[k].cargo.produce = Some(Produce::Grass);
        assert!(m.unload_combine(&mut c, 1.0), "refused");
        assert_eq!(m.implements[k].hopper_l, 25.0);
        assert_eq!(c.h.tank_l, 975.0);
    }
}
