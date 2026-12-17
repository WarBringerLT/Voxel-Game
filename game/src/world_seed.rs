//! The save's world seed (`world_seed.txt` beside `clock.json`).
//!
//! New Game draws a fresh seed; Continue reads it back. The seed decides
//! the designed farm's crop rolls and the whole open world around it, and
//! is what a multiplayer host sends joiners so they generate the same map
//! (`docs/multiplayer/PROTOCOL.md`, world sync).

use std::fs;
use std::path::PathBuf;

use crate::menu::MenuAction;

fn seed_path() -> PathBuf {
    crate::profile::save_dir().join("world_seed.txt")
}

/// Seed stored in the save, if any.
pub fn read_saved() -> Option<u64> {
    let text = fs::read_to_string(seed_path()).ok()?;
    let text = text.trim();
    u64::from_str_radix(text.trim_start_matches("0x"), 16)
        .ok()
        .filter(|&s| s != 0)
}

fn write(seed: u64) {
    crate::saves::set_meta_seed(seed);
    if crate::clock::saving_disabled() {
        return;
    }
    let path = seed_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Err(error) = fs::write(&path, format!("0x{seed:016x}\n")) {
        log::warn!("could not save the world seed: {error}");
    }
}

/// Seed for this load: a new one for New Game (stored right away), the
/// save's for Continue (a save from before seeds gets one now).
pub fn for_action(action: MenuAction) -> u64 {
    if let Some(seed) = std::env::var("VOXEL_WORLD_SEED")
        .ok()
        .and_then(|s| u64::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok())
        .filter(|&s| s != 0)
    {
        log::info!("world seed 0x{seed:016x} (VOXEL_WORLD_SEED)");
        write(seed);
        return seed;
    }
    if action.loads_save()
        && let Some(seed) = read_saved()
    {
        log::info!("world seed 0x{seed:016x} (save)");
        return seed;
    }
    let seed = voxel_walkable_map::new_world_seed();
    log::info!("world seed 0x{seed:016x} (new)");
    write(seed);
    seed
}

/// Multiplayer joiner: stores the host's seed in the active (guest) folder.
pub fn for_join(seed: u64) {
    write(seed);
}
