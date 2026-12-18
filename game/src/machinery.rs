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

use crate::combine::{Combine, TrailerHud, WorldHeader};
use crate::condition;
use crate::drive::Tractor;
use crate::hud::{StatusBox, StatusStack, Tone};
use crate::settings::{BindAction, ControlBinds, key_label};
use crate::theme::Icon;

/// Litres per second the collector's discharge elevator pours.
pub const COLLECTOR_UNLOAD_LPS: f32 = 120.0;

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
    pub(crate) parts: Vec<Articulated>,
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
    pub(crate) active_is_dev: bool,
    /// Farm implements that are neither owned nor leased (cannot be hitched).
    pub locked: Vec<ImplementKind>,
    /// The sprayer needs fertilizer and the drill wheat / grass seed.
    pub uses_supplies: bool,
    /// The farm's combine, while owned or leased.
    pub combine: Option<Combine>,
    /// Combine headers standing in the world.
    pub headers: Vec<WorldHeader>,
    /// Seconds until the tractor train can take another impact.
    impact_cd: f32,
    /// Vehicle ids, owners, seats, remote trains, recorded field work.
    pub(crate) net: crate::vehicle_net::NetBook,
    /// Condition of machines not in play yet (bought tractors restored
    /// later), keyed like [`Self::condition_book`].
    pub pending_condition: std::collections::BTreeMap<String, f32>,
}

/// Why the collector's elevator is or is not pouring (HUD).
fn collector_unload_status(
    unloading: bool,
    hopper_l: f32,
    trailer_can_take: Option<bool>,
) -> (&'static str, Tone) {
    match (unloading, trailer_can_take) {
        (false, _) => ("Stowed", Tone::Dim),
        (true, None) => ("No trailer under the elevator", Tone::Warn),
        (true, Some(false)) => ("Trailer full or holds something else", Tone::Warn),
        (true, Some(_)) if hopper_l < 1.0 => ("Hopper empty", Tone::Ink),
        (true, Some(_)) => ("Unloading", Tone::Good),
    }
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
        let n_impl = implements.len();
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
            impact_cd: 0.0,
            net: crate::vehicle_net::NetBook::starter(n_impl),
            pending_condition: std::collections::BTreeMap::new(),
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
        let id = self.net.alloc();
        self.net.dev.push(id);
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
        self.net.fit(
            self.bought_tractors.len(),
            self.dev_tractors.len(),
            self.implements.len(),
        );
        if let Some(why) = self.parked_id(i).and_then(|id| self.net.blocked_reason(id)) {
            self.notice(why);
            return false;
        }
        let n_bought = self.bought_tractors.len();
        let from_dev = i >= n_bought;
        let (kind, state, new_id) = if !from_dev {
            let (k, s) = self.bought_tractors.remove(i);
            (k, s, self.net.bought.remove(i))
        } else if i - n_bought < self.dev_tractors.len() {
            let (k, s) = self.dev_tractors.remove(i - n_bought);
            (k, s, self.net.dev.remove(i - n_bought))
        } else {
            return false;
        };
        self.unhitch_all();
        let mut parked = self.tractor.state.clone();
        parked.speed = 0.0;
        let old = (self.tractor.kind, parked);
        let old_id = std::mem::replace(&mut self.net.tractor, new_id);
        if self.active_is_dev {
            self.dev_tractors.push(old);
            self.net.dev.push(old_id);
        } else {
            self.bought_tractors.push(old);
            self.net.bought.push(old_id);
        }
        self.active_is_dev = from_dev;
        self.set_active(kind, state);
        self.refresh_gates();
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
        let id = self.net.alloc();
        self.net.impls.push(id);
        self.notice(format!("{} spawned", kind.name()));
    }

    /// Developer menu: removes every developer-spawned tractor and
    /// implement (farm and shop machines stay). Returns how many went.
    pub fn despawn_dev(&mut self) -> usize {
        let mut removed = self.dev_tractors.len();
        self.dev_tractors.clear();
        self.net.dev.clear();
        // A developer tractor being driven stays until the player gets out;
        // a parked-but-active one goes, and an owned tractor takes its place.
        if self.active_is_dev
            && !self.tractor.occupied
            && let Some((kind, state)) = self.bought_tractors.pop()
        {
            self.unhitch_all();
            self.set_active(kind, state);
            self.active_is_dev = false;
            if let Some(id) = self.net.bought.pop() {
                self.net.tractor = id;
            }
            self.refresh_gates();
            removed += 1;
        }
        for k in (0..self.implements.len()).rev() {
            if self.implements[k].dev_spawned {
                self.implements.remove(k);
                self.parts.remove(k);
                self.parks.remove(k);
                if k < self.net.impls.len() {
                    self.net.impls.remove(k);
                }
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
        state.condition = old.condition;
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
        let mut state = voxel_vehicle::VehicleState::parked(&spec, pos, yaw);
        if let Some(c) = self.pending_condition.remove(&tractor_key(kind)) {
            state.condition = c;
        }
        self.bought_tractors.push((kind, state));
        let id = self.net.alloc();
        self.net.bought.push(id);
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
            parked.condition = state.condition;
            parked.fuel_l = state.fuel_l;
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
        let id = self.net.alloc();
        self.net.impls.push(id);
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
            .filter(|(k, i)| !i.state.attached && !self.implement_remote(*k))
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

    /// Engine speed of the driven vehicle as a `0..1` fraction of its rev
    /// range (idle..max), for force-feedback idle rumble. `0.0` when nobody
    /// is driving.
    pub fn driven_rpm_frac(&self) -> f32 {
        let frac = |state: &voxel_vehicle::VehicleState, spec: &voxel_vehicle::DriveSpec| {
            let span = spec.max_rpm - spec.idle_rpm;
            if span > 0.0 {
                ((state.rpm - spec.idle_rpm) / span).clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        match self.driven_combine() {
            Some(c) => frac(&c.h.state, &voxel_vehicle::harvester_spec()),
            None if self.tractor.occupied => frac(&self.tractor.state, &self.tractor.spec),
            None => 0.0,
        }
    }

    /// True while an attached implement is working the field (plough, till,
    /// harvest) and the tractor moves — the shake signal for force feedback.
    /// Mirrors the working counter in the field-work update.
    pub fn working_active(&self) -> bool {
        self.tractor.state.speed > 0.05
            && self
                .implements
                .iter()
                .any(|i| i.state.attached && i.state.working_pose())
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
        !i.dev_spawned && !self.implement_is_extra(k) && self.locked.contains(&i.spec.kind)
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
    #[cfg(test)]
    pub fn trailer_room(&self, produce: Produce) -> f32 {
        if self.locked.contains(&ImplementKind::GrassTrailer) {
            return 0.0;
        }
        self.farm_unit(ImplementKind::GrassTrailer)
            .map_or(0.0, |t| room_for(t, produce))
    }

    /// Puts up to `litres` of `produce` in the farm trailer and returns what
    /// fitted.
    #[cfg(test)]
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
        if self.combine_remote() {
            // Shown for another player: placed, not simulated.
            self.combine = Some(c);
            return None;
        }
        if let Some((step, binds, _)) = controls.filter(|_| c.occupied)
            && step.input.key_pressed(binds.key(BindAction::Hitch))
        {
            let note = self.hitch_header(&mut c, world);
            self.notice(note);
        }
        let before = c.h.state.clone();
        if let Some(note) = c.tick(controls, world, dt) {
            self.notice(note);
        }
        if let Some(note) = c.wear(&before, dt) {
            self.notice(note);
        }
        // A worn header leaves crop behind: the tank gets its yield share.
        let output = condition::yield_factor(c.h.header_condition);
        let mut denied = None;
        c.h.harvest(|prev, cur, yaw, room, crops| {
            let w = crate::vehicle_net::harvest_bar(
                &mut self.net,
                fields,
                prev,
                cur,
                yaw,
                room / output,
                crops,
            );
            denied = w.denied;
            w.report.crop.map(|crop| (crop, w.report.liters * output))
        });
        if let Some(why) = denied {
            crate::vehicle_net::rights_notice(self, why);
        }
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
        self.net.tick(dt);
        self.refresh_gates();
        crate::vehicle_net::tick_remote(self, dt);
        let remote_tractor = self.tractor_remote();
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
                            let kind = self.implements[k].spec.kind;
                            let (open, close) = kind.fold_verbs();
                            let key = key_label(binds.key(BindAction::Fold));
                            let name = kind.name();
                            if open.is_empty() {
                                self.notice(format!("{name} attached"));
                            } else {
                                self.notice(format!("{name} attached — {key} {open}s / {close}s"));
                            }
                        }
                    } else if self.implements[k].spec.mount == HitchMount::Front {
                        self.notice("Drive the front hitch up to the mower");
                    } else {
                        self.notice("Reverse the hitch up to an implement's drawbar");
                    }
                }
            }
            // X: fold / unfold (raise / lower) every hitched working
            // implement. A broken one only closes.
            if step.input.key_pressed(binds.key(BindAction::Fold)) {
                let mut notes = Vec::new();
                for i in &mut self.implements {
                    if !i.state.attached || i.spec.kind == ImplementKind::GrassTrailer {
                        continue;
                    }
                    let (open_verb, close_verb) = i.spec.kind.fold_verbs();
                    let opening = i.state.fold_target < 0.5;
                    if opening && condition::broken(i.state.condition) {
                        notes.push(format!(
                            "{}: broken down, repair it at the garage",
                            i.spec.kind.name()
                        ));
                        continue;
                    }
                    let open = i.state.toggle_fold() > 0.5;
                    let verb = if open { open_verb } else { close_verb };
                    let verb = match verb {
                        "raise" => "raising",
                        "lower" => "lowering",
                        "fold" => "folding",
                        _ => "unfolding",
                    };
                    if i.spec.kind.needs_power() && open {
                        // Lowered is not cutting: the discs need R too.
                        let key = key_label(binds.key(BindAction::Header));
                        notes.push(format!(
                            "{}: {verb} — press {key} to start",
                            i.spec.kind.name()
                        ));
                    } else {
                        notes.push(format!("{}: {verb}", i.spec.kind.name()));
                    }
                }
                if notes.is_empty() {
                    self.notice("Nothing attached to fold or lower");
                } else {
                    for n in notes {
                        self.notice(n);
                    }
                }
            }
            // U: swing the collector's discharge elevator out / in.
            if step.input.key_pressed(binds.key(BindAction::Dump)) {
                let mut notes = Vec::new();
                for i in &mut self.implements {
                    if !i.state.attached || !i.spec.kind.unloads() {
                        continue;
                    }
                    let out = i.state.unload_target < 0.5;
                    if out && condition::broken(i.state.condition) {
                        notes.push(format!(
                            "{}: broken down, repair it at the garage",
                            i.spec.kind.name()
                        ));
                        continue;
                    }
                    i.state.toggle_unload();
                    notes.push(format!(
                        "{}: {}",
                        i.spec.kind.name(),
                        if out {
                            "unloading into the trailer"
                        } else {
                            "elevator stowed"
                        }
                    ));
                }
                if notes.is_empty() {
                    self.notice("Nothing attached that unloads");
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
                        let name = i.spec.kind.name();
                        if i.state.fold_target < 0.5 && condition::broken(i.state.condition) {
                            notes.push(format!("{name}: broken down, repair it at the garage"));
                            continue;
                        }
                        let down = i.state.toggle_fold() > 0.5;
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
                        let name = i.spec.kind.name();
                        if !i.powered && condition::broken(i.state.condition) {
                            notes.push(format!("{name}: broken down, repair it at the garage"));
                            continue;
                        }
                        i.powered = !i.powered;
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

        // Tractor (with every attached implement's load), then the train. A
        // tractor shown for another player is placed, not simulated.
        if !remote_tractor {
            let mut load = TowLoad::NONE;
            for i in &self.implements {
                if i.state.attached {
                    let working = i.state.cutting(i.powered, i.spec.kind.needs_power())
                        && !condition::broken(i.state.condition)
                        && working_speed(i.spec.kind, self.tractor.state.speed, 0.1);
                    load = load.combine(i.spec.load(i.state.fold, working));
                }
            }
            let tractor_before = self.tractor.state.clone();
            let timer = scope(Probe::Drive);
            self.tractor
                .tick(controls.filter(|_| driving), world, dt, &load);
            drop(timer);
            let rescued = self.tractor.state.rescued;
            if rescued && driving {
                self.notice("Tractor was stuck in the ground: put back on top");
            }
            let timer = (!load_free(&self.implements)).then(|| scope(Probe::Towing));
            let attached: Vec<usize> = self
                .implements
                .iter()
                .enumerate()
                .filter(|(_, i)| i.state.attached)
                .map(|(k, _)| k)
                .collect();
            let mut blocked = false;
            let mut hit: Vec<usize> = Vec::new();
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
                let (hits, edge_was) = before.body_scan(parts, world);
                let moved = i.state.follow(&i.spec, hitch, yaw, world, dt);
                let (now, edge_now) = i.state.body_scan(parts, world);
                // A rescued tractor was lifted out of the ground: the train
                // comes with it, whatever the implement touches on the way.
                if !rescued && now > hits {
                    i.state = before;
                    blocked = true;
                    // Only the invisible world-edge wall: stop, no damage.
                    if now - edge_now > hits - edge_was {
                        hit.push(k);
                    }
                } else {
                    // Towing wears the running gear a little.
                    let km = moved.abs() * VOXEL_SIZE_M / 1000.0;
                    condition::wear(&mut i.state.condition, km * condition::TOW_WEAR_PER_KM);
                }
            }
            if blocked {
                // The implement would go into a wall: the whole train bounces
                // back a little (or stops on a light tap), like the tractor.
                let fuel = self.tractor.state.fuel_l;
                let impact = self.tractor.state.speed;
                let recoiling = tractor_before.recoil_s > 0.0;
                let worn = self.tractor.state.condition;
                self.tractor.state = tractor_before.clone();
                self.tractor.state.fuel_l = fuel;
                self.tractor.state.condition = worn;
                if recoiling {
                    self.tractor.state.speed = 0.0;
                    self.tractor.state.recoil_s = 0.0;
                    self.tractor.state.bumped = true;
                } else {
                    self.tractor.state.bounce(impact);
                }
                self.tractor.state.impact = if hit.is_empty() {
                    voxel_vehicle::Impact::WorldEdge
                } else {
                    voxel_vehicle::Impact::Obstacle
                };
            }
            drop(timer);
            self.wear_tractor(&tractor_before, &hit, dt);
        }
        // Fold animations and parked implements on their stands.
        let timer = scope(Probe::ImplementAnim);
        let remote_impl: Vec<bool> = (0..self.implements.len())
            .map(|k| self.implement_remote(k))
            .collect();
        for (k, i) in self.implements.iter_mut().enumerate() {
            if remote_impl.get(k).copied().unwrap_or(false) {
                continue;
            }
            i.state.animate(&i.spec, dt);
            if !i.state.attached {
                i.state.settle(&i.spec, None, world, dt);
            }
        }
        drop(timer);
        // Field work for every attached working tool. The collector also
        // picks up while reversing.
        let speed = self.tractor.state.speed;
        let mut refused = None;
        let mut denied: Option<String> = None;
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
        let mut broke = Vec::new();
        for k in workers {
            let parts = &self.parts[k];
            let i = &mut self.implements[k];
            let broken = condition::broken(i.state.condition);
            if broken && i.state.fold_target > 0.5 && i.spec.kind != ImplementKind::GrassTrailer {
                // Broke down mid-work: it lifts, switches off and stays up
                // until repaired.
                i.state.fold_target = 0.0;
                i.state.unload_target = 0.0;
                i.powered = false;
                broke.push(i.spec.kind.name());
            }
            if i.state.cutting(i.powered, i.spec.kind.needs_power())
                && !broken
                && working_speed(i.spec.kind, speed, 0.05)
            {
                working += 1;
                let _t = match i.spec.kind.effect() {
                    ToolEffect::Mow => Some(scope(Probe::Mowing)),
                    ToolEffect::Collect => Some(scope(Probe::Collecting)),
                    ToolEffect::Plough => Some(scope(Probe::Ploughing)),
                    ToolEffect::Seed => Some(scope(Probe::Seeding)),
                    ToolEffect::Fertilize => Some(scope(Probe::Fertilizing)),
                    ToolEffect::Carry => None,
                };
                let output = condition::yield_factor(i.state.condition);
                let full_bar = i.state.bar_world(&i.spec, parts);
                // A worn soil tool covers less of its width.
                let bar = match i.spec.kind.effect() {
                    ToolEffect::Collect | ToolEffect::Carry => full_bar,
                    _ => narrow_bar(full_bar, output),
                };
                if i.spec.kind.effect() != ToolEffect::Carry {
                    condition::wear(&mut i.state.condition, condition::WORK_WEAR_PER_SEC * dt);
                }
                if let Some(last) = i.state.last_bar {
                    match i.spec.kind.effect() {
                        ToolEffect::Mow => {
                            let w = crate::vehicle_net::work_bar(
                                &mut self.net,
                                fields,
                                last,
                                bar,
                                AttachmentKind::Mower,
                                None,
                                i.state.yaw,
                            );
                            denied = denied.or(w.denied);
                            let report = w.report;
                            i.worked_ha +=
                                report.converted as f32 * VOXEL_SIZE_M * VOXEL_SIZE_M / 10_000.0;
                        }
                        ToolEffect::Collect => {
                            let room = (i.spec.capacity_l - i.hopper_l).max(0.0);
                            let w = crate::vehicle_net::collect_bar(
                                &mut self.net,
                                fields,
                                last,
                                bar,
                                i.state.yaw,
                                room / output,
                            );
                            denied = denied.or(w.denied);
                            let (report, liters) = w.report;
                            i.hopper_l = (i.hopper_l + liters * output).min(i.spec.capacity_l);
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
                            let w = crate::vehicle_net::work_bar(
                                &mut self.net,
                                fields,
                                last,
                                bar,
                                kind,
                                seed,
                                i.state.yaw,
                            );
                            denied = denied.or(w.denied);
                            let report = w.report;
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
        if let Some(why) = denied {
            crate::vehicle_net::rights_notice(self, why);
        }
        for name in broke {
            self.notice(format!(
                "{name} broke down: tow it to the garage for repair"
            ));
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
        self.unload_collectors(dt);
        let out = self.tick_combine(controls, world, fields, dt).or(prompt);
        self.pick_up_refusals();
        self.update_seat();
        out
    }

    /// Normal wear of the tractor (distance, engine hours) and impact
    /// damage when it or an implement in `hit` struck something this tick.
    fn wear_tractor(&mut self, before: &voxel_vehicle::VehicleState, hit: &[usize], dt: f32) {
        self.impact_cd = (self.impact_cd - dt).max(0.0);
        let s = &mut self.tractor.state;
        let km = (s.odometer_m - before.odometer_m).abs() / 1000.0;
        let mut worn = km * condition::VEHICLE_WEAR_PER_KM;
        if s.engine_on {
            worn += condition::VEHICLE_WEAR_PER_ENGINE_HOUR * dt / 3600.0;
        }
        condition::wear(&mut s.condition, worn);
        // Walls, trunks, buildings and hard landings wear the machine; the
        // invisible world edge and kerbs too tall to climb just stop it.
        if !s.bumped || !s.impact.damages() || self.impact_cd > 0.0 {
            return;
        }
        // The sim records the speed it bounced off at; slower nudges fall
        // back to the speed before the tick.
        let speed = if s.last_impact_ms > 0.0 {
            s.last_impact_ms
        } else {
            before.speed.abs()
        };
        let damage = condition::impact_damage(speed);
        if damage <= 0.0 {
            return;
        }
        self.impact_cd = condition::IMPACT_COOLDOWN;
        if hit.is_empty() {
            condition::wear(&mut s.condition, damage);
        } else {
            // The implement took the blow; the tractor feels some of it.
            condition::wear(&mut s.condition, damage * 0.3);
            for &k in hit {
                condition::wear(&mut self.implements[k].state.condition, damage);
            }
        }
        self.notice(format!(
            "Impact at {:.0} km/h: −{:.0}% condition",
            speed * 3.6,
            damage * 100.0
        ));
    }

    fn detach_target(&self) -> Option<usize> {
        if let Some(t) = self.trailer_index()
            && self.implements[t].state.attached
        {
            return Some(t);
        }
        self.hitched()
    }

    /// Trailer under collector `c`'s discharge mouth: its index and whether
    /// it can take grass now.
    fn trailer_under_spout(&self, c: usize) -> Option<(usize, bool)> {
        let col = &self.implements[c];
        let t = self.implements.iter().enumerate().position(|(k, t)| {
            k != c && col.state.spout_over(&col.spec, &self.parts[c], &t.state)
        })?;
        let can = !self.is_locked(t) && room_for(&self.implements[t], Produce::Grass) > 0.0;
        Some((t, can))
    }

    /// Collectors with the elevator out pour into the trailer under it
    /// (chained on the rear pin or parked there).
    fn unload_collectors(&mut self, dt: f32) {
        for c in 0..self.implements.len() {
            let i = &self.implements[c];
            if self.implement_remote(c)
                || !i.spec.kind.unloads()
                || !i.state.unloading_pose()
                || i.hopper_l <= 0.0
                || condition::broken(i.state.condition)
            {
                continue;
            }
            let Some((t, true)) = self.trailer_under_spout(c) else {
                continue;
            };
            let room = room_for(&self.implements[t], Produce::Grass);
            let pour = self.implements[c]
                .hopper_l
                .min(COLLECTOR_UNLOAD_LPS * dt)
                .min(room);
            if pour <= 0.0 {
                continue;
            }
            self.implements[c].hopper_l -= pour;
            let trailer = &mut self.implements[t];
            trailer.cargo.produce = Some(Produce::Grass);
            trailer.hopper_l += pour;
        }
    }

    /// Attached implements in HUD order: front, rear, then what the rear
    /// one tows.
    pub(crate) fn attached_in_order(&self) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        out.extend(self.hitched_on(HitchMount::Front));
        let rear: Vec<usize> = self
            .implements
            .iter()
            .enumerate()
            .filter(|(_, i)| i.state.attached && i.spec.mount == HitchMount::Rear)
            .map(|(k, _)| k)
            .collect();
        // The chained trailer goes last.
        let (chained, direct): (Vec<usize>, Vec<usize>) = rear.into_iter().partition(|&k| {
            self.implements[k].spec.kind == ImplementKind::GrassTrailer
                && self
                    .collector_index()
                    .is_some_and(|c| self.implements[c].state.attached)
        });
        out.extend(direct);
        out.extend(chained);
        out
    }

    /// Status boxes for the driven vehicle and its attachments.
    pub fn status_stack(&self, binds: &ControlBinds) -> Option<StatusStack> {
        if let Some(c) = self.driven_combine() {
            return Some(self.combine_stack(c, binds));
        }
        if !self.tractor.occupied {
            return None;
        }
        let key = |a| key_label(binds.key(a));
        let s = &self.tractor.state;
        let attached = self.attached_in_order();
        let mut rows = vec![(
            "Fuel".to_string(),
            format!(
                "{:.0} / {:.0} L  ({:.1} L/km)",
                s.fuel_l,
                self.tractor.spec.fuel_capacity_l,
                s.litres_per_km()
            ),
            if s.fuel_fraction(&self.tractor.spec) < 0.15 {
                Tone::Warn
            } else {
                Tone::Ink
            },
        )];
        let limit = attached
            .iter()
            .map(|&k| {
                let i = &self.implements[k];
                if i.state.fold > 0.001 {
                    i.spec.max_kmh_open
                } else {
                    i.spec.max_kmh_closed
                }
            })
            .fold(f32::INFINITY, f32::min);
        if limit.is_finite() {
            rows.push(("Speed limit".into(), format!("{limit:.0} km/h"), Tone::Ink));
        }
        rows.push((
            "Odometer".into(),
            format!("{:.1} km", s.odometer_m / 1000.0),
            Tone::Dim,
        ));
        let mut keys = vec![
            (
                key(BindAction::Engine),
                if s.engine_on {
                    "Stop engine"
                } else {
                    "Start engine"
                }
                .to_string(),
            ),
            (key(BindAction::VehicleCamera), "Camera".to_string()),
            (key(BindAction::Interact), "Get out".to_string()),
        ];
        if let Some((k, d)) = self.nearest_unhitched()
            && d <= HITCH_REACH
            && !self.mount_taken(k)
            && !self.is_locked(k)
        {
            keys.push((
                key(BindAction::Hitch),
                format!(
                    "Attach {}",
                    self.implements[k].spec.kind.name().to_lowercase()
                ),
            ));
        }
        let vehicle = StatusBox {
            icon: Icon::Tractor,
            title: self.tractor.kind.name().to_string(),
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
        let attachments = attached
            .into_iter()
            .map(|k| self.implement_box(k, binds))
            .collect();
        Some(StatusStack {
            vehicle: Some(vehicle),
            attachments,
        })
    }

    /// One attachment's HUD box, with only the keys that work now.
    fn implement_box(&self, k: usize, binds: &ControlBinds) -> StatusBox {
        let key = |a| key_label(binds.key(a));
        let i = &self.implements[k];
        let s = &i.state;
        let kind = i.spec.kind;
        let broken = condition::broken(s.condition);
        let trailer = kind == ImplementKind::GrassTrailer;
        let output = condition::yield_factor(s.condition);
        let (open_word, closed_word) = kind.pose_words();
        let (open_verb, close_verb) = kind.fold_verbs();
        let powered = kind.needs_power();
        let working = s.cutting(i.powered, powered)
            && !broken
            && working_speed(kind, self.tractor.state.speed, 0.05);
        let effect = match kind.effect() {
            ToolEffect::Plough => "Ploughing",
            ToolEffect::Seed => "Sowing",
            ToolEffect::Fertilize => "Fertilizing",
            ToolEffect::Mow => "Mowing",
            ToolEffect::Collect => "Collecting",
            ToolEffect::Carry => "Hauling",
        };
        let status = if trailer {
            None
        } else if broken {
            Some(("Broken down".to_string(), Tone::Bad))
        } else if s.moving() {
            let verb = if s.fold_target > 0.5 {
                open_verb
            } else {
                close_verb
            };
            let mut verb = verb.to_string();
            if let Some(first) = verb.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            Some((format!("{verb} {:.0}%", s.fold * 100.0), Tone::Warn))
        } else if working {
            Some((effect.to_string(), Tone::Good))
        } else if powered && s.working_pose() {
            let on = if i.powered { "On" } else { "Off" };
            Some((format!("{open_word} · {on}"), Tone::Ink))
        } else if powered && i.powered {
            Some((format!("{closed_word} · On"), Tone::Ink))
        } else if s.working_pose() {
            Some((open_word.to_string(), Tone::Ink))
        } else {
            Some((closed_word.to_string(), Tone::Dim))
        };
        let mut rows: Vec<(String, String, Tone)> = Vec::new();
        if !trailer {
            let width = i.spec.working_width_m(&self.parts[k]);
            let shown = match kind.effect() {
                ToolEffect::Collect => width,
                _ => width * output,
            };
            let tone = if shown < width - 0.01 {
                Tone::Warn
            } else {
                Tone::Ink
            };
            rows.push(("Working width".into(), format!("{shown:.1} m"), tone));
            let limit = if s.fold > 0.001 {
                i.spec.max_kmh_open
            } else {
                i.spec.max_kmh_closed
            };
            rows.push(("Speed limit".into(), format!("{limit:.0} km/h"), Tone::Ink));
            rows.push(("Worked".into(), format!("{:.2} ha", i.worked_ha), Tone::Ink));
        }
        if kind == ImplementKind::Seeder {
            rows.push(("Seed".into(), self.seed.label().to_string(), Tone::Ink));
        }
        let fill = if kind == ImplementKind::Sprayer && self.uses_supplies {
            Some((i.hopper_l, SPRAYER_TANK_L))
        } else if kind == ImplementKind::Seeder && self.uses_supplies {
            bag_slot(self.seed).map(|slot| (i.seed_l[slot], DRILL_TANK_L))
        } else {
            (i.spec.capacity_l > 0.0).then_some((i.hopper_l, i.spec.capacity_l))
        };
        if trailer {
            let holds = match i.cargo.produce {
                Some(Produce::Grass) if i.hopper_l > 0.0 => "Grass",
                Some(Produce::Wheat) if i.hopper_l > 0.0 => "Wheat",
                Some(Produce::Sunflower) if i.hopper_l > 0.0 => "Sunflower",
                _ if i.cargo.bags() > 0 => "Bags",
                _ => "Empty",
            };
            rows.push(("Holds".into(), holds.to_string(), Tone::Ink));
            if i.cargo.bags() > 0 {
                rows.push((
                    "Bags".into(),
                    format!(
                        "{} seed · {} grass · {} fertilizer",
                        i.cargo.seed_bags, i.cargo.grass_bags, i.cargo.fert_bags
                    ),
                    Tone::Ink,
                ));
            }
        }
        if let Some((l, cap)) = fill {
            let tone = if l >= cap - 0.5 {
                Tone::Warn
            } else {
                Tone::Ink
            };
            rows.push(("Load".into(), format!("{l:.0} / {cap:.0} L"), tone));
        }
        if kind.unloads() {
            let elevator = if s.unload_target > 0.5 && s.unload < 0.999 {
                ("Swinging out".to_string(), Tone::Warn)
            } else if s.unload_target < 0.5 && s.unload > 0.001 {
                ("Stowing".to_string(), Tone::Warn)
            } else {
                let under = self.trailer_under_spout(k).map(|(_, can)| can);
                let (text, tone) = collector_unload_status(s.unloading_pose(), i.hopper_l, under);
                (text.to_string(), tone)
            };
            rows.push(("Elevator".into(), elevator.0, elevator.1));
        }
        let mut keys = Vec::new();
        if !trailer && !open_verb.is_empty() {
            let open = s.fold_target > 0.5;
            if open || !broken {
                let verb = if open { close_verb } else { open_verb };
                keys.push((key(BindAction::Fold), capitalise(verb)));
            }
        }
        if powered {
            if i.powered {
                keys.push((key(BindAction::Header), "Turn off".to_string()));
            } else if !broken {
                keys.push((key(BindAction::Header), "Turn on".to_string()));
            }
        }
        if kind == ImplementKind::Seeder && !broken {
            keys.push((key(BindAction::SeedType), "Seed type".to_string()));
        }
        if kind.unloads() {
            let out = s.unload_target > 0.5;
            if out || !broken {
                keys.push((
                    key(BindAction::Dump),
                    if out { "Stop unloading" } else { "Unload" }.to_string(),
                ));
            }
        }
        if self.detach_target() == Some(k) {
            keys.push((key(BindAction::Hitch), "Detach".to_string()));
        }
        StatusBox {
            icon: if trailer { Icon::Cart } else { Icon::Implement },
            title: kind.name().to_string(),
            status,
            condition: Some(s.condition),
            yield_pct: (!trailer).then_some(output * 100.0),
            rows,
            keys,
            alert: condition::alert(s.condition),
        }
    }

    /// Every machine's condition, keyed for the save: `tractor:<id>`,
    /// `implement:<name>` (farm units), `harvester`, `header:<id>`.
    pub fn condition_book(&self) -> std::collections::BTreeMap<String, f32> {
        let mut book = self.pending_condition.clone();
        if !self.active_is_dev {
            book.insert(tractor_key(self.tractor.kind), self.tractor.state.condition);
        }
        for (kind, state) in &self.bought_tractors {
            book.insert(tractor_key(*kind), state.condition);
        }
        for i in self.implements.iter().filter(|i| !i.dev_spawned) {
            book.insert(implement_key(i.spec.kind), i.state.condition);
        }
        if let Some(c) = self.combine.as_ref().filter(|c| !c.dev) {
            book.insert("harvester".into(), c.h.state.condition);
            if let Some(spec) = c.h.header()
                && !c.header_dev
            {
                book.insert(header_key(spec.id), c.h.header_condition);
            }
        }
        for w in self.headers.iter().filter(|w| !w.dev) {
            book.insert(header_key(w.header.spec.id), w.header.condition);
        }
        book
    }

    /// Restores [`Self::condition_book`] onto the machines in play; the
    /// rest waits in [`Self::pending_condition`].
    pub fn apply_condition_book(&mut self, book: &std::collections::BTreeMap<String, f32>) {
        let mut pending = book.clone();
        let mut take = |key: String| pending.remove(&key).map(|c| c.clamp(0.0, 1.0));
        if let Some(c) = take(tractor_key(self.tractor.kind)) {
            self.tractor.state.condition = c;
        }
        for (kind, state) in &mut self.bought_tractors {
            if let Some(c) = take(tractor_key(*kind)) {
                state.condition = c;
            }
        }
        for i in self.implements.iter_mut().filter(|i| !i.dev_spawned) {
            if let Some(c) = take(implement_key(i.spec.kind)) {
                i.state.condition = c;
            }
        }
        if let Some(c) = self.combine.as_mut().filter(|c| !c.dev) {
            if let Some(v) = take("harvester".into()) {
                c.h.state.condition = v;
            }
            if let Some(spec) = c.h.header()
                && let Some(v) = take(header_key(spec.id))
            {
                c.h.header_condition = v;
            }
        }
        for w in self.headers.iter_mut().filter(|w| !w.dev) {
            if let Some(v) = take(header_key(w.header.spec.id)) {
                w.header.condition = v;
            }
        }
        self.pending_condition = pending;
    }

    /// Developer menu: every machine's condition to `condition`.
    pub fn set_condition_all(&mut self, condition: f32) -> usize {
        let c = condition.clamp(0.0, 1.0);
        let mut n = 1 + self.bought_tractors.len() + self.dev_tractors.len();
        self.tractor.state.condition = c;
        for (_, s) in self
            .bought_tractors
            .iter_mut()
            .chain(&mut self.dev_tractors)
        {
            s.condition = c;
        }
        for i in &mut self.implements {
            i.state.condition = c;
            n += 1;
        }
        if let Some(h) = self.combine.as_mut().map(|c| &mut c.h) {
            h.state.condition = c;
            n += 1;
            if h.header().is_some() {
                h.header_condition = c;
                n += 1;
            }
        }
        for w in &mut self.headers {
            w.header.condition = c;
            n += 1;
        }
        n
    }

    /// Machines standing where `inside` says (the garage), with the repair
    /// bill for each: `(name, condition, pence)`.
    pub fn repairs(&self, inside: impl Fn([f32; 3]) -> bool) -> Vec<(String, f32, i64)> {
        let mut out = Vec::new();
        let mut push = |name: String, c: f32, price: i64| {
            let pence = condition::repair_pence(price, c);
            if pence > 0 {
                out.push((name, c, pence));
            }
        };
        if inside(self.tractor.state.pos) {
            push(
                self.tractor.kind.name().to_string(),
                self.tractor.state.condition,
                condition::tractor_price(self.tractor.kind),
            );
        }
        for (kind, s) in self.bought_tractors.iter().chain(&self.dev_tractors) {
            if inside(s.pos) {
                push(
                    kind.name().to_string(),
                    s.condition,
                    condition::tractor_price(*kind),
                );
            }
        }
        for i in &self.implements {
            if inside(i.state.pos) {
                push(
                    i.spec.kind.name().to_string(),
                    i.state.condition,
                    condition::implement_price(i.spec.kind),
                );
            }
        }
        if let Some(c) = &self.combine
            && inside(c.h.state.pos)
        {
            push(
                "Harvester".into(),
                c.h.state.condition,
                condition::harvester_price(),
            );
            if let Some(spec) = c.h.header() {
                push(
                    spec.name.to_string(),
                    c.h.header_condition,
                    condition::header_price(spec),
                );
            }
        }
        for w in &self.headers {
            if inside(w.header.pos) {
                push(
                    w.header.spec.name.to_string(),
                    w.header.condition,
                    condition::header_price(w.header.spec),
                );
            }
        }
        out
    }

    /// Repairs every machine where `inside` says to 100 %. Returns how many.
    pub fn repair_all(&mut self, inside: impl Fn([f32; 3]) -> bool) -> usize {
        let mut n = 0;
        let mut fix = |c: &mut f32| {
            if *c < 0.995 {
                *c = 1.0;
                n += 1;
            }
        };
        if inside(self.tractor.state.pos) {
            fix(&mut self.tractor.state.condition);
        }
        for (_, s) in self
            .bought_tractors
            .iter_mut()
            .chain(&mut self.dev_tractors)
        {
            if inside(s.pos) {
                fix(&mut s.condition);
            }
        }
        for i in &mut self.implements {
            if inside(i.state.pos) {
                fix(&mut i.state.condition);
            }
        }
        if let Some(c) = &mut self.combine
            && inside(c.h.state.pos)
        {
            fix(&mut c.h.state.condition);
            if c.h.header().is_some() {
                fix(&mut c.h.header_condition);
            }
        }
        for w in &mut self.headers {
            if inside(w.header.pos) {
                fix(&mut w.header.condition);
            }
        }
        n
    }
}

/// Save key of a tractor model.
pub(crate) fn tractor_key(kind: voxel_vehicle::TractorKind) -> String {
    format!("tractor:{}", kind.id())
}

fn implement_key(kind: ImplementKind) -> String {
    format!("implement:{}", kind.name())
}

pub(crate) fn header_key(id: &str) -> String {
    format!("header:{id}")
}

fn capitalise(s: &str) -> String {
    let mut out = s.to_string();
    if let Some(first) = out.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    out
}

/// Fast enough (m/s) for `kind` to work: forward, or either way for the
/// collector, which picks up while reversing too.
fn working_speed(kind: ImplementKind, speed: f32, min: f32) -> bool {
    if kind.effect() == ToolEffect::Collect {
        speed.abs() > min
    } else {
        speed > min
    }
}

/// Tool bar shrunk about its middle to `share` of its width.
fn narrow_bar(bar: [[f32; 2]; 2], share: f32) -> [[f32; 2]; 2] {
    let mid = [(bar[0][0] + bar[1][0]) * 0.5, (bar[0][1] + bar[1][1]) * 0.5];
    let at = |p: [f32; 2]| {
        [
            mid[0] + (p[0] - mid[0]) * share,
            mid[1] + (p[1] - mid[1]) * share,
        ]
    };
    [at(bar[0]), at(bar[1])]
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
