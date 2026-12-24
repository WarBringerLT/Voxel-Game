//! Save slots (`docs/ux/SAVES.md`): one folder per world under
//! `<game_data>/saves/slot_NN/`, a `meta.json` per slot (created, last
//! played, play time, character, seed), the active slot every save file
//! goes to, and the multiplayer guest scratch folder.
//!
//! OWNER: agent A (saves backend). Contract: `AI/MENUS_MP_PLAN.md`.
//! Signatures here are fixed; other agents code against them.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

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

/// Highest slot number `create_slot` hands out.
const MAX_SLOT: SlotId = 99;

/// Loose per-world files that older builds kept in the config root.
const LEGACY_FILES: [&str; 7] = [
    "clock.json",
    "world_seed.txt",
    "wallet.json",
    "inventory.json",
    "progress.json",
    "weather.json",
    "fields.bin",
];

/// `meta.json` of a slot (docs/ux/SAVES.md). Every field defaults so old and
/// partial files parse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Meta {
    #[serde(default = "one")]
    pub format_version: u32,
    #[serde(default = "one")]
    pub content_version: u32,
    #[serde(default = "default_stock_map_id")]
    pub stock_map_id: String,
    #[serde(default)]
    pub created_unix: u64,
    #[serde(default)]
    pub last_played_unix: u64,
    #[serde(default)]
    pub playtime_seconds: u64,
    #[serde(default)]
    pub player_summary: PlayerSummary,
    #[serde(default)]
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PlayerSummary {
    #[serde(default = "one_u8")]
    pub character: u8,
}

impl Default for PlayerSummary {
    fn default() -> Self {
        Self { character: 1 }
    }
}

fn one() -> u32 {
    1
}

fn one_u8() -> u8 {
    1
}

fn default_stock_map_id() -> String {
    voxel_walkable_map::STOCK_MAP_ID.into()
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            format_version: 1,
            content_version: 1,
            stock_map_id: default_stock_map_id(),
            created_unix: 0,
            last_played_unix: 0,
            playtime_seconds: 0,
            player_summary: PlayerSummary::default(),
            seed: None,
        }
    }
}

pub(crate) fn read_meta_at(dir: &Path) -> Option<Meta> {
    let text = fs::read_to_string(dir.join("meta.json")).ok()?;
    serde_json::from_str(&text).ok()
}

pub(crate) fn write_meta_at(dir: &Path, meta: &Meta) {
    if crate::clock::saving_disabled() {
        return;
    }
    let _ = fs::create_dir_all(dir);
    match serde_json::to_string_pretty(meta) {
        Ok(body) => {
            if let Err(error) = fs::write(dir.join("meta.json"), body) {
                log::warn!("could not save meta: {error}");
            }
        }
        Err(error) => log::warn!("could not serialise meta: {error}"),
    }
}

/// Read-modify-write of the meta in `dir` (a missing meta starts from the
/// default). Skipped for the guest folder's callers by the caller.
pub(crate) fn update_meta_at(dir: &Path, f: impl FnOnce(&mut Meta)) {
    let mut meta = read_meta_at(dir).unwrap_or_default();
    f(&mut meta);
    write_meta_at(dir, &meta);
}

struct State {
    active: ActiveSlot,
    pending_secs: f64,
}

static STATE: Mutex<State> = Mutex::new(State {
    active: ActiveSlot::None,
    pending_secs: 0.0,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    let mut st = state();
    st.active = ActiveSlot::None;
    st.pending_secs = 0.0;
}

fn guest_dir() -> PathBuf {
    saves_root().join("guest")
}

/// `<game_data>/saves/` (portable, next to the exe).
pub fn saves_root() -> PathBuf {
    crate::game_data::saves_root()
}

/// `<config>/saves/slot_NN/`.
pub fn slot_dir(id: SlotId) -> PathBuf {
    saves_root().join(format!("slot_{id:02}"))
}

/// Folder every save file of the running session goes to
/// (`profile::save_dir` returns this).
pub fn active_dir() -> PathBuf {
    match state().active {
        ActiveSlot::Slot(id) => slot_dir(id),
        ActiveSlot::None | ActiveSlot::Guest => guest_dir(),
    }
}

pub fn active() -> ActiveSlot {
    state().active
}

fn parse_slot_name(name: &str) -> Option<SlotId> {
    let digits = name.strip_prefix("slot_")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Every valid slot on disk, most recently played first. Re-reads the disk
/// on every call (slots may be deleted by hand while the menu is open).
pub fn list_slots() -> Vec<SlotInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(saves_root()) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(parse_slot_name) else {
            continue;
        };
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let Some(meta) = read_meta_at(&dir) else {
            continue;
        };
        out.push(SlotInfo {
            id,
            created_unix: meta.created_unix,
            last_played_unix: meta.last_played_unix,
            playtime_seconds: meta.playtime_seconds,
            character: meta.player_summary.character,
            seed: meta.seed,
        });
    }
    out.sort_by(|a, b| {
        b.last_played_unix
            .cmp(&a.last_played_unix)
            .then(a.id.cmp(&b.id))
    });
    out
}

pub fn has_any_slot() -> bool {
    !list_slots().is_empty()
}

/// True when the slot folder and its meta still exist on disk.
pub fn slot_exists(id: SlotId) -> bool {
    let dir = slot_dir(id);
    dir.is_dir() && read_meta_at(&dir).is_some()
}

pub fn most_recent() -> Option<SlotInfo> {
    list_slots().into_iter().next()
}

/// Creates the lowest free slot folder with a fresh meta, not activated.
fn create_slot_dir(created: u64, last_played: u64) -> Result<SlotId, SaveError> {
    for id in 1..=MAX_SLOT {
        if slot_dir(id).exists() {
            continue;
        }
        let dir = slot_dir(id);
        fs::create_dir_all(&dir).map_err(|e| SaveError::Io(e.to_string()))?;
        let meta = Meta {
            created_unix: created,
            last_played_unix: last_played,
            ..Meta::default()
        };
        let body = serde_json::to_string_pretty(&meta).map_err(|e| SaveError::Io(e.to_string()))?;
        fs::write(dir.join("meta.json"), body).map_err(|e| SaveError::Io(e.to_string()))?;
        return Ok(id);
    }
    Err(SaveError::Io("all save slots are in use".into()))
}

/// Creates the lowest free slot (meta: created = last played = now),
/// makes it active and returns its id.
pub fn create_slot() -> Result<SlotId, SaveError> {
    let now = now_unix();
    let id = create_slot_dir(now, now)?;
    let mut st = state();
    st.active = ActiveSlot::Slot(id);
    st.pending_secs = 0.0;
    Ok(id)
}

/// Makes an existing slot active (last played = now).
/// `Err(NotFound)` when it vanished from disk.
pub fn activate(id: SlotId) -> Result<(), SaveError> {
    let dir = slot_dir(id);
    let Some(mut meta) = read_meta_at(&dir).filter(|_| dir.is_dir()) else {
        return Err(SaveError::NotFound);
    };
    meta.last_played_unix = now_unix();
    write_meta_at(&dir, &meta);
    let mut st = state();
    st.active = ActiveSlot::Slot(id);
    st.pending_secs = 0.0;
    Ok(())
}

/// Multiplayer joiner: wipes and activates the guest scratch folder.
pub fn activate_guest() {
    let dir = guest_dir();
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let mut st = state();
    st.active = ActiveSlot::Guest;
    st.pending_secs = 0.0;
}

/// Leaving play: flushes meta and clears the active slot.
pub fn deactivate() {
    flush_meta();
    let mut st = state();
    st.active = ActiveSlot::None;
    st.pending_secs = 0.0;
}

/// Deletes a slot folder. `Err(InUse)` for the active slot,
/// `Err(NotFound)` when already gone.
pub fn delete_slot(id: SlotId) -> Result<(), SaveError> {
    if state().active == ActiveSlot::Slot(id) {
        return Err(SaveError::InUse);
    }
    let dir = slot_dir(id);
    if !dir.exists() {
        return Err(SaveError::NotFound);
    }
    fs::remove_dir_all(&dir).map_err(|e| SaveError::Io(e.to_string()))
}

/// Adds real seconds of play to the active slot (kept in memory).
pub fn record_play(seconds: f32) {
    if seconds.is_finite() && seconds > 0.0 {
        state().pending_secs += f64::from(seconds);
    }
}

/// Writes the active slot's meta (play time, last played = now).
pub fn flush_meta() {
    if crate::clock::saving_disabled() {
        return;
    }
    let (id, secs) = {
        let mut st = state();
        let ActiveSlot::Slot(id) = st.active else {
            return;
        };
        let secs = st.pending_secs;
        st.pending_secs = 0.0;
        (id, secs)
    };
    let dir = slot_dir(id);
    if !dir.is_dir() {
        // Deleted by hand while playing: do not resurrect a half slot.
        return;
    }
    update_meta_at(&dir, |m| {
        m.playtime_seconds += secs.round() as u64;
        m.last_played_unix = now_unix();
    });
}

/// Records the world seed in the active slot's meta.
pub fn set_meta_seed(seed: u64) {
    let ActiveSlot::Slot(id) = active() else {
        return;
    };
    let dir = slot_dir(id);
    if dir.is_dir() {
        update_meta_at(&dir, |m| m.seed = Some(seed));
    }
}

fn mtime_unix(path: &Path) -> Option<u64> {
    fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

fn move_file(from: &Path, to: &Path) {
    if fs::rename(from, to).is_err() && fs::copy(from, to).is_ok() {
        let _ = fs::remove_file(from);
    }
}

/// Moves pre-slot save files (loose in the config folder) into `slot_01`.
/// Idempotent; called once at boot.
pub fn migrate_legacy() {
    let root = crate::profile::config_root();
    let legacy_meta = saves_root().join("meta.json");
    let present: Vec<PathBuf> = LEGACY_FILES
        .iter()
        .map(|f| root.join(f))
        .filter(|p| p.is_file())
        .collect();
    if present.is_empty() && !legacy_meta.is_file() {
        return;
    }
    let stamp = present
        .iter()
        .chain(std::iter::once(&legacy_meta))
        .filter_map(|p| mtime_unix(p))
        .max()
        .unwrap_or_else(now_unix);
    let id = match create_slot_dir(stamp, stamp) {
        Ok(id) => id,
        Err(error) => {
            log::warn!("save migration failed: {error:?}");
            return;
        }
    };
    let dir = slot_dir(id);
    for path in &present {
        if let Some(name) = path.file_name() {
            move_file(path, &dir.join(name));
        }
    }
    if legacy_meta.is_file() {
        let old: Meta = fs::read_to_string(&legacy_meta)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let _ = fs::remove_file(&legacy_meta);
        let meta = Meta {
            created_unix: stamp,
            last_played_unix: stamp,
            ..old
        };
        write_meta_at(&dir, &meta);
    }
    if let Some(seed) = fs::read_to_string(dir.join("world_seed.txt"))
        .ok()
        .and_then(|t| u64::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok())
    {
        update_meta_at(&dir, |m| m.seed = Some(seed));
    }
    log::info!("moved the old save into slot {id}");
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "just now", "1 min ago", "5 mins ago", "1 hour ago", "3 days ago",
/// "2 months ago", "1 year ago".
pub fn format_ago(now_unix: u64, then_unix: u64) -> String {
    let d = now_unix.saturating_sub(then_unix);
    let days = d / 86_400;
    if d < 60 {
        "just now".into()
    } else if d < 3_600 {
        format!("{} ago", plural(d / 60, "min", "mins"))
    } else if d < 86_400 {
        format!("{} ago", plural(d / 3_600, "hour", "hours"))
    } else if days < 30 {
        format!("{} ago", plural(days, "day", "days"))
    } else if days < 365 {
        format!("{} ago", plural(days / 30, "month", "months"))
    } else {
        format!("{} ago", plural(days / 365, "year", "years"))
    }
}

/// Play time: "less than a minute", "45 mins", "3 hrs 12 mins",
/// "2 days 4 hrs".
pub fn format_duration(seconds: u64) -> String {
    let mins = seconds / 60;
    let hours = mins / 60;
    let days = hours / 24;
    if seconds < 60 {
        "less than a minute".into()
    } else if hours == 0 {
        plural(mins, "min", "mins")
    } else if days == 0 {
        let m = mins % 60;
        if m == 0 {
            plural(hours, "hr", "hrs")
        } else {
            format!(
                "{} {}",
                plural(hours, "hr", "hrs"),
                plural(m, "min", "mins")
            )
        }
    } else {
        let h = hours % 24;
        if h == 0 {
            plural(days, "day", "days")
        } else {
            format!("{} {}", plural(days, "day", "days"), plural(h, "hr", "hrs"))
        }
    }
}

/// Calendar date (UTC): "17 Dec 2026".
pub fn format_date(unix: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    // Howard Hinnant's civil-from-days.
    let z = (unix / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::with_temp_saves;

    #[test]
    fn ago_formats() {
        let n: u64 = 100_000_000;
        assert_eq!(format_ago(n, n), "just now");
        assert_eq!(format_ago(n, n - 59), "just now");
        assert_eq!(format_ago(n, n - 60), "1 min ago");
        assert_eq!(format_ago(n, n - 300), "5 mins ago");
        assert_eq!(format_ago(n, n - 3_600), "1 hour ago");
        assert_eq!(format_ago(n, n - 3 * 3_600), "3 hours ago");
        assert_eq!(format_ago(n, n - 86_400), "1 day ago");
        assert_eq!(format_ago(n, n - 60 * 86_400), "2 months ago");
        assert_eq!(format_ago(n, n - 365 * 86_400), "1 year ago");
        assert_eq!(format_ago(n, n + 100), "just now");
    }

    #[test]
    fn duration_formats() {
        assert_eq!(format_duration(0), "less than a minute");
        assert_eq!(format_duration(60), "1 min");
        assert_eq!(format_duration(45 * 60), "45 mins");
        assert_eq!(format_duration(3 * 3600 + 12 * 60), "3 hrs 12 mins");
        assert_eq!(format_duration(3600), "1 hr");
        assert_eq!(format_duration(2 * 86_400 + 4 * 3600), "2 days 4 hrs");
    }

    #[test]
    fn date_formats() {
        assert_eq!(format_date(0), "1 Jan 1970");
        assert_eq!(format_date(1_797_465_600), "17 Dec 2026");
        assert_eq!(format_date(951_782_400), "29 Feb 2000");
    }

    #[test]
    fn slot_lifecycle() {
        with_temp_saves(|| {
            reset_for_tests();
            assert!(!has_any_slot());
            let a = create_slot().unwrap();
            assert_eq!(a, 1);
            assert_eq!(active(), ActiveSlot::Slot(1));
            assert_eq!(active_dir(), slot_dir(1));
            set_meta_seed(0xABCD);
            record_play(90.0);
            flush_meta();
            let b = create_slot().unwrap();
            assert_eq!(b, 2);
            let list = list_slots();
            assert_eq!(list.len(), 2);
            let one = list.iter().find(|s| s.id == 1).unwrap();
            assert_eq!(one.seed, Some(0xABCD));
            assert_eq!(one.playtime_seconds, 90);
            assert_eq!(delete_slot(2), Err(SaveError::InUse));
            assert_eq!(delete_slot(1), Ok(()));
            assert!(!slot_exists(1));
            assert_eq!(delete_slot(1), Err(SaveError::NotFound));
            assert_eq!(activate(1), Err(SaveError::NotFound));
            // Lowest free id is reused.
            deactivate();
            assert_eq!(create_slot().unwrap(), 1);
            assert_eq!(most_recent().map(|s| s.id), Some(1));
            reset_for_tests();
        });
    }

    #[test]
    fn guest_is_wiped_and_not_listed() {
        with_temp_saves(|| {
            reset_for_tests();
            activate_guest();
            fs::write(active_dir().join("x.bin"), b"1").unwrap();
            activate_guest();
            assert!(!active_dir().join("x.bin").exists());
            assert!(list_slots().is_empty());
            reset_for_tests();
        });
    }

    #[test]
    fn manual_delete_is_detected() {
        with_temp_saves(|| {
            reset_for_tests();
            let id = create_slot().unwrap();
            deactivate();
            fs::remove_dir_all(slot_dir(id)).unwrap();
            assert!(!has_any_slot());
            assert_eq!(activate(id), Err(SaveError::NotFound));
            reset_for_tests();
        });
    }

    #[test]
    fn slots_live_under_the_portable_game_data_folder() {
        with_temp_saves(|| {
            reset_for_tests();
            let id = create_slot().unwrap();
            // The rewired API resolves through game_data: the temp root
            // stands in for `<exe dir>/game_data`.
            let root = crate::game_data::root();
            assert!(slot_dir(id).starts_with(root.join("saves")));
            assert!(slot_dir(id).join("meta.json").is_file());
            // Never the old `%APPDATA%` location.
            if let Ok(appdata) = std::env::var("APPDATA") {
                assert!(!slot_dir(id).starts_with(std::path::Path::new(&appdata)));
            }
            reset_for_tests();
        });
    }

    #[test]
    fn migrates_loose_files_once() {
        with_temp_saves(|| {
            reset_for_tests();
            let root = crate::profile::config_root();
            fs::write(root.join("clock.json"), "{}").unwrap();
            fs::write(root.join("world_seed.txt"), "0x00000000000000ff\n").unwrap();
            migrate_legacy();
            assert!(!root.join("clock.json").exists());
            assert!(slot_dir(1).join("clock.json").exists());
            let list = list_slots();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].seed, Some(0xff));
            migrate_legacy();
            assert_eq!(list_slots().len(), 1);
            reset_for_tests();
        });
    }
}
