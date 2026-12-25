//! Build number and the changelog acknowledgement ("versionfile").
//!
//! The acknowledgement is a plain file next to `settings.json`
//! (`version.txt`), not a settings key: closing the changelog records the
//! build the player has seen, so the panel only auto-opens once per build.

use std::path::{Path, PathBuf};

use crate::settings::{NO_SAVE, config_dir};

/// The PR number of the PR shipping this feature.
pub const BUILD: u32 = 139;

/// Short version label, e.g. `ALPHA V1.0.119`.
pub fn version_label() -> String {
    format!("ALPHA V1.0.{BUILD}")
}

/// Version line shown on the main menu board.
pub fn version_line() -> String {
    format!("Game Version: {}", version_label())
}

/// The acknowledgement file (plain text holding one build number).
pub fn versionfile_path() -> PathBuf {
    config_dir().join("version.txt")
}

/// Reads the acknowledged build; `None` when missing or corrupt.
pub fn read_ack(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Writes the acknowledged build, creating the parent directory.
pub fn write_ack(path: &Path, build: u32) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, format!("{build}\n"));
}

/// True when the player has not acknowledged build [`BUILD`] yet (missing or
/// corrupt file counts as unacknowledged).
pub fn needs_changelog() -> bool {
    needs_changelog_at(&versionfile_path())
}

fn needs_changelog_at(path: &Path) -> bool {
    read_ack(path) != Some(BUILD)
}

/// Records the current build as acknowledged. Test runs (`NO_SAVE`) never
/// touch the player's file.
pub fn write_acknowledged() {
    if NO_SAVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    write_ack(&versionfile_path(), BUILD);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique temp path that no other test touches.
    fn temp_path(tag: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "voxel_game_version_test_{}_{}.txt",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn version_line_is_the_alpha_label() {
        assert_eq!(version_label(), format!("ALPHA V1.0.{BUILD}"));
        assert_eq!(version_line(), format!("Game Version: ALPHA V1.0.{BUILD}"));
    }

    #[test]
    fn ack_round_trips_through_a_temp_file() {
        let path = temp_path("round_trip");
        write_ack(&path, 42);
        assert_eq!(read_ack(&path), Some(42));
        // Trailing whitespace and newlines are tolerated.
        std::fs::write(&path, "  7\n\n").unwrap();
        assert_eq!(read_ack(&path), Some(7));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn needs_changelog_for_missing_corrupt_and_matching_files() {
        let path = temp_path("needs");
        // Missing file → needed.
        assert!(needs_changelog_at(&path));
        // Corrupt file → needed.
        std::fs::write(&path, "not a number").unwrap();
        assert!(needs_changelog_at(&path));
        // Older build → needed.
        write_ack(&path, BUILD - 1);
        assert!(needs_changelog_at(&path));
        // Current build → acknowledged.
        write_ack(&path, BUILD);
        assert!(!needs_changelog_at(&path));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn write_acknowledged_respects_no_save() {
        // Whatever the player's file says, a NO_SAVE run must leave it alone.
        let before = read_ack(&versionfile_path());
        NO_SAVE.store(true, std::sync::atomic::Ordering::Relaxed);
        write_acknowledged();
        NO_SAVE.store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(read_ack(&versionfile_path()), before);
    }
}
