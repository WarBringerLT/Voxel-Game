//! Local player profile: nickname and money balance.
//!
//! Username lives in `profile.json` beside settings. Money is a wallet in
//! pence. Selling, leasing and the starting money are applied by `story`.

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddrV4;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Tests point the wallet at a temp folder so they never share a balance.
static TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
#[cfg(test)]
static TEST_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProfileFile {
    #[serde(default = "default_name")]
    username: String,
    /// Selected character (CHARACTERS.md P4); 1 is the default.
    #[serde(default = "default_character_id")]
    character_id: u8,
    /// Multiplayer skin per joined world, keyed by the seed in hex.
    #[serde(default)]
    mp_skins: BTreeMap<String, u8>,
    /// Recently joined servers, newest first (`ip:port`).
    #[serde(default)]
    recent_servers: Vec<String>,
    /// Fields written by other versions survive a rewrite.
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for ProfileFile {
    fn default() -> Self {
        Self {
            username: default_name(),
            character_id: default_character_id(),
            mp_skins: BTreeMap::new(),
            recent_servers: Vec::new(),
            extra: serde_json::Map::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalletFile {
    #[serde(default)]
    pence: i64,
}

fn default_name() -> String {
    "Farmer".into()
}

fn default_character_id() -> u8 {
    1
}

fn profile_path() -> PathBuf {
    if let Ok(dir) = TEST_DIR.lock()
        && let Some(dir) = dir.as_ref()
    {
        return dir.join("profile.json");
    }
    crate::game_data::root().join("profile.json")
}

/// Folder holding `settings.json`, `profile.json` and `saves/` — the
/// portable `game_data/` folder (a temp folder under test).
pub(crate) fn config_root() -> PathBuf {
    if let Ok(dir) = TEST_DIR.lock()
        && let Some(dir) = dir.as_ref()
    {
        return dir.clone();
    }
    crate::game_data::root()
}

fn test_dir() -> Option<PathBuf> {
    TEST_DIR.lock().ok().and_then(|d| d.clone())
}

/// Folder of the running world's save files: the active slot (or the guest
/// folder). Tests with no slot active use their temp folder directly.
pub fn save_dir() -> PathBuf {
    if let Some(dir) = test_dir()
        && crate::saves::active() == crate::saves::ActiveSlot::None
    {
        return dir;
    }
    crate::saves::active_dir()
}

#[cfg(test)]
fn meta_path() -> PathBuf {
    save_dir().join("meta.json")
}

fn wallet_path() -> PathBuf {
    save_dir().join("wallet.json")
}

#[cfg(test)]
pub fn with_temp_saves<T>(f: impl FnOnce() -> T) -> T {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Serialise against tests that mutate the game_data location (env or
    // test root); same lock order everywhere (profile lock first).
    let _gd_guard = crate::game_data::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    crate::saves::reset_for_tests();
    let dir = std::env::temp_dir().join(format!(
        "voxel-saves-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut slot) = TEST_DIR.lock() {
        *slot = Some(dir.clone());
    }
    // Everything resolved through game_data (settings, saves, cache) lands
    // in the same temp folder.
    crate::game_data::set_test_root(Some(dir.clone()));
    let out = f();
    crate::saves::reset_for_tests();
    if let Ok(mut slot) = TEST_DIR.lock() {
        *slot = None;
    }
    crate::game_data::set_test_root(None);
    let _ = fs::remove_dir_all(&dir);
    out
}

fn load_profile() -> ProfileFile {
    fs::read_to_string(profile_path())
        .ok()
        .and_then(|text| serde_json::from_str::<ProfileFile>(&text).ok())
        .unwrap_or_default()
}

/// Read-modify-write of `profile.json`, keeping fields this build does not
/// know about.
fn update_profile(f: impl FnOnce(&mut ProfileFile)) {
    let mut profile = load_profile();
    f(&mut profile);
    let path = profile_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    match serde_json::to_string_pretty(&profile) {
        Ok(body) => {
            if let Err(error) = fs::write(&path, body) {
                log::warn!("could not save profile: {error}");
            }
        }
        Err(error) => log::warn!("could not serialise profile: {error}"),
    }
}

/// Nickname shown on the HUD. Falls back to Farmer when no profile is saved.
pub fn nickname() -> String {
    let name = load_profile().username;
    let name = name.trim();
    if name.is_empty() {
        default_name()
    } else {
        name.chars().take(16).collect()
    }
}

/// Selected character id (CHARACTERS.md P4). Missing file or field means
/// the default character.
pub fn character_id() -> u8 {
    load_profile().character_id
}

/// Writes the selected character, preserving the saved username.
pub fn save_character_id(id: u8) {
    update_profile(|p| p.character_id = id);
}

/// Character recorded in the save meta (read on Continue). `None` when no
/// save meta exists yet.
pub fn meta_character() -> Option<u8> {
    crate::saves::read_meta_at(&save_dir()).map(|meta| meta.player_summary.character)
}

/// Records the chosen character in the save meta (written on New World).
pub fn save_meta_character(id: u8) {
    let dir = save_dir();
    crate::saves::update_meta_at(&dir, |m| m.player_summary.character = id);
}

/// Stores the multiplayer username (trimmed, at most 16 characters),
/// keeping the character.
#[allow(dead_code)]
pub fn save_username(name: &str) {
    let name: String = name.trim().chars().take(16).collect();
    if name.is_empty() {
        return;
    }
    update_profile(|p| p.username = name);
}

/// Skin this player picked for a joined world `seed`.
#[allow(dead_code)]
pub fn mp_skin(seed: u64) -> Option<u8> {
    load_profile()
        .mp_skins
        .get(&format!("{seed:016x}"))
        .copied()
}

#[allow(dead_code)]
pub fn set_mp_skin(seed: u64, character: u8) {
    update_profile(|p| {
        p.mp_skins.insert(format!("{seed:016x}"), character);
    });
}

/// A recently joined server. `invite` is true when it was joined with an
/// invite code: the menu then shows the code, never the address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentServer {
    pub addr: SocketAddrV4,
    pub invite: bool,
}

impl RecentServer {
    /// What the menu shows: the invite code, or `ip:port` for typed IPs.
    pub fn label(&self) -> String {
        if self.invite {
            voxel_net::encode_invite(self.addr)
        } else {
            self.addr.to_string()
        }
    }
}

/// Stored as `ip:port` (typed IP) or `ip:port#invite` (invite code).
fn parse_recent(text: &str) -> Option<RecentServer> {
    let (addr, invite) = match text.strip_suffix("#invite") {
        Some(a) => (a, true),
        None => (text, false),
    };
    Some(RecentServer {
        addr: addr.parse().ok()?,
        invite,
    })
}

/// Recently joined servers, newest first (at most 6).
pub fn recent_servers() -> Vec<RecentServer> {
    load_profile()
        .recent_servers
        .iter()
        .filter_map(|s| parse_recent(s))
        .collect()
}

/// Puts `addr` at the front of the recent list (deduplicated by address,
/// max 6).
pub fn remember_server(addr: SocketAddrV4, invite: bool) {
    let text = if invite {
        format!("{addr}#invite")
    } else {
        addr.to_string()
    };
    update_profile(|p| {
        p.recent_servers
            .retain(|s| parse_recent(s).is_none_or(|r| r.addr != addr));
        p.recent_servers.insert(0, text);
        p.recent_servers.truncate(6);
    });
}

/// What grandpa leaves in the tin: covers the first two leases (£820).
pub const STARTING_WALLET_PENCE: i64 = 100_000;

/// Wallet balance in pence. Missing file means a new farm with no sales yet.
pub fn money_pence() -> i64 {
    match fs::read_to_string(wallet_path()) {
        Ok(text) => serde_json::from_str::<WalletFile>(&text)
            .map(|w| w.pence)
            .unwrap_or(0),
        Err(_) => 0,
    }
}

/// The saved wallet, or `None` when this world has none yet (migration).
pub fn saved_wallet() -> Option<i64> {
    let text = fs::read_to_string(wallet_path()).ok()?;
    serde_json::from_str::<WalletFile>(&text)
        .ok()
        .map(|w| w.pence)
}

/// Writes the wallet. Shop captures and tests use a temp config dir so a
/// spend never touches another run's balance.
pub fn save_money_pence(pence: i64) {
    let path = wallet_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let body = serde_json::to_string_pretty(&WalletFile { pence })
        .unwrap_or_else(|_| format!("{{\n  \"pence\": {pence}\n}}"));
    if let Err(error) = fs::write(&path, body) {
        log::warn!("could not save wallet: {error}");
    }
}

/// Debit `amount` pence when the balance covers it. Returns the new balance.
#[cfg(test)]
pub fn try_spend(amount: i64) -> Option<i64> {
    if amount < 0 {
        return None;
    }
    let have = money_pence();
    if have < amount {
        return None;
    }
    let next = have - amount;
    save_money_pence(next);
    Some(next)
}

pub fn format_money(pence: i64) -> String {
    let sign = if pence < 0 { "-" } else { "" };
    let abs = pence.unsigned_abs();
    format!("{sign}£{}.{:02}", abs / 100, abs % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_formats_pounds_and_pence() {
        assert_eq!(format_money(0), "£0.00");
        assert_eq!(format_money(300_000), "£3000.00");
        assert_eq!(format_money(-125), "-£1.25");
    }

    #[test]
    fn spend_debits_the_saved_wallet() {
        with_temp_saves(|| {
            save_money_pence(10_000);
            assert_eq!(money_pence(), 10_000);
            assert_eq!(try_spend(2_500), Some(7_500));
            assert_eq!(money_pence(), 7_500);
            assert_eq!(format_money(money_pence()), "£75.00");
            assert!(try_spend(8_000).is_none());
            assert_eq!(money_pence(), 7_500);
        });
    }

    #[test]
    fn character_id_defaults_to_one_and_round_trips() {
        with_temp_saves(|| {
            assert_eq!(character_id(), 1);
            save_character_id(5);
            assert_eq!(character_id(), 5);
            save_character_id(1);
            assert_eq!(character_id(), 1);
        });
    }

    #[test]
    fn save_meta_character_round_trips() {
        with_temp_saves(|| {
            assert_eq!(meta_character(), None);
            save_meta_character(3);
            assert_eq!(meta_character(), Some(3));
        });
    }

    #[test]
    fn save_meta_parses_a_partial_file() {
        with_temp_saves(|| {
            let path = meta_path();
            fs::write(&path, "{\"player_summary\": {}}").unwrap();
            // Missing fields fall back to their serde defaults.
            assert_eq!(meta_character(), Some(1));
        });
    }

    #[test]
    fn meta_lives_in_the_active_slot() {
        with_temp_saves(|| {
            let id = crate::saves::create_slot().unwrap();
            save_meta_character(4);
            save_money_pence(77);
            assert_eq!(meta_character(), Some(4));
            assert!(crate::saves::slot_dir(id).join("wallet.json").exists());
            assert_eq!(crate::saves::list_slots()[0].character, 4);
        });
    }

    #[test]
    fn mp_skin_and_recent_servers_round_trip() {
        with_temp_saves(|| {
            assert_eq!(mp_skin(5), None);
            set_mp_skin(5, 3);
            assert_eq!(mp_skin(5), Some(3));
            save_username("Farmer99");
            assert_eq!(nickname(), "Farmer99");
            assert_eq!(character_id(), 1);
            for i in 0..8u8 {
                remember_server(SocketAddrV4::new([10, 0, 0, i].into(), 43933), false);
            }
            let five = SocketAddrV4::new([10, 0, 0, 5].into(), 43933);
            remember_server(five, true);
            let list = recent_servers();
            assert_eq!(list.len(), 6);
            assert_eq!(list[0].addr.ip().octets()[3], 5);
            assert!(list[0].invite);
            assert_eq!(list[0].label(), voxel_net::encode_invite(five));
            assert!(!list[0].label().contains("10.0.0.5"));
            assert_eq!(
                list.iter().filter(|r| r.addr.ip().octets()[3] == 5).count(),
                1
            );
        });
    }

    #[test]
    fn settings_and_profile_round_trip_under_the_temp_root() {
        with_temp_saves(|| {
            // Both files sit side by side in the portable game_data root.
            let root = crate::game_data::root();
            assert_eq!(config_root(), root);
            assert_eq!(crate::settings::settings_path(), root.join("settings.json"));
            assert_eq!(profile_path(), root.join("profile.json"));
            let settings = crate::settings::GameSettings {
                show_compass: false,
                ..crate::settings::GameSettings::default()
            };
            crate::settings::save_to(&settings, &crate::settings::settings_path());
            assert!(!crate::settings::GameSettings::load().show_compass);
            save_username("RoundTrip");
            assert_eq!(nickname(), "RoundTrip");
            assert!(root.join("settings.json").is_file());
            assert!(root.join("profile.json").is_file());
        });
    }

    #[test]
    fn unknown_profile_fields_survive() {
        with_temp_saves(|| {
            fs::write(profile_path(), "{\"username\":\"Bob\",\"future\":42}").unwrap();
            save_character_id(2);
            let text = fs::read_to_string(profile_path()).unwrap();
            assert!(text.contains("future"));
            assert_eq!(nickname(), "Bob");
        });
    }
}
