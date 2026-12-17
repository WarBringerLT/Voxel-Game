//! Save slots (`docs/ux/SAVES.md`): one folder per world under
//! `<config>/saves/slot_NN/`, a `meta.json` per slot (created, last played,
//! play time, character, seed), the active slot every save file goes to,
//! and the multiplayer guest scratch folder.
//!
//! OWNER: agent A (saves backend). Contract: `AI/MENUS_MP_PLAN.md`.
//! Signatures here are fixed; other agents code against them.
#![allow(dead_code)]

use std::path::PathBuf;

/// Save slot number as shown to the player ("Save slot 3").
pub type SlotId = u32;

/// Which folder save files go to right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSlot {
    /// Nothing loaded (menus). Writes fall back to the guest folder.
    None,
    Slot(SlotId),
    /// Multiplayer joiner: a scratch folder wiped on every join; never a
    /// real save.
    Guest,
}

/// One row of the Load Save panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotInfo {
    pub id: SlotId,
    /// Unix seconds (UTC).
    pub created_unix: u64,
    pub last_played_unix: u64,
    pub playtime_seconds: u64,
    pub character: u8,
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// The slot folder or its meta is gone (e.g. deleted by hand).
    NotFound,
    /// Refused: the slot is the one being played.
    InUse,
    Io(String),
}

impl SaveError {
    /// Player-facing text.
    pub fn message(&self) -> String {
        match self {
            SaveError::NotFound => "This world could not be found in the save folder!".into(),
            SaveError::InUse => "This world is in use.".into(),
            SaveError::Io(e) => format!("Save folder error: {e}"),
        }
    }
}

/// `<config>/saves/`.
pub fn saves_root() -> PathBuf {
    todo!("agent A")
}

/// `<config>/saves/slot_NN/`.
pub fn slot_dir(id: SlotId) -> PathBuf {
    todo!("agent A: {id}")
}

/// Folder every save file of the running session goes to
/// (`profile::save_dir` returns this).
pub fn active_dir() -> PathBuf {
    todo!("agent A")
}

pub fn active() -> ActiveSlot {
    todo!("agent A")
}

/// Every valid slot on disk, most recently played first. Re-reads the disk
/// on every call (slots may be deleted by hand while the menu is open).
pub fn list_slots() -> Vec<SlotInfo> {
    todo!("agent A")
}

pub fn has_any_slot() -> bool {
    todo!("agent A")
}

/// True when the slot folder and its meta still exist on disk.
pub fn slot_exists(id: SlotId) -> bool {
    todo!("agent A: {id}")
}

pub fn most_recent() -> Option<SlotInfo> {
    todo!("agent A")
}

/// Creates the lowest free slot (meta: created = last played = now),
/// makes it active and returns its id.
pub fn create_slot() -> Result<SlotId, SaveError> {
    todo!("agent A")
}

/// Makes an existing slot active (last played = now).
/// `Err(NotFound)` when it vanished from disk.
pub fn activate(id: SlotId) -> Result<(), SaveError> {
    todo!("agent A: {id}")
}

/// Multiplayer joiner: wipes and activates the guest scratch folder.
pub fn activate_guest() {
    todo!("agent A")
}

/// Leaving play: flushes meta and clears the active slot.
pub fn deactivate() {
    todo!("agent A")
}

/// Deletes a slot folder. `Err(InUse)` for the active slot,
/// `Err(NotFound)` when already gone.
pub fn delete_slot(id: SlotId) -> Result<(), SaveError> {
    todo!("agent A: {id}")
}

/// Adds real seconds of play to the active slot (kept in memory).
pub fn record_play(seconds: f32) {
    todo!("agent A: {seconds}")
}

/// Writes the active slot's meta (play time, last played = now).
pub fn flush_meta() {
    todo!("agent A")
}

/// Records the world seed / character in the active slot's meta.
pub fn set_meta_seed(seed: u64) {
    todo!("agent A: {seed}")
}

/// Moves pre-slot save files (loose in the config folder) into `slot_01`.
/// Idempotent; called once at boot.
pub fn migrate_legacy() {
    todo!("agent A")
}

pub fn now_unix() -> u64 {
    todo!("agent A")
}

/// "just now", "1 min ago", "5 mins ago", "1 hour ago", "3 days ago",
/// "2 months ago", "1 year ago".
pub fn format_ago(now_unix: u64, then_unix: u64) -> String {
    todo!("agent A: {now_unix} {then_unix}")
}

/// Play time: "less than a minute", "45 mins", "3 hrs 12 mins",
/// "2 days 4 hrs".
pub fn format_duration(seconds: u64) -> String {
    todo!("agent A: {seconds}")
}

/// Calendar date (UTC): "17 Dec 2026".
pub fn format_date(unix: u64) -> String {
    todo!("agent A: {unix}")
}
