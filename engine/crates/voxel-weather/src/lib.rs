//! Weather: clear / cloudy / rain / storm / snow events tied to the game
//! calendar, temperature, ground wetness and snow cover, and a forecast.
//!
//! Pure Rust, no GPU. The contract is `docs/architecture/WEATHER.md`.
//!
//! * **Driven only by game time.** [`Weather::update`] advances to the
//!   clock's monotonic [`GameClock::elapsed_game_seconds`], in steps of at
//!   most [`MAX_STEP_SECONDS`], so time skips (`add_days`, a high time
//!   scale) give the same weather as playing through. Calendar jumps
//!   (`set_date`) do not count as time passing; they only change the season
//!   used for the next events and the temperature.
//! * **Events.** The sky is a chain of events lasting game hours. Each next
//!   event is rolled from the seed and its index (deterministic), with
//!   month-dependent odds ([`month_odds`]): rain is likelier in spring and
//!   autumn, snow only in Nov–Mar and only when it is cold enough.
//!   Consecutive events blend over [`RAMP_SECONDS`] (cloud, precipitation
//!   and wind ramp, nothing pops).
//! * **Temperature** ([`temperature_at`]): seasonal curve (≈ −0.5 °C mean in
//!   January, ≈ 17.5 °C in July), a day / night swing damped by cloud, a
//!   smooth per-day anomaly from the seed, and cooling under precipitation.
//!   Precipitation falls as snow at or below about 0 °C, as rain above
//!   2.5 °C, mixed in between.
//! * **Ground state.** Wetness 0..1 rises with rain and snow melt and dries
//!   with sun, warmth and time. Snow depth (cm) builds while snow falls on
//!   cold ground and melts above freezing, faster in sun and rain.

use std::fmt;

use serde::{Deserialize, Serialize};
use voxel_time::{GameClock, GameDate, SECONDS_PER_DAY, SECONDS_PER_HOUR, sun_position};

/// Game seconds over which one event blends into the next.
pub const RAMP_SECONDS: f64 = 45.0 * 60.0;
/// Longest integration step for wetness and snow (game seconds).
pub const MAX_STEP_SECONDS: f64 = 600.0;
/// How long [`Weather::set_weather`] holds before the natural chain resumes.
pub const FORCED_HOURS: f64 = 6.0;
/// Snow depth cap (cm).
pub const MAX_SNOW_DEPTH_CM: f32 = 60.0;
/// Depth (cm) at which snow covers ≈ 63 % of the ground ([`WeatherSample::snow_cover`]).
pub const SNOW_COVER_SCALE_CM: f32 = 3.0;
/// At or below this temperature (°C) precipitation is all snow.
pub const SNOW_ALL_BELOW_C: f32 = 0.0;
/// At or above this temperature (°C) precipitation is all rain.
pub const RAIN_ALL_ABOVE_C: f32 = 2.5;
/// Longest skip integrated step by step; longer gaps restart the chain.
const MAX_INTEGRATED_SECONDS: f64 = 4.0 * 36.0 * SECONDS_PER_DAY;

/// What the sky is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeatherKind {
    #[default]
    Clear,
    Cloudy,
    Rain,
    /// Heavy rain and strong wind.
    Storm,
    Snow,
}

impl WeatherKind {
    pub const ALL: [WeatherKind; 5] = [
        WeatherKind::Clear,
        WeatherKind::Cloudy,
        WeatherKind::Rain,
        WeatherKind::Storm,
        WeatherKind::Snow,
    ];

    /// English UI name.
    pub fn name(self) -> &'static str {
        match self {
            WeatherKind::Clear => "Clear",
            WeatherKind::Cloudy => "Cloudy",
            WeatherKind::Rain => "Rain",
            WeatherKind::Storm => "Storm",
            WeatherKind::Snow => "Snow",
        }
    }

    /// Lower-case id (`--weather`, saves).
    pub fn id(self) -> &'static str {
        match self {
            WeatherKind::Clear => "clear",
            WeatherKind::Cloudy => "cloudy",
            WeatherKind::Rain => "rain",
            WeatherKind::Storm => "storm",
            WeatherKind::Snow => "snow",
        }
    }

    /// Parses an id (case-insensitive).
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|k| k.id() == t)
    }

    /// Rain, storm or snow.
    pub fn is_precipitation(self) -> bool {
        matches!(
            self,
            WeatherKind::Rain | WeatherKind::Storm | WeatherKind::Snow
        )
    }

    /// Intensity used when a caller does not give one.
    pub fn default_intensity(self) -> f32 {
        match self {
            WeatherKind::Clear => 0.1,
            WeatherKind::Cloudy => 0.6,
            WeatherKind::Rain => 0.6,
            WeatherKind::Storm => 1.0,
            WeatherKind::Snow => 0.7,
        }
    }

    fn duration_hours(self) -> (f64, f64) {
        match self {
            WeatherKind::Clear => (4.0, 12.0),
            WeatherKind::Cloudy => (3.0, 9.0),
            WeatherKind::Rain => (2.0, 6.0),
            WeatherKind::Storm => (1.5, 4.0),
            WeatherKind::Snow => (3.0, 8.0),
        }
    }

    fn intensity_range(self) -> (f32, f32) {
        match self {
            WeatherKind::Clear => (0.0, 0.3),
            WeatherKind::Cloudy => (0.2, 1.0),
            WeatherKind::Rain => (0.3, 0.75),
            WeatherKind::Storm => (0.85, 1.0),
            WeatherKind::Snow => (0.3, 1.0),
        }
    }

    fn wind_range(self) -> (f32, f32) {
        match self {
            WeatherKind::Clear => (1.0, 4.0),
            WeatherKind::Cloudy => (2.0, 6.0),
            WeatherKind::Rain => (3.0, 7.0),
            WeatherKind::Storm => (9.0, 15.0),
            WeatherKind::Snow => (1.0, 6.0),
        }
    }

    fn index(self) -> usize {
        match self {
            WeatherKind::Clear => 0,
            WeatherKind::Cloudy => 1,
            WeatherKind::Rain => 2,
            WeatherKind::Storm => 3,
            WeatherKind::Snow => 4,
        }
    }
}

impl fmt::Display for WeatherKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Relative odds of the next event per month 1–12, in
/// [`WeatherKind::ALL`] order (clear, cloudy, rain, storm, snow). Snow is
/// still turned into rain when it is too warm, and rain into snow when it
/// is freezing.
pub fn month_odds(month: u8) -> [f32; 5] {
    match month {
        12 | 1 | 2 => [0.25, 0.30, 0.12, 0.03, 0.30],
        3 => [0.25, 0.30, 0.30, 0.05, 0.10],
        4 | 5 => [0.30, 0.28, 0.35, 0.07, 0.0],
        6..=8 => [0.50, 0.25, 0.17, 0.08, 0.0],
        9 | 10 => [0.30, 0.30, 0.32, 0.08, 0.0],
        11 => [0.25, 0.30, 0.30, 0.07, 0.08],
        _ => [0.4, 0.3, 0.3, 0.0, 0.0],
    }
}

/// Months in which precipitation may fall as snow (winter, plus cold
/// November and March days).
pub fn snow_months(month: u8) -> bool {
    matches!(month, 11 | 12 | 1 | 2 | 3)
}

/// One weather event on the monotonic game timeline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WeatherEvent {
    pub kind: WeatherKind,
    /// Elapsed game seconds ([`GameClock::elapsed_game_seconds`]) at start.
    pub start: f64,
    /// Elapsed game seconds at the end (the next event starts here).
    pub end: f64,
    /// 0..1: cloud amount for clear / cloudy, precipitation for the rest.
    pub intensity: f32,
    /// Wind velocity (m/s) toward +X east, +Z north.
    pub wind: [f32; 2],
    /// Set by the dev API: rain stays rain and snow stays snow whatever the
    /// temperature.
    #[serde(default)]
    pub forced: bool,
}

/// Sky values an event aims for.
#[derive(Debug, Clone, Copy)]
struct Profile {
    cloud: f32,
    precip: f32,
    /// Share of the precipitation that is snow when forced (else from
    /// temperature).
    snow_share: f32,
    wind: [f32; 2],
    forced: bool,
}

impl WeatherEvent {
    fn profile(&self) -> Profile {
        let i = self.intensity.clamp(0.0, 1.0);
        let (cloud, precip) = match self.kind {
            WeatherKind::Clear => (0.3 * i, 0.0),
            WeatherKind::Cloudy => (0.55 + 0.4 * i, 0.0),
            WeatherKind::Rain => (0.85 + 0.1 * i, i),
            WeatherKind::Storm => (1.0, i),
            WeatherKind::Snow => (0.9, i),
        };
        Profile {
            cloud,
            precip,
            snow_share: if self.kind == WeatherKind::Snow {
                1.0
            } else {
                0.0
            },
            wind: self.wind,
            forced: self.forced,
        }
    }

    /// Hours this event lasts.
    pub fn duration_hours(&self) -> f64 {
        (self.end - self.start) / SECONDS_PER_HOUR
    }
}

/// Weather now (or at a forecast hour).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WeatherSample {
    /// Dominant kind (what the HUD shows).
    pub kind: WeatherKind,
    /// Cloud cover 0..1 (1 = overcast).
    pub cloud: f32,
    /// Falling rain 0..1.
    pub rain: f32,
    /// Falling snow 0..1.
    pub snow: f32,
    /// Wind (m/s) toward +X east, +Z north.
    pub wind: [f32; 2],
    /// Air temperature (°C).
    pub temperature_c: f32,
    /// Ground wetness 0..1.
    pub wetness: f32,
    /// Snow lying on the ground (cm).
    pub snow_depth_cm: f32,
}

impl WeatherSample {
    /// Share of the ground snow covers (0..1), from the depth.
    pub fn snow_cover(&self) -> f32 {
        snow_cover_for_depth(self.snow_depth_cm)
    }

    /// Rain + snow falling now (0..1).
    pub fn precipitation(&self) -> f32 {
        (self.rain + self.snow).min(1.0)
    }

    /// True while the storm look (heavy rain, strong wind) applies.
    pub fn is_storm(&self) -> bool {
        self.kind == WeatherKind::Storm
    }
}

/// Visible snow cover 0..1 for a depth in cm.
pub fn snow_cover_for_depth(depth_cm: f32) -> f32 {
    if depth_cm.is_nan() || depth_cm <= 0.0 {
        return 0.0;
    }
    1.0 - (-depth_cm / SNOW_COVER_SCALE_CM).exp()
}

/// One forecast hour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HourForecast {
    /// Calendar moment of the sample.
    pub date: GameDate,
    pub sample: WeatherSample,
}

/// One forecast day (summary of its hours).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayForecast {
    /// The day (hour and minute 0).
    pub date: GameDate,
    pub kind: WeatherKind,
    pub temp_min_c: f32,
    pub temp_max_c: f32,
    /// Hours with rain / snow falling (> 0.05).
    pub rain_hours: u32,
    pub snow_hours: u32,
    /// Snow on the ground at the end of the day (cm).
    pub snow_depth_cm: f32,
}

/// The weather of one save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Weather {
    seed: u64,
    /// Elapsed game seconds the state has been advanced to.
    time: f64,
    /// Events rolled so far (index of the next roll).
    next_index: u64,
    /// The event blending out (equals `current` after a forced change).
    prev: WeatherEvent,
    current: WeatherEvent,
    wetness: f32,
    snow_depth_cm: f32,
    /// Test / dev hold: the current event never ends (not saved).
    #[serde(skip)]
    locked: bool,
}

/// Calendar seconds minus elapsed seconds: maps the monotonic timeline to
/// dates (valid until the next calendar jump).
pub fn calendar_offset(clock: &GameClock) -> f64 {
    clock.seconds_since_epoch() - clock.elapsed_game_seconds()
}

impl Weather {
    /// Fresh weather for a new save: starts with a few hours of fair sky.
    pub fn new(seed: u64, clock: &GameClock) -> Self {
        let t = clock.elapsed_game_seconds();
        let mut rng = Rng::new(seed ^ 0xC1EA_55EE_D000_0001);
        let current = WeatherEvent {
            kind: WeatherKind::Clear,
            start: t,
            end: t + rng.range(4.0, 8.0) * SECONDS_PER_HOUR,
            intensity: rng.range(0.05, 0.25) as f32,
            wind: wind(&mut rng, WeatherKind::Clear),
            forced: false,
        };
        Self {
            seed,
            time: t,
            next_index: 0,
            prev: current,
            current,
            wetness: 0.0,
            snow_depth_cm: 0.0,
            locked: false,
        }
    }

    /// Repairs a hand-edited or corrupt save.
    pub fn sanitized(mut self) -> Self {
        let fix = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
        self.time = fix(self.time);
        for e in [&mut self.prev, &mut self.current] {
            e.start = fix(e.start);
            e.end = fix(e.end).max(e.start + 60.0);
            e.intensity = if e.intensity.is_finite() {
                e.intensity.clamp(0.0, 1.0)
            } else {
                0.0
            };
            for w in &mut e.wind {
                if !w.is_finite() {
                    *w = 0.0;
                }
                *w = w.clamp(-40.0, 40.0);
            }
        }
        self.wetness = if self.wetness.is_finite() {
            self.wetness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.snow_depth_cm = if self.snow_depth_cm.is_finite() {
            self.snow_depth_cm.clamp(0.0, MAX_SNOW_DEPTH_CM)
        } else {
            0.0
        };
        self
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Elapsed game seconds the weather has reached.
    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn current_event(&self) -> WeatherEvent {
        self.current
    }

    pub fn previous_event(&self) -> WeatherEvent {
        self.prev
    }

    pub fn wetness(&self) -> f32 {
        self.wetness
    }

    pub fn snow_depth_cm(&self) -> f32 {
        self.snow_depth_cm
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Holds the current event (tests, `--weather`): it never ends while
    /// locked. Wetness and snow still change with time.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Advances to the clock's elapsed game time (call every sim step).
    pub fn update(&mut self, clock: &GameClock) {
        self.advance_to(clock.elapsed_game_seconds(), calendar_offset(clock));
    }

    /// The weather now, for the clock's calendar (call after [`update`](Self::update)).
    pub fn sample(&self, clock: &GameClock) -> WeatherSample {
        self.sample_at(self.time, calendar_offset(clock))
    }

    /// Dev: switch to `kind` at `intensity` (0..1) **now**, without a ramp.
    /// It lasts [`FORCED_HOURS`], then the natural chain resumes. Rain stays
    /// rain and snow stays snow whatever the temperature.
    pub fn set_weather(&mut self, kind: WeatherKind, intensity: f32) {
        self.set_weather_for(kind, intensity, FORCED_HOURS);
    }

    /// Like [`set_weather`](Self::set_weather) for `hours` game hours.
    pub fn set_weather_for(&mut self, kind: WeatherKind, intensity: f32, hours: f64) {
        let mut rng = Rng::new(self.seed ^ self.next_index.wrapping_mul(0x9E37_79B9) ^ 0xF0);
        let hours = if hours.is_finite() {
            hours.clamp(0.1, 24.0 * 365.0)
        } else {
            FORCED_HOURS
        };
        let intensity = if intensity.is_finite() {
            intensity.clamp(0.0, 1.0)
        } else {
            kind.default_intensity()
        };
        let event = WeatherEvent {
            kind,
            start: self.time,
            end: self.time + hours * SECONDS_PER_HOUR,
            intensity,
            wind: wind(&mut rng, kind),
            forced: true,
        };
        self.prev = event;
        self.current = event;
    }

    /// Dev: clear sky now (keeps the ground state).
    pub fn clear(&mut self) {
        self.set_weather(WeatherKind::Clear, 0.05);
    }

    /// Dev: snow lying on the ground (cm, clamped to 0..[`MAX_SNOW_DEPTH_CM`]).
    pub fn set_snow_depth_cm(&mut self, depth: f32) {
        self.snow_depth_cm = if depth.is_finite() {
            depth.clamp(0.0, MAX_SNOW_DEPTH_CM)
        } else {
            0.0
        };
    }

    /// Dev: ground wetness (0..1).
    pub fn set_wetness(&mut self, wetness: f32) {
        self.wetness = if wetness.is_finite() {
            wetness.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// The next `hours` whole hours (1 h apart, starting one hour from
    /// now). Simulates a copy of the state, so it is exactly what will
    /// happen unless the dev API or a calendar jump intervenes.
    pub fn forecast_hours(&self, clock: &GameClock, hours: u32) -> Vec<HourForecast> {
        let off = calendar_offset(clock);
        let mut w = self.clone();
        let t0 = self.time.max(clock.elapsed_game_seconds());
        (1..=hours)
            .map(|i| {
                let t = t0 + i as f64 * SECONDS_PER_HOUR;
                w.advance_to(t, off);
                HourForecast {
                    date: GameDate::from_seconds(t + off),
                    sample: w.sample_at(t, off),
                }
            })
            .collect()
    }

    /// Today (the rest of it) and the following days, `days` in all.
    pub fn forecast_days(&self, clock: &GameClock, days: u32) -> Vec<DayForecast> {
        let off = calendar_offset(clock);
        let mut w = self.clone();
        let now = self.time.max(clock.elapsed_game_seconds());
        let now_cal = now + off;
        let today = (now_cal / SECONDS_PER_DAY).floor();
        let mut out = Vec::new();
        for d in 0..days as u64 {
            let day_start = (today + d as f64) * SECONDS_PER_DAY;
            let mut first = true;
            let mut f = DayForecast {
                date: GameDate::from_seconds(day_start),
                kind: WeatherKind::Clear,
                temp_min_c: f32::MAX,
                temp_max_c: f32::MIN,
                rain_hours: 0,
                snow_hours: 0,
                snow_depth_cm: 0.0,
            };
            let mut counts = [0u32; 5];
            for h in 0..24 {
                let cal = day_start + h as f64 * SECONDS_PER_HOUR + 1800.0;
                if cal < now_cal {
                    continue;
                }
                let t = cal - off;
                w.advance_to(t, off);
                let s = w.sample_at(t, off);
                first = false;
                f.temp_min_c = f.temp_min_c.min(s.temperature_c);
                f.temp_max_c = f.temp_max_c.max(s.temperature_c);
                if s.rain > 0.05 {
                    f.rain_hours += 1;
                }
                if s.snow > 0.05 {
                    f.snow_hours += 1;
                }
                counts[s.kind.index()] += 1;
                f.snow_depth_cm = s.snow_depth_cm;
            }
            if first {
                // Nothing left of today (should not happen: the last
                // half-hour sample is at 23:30).
                let s = w.sample_at(now, off);
                f.temp_min_c = s.temperature_c;
                f.temp_max_c = s.temperature_c;
                f.kind = s.kind;
                f.snow_depth_cm = s.snow_depth_cm;
            } else {
                let total: u32 = counts.iter().sum();
                f.kind = if f.snow_hours >= 2 {
                    WeatherKind::Snow
                } else if counts[WeatherKind::Storm.index()] >= 1 {
                    WeatherKind::Storm
                } else if f.rain_hours >= 2 {
                    WeatherKind::Rain
                } else if counts[WeatherKind::Cloudy.index()] * 2 >= total {
                    WeatherKind::Cloudy
                } else {
                    WeatherKind::Clear
                };
            }
            out.push(f);
        }
        out
    }

    /// Advances to elapsed time `target` (`off` = [`calendar_offset`]).
    fn advance_to(&mut self, target: f64, off: f64) {
        if !target.is_finite() {
            return;
        }
        if target < self.time {
            // The clock went back (an older clock with a newer weather
            // file): shift the chain onto the new timeline.
            let shift = target - self.time;
            self.time = target;
            for e in [&mut self.prev, &mut self.current] {
                e.start += shift;
                e.end += shift;
            }
            return;
        }
        if target - self.time > MAX_INTEGRATED_SECONDS {
            // A skip of years: restart the chain near the target instead of
            // integrating every step.
            let shift = target - MAX_INTEGRATED_SECONDS * 0.25 - self.time;
            self.time += shift;
            for e in [&mut self.prev, &mut self.current] {
                e.start += shift;
                e.end += shift;
            }
        }
        while self.time < target {
            if self.time >= self.current.end {
                self.roll(off);
                continue;
            }
            let step = (target - self.time)
                .min(MAX_STEP_SECONDS)
                .min(self.current.end - self.time);
            self.integrate(step, off);
            self.time += step;
        }
    }

    fn roll(&mut self, off: f64) {
        if self.locked {
            self.current.end = self.time + FORCED_HOURS * SECONDS_PER_HOUR;
            return;
        }
        let start = self.current.end;
        let next = roll_event(
            self.seed,
            self.next_index,
            self.current.kind,
            start,
            start + off,
        );
        self.next_index += 1;
        self.prev = self.current;
        self.current = next;
    }

    /// Ground state over `[time, time + dt]`, sampled at the middle.
    fn integrate(&mut self, dt: f64, off: f64) {
        let mid = self.time + dt * 0.5;
        let s = self.sample_at(mid, off);
        let h = (dt / SECONDS_PER_HOUR) as f32;
        let hour = (mid + off).rem_euclid(SECONDS_PER_DAY) / SECONDS_PER_HOUR;
        let elev = sun_position(hour).elevation;
        let sun = elev.max(0.0).sin() * (1.0 - 0.85 * s.cloud);
        let t = s.temperature_c;

        // Snow: builds on cold ground, melts with warmth, sun and rain.
        let accum = if t <= 1.5 { 1.8 } else { 0.4 } * s.snow * h;
        let mut melt = 0.0;
        if t > 0.0 {
            melt += (0.12 * t + 0.8 * s.rain) * h;
        }
        if t > -3.0 {
            melt += 0.5 * sun * h;
        }
        let before = self.snow_depth_cm;
        self.snow_depth_cm = (before + accum - melt).clamp(0.0, MAX_SNOW_DEPTH_CM);
        let melted = (before + accum - self.snow_depth_cm).max(0.0);

        // Wetness: rain and melt water in, sun / warmth / time out (not
        // while it rains; slowly under snow).
        let gain = 1.5 * s.rain * h + 0.15 * melted;
        let mut dry = (0.05 + 0.3 * sun + 0.01 * t.max(0.0)) * h;
        dry *= 1.0 - (s.rain * 5.0).min(1.0);
        if self.snow_depth_cm > 1.0 {
            dry *= 0.3;
        }
        self.wetness = (self.wetness + gain - dry).clamp(0.0, 1.0);
    }

    /// Sky at elapsed time `t` (pure: events + calendar), with the stored
    /// ground state.
    fn sample_at(&self, t: f64, off: f64) -> WeatherSample {
        let a = self.prev.profile();
        let b = self.current.profile();
        let r = smoothstep(0.0, RAMP_SECONDS, t - self.current.start) as f32;
        let lerp = |x: f32, y: f32| x + (y - x) * r;
        let cloud = lerp(a.cloud, b.cloud).clamp(0.0, 1.0);
        // Showers: precipitation breathes ±25 % over ~40 game minutes.
        let breathe = 0.75 + 0.25 * value_noise(self.seed ^ 0x5EED_5A1F, t / 2400.0);
        let precip = (lerp(a.precip, b.precip) * breathe).clamp(0.0, 1.0);
        let wind = [lerp(a.wind[0], b.wind[0]), lerp(a.wind[1], b.wind[1])];
        let temperature_c = temperature_at(self.seed, t + off, cloud) - 1.5 * precip;
        let forced = if r < 0.5 { a.forced } else { b.forced };
        let snow_share = if forced {
            lerp(a.snow_share, b.snow_share)
        } else if snow_months(GameDate::from_seconds(t + off).month) {
            smoothstep(
                RAIN_ALL_ABOVE_C as f64,
                SNOW_ALL_BELOW_C as f64,
                temperature_c as f64,
            ) as f32
        } else {
            0.0
        };
        let snow = precip * snow_share;
        let rain = precip - snow;
        let dominant = if r < 0.5 { self.prev } else { self.current };
        let kind = if precip > 0.05 {
            if snow > rain {
                WeatherKind::Snow
            } else if dominant.kind == WeatherKind::Storm {
                WeatherKind::Storm
            } else {
                WeatherKind::Rain
            }
        } else if cloud > 0.5 {
            WeatherKind::Cloudy
        } else {
            WeatherKind::Clear
        };
        WeatherSample {
            kind,
            cloud,
            rain,
            snow,
            wind,
            temperature_c,
            wetness: self.wetness,
            snow_depth_cm: self.snow_depth_cm,
        }
    }
}

/// Rolls event `index` starting at elapsed `start` (calendar `cal`).
fn roll_event(seed: u64, index: u64, prev: WeatherKind, start: f64, cal: f64) -> WeatherEvent {
    let mut rng = Rng::new(seed ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xE7E7);
    let month = GameDate::from_seconds(cal).month;
    let mut odds = month_odds(month);
    // Weather persists a little.
    odds[prev.index()] *= 1.6;
    let total: f32 = odds.iter().sum();
    let mut pick = rng.next_f32() * total;
    let mut kind = WeatherKind::Clear;
    for (k, w) in WeatherKind::ALL.into_iter().zip(odds) {
        if pick < w {
            kind = k;
            break;
        }
        pick -= w;
    }
    // Too warm to snow / cold enough that rain is snow (label only: the
    // split by temperature happens per sample).
    let temp = temperature_at(seed, cal + 1800.0, 0.9);
    if kind == WeatherKind::Snow && (temp > RAIN_ALL_ABOVE_C + 1.0 || !snow_months(month)) {
        kind = WeatherKind::Rain;
    } else if matches!(kind, WeatherKind::Rain | WeatherKind::Storm)
        && temp < SNOW_ALL_BELOW_C - 1.0
        && snow_months(month)
    {
        kind = WeatherKind::Snow;
    }
    let (d0, d1) = kind.duration_hours();
    let (i0, i1) = kind.intensity_range();
    let duration = rng.range(d0, d1) * SECONDS_PER_HOUR;
    let intensity = rng.range(i0 as f64, i1 as f64) as f32;
    WeatherEvent {
        kind,
        start,
        end: start + duration,
        intensity,
        wind: wind(&mut rng, kind),
        forced: false,
    }
}

/// Prevailing south-westerly (blowing toward the north-east) ± 70°.
fn wind(rng: &mut Rng, kind: WeatherKind) -> [f32; 2] {
    let (s0, s1) = kind.wind_range();
    let speed = rng.range(s0 as f64, s1 as f64) as f32;
    let bearing = (45.0 + rng.range(-70.0, 70.0)).to_radians() as f32;
    [bearing.sin() * speed, bearing.cos() * speed]
}

/// Air temperature (°C) at calendar seconds `cal` under `cloud` cover,
/// before precipitation cooling: seasonal curve + day / night swing (damped
/// by cloud) + a smooth per-day anomaly (±3 °C) from the seed.
pub fn temperature_at(seed: u64, cal: f64, cloud: f32) -> f32 {
    use std::f64::consts::TAU;
    let days = cal / SECONDS_PER_DAY;
    let hour = (days - days.floor()) * 24.0;
    let date = GameDate::from_seconds(cal);
    let year_frac =
        (date.day_of_year() as f64 - 1.0 + hour / 24.0) / voxel_time::DAYS_PER_YEAR as f64;
    // Coldest ≈ mid January, warmest ≈ mid July.
    let seasonal = 8.5 - 9.0 * (TAU * (year_frac - 0.04)).cos();
    let swing = 4.5 * (1.0 - 0.6 * cloud.clamp(0.0, 1.0) as f64);
    let diurnal = swing * (TAU * (hour - 15.0) / 24.0).cos();
    // Anomaly per day, keyed at noon and blended between noons.
    let x = days - 0.5;
    let d0 = x.floor();
    let f = smoothstep(0.0, 1.0, x - d0);
    let anomaly = |d: f64| (hash_unit(seed ^ 0x7E3A_0000, d as i64 as u64) * 2.0 - 1.0) * 3.0;
    let a = anomaly(d0) + (anomaly(d0 + 1.0) - anomaly(d0)) * f;
    (seasonal + diurnal + a) as f32
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 0..1 from a seed and a key.
fn hash_unit(seed: u64, key: u64) -> f64 {
    (splitmix(seed ^ splitmix(key)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth 1D value noise in 0..1.
fn value_noise(seed: u64, x: f64) -> f32 {
    let i = x.floor();
    let f = smoothstep(0.0, 1.0, x - i);
    let a = hash_unit(seed, i as i64 as u64);
    let b = hash_unit(seed, (i as i64 + 1) as u64);
    (a + (b - a) * f) as f32
}

/// Small deterministic RNG (SplitMix64).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(splitmix(seed))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        splitmix(self.0)
    }

    fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        lo + (hi - lo) * u
    }
}

#[cfg(test)]
mod tests;
