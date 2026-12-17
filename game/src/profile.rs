//! Local player profile: nickname and money balance.
//!
//! Username lives in `profile.json` beside settings. Money is a wallet in
//! pence. Selling, leasing and the starting money are applied by `story`.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::settings::settings_path;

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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalletFile {
    #[serde(default)]
    pence: i64,
}

/// Save meta (docs/ux/SAVES.md). The full slot system will own this file;
/// for now it carries only the player summary the character flow needs, so
/// every field defaults and old / partial files still parse.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SaveMeta {
    #[serde(default = "default_meta_version")]
    format_version: u32,
    #[serde(default = "default_meta_version")]
    content_version: u32,
    #[serde(default = "default_stock_map_id")]
    stock_map_id: String,
    #[serde(default = "default_player_summary")]
    player_summary: PlayerSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlayerSummary {
    /// The character this save plays (CHARACTERS.md P4).
    #[serde(default = "default_character_id")]
    character: u8,
}

fn default_name() -> String {
    "Farmer".into()
}

fn default_character_id() -> u8 {
    1
}

fn default_meta_version() -> u32 {
    1
}

fn default_stock_map_id() -> String {
    voxel_walkable_map::STOCK_MAP_ID.into()
}

fn default_player_summary() -> PlayerSummary {
    PlayerSummary {
        character: default_character_id(),
    }
}

fn profile_path() -> PathBuf {
    if let Ok(dir) = TEST_DIR.lock()
        && let Some(dir) = dir.as_ref()
    {
        return dir.join("profile.json");
    }
    settings_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("profile.json")
}

/// Save meta lives in `saves/` beside the profile (docs/ux/SAVES.md).
fn meta_path() -> PathBuf {
    if let Ok(dir) = TEST_DIR.lock()
        && let Some(dir) = dir.as_ref()
    {
        return dir.join("meta.json");
    }
    settings_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("saves")
        .join("meta.json")
}

fn wallet_path() -> PathBuf {
    if let Ok(dir) = TEST_DIR.lock()
        && let Some(dir) = dir.as_ref()
    {
        return dir.join("wallet.json");
    }
    settings_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("wallet.json")
}

/// Folder used for inventory beside the wallet.
pub fn save_dir() -> PathBuf {
    wallet_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf()
}

#[cfg(test)]
pub fn with_temp_saves<T>(f: impl FnOnce() -> T) -> T {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    let out = f();
    if let Ok(mut slot) = TEST_DIR.lock() {
        *slot = None;
    }
    let _ = fs::remove_dir_all(&dir);
    out
}

/// Nickname shown on the HUD. Falls back to Farmer when no profile is saved.
pub fn nickname() -> String {
    match fs::read_to_string(profile_path()) {
        Ok(text) => serde_json::from_str::<ProfileFile>(&text)
            .ok()
            .map(|p| {
                let name = p.username.trim();
                if name.is_empty() {
                    default_name()
                } else {
                    name.chars().take(16).collect()
                }
            })
            .unwrap_or_else(default_name),
        Err(_) => default_name(),
    }
}

/// Selected character id (CHARACTERS.md P4). Missing file or field means
/// the default character.
pub fn character_id() -> u8 {
    match fs::read_to_string(profile_path()) {
        Ok(text) => serde_json::from_str::<ProfileFile>(&text)
            .ok()
            .map(|p| p.character_id)
            .unwrap_or_else(default_character_id),
        Err(_) => default_character_id(),
    }
}

/// Writes the selected character, preserving the saved username.
pub fn save_character_id(id: u8) {
    let username = fs::read_to_string(profile_path())
        .ok()
        .and_then(|text| serde_json::from_str::<ProfileFile>(&text).ok())
        .map(|p| p.username)
        .unwrap_or_else(default_name);
    let path = profile_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let body = serde_json::to_string_pretty(&ProfileFile {
        username,
        character_id: id,
    })
    .unwrap_or_else(|_| format!("{{\n  \"character_id\": {id}\n}}"));
    if let Err(error) = fs::write(&path, body) {
        log::warn!("could not save profile: {error}");
    }
}

/// Character recorded in the save meta (read on Continue). `None` when no
/// save meta exists yet.
pub fn meta_character() -> Option<u8> {
    fs::read_to_string(meta_path())
        .ok()
        .and_then(|text| serde_json::from_str::<SaveMeta>(&text).ok())
        .map(|meta| meta.player_summary.character)
}

/// Records the chosen character in the save meta (written on New World).
pub fn save_meta_character(id: u8) {
    let path = meta_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let meta = SaveMeta {
        format_version: default_meta_version(),
        content_version: default_meta_version(),
        stock_map_id: default_stock_map_id(),
        player_summary: PlayerSummary { character: id },
    };
    match serde_json::to_string_pretty(&meta) {
        Ok(body) => {
            if let Err(error) = fs::write(&path, body) {
                log::warn!("could not save meta: {error}");
            }
        }
        Err(error) => log::warn!("could not serialise meta: {error}"),
    }
}

/// Contract (`AI/MENUS_MP_PLAN.md`, agent A): stores the multiplayer
/// username (4–16 `A-Za-z0-9`), keeping the character.
#[allow(dead_code)]
pub fn save_username(name: &str) {
    todo!("agent A: {name}")
}

/// Contract (agent A): skin this player picked for a joined world `seed`.
#[allow(dead_code)]
pub fn mp_skin(seed: u64) -> Option<u8> {
    todo!("agent A: {seed}")
}

/// Contract (agent A).
#[allow(dead_code)]
pub fn set_mp_skin(seed: u64, character: u8) {
    todo!("agent A: {seed} {character}")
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

/// Credits `amount` pence to the saved wallet (F8 developer menu). Returns
/// the new balance; saturates instead of overflowing.
pub fn add_money(amount: i64) -> i64 {
    let next = money_pence().saturating_add(amount.max(0));
    save_money_pence(next);
    next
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
    fn add_money_credits_the_saved_wallet() {
        with_temp_saves(|| {
            save_money_pence(500);
            assert_eq!(add_money(100_000), 100_500);
            assert_eq!(money_pence(), 100_500);
            assert_eq!(add_money(-5), 100_500);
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
}
