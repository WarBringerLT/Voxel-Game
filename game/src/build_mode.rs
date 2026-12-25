//! Build mode: `devbuild` (default) vs `production` (R1.1–R1.3, design D3/D4).
//!
//! `--production-mode <devbuild|production>` is extracted by a pre-scan pass
//! in `main()` **before** the main parse loop, so production filtering can
//! run; the global flag is set once, before `run()` executes. In production
//! every dev/test CLI argument is silently ignored together with its value
//! (zero side effects) and only `-h/--help` and `--production-mode` act.
//! `is_production()` is the global gate future production-only/disabled
//! features read (R1.3).
//!
//! A `PRODUCTION.mode` marker file next to the .exe (shipped by
//! `scripts\windows\package_release_production.bat`, workflow in
//! `docs/RELEASING.md`) defaults packaged games to production when argv
//! carries no explicit `--production-mode`; an explicit argument always wins.

use std::sync::atomic::{AtomicBool, Ordering};

/// The global mode flag. Default `false` = devbuild; set once from the
/// argument pre-scan in `main()`.
static PRODUCTION: AtomicBool = AtomicBool::new(false);

/// The value of `--production-mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BuildMode {
    /// Development/test build (default): every CLI argument acts.
    #[default]
    Devbuild,
    /// Release build: dev/test arguments are silently ignored and the F8
    /// developer menu is gated off (R1.2, R1.7).
    Production,
}

impl BuildMode {
    /// Parses an argument value (case-insensitive); `None` when invalid.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "devbuild" => Some(Self::Devbuild),
            "production" => Some(Self::Production),
            _ => None,
        }
    }
}

/// Sets the global flag. Called once from `main()` right after the pre-scan,
/// before `run()`; a plain store, so a repeated identical value is a no-op.
pub fn set(mode: BuildMode) {
    PRODUCTION.store(matches!(mode, BuildMode::Production), Ordering::Relaxed);
}

/// True when running with `--production-mode production` (R1.3).
pub fn is_production() -> bool {
    PRODUCTION.load(Ordering::Relaxed)
}

/// Marker file shipped next to the .exe by `package_release_production.bat`
/// (workflow: `docs/RELEASING.md`). When present and argv carries no explicit
/// `--production-mode`, the game defaults to production, so the packaged
/// production zip stays locked down even when the player double-clicks the
/// .exe directly. An explicit argument always wins; deleting the marker
/// reverts the folder to devbuild.
pub const PRODUCTION_MARKER: &str = "PRODUCTION.mode";

/// True when `<exe dir>/PRODUCTION.mode` exists (packaged production builds).
fn production_marker_present() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent()
                .map(|dir| dir.join(PRODUCTION_MARKER).is_file())
        })
        .unwrap_or(false)
}

/// Pre-scan pass (D3): extracts the mode from raw argv **before** the main
/// parse loop, so production filtering can run. `--production-mode` may
/// appear anywhere; the last occurrence wins. An invalid or value-less
/// occurrence is an error (exit code 2). Absent => the `PRODUCTION.mode`
/// marker decides (packaged production builds), else `Devbuild`.
pub fn prescan(args: &[String]) -> Result<BuildMode, String> {
    prescan_with(args, production_marker_present())
}

/// Pure core of [`prescan`]: an explicit `--production-mode` (last occurrence
/// wins) beats the marker; absent both => [`BuildMode::default`].
fn prescan_with(args: &[String], marker_present: bool) -> Result<BuildMode, String> {
    let mut mode = BuildMode::default();
    let mut explicit = false;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--production-mode" {
            let value = args
                .get(i + 1)
                .ok_or("--production-mode needs devbuild|production")?;
            mode = BuildMode::parse(value).ok_or_else(|| {
                format!("--production-mode expected devbuild|production, got {value:?}")
            })?;
            explicit = true;
        }
        i += 1;
    }
    if !explicit && marker_present {
        mode = BuildMode::Production;
    }
    Ok(mode)
}

/// Gate helper (D4): the developer menu may only open outside production.
/// Pure (takes the flag as input) so the gate is unit-testable without
/// mutating the global.
pub fn dev_menu_gate(is_production: bool) -> bool {
    !is_production
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn mode_parse_is_case_insensitive() {
        assert_eq!(BuildMode::parse("devbuild"), Some(BuildMode::Devbuild));
        assert_eq!(BuildMode::parse("production"), Some(BuildMode::Production));
        assert_eq!(BuildMode::parse("PRODUCTION"), Some(BuildMode::Production));
        assert_eq!(BuildMode::parse("DevBuild"), Some(BuildMode::Devbuild));
        assert_eq!(
            BuildMode::parse(" production "),
            Some(BuildMode::Production)
        );
        assert_eq!(BuildMode::default(), BuildMode::Devbuild);
        assert_eq!(BuildMode::parse("prod"), None);
        assert_eq!(BuildMode::parse("release"), None);
        assert_eq!(BuildMode::parse(""), None);
    }

    #[test]
    fn prescan_finds_the_mode_anywhere_in_argv() {
        assert_eq!(prescan(&args(&[])).unwrap(), BuildMode::Devbuild);
        assert_eq!(
            prescan(&args(&["--production-mode", "production"])).unwrap(),
            BuildMode::Production
        );
        assert_eq!(
            prescan(&args(&[
                "--frames",
                "5",
                "--production-mode",
                "PRODUCTION",
                "--walkable"
            ]))
            .unwrap(),
            BuildMode::Production
        );
        // Last occurrence wins.
        assert_eq!(
            prescan(&args(&[
                "--production-mode",
                "production",
                "--production-mode",
                "devbuild"
            ]))
            .unwrap(),
            BuildMode::Devbuild
        );
        assert_eq!(
            prescan(&args(&["--production-mode", "devbuild"])).unwrap(),
            BuildMode::Devbuild
        );
        assert!(prescan(&args(&["--production-mode", "nope"])).is_err());
        assert!(prescan(&args(&["--production-mode"])).is_err());
        // The value may not look like another flag.
        assert!(prescan(&args(&["--production-mode", "--frames"])).is_err());
    }

    #[test]
    fn dev_menu_gate_follows_production() {
        assert!(dev_menu_gate(false), "devbuild keeps F8");
        assert!(!dev_menu_gate(true), "production kills F8");
    }

    #[test]
    fn production_marker_defaults_packaged_games_to_production() {
        // No explicit arg: the marker decides.
        assert_eq!(
            prescan_with(&args(&[]), true).unwrap(),
            BuildMode::Production
        );
        assert_eq!(
            prescan_with(&args(&[]), false).unwrap(),
            BuildMode::Devbuild
        );
        // An explicit argument wins over the marker, in both directions.
        assert_eq!(
            prescan_with(&args(&["--production-mode", "devbuild"]), true).unwrap(),
            BuildMode::Devbuild,
            "explicit devbuild beats the marker"
        );
        assert_eq!(
            prescan_with(&args(&["--production-mode", "production"]), false).unwrap(),
            BuildMode::Production,
            "explicit production works without the marker"
        );
        // Invalid values still error even with the marker present.
        assert!(prescan_with(&args(&["--production-mode", "nope"]), true).is_err());
        assert!(prescan_with(&args(&["--production-mode"]), true).is_err());
    }

    #[test]
    fn global_flag_defaults_to_devbuild_and_round_trips() {
        // Only this test mutates the flag; every reader (session F8 gate,
        // dev menu open path, world_net dev access) is a runtime path no
        // unit test exercises, so there is no cross-test interference.
        assert!(!is_production(), "default must be devbuild");
        set(BuildMode::Production);
        assert!(is_production());
        set(BuildMode::Devbuild);
        assert!(!is_production());
    }
}
