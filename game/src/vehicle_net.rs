//! Vehicle sync: stable vehicle ids and owners, seat events, driven-train
//! capture/apply, field-work op capture/replay, FS-style work rights,
//! roster snapshots and the host's extra-vehicle save.
//!
//! OWNER: worker W2 (with `machinery.rs`, `combine.rs`, `drive.rs`).
//! Contract: `AI/FARMS_MP_PLAN.md`. Public items fixed; add as needed.
//! Wire layouts: `docs/multiplayer/PACKET_DESIGN.md` ("Farm and vehicle
//! sync"); behaviour notes: `docs/multiplayer/VEHICLE_SYNC.md`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use voxel_farms::{FarmId, HOMESTEAD_FARM};
use voxel_field::{AttachmentKind, CropKind, FieldMap, WorkReport};
use voxel_net::game_msg::{
    FieldOp, OP_COLLECT_BAR, OP_HARVEST_BAR, OP_WORK_BAR, TrainPart, TrainState, snap_pos, snap_yaw,
};
use voxel_vehicle::{
    DetachedHeader, HEADERS, Harvester, ImplementKind, ImplementState, STARTER_HEADER_ID,
    TractorKind, VehicleState, header_spec, implement, spec_of,
};

use crate::combine::{Combine, WorldHeader};
use crate::machinery::{Cargo, Implement, Machinery, header_key, tractor_key};

pub type VehicleId = u32;

/// The starter tractor (the active one at world creation).
pub const TRACTOR_ID: VehicleId = 1;
/// The farm's combine.
pub const COMBINE_ID: VehicleId = 2;
/// Starter implement `ImplementKind::ALL[i]` has id `IMPLEMENT_BASE + i`.
pub const IMPLEMENT_BASE: VehicleId = 10;
/// Combine header of `HEADERS[i]`: `HEADER_BASE + i` (`DEV_HEADER_BASE + i`
/// when spawned from the developer menu).
pub const HEADER_BASE: VehicleId = 100;
pub const DEV_HEADER_BASE: VehicleId = 500;
/// Vehicles spawned later get ids from here, assigned by the host.
pub const FIRST_EXTRA_ID: VehicleId = 1000;

/// A remote train that stopped updating this long ago is let go.
const REMOTE_TIMEOUT_S: f32 = 5.0;
/// Jumps bigger than this (metres) snap instead of gliding.
const SNAP_M: f32 = 8.0;
/// Remote glide rate (1/s): about 70 ms to close most of the gap.
const GLIDE_RATE: f32 = 15.0;
/// Longest bar a field op may carry (cubes) and the coordinate bound.
const OP_BAR_MAX: f32 = 2_500.0;
const OP_COORD_MAX: f32 = 5.0e6;
/// Unread field ops are capped here.
const OPS_CAP: usize = 8_192;
/// Seconds between two "not your land" notices.
const RIGHTS_NOTICE_S: f32 = 2.0;
/// Roster / extras format version.
const ROSTER_VERSION: u8 = 1;

/// One vehicle as the sync and the UI see it.
#[derive(Debug, Clone, PartialEq)]
pub struct VehicleInfo {
    pub id: VehicleId,
    /// Item key, e.g. `tractor:mid`, `implement:plough`, `harvester`,
    /// `header:<id>` (same keys as `voxel_farms::LeaseTag::key`).
    pub key: String,
    pub owner: FarmId,
    pub feet: [f32; 3],
    pub yaw: f32,
    /// Driven (or towed) by another player right now.
    pub remote: bool,
}

/// The local player got in / out of a vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeatEvent {
    Entered(VehicleId),
    Left(VehicleId),
}

/// FS work rights: `allowed(x, z)` is `Err(notice)` where tools must not
/// work (another farm's or unowned land).
pub struct WorkRights {
    pub allowed: Box<dyn Fn(i32, i32) -> Result<(), String> + Send>,
}

/// Item key of an implement kind (`LeaseTag::key` form).
pub fn implement_item_key(kind: ImplementKind) -> &'static str {
    match kind {
        ImplementKind::Plough => "implement:plough",
        ImplementKind::Seeder => "implement:seeder",
        ImplementKind::Sprayer => "implement:sprayer",
        ImplementKind::FrontMower => "implement:front_mower",
        ImplementKind::GrassCollector => "implement:grass_collector",
        ImplementKind::GrassTrailer => "implement:grass_trailer",
    }
}

fn implement_from_key(key: &str) -> Option<ImplementKind> {
    ImplementKind::ALL
        .into_iter()
        .find(|k| implement_item_key(*k) == key)
}

fn header_index(spec_id: &str) -> u32 {
    HEADERS.iter().position(|h| h.id == spec_id).unwrap_or(0) as u32
}

/// Stable id of the (single) header of `spec_id`.
pub fn header_id(spec_id: &str, dev: bool) -> VehicleId {
    header_index(spec_id) + if dev { DEV_HEADER_BASE } else { HEADER_BASE }
}

/// Where a vehicle is held in the machinery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    /// `Machinery::tractor`.
    Active,
    Bought(usize),
    Dev(usize),
    Impl(usize),
    Combine,
    /// `Machinery::headers[i]`, standing in the world.
    Header(usize),
    /// The header fitted to the combine.
    Fitted,
}

/// What a remote driver's latest packet says about one vehicle.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Target {
    peer: u8,
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    roll: f32,
    speed: f32,
    steer: f32,
    flags: u8,
    fold: f32,
    fill: f32,
    age: f32,
}

/// Sync state kept beside the machinery (ids, owners, seats, remote
/// trains, recorded field work).
pub struct NetBook {
    next_id: VehicleId,
    /// Id of `Machinery::tractor`.
    pub(crate) tractor: VehicleId,
    pub(crate) bought: Vec<VehicleId>,
    pub(crate) dev: Vec<VehicleId>,
    pub(crate) impls: Vec<VehicleId>,
    owners: BTreeMap<VehicleId, FarmId>,
    blocked: BTreeMap<VehicleId, String>,
    remote: BTreeMap<VehicleId, Target>,
    last_driven: Option<VehicleId>,
    seat_events: Vec<SeatEvent>,
    recording: bool,
    ops: Vec<FieldOp>,
    rights: Option<WorkRights>,
    notice_cd: f32,
}

impl NetBook {
    /// The deterministic starter set for `n` implements.
    pub(crate) fn starter(n: usize) -> Self {
        let mut book = Self {
            next_id: FIRST_EXTRA_ID,
            tractor: TRACTOR_ID,
            bought: Vec::new(),
            dev: Vec::new(),
            impls: Vec::new(),
            owners: BTreeMap::new(),
            blocked: BTreeMap::new(),
            remote: BTreeMap::new(),
            last_driven: None,
            seat_events: Vec::new(),
            recording: false,
            ops: Vec::new(),
            rights: None,
            notice_cd: 0.0,
        };
        for k in 0..n {
            let id = if k < ImplementKind::ALL.len() {
                IMPLEMENT_BASE + k as u32
            } else {
                book.alloc()
            };
            book.impls.push(id);
        }
        book
    }

    pub(crate) fn alloc(&mut self) -> VehicleId {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Pads / trims the id lists to the machinery's lists (safety net for
    /// code that pushed a vehicle without telling the book).
    pub(crate) fn fit(&mut self, bought: usize, dev: usize, impls: usize) {
        let mut next = self.next_id;
        let mut grow = |ids: &mut Vec<VehicleId>, n: usize| {
            while ids.len() < n {
                ids.push(next);
                next = next.saturating_add(1);
            }
            ids.truncate(n);
        };
        grow(&mut self.bought, bought);
        grow(&mut self.dev, dev);
        grow(&mut self.impls, impls);
        self.next_id = next;
    }

    pub(crate) fn is_remote(&self, id: VehicleId) -> bool {
        self.remote.contains_key(&id)
    }

    pub(crate) fn blocked_reason(&self, id: VehicleId) -> Option<String> {
        if let Some(reason) = self.blocked.get(&id) {
            return Some(reason.clone());
        }
        self.is_remote(id)
            .then(|| "Another player is driving this".to_string())
    }

    #[allow(dead_code)] // used by tests / screenshots
    /// Field work is recorded once somebody asks for the ops.
    pub(crate) fn recording(&self) -> bool {
        self.recording
    }

    pub(crate) fn tick(&mut self, dt: f32) {
        self.notice_cd = (self.notice_cd - dt).max(0.0);
    }

    fn owner_of(&self, id: VehicleId) -> FarmId {
        self.owners.get(&id).copied().unwrap_or(HOMESTEAD_FARM)
    }

    fn push_op(&mut self, op: FieldOp) {
        if self.recording && self.ops.len() < OPS_CAP {
            self.ops.push(op);
        }
    }
}

// --- slots ------------------------------------------------------------------

fn locate(m: &Machinery, id: VehicleId) -> Option<Slot> {
    let b = &m.net;
    if id == b.tractor {
        return Some(Slot::Active);
    }
    if let Some(i) = b.bought.iter().position(|v| *v == id)
        && i < m.bought_tractors.len()
    {
        return Some(Slot::Bought(i));
    }
    if let Some(i) = b.dev.iter().position(|v| *v == id)
        && i < m.dev_tractors.len()
    {
        return Some(Slot::Dev(i));
    }
    if let Some(i) = b.impls.iter().position(|v| *v == id)
        && i < m.implements.len()
    {
        return Some(Slot::Impl(i));
    }
    if id == COMBINE_ID && m.combine.is_some() {
        return Some(Slot::Combine);
    }
    if let Some(i) = m
        .headers
        .iter()
        .position(|w| header_id(w.header.spec.id, w.dev) == id)
    {
        return Some(Slot::Header(i));
    }
    if let Some(c) = &m.combine
        && let Some(spec) = c.h.header()
        && header_id(spec.id, c.header_dev) == id
    {
        return Some(Slot::Fitted);
    }
    None
}

/// Every vehicle with its slot, tractors first.
fn slots(m: &Machinery) -> Vec<(VehicleId, Slot)> {
    let mut out = vec![(m.net.tractor, Slot::Active)];
    for (i, id) in m
        .net
        .bought
        .iter()
        .enumerate()
        .take(m.bought_tractors.len())
    {
        out.push((*id, Slot::Bought(i)));
    }
    for (i, id) in m.net.dev.iter().enumerate().take(m.dev_tractors.len()) {
        out.push((*id, Slot::Dev(i)));
    }
    for (i, id) in m.net.impls.iter().enumerate().take(m.implements.len()) {
        out.push((*id, Slot::Impl(i)));
    }
    if m.combine.is_some() {
        out.push((COMBINE_ID, Slot::Combine));
    }
    if let Some(c) = &m.combine
        && let Some(spec) = c.h.header()
    {
        out.push((header_id(spec.id, c.header_dev), Slot::Fitted));
    }
    for (i, w) in m.headers.iter().enumerate() {
        out.push((header_id(w.header.spec.id, w.dev), Slot::Header(i)));
    }
    out
}

fn key_of(m: &Machinery, slot: Slot) -> String {
    match slot {
        Slot::Active => tractor_key(m.tractor.kind),
        Slot::Bought(i) => tractor_key(m.bought_tractors[i].0),
        Slot::Dev(i) => tractor_key(m.dev_tractors[i].0),
        Slot::Impl(i) => implement_item_key(m.implements[i].spec.kind).to_string(),
        Slot::Combine => "harvester".to_string(),
        Slot::Header(i) => header_key(m.headers[i].header.spec.id),
        Slot::Fitted => m
            .combine
            .as_ref()
            .and_then(|c| c.h.header())
            .map_or_else(String::new, |s| header_key(s.id)),
    }
}

fn pose_of(m: &Machinery, slot: Slot) -> ([f32; 3], f32) {
    match slot {
        Slot::Active => (m.tractor.state.pos, m.tractor.state.yaw),
        Slot::Bought(i) => (m.bought_tractors[i].1.pos, m.bought_tractors[i].1.yaw),
        Slot::Dev(i) => (m.dev_tractors[i].1.pos, m.dev_tractors[i].1.yaw),
        Slot::Impl(i) => (m.implements[i].state.pos, m.implements[i].state.yaw),
        Slot::Combine | Slot::Fitted => m
            .combine
            .as_ref()
            .map_or(([0.0; 3], 0.0), |c| (c.h.state.pos, c.h.state.yaw)),
        Slot::Header(i) => (m.headers[i].header.pos, m.headers[i].header.yaw),
    }
}

fn is_dev(m: &Machinery, slot: Slot) -> bool {
    match slot {
        Slot::Active => m.active_is_dev,
        Slot::Bought(_) => false,
        Slot::Dev(_) => true,
        Slot::Impl(i) => m.implements[i].dev_spawned,
        Slot::Combine => m.combine.as_ref().is_some_and(|c| c.dev),
        Slot::Header(i) => m.headers[i].dev,
        Slot::Fitted => m.combine.as_ref().is_some_and(|c| c.header_dev),
    }
}

fn state_mut(m: &mut Machinery, slot: Slot) -> Option<&mut VehicleState> {
    match slot {
        Slot::Active => Some(&mut m.tractor.state),
        Slot::Bought(i) => m.bought_tractors.get_mut(i).map(|t| &mut t.1),
        Slot::Dev(i) => m.dev_tractors.get_mut(i).map(|t| &mut t.1),
        Slot::Combine => m.combine.as_mut().map(|c| &mut c.h.state),
        _ => None,
    }
}

/// The id of what the local player drives.
fn driven_id(m: &Machinery) -> Option<VehicleId> {
    if m.combine.as_ref().is_some_and(|c| c.occupied) {
        Some(COMBINE_ID)
    } else if m.tractor.occupied {
        Some(m.net.tractor)
    } else {
        None
    }
}

// --- the public contract ----------------------------------------------------

pub fn vehicles(m: &Machinery) -> Vec<VehicleInfo> {
    slots(m)
        .into_iter()
        .map(|(id, slot)| {
            let (feet, yaw) = pose_of(m, slot);
            VehicleInfo {
                id,
                key: key_of(m, slot),
                owner: m.net.owner_of(id),
                feet,
                yaw,
                remote: m.net.is_remote(id),
            }
        })
        .collect()
}

/// The vehicle the local player drives.
pub fn driven(m: &Machinery) -> Option<VehicleId> {
    driven_id(m)
}

pub fn owner(m: &Machinery, id: VehicleId) -> Option<FarmId> {
    locate(m, id).map(|_| m.net.owner_of(id))
}

pub fn set_owner(m: &mut Machinery, id: VehicleId, farm: FarmId) {
    if locate(m, id).is_some() {
        m.net.owners.insert(id, farm);
    }
}

/// Vehicles the local player may not enter, with the notice to show
/// ("Owned by [Farm]", "Joe is driving this"). Replaces the previous set.
pub fn set_blocked(m: &mut Machinery, blocked: Vec<(VehicleId, String)>) {
    m.net.blocked = blocked.into_iter().collect();
    m.refresh_gates();
}

pub fn take_seat_events(m: &mut Machinery) -> Vec<SeatEvent> {
    m.update_seat();
    std::mem::take(&mut m.net.seat_events)
}

/// Puts the local player back on foot (lost a seat race). The player body
/// stays where it was when it got in (next to the vehicle).
pub fn force_exit(m: &mut Machinery, notice: &str) {
    m.tractor.occupied = false;
    if let Some(c) = &mut m.combine {
        c.occupied = false;
    }
    m.update_seat();
    m.notice(notice.to_string());
}

fn lit(flag: bool, bit: u8) -> u8 {
    if flag { bit } else { 0 }
}

fn part_of(id: VehicleId, i: &Implement) -> TrainPart {
    let s = &i.state;
    TrainPart {
        vehicle: id,
        pos: s.pos,
        yaw: s.yaw,
        pitch: s.pitch,
        roll: s.roll,
        flags: lit(s.fold_target > 0.5, 1) | lit(i.powered, 2) | lit(s.unload_target > 0.5, 4),
        fold: s.fold,
        fill: if i.spec.capacity_l > 0.0 {
            (i.hopper_l / i.spec.capacity_l).clamp(0.0, 1.0)
        } else {
            0.0
        },
    }
}

/// What the local player drives now (None on foot).
pub fn capture_train(m: &Machinery) -> Option<TrainState> {
    if let Some(c) = m.combine.as_ref().filter(|c| c.occupied) {
        let h = &c.h;
        let mut t = TrainState {
            vehicle: COMBINE_ID,
            pos: h.state.pos,
            yaw: h.state.yaw,
            pitch: h.state.pitch,
            roll: h.state.roll,
            speed: h.state.speed,
            steer: h.state.steer,
            flags: lit(h.state.engine_on, 1 | 2 | 4)
                | lit(h.cutting() && h.state.speed > 0.05, 8)
                | lit(h.auger_target > 0.5, 16)
                | lit(h.dumping, 32)
                | lit(h.header_down, 64)
                | lit(h.header_on, 128),
            parts: Vec::new(),
        };
        if let Some(spec) = h.header() {
            t.parts.push(TrainPart {
                vehicle: header_id(spec.id, c.header_dev),
                pos: h.state.pos,
                yaw: h.state.yaw,
                pitch: h.state.pitch,
                roll: h.state.roll,
                flags: lit(h.header_down, 1) | lit(h.header_on, 2),
                fold: h.lower,
                fill: 0.0,
            });
        }
        return Some(t);
    }
    if !m.tractor.occupied {
        return None;
    }
    let s = &m.tractor.state;
    let mut parts: Vec<TrainPart> = m
        .attached_in_order()
        .into_iter()
        .filter_map(|k| Some(part_of(*m.net.impls.get(k)?, &m.implements[k])))
        .collect();
    parts.truncate(voxel_net::game_msg::TRAIN_PARTS_MAX);
    Some(TrainState {
        vehicle: m.net.tractor,
        pos: s.pos,
        yaw: s.yaw,
        pitch: s.pitch,
        roll: s.roll,
        speed: s.speed,
        steer: s.steer,
        flags: lit(s.engine_on, 1 | 2 | 4) | lit(m.working_active(), 8),
        parts,
    })
}

fn target_of(peer: u8, t: &TrainState) -> Target {
    Target {
        peer,
        pos: t.pos,
        yaw: t.yaw,
        pitch: t.pitch,
        roll: t.roll,
        speed: t.speed,
        steer: t.steer,
        flags: t.flags,
        fold: 0.0,
        fill: 0.0,
        age: 0.0,
    }
}

fn finite3(p: [f32; 3]) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() < 1.0e7)
}

/// Shows another player's train (kinematic, smoothed, no local physics).
pub fn apply_train(m: &mut Machinery, peer: u8, train: &TrainState) {
    m.net.fit(
        m.bought_tractors.len(),
        m.dev_tractors.len(),
        m.implements.len(),
    );
    let mine = driven_id(m);
    if mine == Some(train.vehicle) || !finite3(train.pos) {
        return;
    }
    let Some(main) = locate(m, train.vehicle) else {
        return;
    };
    if !matches!(
        main,
        Slot::Active | Slot::Bought(_) | Slot::Dev(_) | Slot::Combine
    ) {
        return;
    }
    // Everything this peer showed before and no longer does is let go.
    let keep: Vec<VehicleId> = std::iter::once(train.vehicle)
        .chain(train.parts.iter().map(|p| p.vehicle))
        .collect();
    let stale: Vec<VehicleId> = m
        .net
        .remote
        .iter()
        .filter(|(id, t)| t.peer == peer && !keep.contains(id))
        .map(|(id, _)| *id)
        .collect();
    for id in stale {
        release(m, id);
    }
    let mut placed = vec![(train.vehicle, main, target_of(peer, train))];
    for p in &train.parts {
        if !finite3(p.pos) || p.vehicle == train.vehicle || mine == Some(p.vehicle) {
            continue;
        }
        let Some(slot) = locate(m, p.vehicle) else {
            continue;
        };
        if !matches!(slot, Slot::Impl(_) | Slot::Fitted) {
            continue;
        }
        // An implement my own train has hitched stays mine.
        if let Slot::Impl(k) = slot
            && m.implements[k].state.attached
            && m.net.remote.get(&p.vehicle).is_none_or(|t| t.peer != peer)
        {
            continue;
        }
        let mut t = target_of(peer, train);
        t.pos = p.pos;
        t.yaw = p.yaw;
        t.pitch = p.pitch;
        t.roll = p.roll;
        t.flags = p.flags;
        t.fold = p.fold.clamp(0.0, 1.0);
        t.fill = p.fill.clamp(0.0, 1.0);
        t.speed = train.speed;
        placed.push((p.vehicle, slot, t));
    }
    // The tractor's own implements that this train does not carry are not
    // hitched to it any more.
    if main == Slot::Active {
        for k in 0..m.implements.len() {
            let id = m.net.impls[k];
            if m.implements[k].state.attached && !keep.contains(&id) {
                m.implements[k].state.attached = false;
                m.implements[k].powered = false;
                m.implements[k].state.last_bar = None;
            }
        }
    }
    for (id, slot, t) in placed {
        let fresh = !m.net.remote.contains_key(&id);
        m.net.remote.insert(id, t);
        if let Slot::Impl(k) = slot {
            let i = &mut m.implements[k];
            i.state.attached = false;
            i.state.last_bar = None;
            i.powered = t.flags & 2 != 0;
        }
        if fresh {
            glide(m, id, slot, 1.0, true);
        }
    }
    m.refresh_gates();
}

/// Lets one vehicle go: idle where it stands.
fn release(m: &mut Machinery, id: VehicleId) {
    if m.net.remote.remove(&id).is_none() {
        return;
    }
    match locate(m, id) {
        Some(Slot::Impl(k)) => {
            m.implements[k].state.last_bar = None;
            m.implements[k].powered = false;
        }
        Some(slot @ (Slot::Active | Slot::Bought(_) | Slot::Dev(_) | Slot::Combine)) => {
            if let Some(s) = state_mut(m, slot) {
                s.speed = 0.0;
                s.steer = 0.0;
            }
            if let Some(c) = &mut m.combine
                && slot == Slot::Combine
            {
                c.h.dumping = false;
            }
        }
        _ => {}
    }
}

/// The peer left or got out: its vehicles stay where they are, idle.
pub fn clear_remote(m: &mut Machinery, peer: u8) {
    let ids: Vec<VehicleId> = m
        .net
        .remote
        .iter()
        .filter(|(_, t)| t.peer == peer)
        .map(|(id, _)| *id)
        .collect();
    for id in ids {
        release(m, id);
    }
    m.refresh_gates();
}

fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let d = (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    a + d * t
}

fn towards(cur: &mut f32, target: f32, t: f32) {
    *cur += (target - *cur) * t;
}

/// Moves a pose toward `tg`; returns the signed distance rolled along the
/// heading (cubes).
fn glide_pose(
    pos: &mut [f32; 3],
    yaw: &mut f32,
    pitch: &mut f32,
    roll: &mut f32,
    tg: &Target,
    alpha: f32,
    snap: bool,
) -> f32 {
    let far = {
        let dx = tg.pos[0] - pos[0];
        let dz = tg.pos[2] - pos[2];
        dx.hypot(dz) * voxel_bricks::VOXEL_SIZE_M > SNAP_M
    };
    let a = if snap || far {
        1.0
    } else {
        alpha.clamp(0.0, 1.0)
    };
    let before = *pos;
    for (p, t) in pos.iter_mut().zip(tg.pos) {
        towards(p, t, a);
    }
    *yaw = lerp_angle(*yaw, tg.yaw, a);
    *pitch = lerp_angle(*pitch, tg.pitch, a);
    *roll = lerp_angle(*roll, tg.roll, a);
    let (s, c) = yaw.sin_cos();
    (pos[0] - before[0]) * s + (pos[2] - before[2]) * c
}

/// One glide step of vehicle `id` toward its target.
fn glide(m: &mut Machinery, id: VehicleId, slot: Slot, alpha: f32, snap: bool) {
    let Some(tg) = m.net.remote.get(&id).copied() else {
        return;
    };
    match slot {
        Slot::Active | Slot::Bought(_) | Slot::Dev(_) | Slot::Combine => {
            if let Some(s) = state_mut(m, slot) {
                let rolled = glide_pose(
                    &mut s.pos,
                    &mut s.yaw,
                    &mut s.pitch,
                    &mut s.roll,
                    &tg,
                    alpha,
                    snap,
                );
                s.rolled += rolled;
                s.odometer_m += rolled.abs() * voxel_bricks::VOXEL_SIZE_M;
                s.speed = tg.speed;
                s.steer = tg.steer;
                s.engine_on = tg.flags & 1 != 0;
                s.bumped = false;
                s.airborne = false;
                s.vel_y = 0.0;
            }
            if slot == Slot::Active && tg.flags & 1 != 0 {
                m.tractor.beacon_t += 0.0;
            }
            if slot == Slot::Combine
                && let Some(c) = &mut m.combine
            {
                let a = if snap { 1.0 } else { alpha.clamp(0.0, 1.0) };
                c.h.auger_target = lit_f(tg.flags & 16 != 0);
                towards(&mut c.h.auger, c.h.auger_target, a.min(0.5));
                c.h.dumping = tg.flags & 32 != 0;
                c.h.header_down = tg.flags & 64 != 0;
                c.h.header_on = tg.flags & 128 != 0;
                if c.h.header_on || c.h.state.engine_on {
                    c.beacon_t += 0.0;
                }
            }
        }
        Slot::Impl(k) => {
            let i = &mut m.implements[k];
            let s = &mut i.state;
            let rolled = glide_pose(
                &mut s.pos,
                &mut s.yaw,
                &mut s.pitch,
                &mut s.roll,
                &tg,
                alpha,
                snap,
            );
            s.rolled += rolled;
            s.fold = tg.fold;
            s.fold_target = lit_f(tg.flags & 1 != 0);
            let a = if snap {
                1.0
            } else {
                alpha.clamp(0.0, 1.0).min(0.5)
            };
            towards(&mut s.unload, lit_f(tg.flags & 4 != 0), a);
            s.unload_target = lit_f(tg.flags & 4 != 0);
            if i.spec.capacity_l > 0.0 {
                i.hopper_l = tg.fill * i.spec.capacity_l;
            }
            i.powered = tg.flags & 2 != 0;
        }
        Slot::Fitted => {
            if let Some(c) = &mut m.combine {
                let a = if snap {
                    1.0
                } else {
                    alpha.clamp(0.0, 1.0).min(0.5)
                };
                towards(&mut c.h.lower, tg.fold, a);
                c.h.header_down = tg.flags & 1 != 0;
                c.h.header_on = tg.flags & 2 != 0;
            }
        }
        Slot::Header(_) => {}
    }
}

fn lit_f(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

/// Smooths remote trains toward their latest state (call every tick).
pub fn tick_remote(m: &mut Machinery, dt: f32) {
    if m.net.remote.is_empty() {
        return;
    }
    let alpha = 1.0 - (-GLIDE_RATE * dt.clamp(0.0, 0.25)).exp();
    let ids: Vec<VehicleId> = m.net.remote.keys().copied().collect();
    let mut gone = Vec::new();
    for id in ids {
        if let Some(t) = m.net.remote.get_mut(&id) {
            t.age += dt;
            if t.age > REMOTE_TIMEOUT_S {
                gone.push(id);
                continue;
            }
        }
        match locate(m, id) {
            Some(slot) => glide(m, id, slot, alpha, false),
            None => gone.push(id),
        }
    }
    if !gone.is_empty() {
        for id in gone {
            release(m, id);
        }
        m.refresh_gates();
    }
    // Remote tractors keep their beacon / engine feel going.
    if m.net.is_remote(m.net.tractor) && m.tractor.state.engine_on {
        m.tractor.beacon_t += dt;
    }
    if let Some(c) = &mut m.combine
        && m.net.remote.contains_key(&COMBINE_ID)
        && c.h.state.engine_on
    {
        c.beacon_t += dt;
    }
}

// --- field work ---------------------------------------------------------------

/// Field work the local player did since the last call.
pub fn take_field_ops(m: &mut Machinery) -> Vec<FieldOp> {
    m.net.recording = true;
    std::mem::take(&mut m.net.ops)
}

fn attach_kind(id: u8) -> AttachmentKind {
    match id {
        1 => AttachmentKind::Plough,
        2 => AttachmentKind::Harrow,
        3 => AttachmentKind::Cultivator,
        4 => AttachmentKind::Seeder,
        5 => AttachmentKind::Fertilizer,
        6 => AttachmentKind::Mower,
        7 => AttachmentKind::Collector,
        _ => AttachmentKind::None,
    }
}

fn attach_id(kind: AttachmentKind) -> u8 {
    match kind {
        AttachmentKind::None => 0,
        AttachmentKind::Plough => 1,
        AttachmentKind::Harrow => 2,
        AttachmentKind::Cultivator => 3,
        AttachmentKind::Seeder => 4,
        AttachmentKind::Fertilizer => 5,
        AttachmentKind::Mower => 6,
        AttachmentKind::Collector => 7,
    }
}

fn crop_mask(crops: &[CropKind]) -> u8 {
    crops
        .iter()
        .fold(0u8, |m, c| m | 1u8.checked_shl(*c as u32 - 1).unwrap_or(0))
}

fn crops_of(mask: u8) -> Vec<CropKind> {
    (1..=7u8)
        .filter(|n| mask & (1 << (n - 1)) != 0)
        .filter_map(CropKind::from_u8)
        .collect()
}

type Bar = [[f32; 2]; 2];

fn snap_bar(b: Bar) -> Bar {
    b.map(|p| [snap_pos(p[0]), snap_pos(p[1])])
}

fn flat(b: Bar) -> [f32; 4] {
    [b[0][0], b[0][1], b[1][0], b[1][1]]
}

fn unflat(a: [f32; 4]) -> Bar {
    [[a[0], a[1]], [a[2], a[3]]]
}

fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// Sample points over the swept quad: `n` slices across the bar.
fn samples(prev: Bar, cur: Bar, n: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity((n + 1) * 3);
    for j in 0..=n {
        let t = j as f32 / n as f32;
        let p = lerp2(prev[0], prev[1], t);
        let c = lerp2(cur[0], cur[1], t);
        out.push(p);
        out.push(c);
        out.push(lerp2(p, c, 0.5));
    }
    out
}

/// `Err(notice)` when a field cell under `pts` may not be worked.
fn denied(fields: &FieldMap, rights: &WorkRights, pts: &[[f32; 2]]) -> Option<String> {
    pts.iter().find_map(|p| {
        let (x, z) = (p[0].floor() as i32, p[1].floor() as i32);
        // Only field cells have rights: bare ground works nothing anyway.
        fields.cover(x, z)?;
        (rights.allowed)(x, z).err()
    })
}

/// What the rights say about a bar.
enum Gate {
    /// Work all of it.
    All,
    /// Work only these slices.
    Slices(Vec<(Bar, Bar)>),
    /// Nothing may be worked: why.
    Denied(String),
}

fn bar_len(b: Bar) -> f32 {
    (b[1][0] - b[0][0]).hypot(b[1][1] - b[0][1])
}

fn gate(fields: &FieldMap, rights: Option<&WorkRights>, prev: Bar, cur: Bar) -> Gate {
    let Some(rights) = rights else {
        return Gate::All;
    };
    let n = (bar_len(cur) / 6.0).ceil().clamp(1.0, 16.0) as usize;
    let pts = samples(prev, cur, n);
    let Some(first) = denied(fields, rights, &pts) else {
        return Gate::All;
    };
    // Mixed: split the bar and keep the slices that are entirely allowed.
    let mut slices = Vec::new();
    for j in 0..n {
        let (t0, t1) = (j as f32 / n as f32, (j + 1) as f32 / n as f32);
        let sp = [lerp2(prev[0], prev[1], t0), lerp2(prev[0], prev[1], t1)];
        let sc = [lerp2(cur[0], cur[1], t0), lerp2(cur[0], cur[1], t1)];
        if denied(fields, rights, &samples(sp, sc, 1)).is_none() {
            slices.push((snap_bar(sp), snap_bar(sc)));
        }
    }
    if slices.is_empty() {
        Gate::Denied(first)
    } else {
        Gate::Slices(slices)
    }
}

fn merge(a: WorkReport, b: WorkReport) -> WorkReport {
    WorkReport {
        touched: a.touched + b.touched,
        converted: a.converted + b.converted,
    }
}

/// Result of one gated, recorded field call.
pub(crate) struct Worked<R> {
    pub report: R,
    /// Set when tools were refused (the caller shows it, throttled).
    pub denied: Option<String>,
}

/// `work_bar` as the local driver makes it: rights-gated, grid-snapped,
/// recorded. `seed` is the drill's crop.
pub(crate) fn work_bar(
    book: &mut NetBook,
    fields: &mut FieldMap,
    prev: Bar,
    cur: Bar,
    kind: AttachmentKind,
    seed: Option<CropKind>,
    yaw: f32,
) -> Worked<WorkReport> {
    let yaw = snap_yaw(yaw);
    let (prev, cur) = (snap_bar(prev), snap_bar(cur));
    let arg = attach_id(kind) | seed.map_or(0, |c| (c as u8) << 4);
    let mut out = Worked {
        report: WorkReport::default(),
        denied: None,
    };
    let bars = match gate(fields, book.rights.as_ref(), prev, cur) {
        Gate::All => vec![(prev, cur)],
        Gate::Slices(s) => s,
        Gate::Denied(why) => {
            out.denied = Some(why);
            return out;
        }
    };
    for (p, c) in bars {
        fields.set_seed_crop(seed);
        let r = fields.work_bar(p, c, kind, yaw);
        fields.set_seed_crop(None);
        out.report = merge(out.report, r);
        book.push_op(FieldOp {
            kind: OP_WORK_BAR,
            arg,
            prev: flat(p),
            cur: flat(c),
            yaw,
            extra: 0.0,
        });
    }
    out
}

/// `collect_bar` as the local driver makes it. Returns the litres taken.
pub(crate) fn collect_bar(
    book: &mut NetBook,
    fields: &mut FieldMap,
    prev: Bar,
    cur: Bar,
    yaw: f32,
    room_l: f32,
) -> Worked<(WorkReport, f32)> {
    let yaw = snap_yaw(yaw);
    let (prev, cur) = (snap_bar(prev), snap_bar(cur));
    let mut out = Worked {
        report: (WorkReport::default(), 0.0),
        denied: None,
    };
    let bars = match gate(fields, book.rights.as_ref(), prev, cur) {
        Gate::All => vec![(prev, cur)],
        Gate::Slices(s) => s,
        Gate::Denied(why) => {
            out.denied = Some(why);
            return out;
        }
    };
    let mut room = room_l;
    for (p, c) in bars {
        let (r, taken) = fields.collect_bar(p, c, yaw, room);
        book.push_op(FieldOp {
            kind: OP_COLLECT_BAR,
            arg: 0,
            prev: flat(p),
            cur: flat(c),
            yaw,
            extra: room,
        });
        room = (room - taken).max(0.0);
        out.report = (merge(out.report.0, r), out.report.1 + taken);
    }
    out
}

/// `harvest_bar` as the combine makes it.
pub(crate) fn harvest_bar(
    book: &mut NetBook,
    fields: &mut FieldMap,
    prev: Bar,
    cur: Bar,
    yaw: f32,
    room_l: f32,
    crops: &[CropKind],
) -> Worked<voxel_field::HarvestReport> {
    let yaw = snap_yaw(yaw);
    let (prev, cur) = (snap_bar(prev), snap_bar(cur));
    let mut out = Worked {
        report: voxel_field::HarvestReport::default(),
        denied: None,
    };
    let bars = match gate(fields, book.rights.as_ref(), prev, cur) {
        Gate::All => vec![(prev, cur)],
        Gate::Slices(s) => s,
        Gate::Denied(why) => {
            out.denied = Some(why);
            return out;
        }
    };
    let mask = crop_mask(crops);
    let mut room = room_l;
    for (p, c) in bars {
        // Later slices of one pass take only the crop the tank holds.
        let allowed: Vec<CropKind> = match out.report.crop {
            Some(held) => vec![held],
            None => crops.to_vec(),
        };
        let r = fields.harvest_bar(p, c, yaw, room, &allowed);
        book.push_op(FieldOp {
            kind: OP_HARVEST_BAR,
            arg: crop_mask(&allowed).min(mask),
            prev: flat(p),
            cur: flat(c),
            yaw,
            extra: room,
        });
        room = (room - r.liters).max(0.0);
        out.report.work = merge(out.report.work, r.work);
        out.report.liters += r.liters;
        out.report.crop = out.report.crop.or(r.crop);
    }
    out
}

fn op_sane(op: &FieldOp) -> bool {
    let ok = |a: &[f32; 4]| a.iter().all(|v| v.is_finite() && v.abs() < OP_COORD_MAX);
    ok(&op.prev)
        && ok(&op.cur)
        && op.yaw.is_finite()
        && op.extra.is_finite()
        && op.extra >= 0.0
        && bar_len(unflat(op.prev)) <= OP_BAR_MAX
        && bar_len(unflat(op.cur)) <= OP_BAR_MAX
        && (op.cur[0] - op.prev[0]).hypot(op.cur[1] - op.prev[1]) <= OP_BAR_MAX
}

/// Performs one op on `fields` (no rights check). False for a malformed op.
fn replay_one(fields: &mut FieldMap, op: &FieldOp) -> bool {
    if !op_sane(op) {
        return false;
    }
    let (prev, cur) = (unflat(op.prev), unflat(op.cur));
    match op.kind {
        OP_WORK_BAR => {
            let kind = attach_kind(op.arg & 15);
            let seed = CropKind::from_u8(op.arg >> 4);
            fields.set_seed_crop(seed);
            fields.work_bar(prev, cur, kind, op.yaw);
            fields.set_seed_crop(None);
            let _ = fields.take_sow_refusal();
        }
        OP_COLLECT_BAR => {
            fields.collect_bar(prev, cur, op.yaw, op.extra);
        }
        OP_HARVEST_BAR => {
            fields.harvest_bar(prev, cur, op.yaw, op.extra, &crops_of(op.arg));
        }
        _ => return false,
    }
    true
}

/// Replays another player's field work on this client's field map.
pub fn replay_field_ops(fields: &mut voxel_field::FieldMap, ops: &[FieldOp]) {
    for op in ops {
        replay_one(fields, op);
    }
}

/// Host: replays a guest's ops, refusing every op that touches a cell the
/// guest's farm may not work. Returns the accepted ops (what the host may
/// pass on to the other guests).
pub fn replay_field_ops_accepted(
    fields: &mut voxel_field::FieldMap,
    ops: &[FieldOp],
    rights: &WorkRights,
) -> Vec<FieldOp> {
    let mut accepted = Vec::with_capacity(ops.len());
    for op in ops {
        if !op_sane(op) {
            continue;
        }
        let (prev, cur) = (unflat(op.prev), unflat(op.cur));
        let n = (bar_len(cur) / 6.0).ceil().clamp(1.0, 16.0) as usize;
        if denied(fields, rights, &samples(prev, cur, n)).is_none() && replay_one(fields, op) {
            accepted.push(op.clone());
        }
    }
    accepted
}

#[allow(dead_code)] // used by tests
/// Like [`replay_field_ops_accepted`], returning how many ops were refused.
pub fn replay_field_ops_checked(
    fields: &mut voxel_field::FieldMap,
    ops: &[FieldOp],
    rights: &WorkRights,
) -> usize {
    ops.len() - replay_field_ops_accepted(fields, ops, rights).len()
}

/// Installs (or clears) the work-rights check used by every tool.
pub fn set_work_rights(m: &mut Machinery, rights: Option<WorkRights>) {
    m.net.rights = rights;
}

/// Shows a refusal notice, at most every couple of seconds.
pub(crate) fn rights_notice(m: &mut Machinery, why: String) {
    if m.net.notice_cd <= 0.0 {
        m.net.notice_cd = RIGHTS_NOTICE_S;
        m.notice(why);
    }
}

// --- roster ---------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    id: u32,
    key: String,
    /// 0 tractor, 1 implement, 2 combine, 3 header (standing).
    kind: u8,
    owner: u16,
    dev: bool,
    active: bool,
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    roll: f32,
    condition: f32,
    fuel: f32,
    fill: f32,
    seed_l: [f32; 2],
    cargo: Cargo,
    fold: f32,
    engine_on: bool,
    /// Combine: fitted header spec id, empty for none.
    header: String,
    header_condition: f32,
    header_dev: bool,
    crop: u8,
    lowered: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct Roster {
    version: u8,
    entries: Vec<Entry>,
}

fn blank(id: u32, key: String, kind: u8, owner: u16, dev: bool) -> Entry {
    Entry {
        id,
        key,
        kind,
        owner,
        dev,
        active: false,
        pos: [0.0; 3],
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        condition: 1.0,
        fuel: 0.0,
        fill: 0.0,
        seed_l: [0.0; 2],
        cargo: Cargo::default(),
        fold: 0.0,
        engine_on: false,
        header: String::new(),
        header_condition: 1.0,
        header_dev: false,
        crop: 0,
        lowered: false,
    }
}

fn entry_of(m: &Machinery, id: VehicleId, slot: Slot) -> Option<Entry> {
    let owner = m.net.owner_of(id);
    let dev = is_dev(m, slot);
    let key = key_of(m, slot);
    let vehicle = |e: &mut Entry, s: &VehicleState| {
        e.pos = s.pos;
        e.yaw = s.yaw;
        e.pitch = s.pitch;
        e.roll = s.roll;
        e.condition = s.condition;
        e.fuel = s.fuel_l;
        e.engine_on = s.engine_on;
    };
    Some(match slot {
        Slot::Active => {
            let mut e = blank(id, key, 0, owner, dev);
            e.active = true;
            vehicle(&mut e, &m.tractor.state);
            e
        }
        Slot::Bought(i) => {
            let mut e = blank(id, key, 0, owner, dev);
            vehicle(&mut e, &m.bought_tractors[i].1);
            e
        }
        Slot::Dev(i) => {
            let mut e = blank(id, key, 0, owner, dev);
            vehicle(&mut e, &m.dev_tractors[i].1);
            e
        }
        Slot::Impl(i) => {
            let im = &m.implements[i];
            let mut e = blank(id, key, 1, owner, dev);
            e.pos = im.state.pos;
            e.yaw = im.state.yaw;
            e.pitch = im.state.pitch;
            e.roll = im.state.roll;
            e.condition = im.state.condition;
            e.fill = im.hopper_l;
            e.seed_l = im.seed_l;
            e.cargo = im.cargo;
            e.fold = im.state.fold;
            e
        }
        Slot::Combine => {
            let c = m.combine.as_ref()?;
            let mut e = blank(id, key, 2, owner, dev);
            vehicle(&mut e, &c.h.state);
            e.fill = c.h.tank_l;
            e.crop = c.h.crop.map_or(0, |k| k as u8);
            e.header = c.h.header().map_or_else(String::new, |s| s.id.to_string());
            e.header_condition = c.h.header_condition;
            e.header_dev = c.header_dev;
            e.lowered = c.h.header_down;
            e
        }
        Slot::Header(i) => {
            let w = &m.headers[i];
            let mut e = blank(id, key, 3, owner, dev);
            e.pos = w.header.pos;
            e.yaw = w.header.yaw;
            e.condition = w.header.condition;
            e
        }
        // Travels inside the combine's entry.
        Slot::Fitted => return None,
    })
}

fn entries(m: &Machinery) -> Vec<Entry> {
    slots(m)
        .into_iter()
        .filter_map(|(id, slot)| entry_of(m, id, slot))
        .collect()
}

/// Host: every vehicle, encoded for guests.
pub fn roster(m: &Machinery) -> Vec<u8> {
    voxel_farms::wire::encode(&Roster {
        version: ROSTER_VERSION,
        entries: entries(m),
    })
}

/// Parks a bought / roster tractor at `pos`.
fn new_tractor(kind: TractorKind, e: &Entry) -> VehicleState {
    let mut s = VehicleState::parked(&spec_of(kind), e.pos, e.yaw);
    s.pitch = e.pitch;
    s.roll = e.roll;
    s
}

fn clean(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

fn apply_vehicle(s: &mut VehicleState, e: &Entry) {
    if finite3(e.pos) {
        s.pos = e.pos;
    }
    s.yaw = clean(e.yaw, s.yaw);
    s.pitch = clean(e.pitch, 0.0);
    s.roll = clean(e.roll, 0.0);
    s.condition = clean(e.condition, 1.0).clamp(0.0, 1.0);
    s.fuel_l = clean(e.fuel, s.fuel_l).max(0.0);
    s.engine_on = e.engine_on;
    s.speed = 0.0;
}

/// Spawns the vehicle `e` describes (it is missing locally).
fn spawn_entry(m: &mut Machinery, e: &Entry) -> bool {
    match e.kind {
        0 => {
            let Some(kind) = e.key.strip_prefix("tractor:").and_then(TractorKind::parse) else {
                return false;
            };
            let mut s = new_tractor(kind, e);
            apply_vehicle(&mut s, e);
            if e.dev {
                m.dev_tractors.push((kind, s));
                m.net.dev.push(e.id);
            } else {
                m.bought_tractors.push((kind, s));
                m.net.bought.push(e.id);
            }
            true
        }
        1 => {
            let Some(kind) = implement_from_key(&e.key) else {
                return false;
            };
            let (parts, spec) = implement(kind);
            m.implements.push(Implement {
                spec,
                state: ImplementState::parked(kind, e.pos, e.yaw),
                worked_ha: 0.0,
                powered: false,
                hopper_l: 0.0,
                cargo: Cargo::default(),
                seed_l: [0.0; 2],
                dev_spawned: e.dev,
            });
            m.parts.push(parts);
            m.parks.push(voxel_walkable_map::SpawnPose {
                position_voxels: e.pos,
                yaw_radians: e.yaw,
            });
            m.net.impls.push(e.id);
            true
        }
        2 => {
            if m.combine.is_some() {
                return false;
            }
            let mut c = Combine::spawn_at(e.pos, e.yaw);
            c.dev = e.dev;
            m.combine = Some(c);
            true
        }
        3 => {
            let Some(spec) = e.key.strip_prefix("header:").and_then(header_spec) else {
                return false;
            };
            let mut header = DetachedHeader::new(spec, e.pos, e.yaw);
            header.condition = clean(e.condition, 1.0).clamp(0.0, 1.0);
            m.headers.push(WorldHeader { header, dev: e.dev });
            true
        }
        _ => false,
    }
}

/// Updates a vehicle that exists locally from `e` unless it is in the
/// local player's hands or a remote driver's.
fn update_entry(m: &mut Machinery, slot: Slot, e: &Entry) {
    match slot {
        Slot::Active | Slot::Bought(_) | Slot::Dev(_) => {
            let busy = slot == Slot::Active && m.tractor.occupied;
            let remote = m.net.is_remote(e.id);
            if let Some(s) = state_mut(m, slot)
                && !busy
                && !remote
            {
                apply_vehicle(s, e);
            } else if let Some(s) = state_mut(m, slot) {
                s.condition = clean(e.condition, 1.0).clamp(0.0, 1.0);
                s.fuel_l = clean(e.fuel, s.fuel_l).max(0.0);
            }
        }
        Slot::Impl(k) => {
            let remote = m.net.is_remote(e.id);
            let i = &mut m.implements[k];
            i.state.condition = clean(e.condition, 1.0).clamp(0.0, 1.0);
            i.hopper_l = clean(e.fill, 0.0).clamp(0.0, i.spec.capacity_l.max(5_000.0));
            i.seed_l = e.seed_l.map(|v| clean(v, 0.0).max(0.0));
            i.cargo = e.cargo;
            if !i.state.attached && !remote {
                if finite3(e.pos) {
                    i.state.pos = e.pos;
                }
                i.state.yaw = clean(e.yaw, 0.0);
                i.state.pitch = clean(e.pitch, 0.0);
                i.state.roll = clean(e.roll, 0.0);
                i.state.fold = clean(e.fold, 0.0).clamp(0.0, 1.0);
                i.state.fold_target = i.state.fold.round();
            }
        }
        Slot::Combine => {
            let busy = m.combine.as_ref().is_some_and(|c| c.occupied);
            let remote = m.net.is_remote(e.id);
            if let Some(c) = &mut m.combine {
                c.dev = e.dev;
                c.h.tank_l = clean(e.fill, 0.0).clamp(0.0, c.h.spec.tank_l);
                c.h.crop = CropKind::from_u8(e.crop);
                c.h.header_condition = clean(e.header_condition, 1.0).clamp(0.0, 1.0);
                c.h.state.condition = clean(e.condition, 1.0).clamp(0.0, 1.0);
                c.h.state.fuel_l = clean(e.fuel, c.h.state.fuel_l).max(0.0);
                if !busy && !remote {
                    apply_vehicle(&mut c.h.state, e);
                }
                // Header: follow the host's fitting.
                let have = c.h.header().map(|s| s.id);
                let want = (!e.header.is_empty()).then_some(e.header.as_str());
                if have != want && !busy && !remote {
                    match want.and_then(header_spec) {
                        Some(spec) if have.is_none() => {
                            if c.h.fit_header(spec).is_ok() {
                                c.header_dev = e.header_dev;
                                c.h.header_condition = clean(e.header_condition, 1.0);
                            }
                        }
                        Some(_) | None => {
                            // Different header fitted: rebuild bare, refit.
                            let mut bare = Harvester::parked(c.h.state.pos, c.h.state.yaw);
                            bare.state = c.h.state.clone();
                            bare.tank_l = c.h.tank_l;
                            bare.crop = c.h.crop;
                            c.h = bare;
                            c.header_dev = false;
                            if let Some(spec) = want.and_then(header_spec)
                                && c.h.fit_header(spec).is_ok()
                            {
                                c.header_dev = e.header_dev;
                                c.h.header_condition = clean(e.header_condition, 1.0);
                            }
                        }
                    }
                }
            }
        }
        Slot::Header(i) => {
            let w = &mut m.headers[i];
            if finite3(e.pos) {
                w.header.pos = e.pos;
            }
            w.header.yaw = clean(e.yaw, 0.0);
            w.header.condition = clean(e.condition, 1.0).clamp(0.0, 1.0);
        }
        Slot::Fitted => {}
    }
}

/// Merges `entries` into the machinery: spawns what is missing, updates
/// what is there, sets owners. With `prune`, extra vehicles absent from
/// the list are removed.
fn merge_entries(m: &mut Machinery, list: &[Entry], prune: bool) {
    m.net.fit(
        m.bought_tractors.len(),
        m.dev_tractors.len(),
        m.implements.len(),
    );
    let mut max_id = m.net.next_id.saturating_sub(1);
    for e in list {
        max_id = max_id.max(e.id);
        match locate(m, e.id) {
            Some(slot) if key_of(m, slot) == e.key || slot == Slot::Combine => {
                update_entry(m, slot, e);
            }
            Some(slot) => {
                // Same id, different thing: replace it.
                if remove_slot(m, e.id, slot) {
                    spawn_entry(m, e);
                }
            }
            None => {
                spawn_entry(m, e);
            }
        }
        if locate(m, e.id).is_some() {
            if e.owner == HOMESTEAD_FARM {
                m.net.owners.remove(&e.id);
            } else {
                m.net.owners.insert(e.id, e.owner);
            }
        }
    }
    m.net.next_id = m
        .net
        .next_id
        .max(max_id.saturating_add(1))
        .max(FIRST_EXTRA_ID);
    if !prune {
        return;
    }
    let present: Vec<VehicleId> = list.iter().map(|e| e.id).collect();
    for (id, slot) in slots(m) {
        if present.contains(&id)
            || id < FIRST_EXTRA_ID && !matches!(slot, Slot::Combine | Slot::Header(_))
        {
            continue;
        }
        // Starter tractor / implements are never pruned; neither is what
        // the local player is in.
        if driven_id(m) == Some(id) || id == m.net.tractor {
            continue;
        }
        remove_slot(m, id, slot);
    }
}

/// Guest: makes the local machinery match the host's roster (spawns
/// missing vehicles, removes gone ones, sets owners, poses and loads).
pub fn apply_roster(m: &mut Machinery, body: &[u8]) -> bool {
    let Some(roster) = voxel_farms::wire::decode::<Roster>(body) else {
        return false;
    };
    if roster.version != ROSTER_VERSION || roster.entries.len() > 4_096 {
        return false;
    }
    merge_entries(m, &roster.entries, true);
    m.refresh_gates();
    true
}

// --- spawning and removing -------------------------------------------------------

/// Apron spot of the `n`th extra tractor: a grid east of the tractor shop.
fn tractor_spot(n: usize) -> ([f32; 3], f32) {
    (
        [
            -3080.0 + (n % 6) as f32 * 90.0,
            26.0,
            -1420.0 - (n / 6) as f32 * 120.0,
        ],
        -std::f32::consts::FRAC_PI_2,
    )
}

/// Apron spot of the `n`th extra implement at the attachment shop.
fn implement_spot(n: usize) -> ([f32; 3], f32) {
    (
        [
            -3080.0 - (n / 8) as f32 * 160.0,
            26.0,
            -480.0 - (n % 8) as f32 * 50.0,
        ],
        -std::f32::consts::FRAC_PI_2,
    )
}

/// Host: spawns bought / leased equipment for a farm other than the
/// homestead at its shop apron (the homestead keeps today's behaviour).
///
/// One harvester and one header per model exist in the world: a second
/// one returns `None`.
pub fn spawn_for_farm(
    m: &mut Machinery,
    grant: crate::shop::Grant,
    farm: FarmId,
) -> Option<VehicleId> {
    use crate::shop::Grant;
    m.net.fit(
        m.bought_tractors.len(),
        m.dev_tractors.len(),
        m.implements.len(),
    );
    let id = match grant {
        Grant::Tractor(kind) => {
            let (pos, yaw) = tractor_spot(m.bought_tractors.len());
            let id = m.net.alloc();
            m.bought_tractors
                .push((kind, VehicleState::parked(&spec_of(kind), pos, yaw)));
            m.net.bought.push(id);
            id
        }
        Grant::Attachment(kind) => {
            let extras = m.net.impls.iter().filter(|i| **i >= FIRST_EXTRA_ID).count();
            let (pos, yaw) = implement_spot(extras);
            let (parts, spec) = implement(kind);
            let id = m.net.alloc();
            m.implements.push(Implement {
                spec,
                state: ImplementState::parked(kind, pos, yaw),
                worked_ha: 0.0,
                powered: false,
                hopper_l: 0.0,
                cargo: Cargo::default(),
                seed_l: [0.0; 2],
                dev_spawned: false,
            });
            m.parts.push(parts);
            m.parks.push(voxel_walkable_map::SpawnPose {
                position_voxels: pos,
                yaw_radians: yaw,
            });
            m.net.impls.push(id);
            id
        }
        Grant::Harvester => {
            if m.combine.is_some() {
                return None;
            }
            let [x0, z0, _, _] = voxel_walkable_map::starter_field_rects()[0].1;
            let mut c = Combine::spawn_at([(x0 + 120) as f32, 26.0, (z0 + 100) as f32], 0.0);
            if let Some(spec) = header_spec(STARTER_HEADER_ID) {
                let _ = c.h.fit_header(spec);
            }
            m.combine = Some(c);
            COMBINE_ID
        }
        Grant::Header(spec_id) => {
            let spec = header_spec(spec_id)?;
            let taken = m
                .headers
                .iter()
                .any(|w| !w.dev && w.header.spec.id == spec.id)
                || m.combine.as_ref().is_some_and(|c| {
                    !c.header_dev && c.h.header().is_some_and(|h| h.id == spec.id)
                });
            if taken {
                return None;
            }
            let row = header_index(spec.id) as i32;
            let [x0, z0, _, _] = voxel_walkable_map::starter_field_rects()[0].1;
            let pos = [
                (x0 + 440 + row % 3 * 300) as f32,
                26.0,
                (z0 + 320 + row / 3 * 400) as f32,
            ];
            m.headers.push(WorldHeader {
                header: DetachedHeader::new(spec, pos, 0.0),
                dev: false,
            });
            header_id(spec.id, false)
        }
        Grant::Seed(_) | Grant::Fertilizer => return None,
    };
    if farm == HOMESTEAD_FARM {
        m.net.owners.remove(&id);
    } else {
        m.net.owners.insert(id, farm);
    }
    Some(id)
}

fn remove_slot(m: &mut Machinery, id: VehicleId, slot: Slot) -> bool {
    let ok = match slot {
        Slot::Active => false,
        Slot::Bought(i) => {
            m.bought_tractors.remove(i);
            m.net.bought.remove(i);
            true
        }
        Slot::Dev(i) => {
            m.dev_tractors.remove(i);
            m.net.dev.remove(i);
            true
        }
        Slot::Impl(k) => {
            if id >= FIRST_EXTRA_ID || m.implements[k].dev_spawned {
                // Anything hitched to it is let go first.
                m.implements.remove(k);
                m.parts.remove(k);
                m.parks.remove(k);
                m.net.impls.remove(k);
                true
            } else {
                // A starter unit cannot vanish: it goes home, empty.
                m.implements[k].state.attached = false;
                m.implements[k].powered = false;
                let kind = m.implements[k].spec.kind;
                m.return_to_park(kind);
                true
            }
        }
        Slot::Combine => {
            if m.combine.as_ref().is_some_and(|c| c.occupied) {
                false
            } else {
                m.combine = None;
                true
            }
        }
        Slot::Header(i) => {
            m.headers.remove(i);
            true
        }
        // Needs the world to set the header down; not supported here.
        Slot::Fitted => false,
    };
    if ok {
        m.net.remote.remove(&id);
        m.net.owners.remove(&id);
        m.net.blocked.remove(&id);
    }
    ok
}

/// Host: removes a vehicle (lease returned, sold, farm disbanded). A
/// starter implement goes back to its park spot instead; the active
/// tractor, a vehicle somebody sits in and a header fitted to the combine
/// are refused (`false`).
pub fn remove_vehicle(m: &mut Machinery, id: VehicleId) -> bool {
    m.net.fit(
        m.bought_tractors.len(),
        m.dev_tractors.len(),
        m.implements.len(),
    );
    if driven_id(m) == Some(id) || m.net.is_remote(id) {
        return false;
    }
    let Some(slot) = locate(m, id) else {
        return false;
    };
    remove_slot(m, id, slot)
}

// --- host persistence ----------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize, Default)]
struct ExtrasFile {
    #[serde(default)]
    version: u8,
    #[serde(default)]
    entries: Vec<Entry>,
    /// Every explicit owner `(vehicle, farm)`, starter units included.
    #[serde(default)]
    owners: Vec<(u32, u16)>,
}

const EXTRAS_FILE: &str = "vehicles.json";

/// The extras a host keeps: vehicles bought later (ids from 1000) and
/// non-homestead combines / headers; owners of everything.
fn extras_of(m: &Machinery) -> ExtrasFile {
    let entries = slots(m)
        .into_iter()
        .filter(|(id, slot)| {
            !is_dev(m, *slot)
                && match slot {
                    Slot::Combine | Slot::Header(_) => m.net.owner_of(*id) != HOMESTEAD_FARM,
                    _ => *id >= FIRST_EXTRA_ID,
                }
        })
        .filter_map(|(id, slot)| entry_of(m, id, slot))
        .collect();
    ExtrasFile {
        version: ROSTER_VERSION,
        entries,
        owners: m
            .net
            .owners
            .iter()
            .filter(|(id, _)| locate(m, **id).is_some_and(|s| !is_dev(m, s)))
            .map(|(id, farm)| (*id, *farm))
            .collect(),
    }
}

/// Host: writes `vehicles.json` (extras and owners) into the save folder.
pub fn save_extras(m: &Machinery) {
    if crate::clock::saving_disabled() {
        return;
    }
    let file = extras_of(m);
    let Ok(text) = serde_json::to_string_pretty(&file) else {
        return;
    };
    let dir = crate::profile::save_dir();
    let path = dir.join(EXTRAS_FILE);
    let tmp = dir.join(format!("{EXTRAS_FILE}.tmp"));
    if std::fs::create_dir_all(&dir).is_ok()
        && std::fs::write(&tmp, text).is_ok()
        && let Err(e) = std::fs::rename(&tmp, &path)
    {
        log::warn!("could not save {}: {e}", path.display());
    }
}

/// Host: restores `vehicles.json` after the base machinery exists.
pub fn load_extras(m: &mut Machinery) {
    let path = crate::profile::save_dir().join(EXTRAS_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(file) = serde_json::from_str::<ExtrasFile>(&text) else {
        log::warn!("{} is damaged; ignored", path.display());
        return;
    };
    if file.version > ROSTER_VERSION || file.entries.len() > 4_096 {
        return;
    }
    merge_entries(m, &file.entries, false);
    for (id, farm) in file.owners {
        if locate(m, id).is_some() && farm != HOMESTEAD_FARM {
            m.net.owners.insert(id, farm);
        }
    }
    m.refresh_gates();
}

// --- machinery hooks ---------------------------------------------------------------------

impl Machinery {
    /// Pushes the blocked / remote state onto the enter gates.
    pub(crate) fn refresh_gates(&mut self) {
        self.net.fit(
            self.bought_tractors.len(),
            self.dev_tractors.len(),
            self.implements.len(),
        );
        self.tractor.blocked = self.net.blocked_reason(self.net.tractor);
        if let Some(c) = &mut self.combine {
            c.blocked = self.net.blocked_reason(COMBINE_ID);
        }
    }

    /// Seat changes of the local player since the last look.
    pub(crate) fn update_seat(&mut self) {
        let now = driven_id(self);
        if now == self.net.last_driven {
            return;
        }
        if let Some(prev) = self.net.last_driven {
            self.net.seat_events.push(SeatEvent::Left(prev));
        }
        if let Some(id) = now {
            self.net.seat_events.push(SeatEvent::Entered(id));
        }
        self.net.last_driven = now;
    }

    #[cfg(test)]
    pub(crate) fn tick_notices_for_test(&mut self) {
        self.pick_up_refusals();
    }

    /// Notices of refused entries.
    pub(crate) fn pick_up_refusals(&mut self) {
        if let Some(text) = self.tractor.refused.take() {
            self.notice(text);
        }
        if let Some(text) = self.combine.as_mut().and_then(|c| c.refused.take()) {
            self.notice(text);
        }
    }

    /// Id of parked tractor `i` (in [`Self::parked_tractors`] order).
    pub(crate) fn parked_id(&self, i: usize) -> Option<VehicleId> {
        let nb = self.bought_tractors.len();
        if i < nb {
            self.net.bought.get(i).copied()
        } else {
            self.net.dev.get(i - nb).copied()
        }
    }

    /// Implement `k` is shown by a remote driver.
    pub(crate) fn implement_remote(&self, k: usize) -> bool {
        self.net
            .impls
            .get(k)
            .is_some_and(|id| self.net.is_remote(*id))
    }

    /// The active tractor is shown by a remote driver.
    pub(crate) fn tractor_remote(&self) -> bool {
        self.net.is_remote(self.net.tractor)
    }

    /// The combine is shown by a remote driver.
    pub(crate) fn combine_remote(&self) -> bool {
        self.net.is_remote(COMBINE_ID)
    }

    /// Implement `k` is not the homestead's starter unit: its farm's own
    /// lease / ownership rules apply, not the shop flags in `locked`.
    pub(crate) fn implement_is_extra(&self, k: usize) -> bool {
        self.net
            .impls
            .get(k)
            .is_some_and(|id| *id >= FIRST_EXTRA_ID)
    }
}

#[cfg(test)]
mod tests;
