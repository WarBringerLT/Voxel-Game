//! Vehicle sync: stable vehicle ids and owners, seat events, driven-train
//! capture/apply, field-work op capture/replay, FS-style work rights.
//!
//! OWNER: worker W2 (with `machinery.rs`, `combine.rs`, `drive.rs`).
//! Contract: `AI/FARMS_MP_PLAN.md`. Public items fixed; add as needed.
#![allow(dead_code)]

use crate::machinery::Machinery;
use voxel_farms::FarmId;
use voxel_net::game_msg::{FieldOp, TrainState};

pub type VehicleId = u32;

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
    pub allowed: Box<dyn Fn(i32, i32) -> Result<(), String>>,
}

pub fn vehicles(m: &Machinery) -> Vec<VehicleInfo> {
    todo!("W2 {}", std::ptr::from_ref(m) as usize)
}

/// The vehicle the local player drives.
pub fn driven(m: &Machinery) -> Option<VehicleId> {
    todo!("W2 {}", std::ptr::from_ref(m) as usize)
}

pub fn owner(m: &Machinery, id: VehicleId) -> Option<FarmId> {
    todo!("W2 {} {id}", std::ptr::from_ref(m) as usize)
}

pub fn set_owner(m: &mut Machinery, id: VehicleId, farm: FarmId) {
    todo!("W2 {} {id} {farm}", std::ptr::from_ref(m) as usize)
}

/// Vehicles the local player may not enter, with the notice to show
/// ("Owned by [Farm]", "Joe is driving this"). Replaces the previous set.
pub fn set_blocked(m: &mut Machinery, blocked: Vec<(VehicleId, String)>) {
    todo!("W2 {} {}", std::ptr::from_ref(m) as usize, blocked.len())
}

pub fn take_seat_events(m: &mut Machinery) -> Vec<SeatEvent> {
    todo!("W2 {}", std::ptr::from_ref(m) as usize)
}

/// Puts the local player back on foot (lost a seat race).
pub fn force_exit(m: &mut Machinery, notice: &str) {
    todo!("W2 {} {notice}", std::ptr::from_ref(m) as usize)
}

/// What the local player drives now (None on foot).
pub fn capture_train(m: &Machinery) -> Option<TrainState> {
    todo!("W2 {}", std::ptr::from_ref(m) as usize)
}

/// Shows another player's train (kinematic, smoothed, no local physics).
pub fn apply_train(m: &mut Machinery, peer: u8, train: &TrainState) {
    todo!("W2 {} {peer} {train:?}", std::ptr::from_ref(m) as usize)
}

/// The peer left or got out: its vehicles stay where they are, idle.
pub fn clear_remote(m: &mut Machinery, peer: u8) {
    todo!("W2 {} {peer}", std::ptr::from_ref(m) as usize)
}

/// Smooths remote trains toward their latest state (call every tick).
pub fn tick_remote(m: &mut Machinery, dt: f32) {
    todo!("W2 {} {dt}", std::ptr::from_ref(m) as usize)
}

/// Field work the local player did since the last call.
pub fn take_field_ops(m: &mut Machinery) -> Vec<FieldOp> {
    todo!("W2 {}", std::ptr::from_ref(m) as usize)
}

/// Replays another player's field work on this client's field map.
pub fn replay_field_ops(fields: &mut voxel_field::FieldMap, ops: &[FieldOp]) {
    todo!("W2 {} {}", std::ptr::from_ref(fields) as usize, ops.len())
}

/// Installs (or clears) the work-rights check used by every tool.
pub fn set_work_rights(m: &mut Machinery, rights: Option<WorkRights>) {
    todo!("W2 {} {}", std::ptr::from_ref(m) as usize, rights.is_some())
}

/// Host: every vehicle, encoded for guests.
pub fn roster(m: &Machinery) -> Vec<u8> {
    todo!("W2 {}", std::ptr::from_ref(m) as usize)
}

/// Guest: makes the local machinery match the host's roster (spawns
/// missing vehicles, removes gone ones, sets owners, poses and loads).
pub fn apply_roster(m: &mut Machinery, body: &[u8]) -> bool {
    todo!("W2 {} {}", std::ptr::from_ref(m) as usize, body.len())
}

/// Host: spawns bought / leased equipment for a farm other than the
/// homestead at its shop apron (the homestead keeps today's behaviour).
pub fn spawn_for_farm(
    m: &mut Machinery,
    grant: crate::shop::Grant,
    farm: FarmId,
) -> Option<VehicleId> {
    todo!("W2 {} {grant:?} {farm}", std::ptr::from_ref(m) as usize)
}

/// Host: removes a vehicle (lease returned, sold, farm disbanded).
pub fn remove_vehicle(m: &mut Machinery, id: VehicleId) -> bool {
    todo!("W2 {} {id}", std::ptr::from_ref(m) as usize)
}
