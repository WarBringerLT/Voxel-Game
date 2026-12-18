//! Game clock glue: per-save `clock.json`, launch-argument overrides
//! (`--time`, `--date`, `--time-scale`) and HUD text. The clock itself is
//! `voxel_time::GameClock`; the contract is `docs/architecture/GAME_TIME.md`.
//!
//! At runtime the clock lives in the play session (`WalkablePlay::clock`),
//! advances in the fixed sim step with real dt while the pause menu is
//! closed, and is copied into every play snapshot for lighting and the HUD.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use voxel_time::{GameClock, GameDate};

use crate::menu::MenuAction;

/// Real seconds between autosaves of `clock.json` during play.
pub const AUTOSAVE_REAL_SECONDS: f32 = 60.0;

/// `--time` / `--date` / `--time-scale` for this run (test only, never saved).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClockArgs {
    /// `--time HH:MM`.
    pub time: Option<(u8, u8)>,
    /// `--date YYYY-MM-DD`.
    pub date: Option<(i32, u8, u8)>,
    /// `--time-scale X`.
    pub scale: Option<f64>,
    /// `--skip-days N`: skip forward N game days after loading (counts as
    /// elapsed time, so crops grow; test only).
    pub skip_days: Option<u32>,
}

impl ClockArgs {
    pub fn is_empty(&self) -> bool {
        self.time.is_none()
            && self.date.is_none()
            && self.scale.is_none()
            && self.skip_days.is_none()
    }

    /// Parses `--time-scale` (0 freezes; at most `voxel_time::MAX_TIME_SCALE`).
    pub fn parse_scale(value: &str) -> Result<f64, String> {
        let scale: f64 = value
            .trim()
            .parse()
            .map_err(|_| format!("--time-scale needs a number, got {value:?}"))?;
        if !scale.is_finite() || !(0.0..=voxel_time::MAX_TIME_SCALE).contains(&scale) {
            return Err(format!(
                "--time-scale must be 0–{}, got {value:?}",
                voxel_time::MAX_TIME_SCALE
            ));
        }
        Ok(scale)
    }

    /// Applies the overrides on top of a loaded clock.
    pub fn apply(&self, clock: &mut GameClock) {
        if let Some((y, m, d)) = self.date
            && let Err(error) = clock.set_date(y, m, d)
        {
            log::warn!("--date ignored: {error}");
        }
        if let Some((h, m)) = self.time
            && let Err(error) = clock.set_time_of_day(h, m)
        {
            log::warn!("--time ignored: {error}");
        }
        if let Some(days) = self.skip_days {
            clock.add_days(days);
        }
        if let Some(scale) = self.scale {
            clock.set_time_scale(scale);
        }
    }
}

/// Launch-argument overrides for this run.
pub static ARGS: OnceLock<ClockArgs> = OnceLock::new();

/// Set for test runs (launch overrides, unattended `--frames` /
/// `--seconds`, shot tours): the clock is never written.
pub static NO_SAVE: AtomicBool = AtomicBool::new(false);

/// Scripted shot tours freeze the clock unless `--time-scale` is given, so
/// a slow software-Vulkan tour does not drift through the evening.
pub static FREEZE: AtomicBool = AtomicBool::new(false);

fn clock_path() -> PathBuf {
    crate::profile::save_dir().join("clock.json")
}

pub(crate) fn saving_disabled() -> bool {
    NO_SAVE.load(Ordering::Relaxed) || crate::settings::NO_SAVE.load(Ordering::Relaxed)
}

/// Reads `clock.json`; `None` when missing or unreadable.
pub fn read_saved() -> Option<GameClock> {
    let text = fs::read_to_string(clock_path()).ok()?;
    match serde_json::from_str::<GameClock>(&text) {
        Ok(clock) => Some(clock.sanitized()),
        Err(error) => {
            log::warn!("clock.json is invalid ({error}); starting a new calendar");
            None
        }
    }
}

/// The clock for a play session. New Game starts at
/// `voxel_time::START_DATE` (1 Jun 2026, 08:00); Continue loads
/// `clock.json` (same default when absent). Launch overrides apply last.
pub fn load_for(action: MenuAction) -> GameClock {
    let mut clock = match action {
        a if a.loads_save() => read_saved().unwrap_or_default(),
        _ => GameClock::default(),
    };
    let args = ARGS.get().copied().unwrap_or_default();
    args.apply(&mut clock);
    if FREEZE.load(Ordering::Relaxed) && args.scale.is_none() {
        clock.set_paused(true);
    }
    log::info!(
        "game clock: {} {} (scale {}{})",
        clock.date(),
        clock.season(),
        clock.time_scale(),
        if clock.is_paused() { ", frozen" } else { "" }
    );
    clock
}

/// The clock of a joined game: the host's time of day and date, no
/// elapsed play (the guest folder starts empty). Launch overrides do not apply.
pub fn for_join(game_seconds: f64) -> GameClock {
    GameClock::at(voxel_time::GameDate::from_seconds(game_seconds))
}

/// Writes `clock.json` beside the wallet, unless this is a test run.
pub fn save(clock: &GameClock) {
    if saving_disabled() {
        return;
    }
    write(clock);
}

fn write(clock: &GameClock) {
    let path = clock_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    match serde_json::to_string_pretty(clock) {
        Ok(body) => {
            if let Err(error) = fs::write(&path, body) {
                log::warn!("could not save clock: {error}");
            }
        }
        Err(error) => log::warn!("could not encode clock: {error}"),
    }
}

/// HUD lines: `("08:00", "1 Jun 2026 · Summer")`.
pub fn hud_lines(date: GameDate) -> (String, String) {
    (
        date.time_label(),
        format!("{} · {}", date.date_label(), date.season()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_clock_follows_the_host_time() {
        let host = GameClock::default();
        let joined = for_join(host.seconds_since_epoch());
        assert_eq!(joined.date(), host.date());
    }

    #[test]
    fn hud_text_matches_start_date() {
        let (time, date) = hud_lines(voxel_time::START_DATE);
        assert_eq!(time, "08:00");
        assert_eq!(date, "1 Jun 2026 · Summer");
    }

    #[test]
    fn args_override_date_and_time() {
        let mut clock = GameClock::default();
        ClockArgs {
            time: Some((19, 30)),
            date: Some((2027, 1, 2)),
            scale: Some(4.0),
            skip_days: None,
        }
        .apply(&mut clock);
        let d = clock.date();
        assert_eq!(
            (d.year, d.month, d.day, d.hour, d.minute),
            (2027, 1, 2, 19, 30)
        );
        let mut skip = GameClock::default();
        ClockArgs {
            skip_days: Some(6),
            ..ClockArgs::default()
        }
        .apply(&mut skip);
        assert_eq!(skip.game_days_elapsed(), 6.0);
        assert_eq!(skip.date().month, 8);
        assert_eq!(clock.time_scale(), 4.0);
        assert!(ClockArgs::parse_scale("-1").is_err());
        assert!(ClockArgs::parse_scale("x").is_err());
        assert_eq!(ClockArgs::parse_scale("60"), Ok(60.0));
    }

    #[test]
    fn clock_round_trips_through_the_save_folder() {
        crate::profile::with_temp_saves(|| {
            assert!(read_saved().is_none());
            let mut clock = GameClock::default();
            clock.add_days(4);
            write(&clock);
            let back = read_saved().expect("saved clock");
            assert_eq!(back.date(), clock.date());
            assert_eq!(back.game_days_elapsed(), clock.game_days_elapsed());
        });
    }
}
