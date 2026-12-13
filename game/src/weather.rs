//! Weather glue: per-save `weather.json`, launch-argument overrides
//! (`--weather`, `--snow-depth`, `--wetness`), the light-rig modifier and the
//! renderer inputs. The weather itself is `voxel_weather::Weather`; the
//! contract is `docs/architecture/WEATHER.md`.
//!
//! At runtime the weather lives in the play session next to the clock
//! (`WalkablePlay::weather`), is advanced in the same fixed sim step from
//! the clock's elapsed game time, and a [`WeatherSample`] is copied into
//! every play snapshot for the renderer and the HUD.
//!
//! Dev API (F8 menu): `play.weather.set_weather(kind, intensity)`,
//! `.clear()`, `.set_snow_depth_cm(cm)`, `.set_wetness(x)`,
//! `.set_locked(bool)`, `.forecast_days(&clock, n)` (all on
//! `voxel_weather::Weather`).

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;

use glam::Vec3;
use voxel_march::{SceneLighting, SceneWeather};
use voxel_time::GameClock;
use voxel_weather::{Weather, WeatherKind, WeatherSample};

use crate::menu::MenuAction;

/// `--weather` / `--snow-depth` / `--wetness` for this run (test only,
/// never saved).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WeatherArgs {
    /// `--weather KIND`: forced and held for the whole run.
    pub kind: Option<WeatherKind>,
    /// `--snow-depth CM`.
    pub snow_depth_cm: Option<f32>,
    /// `--wetness 0..1`.
    pub wetness: Option<f32>,
}

impl WeatherArgs {
    pub fn is_empty(&self) -> bool {
        self.kind.is_none() && self.snow_depth_cm.is_none() && self.wetness.is_none()
    }

    pub fn parse_kind(value: &str) -> Result<WeatherKind, String> {
        WeatherKind::parse(value)
            .ok_or_else(|| format!("--weather must be clear|cloudy|rain|storm|snow, got {value:?}"))
    }

    pub fn parse_snow_depth(value: &str) -> Result<f32, String> {
        let v: f32 = value
            .trim()
            .parse()
            .map_err(|_| format!("--snow-depth needs centimetres, got {value:?}"))?;
        if !v.is_finite() || !(0.0..=voxel_weather::MAX_SNOW_DEPTH_CM).contains(&v) {
            return Err(format!(
                "--snow-depth must be 0–{} cm, got {value:?}",
                voxel_weather::MAX_SNOW_DEPTH_CM
            ));
        }
        Ok(v)
    }

    pub fn parse_wetness(value: &str) -> Result<f32, String> {
        let v: f32 = value
            .trim()
            .parse()
            .map_err(|_| format!("--wetness needs a number 0–1, got {value:?}"))?;
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err(format!("--wetness must be 0–1, got {value:?}"));
        }
        Ok(v)
    }

    /// Applies the overrides (the forced kind is held for the run).
    pub fn apply(&self, weather: &mut Weather) {
        if let Some(kind) = self.kind {
            weather.set_weather(kind, kind.default_intensity());
            weather.set_locked(true);
        }
        if let Some(depth) = self.snow_depth_cm {
            weather.set_snow_depth_cm(depth);
        }
        if let Some(wet) = self.wetness {
            weather.set_wetness(wet);
        }
    }
}

/// Launch-argument overrides for this run.
pub static ARGS: OnceLock<WeatherArgs> = OnceLock::new();

fn weather_path() -> PathBuf {
    crate::profile::save_dir().join("weather.json")
}

/// Same rule as the clock: test runs and launch overrides never write.
fn saving_disabled() -> bool {
    crate::clock::NO_SAVE.load(Ordering::Relaxed)
        || crate::settings::NO_SAVE.load(Ordering::Relaxed)
        || ARGS.get().is_some_and(|a| !a.is_empty())
}

/// A seed for a new save (wall clock; any value is fine).
fn new_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5EED)
}

/// Reads `weather.json`; `None` when missing or unreadable.
pub fn read_saved() -> Option<Weather> {
    let text = fs::read_to_string(weather_path()).ok()?;
    match serde_json::from_str::<Weather>(&text) {
        Ok(w) => Some(w.sanitized()),
        Err(error) => {
            log::warn!("weather.json is invalid ({error}); starting fresh weather");
            None
        }
    }
}

/// The weather for a play session: New Game starts fresh (fair sky, dry
/// ground); Continue loads `weather.json`. Launch overrides apply last.
pub fn load_for(action: MenuAction, clock: &GameClock) -> Weather {
    let mut weather = match action {
        MenuAction::Continue => read_saved(),
        _ => None,
    }
    .unwrap_or_else(|| Weather::new(new_seed(), clock));
    weather.update(clock);
    let args = ARGS.get().copied().unwrap_or_default();
    args.apply(&mut weather);
    let s = weather.sample(clock);
    log::info!(
        "weather: {} cloud {:.2} rain {:.2} snow {:.2}, {:.1} °C, wet {:.2}, snow {:.1} cm{}",
        s.kind,
        s.cloud,
        s.rain,
        s.snow,
        s.temperature_c,
        s.wetness,
        s.snow_depth_cm,
        if weather.is_locked() { " (held)" } else { "" }
    );
    weather
}

/// Writes `weather.json` beside `clock.json`, unless this is a test run.
pub fn save(weather: &Weather) {
    if saving_disabled() {
        return;
    }
    write(weather);
}

fn write(weather: &Weather) {
    let path = weather_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    match serde_json::to_string_pretty(weather) {
        Ok(body) => {
            if let Err(error) = fs::write(&path, body) {
                log::warn!("could not save weather: {error}");
            }
        }
        Err(error) => log::warn!("could not encode weather: {error}"),
    }
}

/// Renderer inputs for a sample.
pub fn scene(s: &WeatherSample) -> SceneWeather {
    SceneWeather {
        snow_cover: s.snow_cover(),
        wetness: s.wetness,
        cloud: s.cloud,
        rain: s.rain,
        snow: s.snow,
        wind: s.wind,
    }
}

fn luma(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Overcast / rain / snow on top of the clock's light rig: cloud dims the
/// key light (fewer, fainter shadows), greys the sky and the fill, haze
/// thickens in rain and snow, and lying snow brightens the ground bounce.
/// A clear sample returns the rig unchanged.
pub fn lighting(base: SceneLighting, s: &WeatherSample) -> SceneLighting {
    let overcast = smoothstep(0.3, 1.0, s.cloud);
    let precip = s.precipitation();
    let storm = if s.is_storm() { 1.0 } else { 0.0 };
    let dark = 1.0 - 0.30 * precip - 0.12 * storm;
    // Grey of the same brightness, keeping a little of the hue (night stays blue).
    let grey = |c: Vec3, k: f32| {
        let g = Vec3::splat(luma(c)) * Vec3::new(0.97, 1.0, 1.04);
        g.lerp(c, 0.3) * k
    };
    let mut l = base;
    l.sun_color = base.sun_color * (1.0 - 0.88 * overcast);
    l.sky_horizon = base
        .sky_horizon
        .lerp(grey(base.sky_horizon, 0.95 * dark), 0.9 * overcast);
    l.sky_zenith = base.sky_zenith.lerp(
        grey(base.sky_horizon.lerp(base.sky_zenith, 0.5), 0.85 * dark),
        0.9 * overcast,
    );
    // Light lost from the key comes back as diffuse sky fill.
    let lost = luma(base.sun_color) * 0.88 * overcast;
    let fill = grey(base.ambient_sky, 1.0) + Vec3::splat(lost * 0.10);
    l.ambient_sky = base.ambient_sky.lerp(fill, 0.85 * overcast) * dark;
    // Haze: greyer and much closer in rain and snow.
    let thick = (0.25 * overcast + 0.75 * precip).min(1.0);
    l.haze = base
        .haze
        .lerp(l.sky_horizon, (0.6 * overcast + 0.3 * precip).min(1.0));
    let snow_share = if precip > 0.0 { s.snow / precip } else { 0.0 };
    let end = 3500.0 + (2200.0 - 3500.0) * snow_share;
    l.haze_start = base.haze_start + (120.0 - base.haze_start) * thick;
    l.haze_end = base.haze_end + (end - base.haze_end) * thick;
    // Snow on the ground bounces light back up.
    l.ambient_ground = base
        .ambient_ground
        .lerp(l.ambient_sky * 0.7, 0.6 * s.snow_cover());
    l.exposure = base.exposure * (1.0 + 0.2 * overcast);
    l
}

/// HUD text: `("Rain", "6 °C")`.
pub fn hud_lines(s: &WeatherSample) -> (String, String) {
    let t = s.temperature_c.round();
    // Avoid "-0 °C".
    let t = if t == 0.0 { 0.0 } else { t };
    (s.kind.name().to_owned(), format!("{t:.0} °C"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: WeatherKind) -> WeatherSample {
        let clock = GameClock::default();
        let mut w = Weather::new(1, &clock);
        w.set_weather(kind, kind.default_intensity());
        w.sample(&clock)
    }

    #[test]
    fn clear_keeps_the_rig_and_overcast_dims_it() {
        let base = SceneLighting::default();
        let mut clear = sample(WeatherKind::Clear);
        clear.cloud = 0.0;
        assert_eq!(lighting(base, &clear), base);
        let rain = lighting(base, &sample(WeatherKind::Rain));
        assert!(luma(rain.sun_color) < 0.3 * luma(base.sun_color));
        assert!(rain.haze_end < 0.5 * base.haze_end);
        let snow = sample(WeatherKind::Snow);
        let s = scene(&snow);
        assert!(s.snow > 0.5 && s.rain == 0.0);
    }

    #[test]
    fn args_parse_and_apply() {
        assert_eq!(WeatherArgs::parse_kind("Snow"), Ok(WeatherKind::Snow));
        assert!(WeatherArgs::parse_kind("hail").is_err());
        assert!(WeatherArgs::parse_snow_depth("-1").is_err());
        assert_eq!(WeatherArgs::parse_snow_depth("12"), Ok(12.0));
        assert!(WeatherArgs::parse_wetness("1.5").is_err());
        let clock = GameClock::default();
        let mut w = Weather::new(3, &clock);
        WeatherArgs {
            kind: Some(WeatherKind::Storm),
            snow_depth_cm: Some(5.0),
            wetness: Some(0.5),
        }
        .apply(&mut w);
        assert!(w.is_locked());
        let s = w.sample(&clock);
        assert_eq!(s.kind, WeatherKind::Storm);
        assert_eq!((s.snow_depth_cm, s.wetness), (5.0, 0.5));
        assert_eq!(hud_lines(&s).0, "Storm");
    }

    #[test]
    fn weather_round_trips_through_the_save_folder() {
        crate::profile::with_temp_saves(|| {
            assert!(read_saved().is_none());
            let mut clock = GameClock::default();
            let mut w = Weather::new(9, &clock);
            clock.add_days(2);
            w.update(&clock);
            write(&w);
            assert_eq!(read_saved(), Some(w));
        });
    }
}
