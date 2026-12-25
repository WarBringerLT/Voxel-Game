//! Portable game data folder (production plan D1): everything the game
//! persists — `settings.json`, `profile.json`, `saves/`, the generated
//! world cache, map templates and the multiplayer cache — lives in
//! `<exe dir>/game_data/` instead of `%APPDATA%`.
//!
//! [`root`] resolves the folder and (re)creates the layout lazily, so any
//! module can just ask for the path it needs and the folder is guaranteed
//! to exist. `VOXEL_GAME_DATA` overrides the location; tests redirect
//! everything into a temp folder with [`set_test_root`] (same pattern as
//! `profile::TEST_DIR`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Tests point the whole folder at a temp dir so they never touch the real
/// `game_data/`.
static TEST_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Serialises tests that mutate the process-global location (test root or
/// `VOXEL_GAME_DATA`) against each other and against `with_temp_saves`.
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

/// Reserved-purpose note written into `map_templates/Homestead/` (R1.5).
const HOMESTEAD_README: &str = "\
# Homestead (reserved)

This folder is reserved for the Homestead map definition: the code,
scripts and settings that currently make up the map. Today the map data
is embedded in the executable and this folder stays empty; the map
definition will move here from the embedded data in a later update.
";

/// Test override: redirect every `game_data` path into `dir` (`None`
/// restores the real location).
#[cfg(test)]
pub fn set_test_root(dir: Option<PathBuf>) {
    if let Ok(mut slot) = TEST_ROOT.lock() {
        *slot = dir;
    }
}

fn test_root() -> Option<PathBuf> {
    TEST_ROOT.lock().ok().and_then(|d| d.clone())
}

/// The portable data folder, layout guaranteed to exist.
///
/// Resolution order: test override, `VOXEL_GAME_DATA`, then
/// `<dir of current_exe>/game_data` (cwd fallback when `current_exe`
/// fails).
pub fn root() -> PathBuf {
    let dir = resolve();
    ensure_layout(&dir);
    dir
}

/// `<game_data>/saves/` (save slots and the guest scratch folder).
pub fn saves_root() -> PathBuf {
    root().join("saves")
}

/// `<game_data>/world_cache/` (generated farm files, one per seed).
pub fn world_cache_dir() -> PathBuf {
    root().join("world_cache")
}

fn resolve() -> PathBuf {
    if let Some(dir) = test_root() {
        return dir;
    }
    if let Ok(p) = std::env::var("VOXEL_GAME_DATA") {
        return PathBuf::from(p);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        return dir.join("game_data");
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.join("game_data")
}

/// Creates the portable layout (idempotent, warn-only): `saves/`,
/// `map_templates/Homestead/` with a reserved-purpose README,
/// `multiplayer_cache/` and `world_cache/`.
fn ensure_layout(dir: &Path) {
    for sub in [
        dir.join("saves"),
        dir.join("map_templates").join("Homestead"),
        dir.join("multiplayer_cache"),
        dir.join("world_cache"),
    ] {
        if let Err(error) = fs::create_dir_all(&sub) {
            log::warn!("could not create {}: {error}", sub.display());
        }
    }
    let readme = dir
        .join("map_templates")
        .join("Homestead")
        .join("README.md");
    if !readme.exists() && fs::write(&readme, HOMESTEAD_README).is_err() {
        log::warn!("could not write {}", readme.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique temp folder no other test touches.
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "voxel-game-data-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn layout_is_complete_and_idempotent() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("layout");
        set_test_root(Some(dir.clone()));
        assert_eq!(root(), dir);
        for sub in ["saves", "multiplayer_cache", "world_cache"] {
            assert!(dir.join(sub).is_dir(), "{sub}/ was not created");
        }
        let homestead = dir.join("map_templates").join("Homestead");
        assert!(homestead.is_dir());
        let readme = homestead.join("README.md");
        let text = fs::read_to_string(&readme).unwrap();
        assert!(text.contains("Homestead map definition"));
        // A second resolution keeps everything and never clobbers the README.
        fs::write(&readme, "kept").unwrap();
        fs::create_dir_all(dir.join("saves").join("slot_01")).unwrap();
        assert_eq!(root(), dir);
        assert_eq!(fs::read_to_string(&readme).unwrap(), "kept");
        assert!(dir.join("saves").join("slot_01").is_dir());
        set_test_root(None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_root_beats_env_override() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("override");
        let env_dir = dir.join("env");
        // Test root wins over a `VOXEL_GAME_DATA` override.
        unsafe {
            std::env::set_var("VOXEL_GAME_DATA", &env_dir);
        }
        set_test_root(Some(dir.clone()));
        assert_eq!(root(), dir);
        // Without a test root the env override decides, layout included.
        set_test_root(None);
        assert_eq!(root(), env_dir);
        assert!(env_dir.join("saves").is_dir());
        assert!(env_dir.join("multiplayer_cache").is_dir());
        unsafe {
            std::env::remove_var("VOXEL_GAME_DATA");
        }
        set_test_root(None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn derived_paths_follow_the_root() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("derived");
        set_test_root(Some(dir.clone()));
        assert_eq!(saves_root(), dir.join("saves"));
        assert_eq!(world_cache_dir(), dir.join("world_cache"));
        set_test_root(None);
        let _ = fs::remove_dir_all(&dir);
    }
}
