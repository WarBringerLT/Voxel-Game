//! Game time: calendar, clock speed, seasons and the sun.
//!
//! Pure Rust, no GPU. The contract other systems code against is
//! `docs/architecture/GAME_TIME.md`; this crate is its implementation.
//!
//! * Calendar: 12 months × **3 days** = 36-day year, 24 h days, years from
//!   [`EPOCH_YEAR`] (2026). Time is stored as game seconds since
//!   1 Jan 2026 00:00 ([`GameClock::seconds_since_epoch`]).
//! * Speed: one game day is **40 real minutes**. Daylight
//!   ([`SUNRISE_HOUR`] → [`SUNSET_HOUR`], 16 game hours) takes 25 real
//!   minutes; night (8 game hours) takes 15 real minutes. The rate is
//!   piecewise constant, see [`clock_rate`].
//! * Sun: [`sun_position`] maps the time of day to elevation and azimuth
//!   (fixed summer sun path at 52° N, so the 25/15 split never changes).
//! * New saves start on [`START_DATE`]: 1 Jun 2026, 08:00.

use std::fmt;

use serde::{Deserialize, Serialize};

/// First calendar year. Dates before 1 Jan of this year do not exist.
pub const EPOCH_YEAR: i32 = 2026;
pub const MONTHS_PER_YEAR: u32 = 12;
/// Days in every month (the calendar is compressed for farming pace).
pub const DAYS_PER_MONTH: u32 = 3;
pub const DAYS_PER_YEAR: u32 = MONTHS_PER_YEAR * DAYS_PER_MONTH;

pub const SECONDS_PER_MINUTE: f64 = 60.0;
pub const SECONDS_PER_HOUR: f64 = 3600.0;
pub const SECONDS_PER_DAY: f64 = 86_400.0;

/// Sun on the horizon in the morning (game hour). Daylight starts here.
pub const SUNRISE_HOUR: f64 = 5.0;
/// Sun on the horizon in the evening (game hour). Night starts here.
pub const SUNSET_HOUR: f64 = 21.0;
/// Solar noon, halfway between sunrise and sunset (13:00, like British
/// Summer Time).
pub const SOLAR_NOON_HOUR: f64 = (SUNRISE_HOUR + SUNSET_HOUR) * 0.5;

/// Real seconds for sunrise + day + sunset (05:00 → 21:00).
pub const REAL_SECONDS_DAYLIGHT: f64 = 25.0 * 60.0;
/// Real seconds for the night (21:00 → 05:00).
pub const REAL_SECONDS_NIGHT: f64 = 15.0 * 60.0;
/// Real seconds for one full game day (40 minutes).
pub const REAL_SECONDS_PER_DAY: f64 = REAL_SECONDS_DAYLIGHT + REAL_SECONDS_NIGHT;

/// Game seconds per real second during daylight (16 h / 25 min = 38.4).
pub const DAY_RATE: f64 = (SUNSET_HOUR - SUNRISE_HOUR) * SECONDS_PER_HOUR / REAL_SECONDS_DAYLIGHT;
/// Game seconds per real second at night (8 h / 15 min = 32).
pub const NIGHT_RATE: f64 =
    (24.0 - (SUNSET_HOUR - SUNRISE_HOUR)) * SECONDS_PER_HOUR / REAL_SECONDS_NIGHT;

/// Latitude of the farm for the sun path (English Midlands).
pub const LATITUDE_DEG: f64 = 52.0;
/// Fixed solar declination (summer). With [`LATITUDE_DEG`] this only shapes
/// the arc; sunrise / sunset are pinned to [`SUNRISE_HOUR`] /
/// [`SUNSET_HOUR`] all year.
pub const DECLINATION_DEG: f64 = 23.44;

/// Highest allowed [`GameClock::time_scale`].
pub const MAX_TIME_SCALE: f64 = 10_000.0;

/// Where new saves start: 1 June 2026, 08:00.
pub const START_DATE: GameDate = GameDate {
    year: 2026,
    month: 6,
    day: 1,
    hour: 8,
    minute: 0,
};

const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTH_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Short English month name (`"Jun"`) for month 1–12; `"?"` otherwise.
pub fn month_short_name(month: u8) -> &'static str {
    MONTH_SHORT
        .get((month as usize).wrapping_sub(1))
        .copied()
        .unwrap_or("?")
}

/// Full English month name (`"June"`) for month 1–12; `"?"` otherwise.
pub fn month_name(month: u8) -> &'static str {
    MONTH_LONG
        .get((month as usize).wrapping_sub(1))
        .copied()
        .unwrap_or("?")
}

/// Meteorological seasons (northern hemisphere).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Season {
    /// March – May.
    Spring,
    /// June – August.
    Summer,
    /// September – November.
    Autumn,
    /// December – February.
    Winter,
}

impl Season {
    pub const ALL: [Season; 4] = [
        Season::Spring,
        Season::Summer,
        Season::Autumn,
        Season::Winter,
    ];

    /// Season of month 1–12 (out-of-range months wrap).
    pub fn from_month(month: u8) -> Self {
        match (month as u32 + 11) % 12 + 1 {
            3..=5 => Season::Spring,
            6..=8 => Season::Summer,
            9..=11 => Season::Autumn,
            _ => Season::Winter,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Spring => "Spring",
            Season::Summer => "Summer",
            Season::Autumn => "Autumn",
            Season::Winter => "Winter",
        }
    }
}

impl fmt::Display for Season {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Why a date or time was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeError {
    /// Year before [`EPOCH_YEAR`] or absurdly far ahead.
    Year(i32),
    /// Month outside 1–12.
    Month(u8),
    /// Day outside 1–[`DAYS_PER_MONTH`].
    Day(u8),
    /// Hour outside 0–23.
    Hour(u8),
    /// Minute outside 0–59.
    Minute(u8),
    /// Text that is not `YYYY-MM-DD` / `HH:MM`.
    Parse(String),
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimeError::Year(y) => write!(f, "year {y} is outside {EPOCH_YEAR}–{MAX_YEAR}"),
            TimeError::Month(m) => write!(f, "month {m} is outside 1–12"),
            TimeError::Day(d) => write!(f, "day {d} is outside 1–{DAYS_PER_MONTH}"),
            TimeError::Hour(h) => write!(f, "hour {h} is outside 0–23"),
            TimeError::Minute(m) => write!(f, "minute {m} is outside 0–59"),
            TimeError::Parse(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for TimeError {}

/// Keeps f64 seconds exact to well under a millisecond.
const MAX_YEAR: i32 = 100_000;

/// A calendar date and time of day (minute precision).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GameDate {
    /// 2026 or later.
    pub year: i32,
    /// 1–12.
    pub month: u8,
    /// 1–3.
    pub day: u8,
    /// 0–23.
    pub hour: u8,
    /// 0–59.
    pub minute: u8,
}

impl GameDate {
    /// Checked constructor.
    pub fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> Result<Self, TimeError> {
        let date = Self {
            year,
            month,
            day,
            hour,
            minute,
        };
        date.validate()?;
        Ok(date)
    }

    pub fn validate(&self) -> Result<(), TimeError> {
        if !(EPOCH_YEAR..=MAX_YEAR).contains(&self.year) {
            return Err(TimeError::Year(self.year));
        }
        if !(1..=12).contains(&self.month) {
            return Err(TimeError::Month(self.month));
        }
        if !(1..=DAYS_PER_MONTH as u8).contains(&self.day) {
            return Err(TimeError::Day(self.day));
        }
        if self.hour > 23 {
            return Err(TimeError::Hour(self.hour));
        }
        if self.minute > 59 {
            return Err(TimeError::Minute(self.minute));
        }
        Ok(())
    }

    pub fn season(&self) -> Season {
        Season::from_month(self.month)
    }

    /// 1–36.
    pub fn day_of_year(&self) -> u32 {
        (self.month as u32 - 1) * DAYS_PER_MONTH + self.day as u32
    }

    /// Short month name, e.g. `"Jun"`.
    pub fn month_short(&self) -> &'static str {
        month_short_name(self.month)
    }

    /// `"1 Jun 2026"`.
    pub fn date_label(&self) -> String {
        format!("{} {} {}", self.day, self.month_short(), self.year)
    }

    /// `"08:00"`.
    pub fn time_label(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// Game seconds since 1 Jan [`EPOCH_YEAR`] 00:00. Call on a valid date.
    pub fn seconds_since_epoch(&self) -> f64 {
        let days = (self.year - EPOCH_YEAR) as f64 * DAYS_PER_YEAR as f64
            + (self.day_of_year() - 1) as f64;
        days * SECONDS_PER_DAY
            + self.hour as f64 * SECONDS_PER_HOUR
            + self.minute as f64 * SECONDS_PER_MINUTE
    }

    /// The date at `seconds` since the epoch (negative clamps to the epoch).
    pub fn from_seconds(seconds: f64) -> Self {
        // A 0.1 ms nudge keeps float drift from 60 Hz steps (…59.99997 s)
        // from showing the previous minute.
        let total = if seconds.is_finite() {
            (seconds.max(0.0) + 1e-4).floor() as i64
        } else {
            0
        };
        let day_index = total / SECONDS_PER_DAY as i64;
        let in_day = total % SECONDS_PER_DAY as i64;
        let year = EPOCH_YEAR as i64 + day_index / DAYS_PER_YEAR as i64;
        let doy = (day_index % DAYS_PER_YEAR as i64) as u32;
        Self {
            year: year.min(i32::MAX as i64) as i32,
            month: (doy / DAYS_PER_MONTH + 1) as u8,
            day: (doy % DAYS_PER_MONTH + 1) as u8,
            hour: (in_day / 3600) as u8,
            minute: ((in_day % 3600) / 60) as u8,
        }
    }
}

impl fmt::Display for GameDate {
    /// `"1 Jun 2026 08:00"`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {} {:02}:{:02}",
            self.day,
            self.month_short(),
            self.year,
            self.hour,
            self.minute
        )
    }
}

/// Parses `YYYY-MM-DD` (day 1–3) into `(year, month, day)`.
pub fn parse_date(text: &str) -> Result<(i32, u8, u8), TimeError> {
    let bad = || TimeError::Parse(format!("expected YYYY-MM-DD (day 1–3), got {text:?}"));
    let mut parts = text.trim().split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    let year: i32 = y.parse().map_err(|_| bad())?;
    let month: u8 = m.parse().map_err(|_| bad())?;
    let day: u8 = d.parse().map_err(|_| bad())?;
    GameDate::new(year, month, day, 0, 0)?;
    Ok((year, month, day))
}

/// Parses `HH:MM` (24 h) into `(hour, minute)`.
pub fn parse_time(text: &str) -> Result<(u8, u8), TimeError> {
    let bad = || TimeError::Parse(format!("expected HH:MM (00:00–23:59), got {text:?}"));
    let (h, m) = text.trim().split_once(':').ok_or_else(bad)?;
    let hour: u8 = h.parse().map_err(|_| bad())?;
    let minute: u8 = m.parse().map_err(|_| bad())?;
    if hour > 23 {
        return Err(TimeError::Hour(hour));
    }
    if minute > 59 {
        return Err(TimeError::Minute(minute));
    }
    Ok((hour, minute))
}

/// `true` from [`SUNRISE_HOUR`] (inclusive) to [`SUNSET_HOUR`] (exclusive).
pub fn is_daylight_hour(hour_of_day: f64) -> bool {
    let h = hour_of_day.rem_euclid(24.0);
    (SUNRISE_HOUR..SUNSET_HOUR).contains(&h)
}

/// Game seconds per real second at `hour_of_day` (before `time_scale`):
/// [`DAY_RATE`] in daylight, [`NIGHT_RATE`] at night.
pub fn clock_rate(hour_of_day: f64) -> f64 {
    if is_daylight_hour(hour_of_day) {
        DAY_RATE
    } else {
        NIGHT_RATE
    }
}

/// Sun position for a time of day. Angles in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunPosition {
    /// Above the horizon is positive; negative at night.
    pub elevation: f32,
    /// Compass bearing: 0 north, π/2 east, π south, 3π/2 west.
    pub azimuth: f32,
}

impl SunPosition {
    /// Unit vector **toward** the sun in world axes (+X east, +Y up,
    /// +Z north; D28).
    pub fn direction(&self) -> [f32; 3] {
        let (se, ce) = self.elevation.sin_cos();
        let (sa, ca) = self.azimuth.sin_cos();
        [sa * ce, se, ca * ce]
    }

    pub fn elevation_degrees(&self) -> f32 {
        self.elevation.to_degrees()
    }

    pub fn azimuth_degrees(&self) -> f32 {
        self.azimuth.to_degrees()
    }

    pub fn is_up(&self) -> bool {
        self.elevation > 0.0
    }
}

fn sunset_hour_angle() -> f64 {
    let lat = LATITUDE_DEG.to_radians();
    let dec = DECLINATION_DEG.to_radians();
    (-lat.tan() * dec.tan()).clamp(-1.0, 1.0).acos()
}

/// Sun elevation / azimuth at `hour_of_day` (0–24, wraps).
///
/// The sun runs on a fixed summer arc at [`LATITUDE_DEG`]. Game time maps
/// to the solar hour angle piecewise so the sun touches the horizon
/// exactly at [`SUNRISE_HOUR`] and [`SUNSET_HOUR`]: daylight sweeps the
/// above-horizon part of the arc, night sweeps the rest. Peak ≈ 61° at
/// [`SOLAR_NOON_HOUR`], lowest ≈ −15° at 01:00 (due north).
pub fn sun_position(hour_of_day: f64) -> SunPosition {
    let h = hour_of_day.rem_euclid(24.0);
    let h0 = sunset_hour_angle();
    let half_day = (SUNSET_HOUR - SUNRISE_HOUR) * 0.5;
    let night = 24.0 - (SUNSET_HOUR - SUNRISE_HOUR);
    let hour_angle = if is_daylight_hour(h) {
        (h - SOLAR_NOON_HOUR) / half_day * h0
    } else {
        let since_sunset = if h >= SUNSET_HOUR {
            h - SUNSET_HOUR
        } else {
            h + 24.0 - SUNSET_HOUR
        };
        h0 + since_sunset / night * (std::f64::consts::TAU - 2.0 * h0)
    };
    let lat = LATITUDE_DEG.to_radians();
    let dec = DECLINATION_DEG.to_radians();
    let sin_e = lat.sin() * dec.sin() + lat.cos() * dec.cos() * hour_angle.cos();
    let elevation = sin_e.clamp(-1.0, 1.0).asin();
    let azimuth = (hour_angle
        .sin()
        .atan2(hour_angle.cos() * lat.sin() - dec.tan() * lat.cos())
        + std::f64::consts::PI)
        .rem_euclid(std::f64::consts::TAU);
    SunPosition {
        elevation: elevation as f32,
        azimuth: azimuth as f32,
    }
}

fn unit_scale() -> f64 {
    1.0
}

/// The game clock. One per save; the sim owns it and advances it each tick.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GameClock {
    /// Game seconds since 1 Jan [`EPOCH_YEAR`] 00:00.
    seconds: f64,
    /// Monotonic game seconds this save has run ([`advance`](Self::advance)
    /// and the `add_*` helpers; jumps by `set_*` do not count).
    #[serde(default)]
    elapsed: f64,
    /// Multiplier on the clock speed (test / dev only, never saved).
    #[serde(skip, default = "unit_scale")]
    time_scale: f64,
    /// Frozen clock (dev only, never saved).
    #[serde(skip)]
    paused: bool,
}

impl Default for GameClock {
    /// A new save: [`START_DATE`].
    fn default() -> Self {
        Self::at(START_DATE)
    }
}

impl GameClock {
    /// A clock at `date` (invalid fields are clamped into range).
    pub fn at(date: GameDate) -> Self {
        let d = GameDate {
            year: date.year.clamp(EPOCH_YEAR, MAX_YEAR),
            month: date.month.clamp(1, 12),
            day: date.day.clamp(1, DAYS_PER_MONTH as u8),
            hour: date.hour.min(23),
            minute: date.minute.min(59),
        };
        Self {
            seconds: d.seconds_since_epoch(),
            elapsed: 0.0,
            time_scale: 1.0,
            paused: false,
        }
    }

    /// Repairs values from a hand-edited or corrupt save (NaN, negative).
    pub fn sanitized(mut self) -> Self {
        let max = (MAX_YEAR - EPOCH_YEAR) as f64 * DAYS_PER_YEAR as f64 * SECONDS_PER_DAY;
        self.seconds = if self.seconds.is_finite() {
            self.seconds.clamp(0.0, max)
        } else {
            START_DATE.seconds_since_epoch()
        };
        if !self.elapsed.is_finite() || self.elapsed < 0.0 {
            self.elapsed = 0.0;
        }
        if !self.time_scale.is_finite() {
            self.time_scale = 1.0;
        }
        self.time_scale = self.time_scale.clamp(0.0, MAX_TIME_SCALE);
        self
    }

    /// Game seconds since 1 Jan [`EPOCH_YEAR`] 00:00.
    pub fn seconds_since_epoch(&self) -> f64 {
        self.seconds
    }

    /// Advances by `real_dt` real seconds at the piecewise day / night rate,
    /// times [`time_scale`](Self::time_scale). Returns the game seconds
    /// added (0 while paused). Splits exactly at sunrise / sunset, so the
    /// result does not depend on the step size.
    pub fn advance(&mut self, real_dt: f64) -> f64 {
        if self.paused || !real_dt.is_finite() || real_dt <= 0.0 || self.time_scale <= 0.0 {
            return 0.0;
        }
        let start = self.seconds;
        let mut real = real_dt * self.time_scale;
        let mut t = self.seconds;
        // Whole 40-minute days first (fast at a high time scale).
        let whole = (real / REAL_SECONDS_PER_DAY).floor();
        if whole >= 1.0 {
            t += whole * SECONDS_PER_DAY;
            real -= whole * REAL_SECONDS_PER_DAY;
        }
        // At most three sunrise / sunset crossings remain.
        for _ in 0..8 {
            if real <= 0.0 {
                break;
            }
            let day_start = (t / SECONDS_PER_DAY).floor() * SECONDS_PER_DAY;
            let tod = t - day_start;
            let rise = SUNRISE_HOUR * SECONDS_PER_HOUR;
            let set = SUNSET_HOUR * SECONDS_PER_HOUR;
            let (rate, boundary) = if tod < rise {
                (NIGHT_RATE, rise)
            } else if tod < set {
                (DAY_RATE, set)
            } else {
                (NIGHT_RATE, SECONDS_PER_DAY + rise)
            };
            let real_to_boundary = (boundary - tod) / rate;
            if real < real_to_boundary {
                t += real * rate;
                real = 0.0;
            } else {
                t = day_start + boundary;
                real -= real_to_boundary;
            }
        }
        self.seconds = t;
        let added = t - start;
        self.elapsed += added;
        added
    }

    /// Current game seconds per real second, including `time_scale` and
    /// pause.
    pub fn current_rate(&self) -> f64 {
        if self.paused {
            0.0
        } else {
            clock_rate(self.hour_of_day()) * self.time_scale
        }
    }

    pub fn date(&self) -> GameDate {
        GameDate::from_seconds(self.seconds)
    }

    pub fn year(&self) -> i32 {
        self.date().year
    }

    /// Fractional hour of the day, 0 ≤ h < 24.
    pub fn hour_of_day(&self) -> f64 {
        self.seconds.rem_euclid(SECONDS_PER_DAY) / SECONDS_PER_HOUR
    }

    /// 1–36.
    pub fn day_of_year(&self) -> u32 {
        self.date().day_of_year()
    }

    pub fn season(&self) -> Season {
        self.date().season()
    }

    /// Whole calendar days since 1 Jan [`EPOCH_YEAR`] (1 Jun 2026 is 15).
    pub fn days_since_epoch(&self) -> u64 {
        (self.seconds / SECONDS_PER_DAY).floor().max(0.0) as u64
    }

    /// Whole calendar months since Jan [`EPOCH_YEAR`] (Jun 2026 is 5).
    pub fn months_elapsed(&self) -> u64 {
        self.days_since_epoch() / DAYS_PER_MONTH as u64
    }

    /// Monotonic game days this save has run (fractional). Growth, wear
    /// and other "time passing" logic should use this: it never goes
    /// backwards, and calendar jumps (`set_date_time`) do not count.
    pub fn game_days_elapsed(&self) -> f64 {
        self.elapsed / SECONDS_PER_DAY
    }

    /// Monotonic game seconds this save has run (see
    /// [`game_days_elapsed`](Self::game_days_elapsed)).
    pub fn elapsed_game_seconds(&self) -> f64 {
        self.elapsed
    }

    pub fn time_scale(&self) -> f64 {
        self.time_scale
    }

    /// Multiplier on clock speed (0 freezes; clamped to
    /// [`MAX_TIME_SCALE`]). Not saved.
    pub fn set_time_scale(&mut self, scale: f64) {
        self.time_scale = if scale.is_finite() {
            scale.clamp(0.0, MAX_TIME_SCALE)
        } else {
            1.0
        };
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Freezes the clock (not saved).
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Jumps to `date`. Does not change [`game_days_elapsed`](Self::game_days_elapsed).
    pub fn set_date_time(&mut self, date: GameDate) -> Result<(), TimeError> {
        date.validate()?;
        self.seconds = date.seconds_since_epoch();
        Ok(())
    }

    /// Keeps the date, sets the time of day. Does not change elapsed time.
    pub fn set_time_of_day(&mut self, hour: u8, minute: u8) -> Result<(), TimeError> {
        let d = self.date();
        self.set_date_time(GameDate { hour, minute, ..d })
    }

    /// Keeps the time of day, sets the date. Does not change elapsed time.
    pub fn set_date(&mut self, year: i32, month: u8, day: u8) -> Result<(), TimeError> {
        let d = self.date();
        self.set_date_time(GameDate {
            year,
            month,
            day,
            ..d
        })
    }

    fn add_seconds(&mut self, seconds: f64) {
        self.seconds += seconds;
        self.elapsed += seconds;
    }

    /// Skips forward (counts as elapsed time, e.g. sleeping).
    pub fn add_minutes(&mut self, minutes: u32) {
        self.add_seconds(minutes as f64 * SECONDS_PER_MINUTE);
    }

    /// Skips forward (counts as elapsed time).
    pub fn add_hours(&mut self, hours: u32) {
        self.add_seconds(hours as f64 * SECONDS_PER_HOUR);
    }

    /// Skips forward (counts as elapsed time).
    pub fn add_days(&mut self, days: u32) {
        self.add_seconds(days as f64 * SECONDS_PER_DAY);
    }

    /// Skips forward whole months (3 days each; counts as elapsed time).
    pub fn add_months(&mut self, months: u32) {
        self.add_days(months.saturating_mul(DAYS_PER_MONTH));
    }

    /// Sun for the current time of day.
    pub fn sun(&self) -> SunPosition {
        sun_position(self.hour_of_day())
    }

    /// Between sunrise and sunset.
    pub fn is_daylight(&self) -> bool {
        is_daylight_hour(self.hour_of_day())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-6;

    fn date(y: i32, mo: u8, d: u8, h: u8, mi: u8) -> GameDate {
        GameDate::new(y, mo, d, h, mi).unwrap()
    }

    #[test]
    fn new_save_starts_1_june_2026_0800() {
        let c = GameClock::default();
        assert_eq!(c.date(), date(2026, 6, 1, 8, 0));
        assert_eq!(c.season(), Season::Summer);
        assert_eq!(c.day_of_year(), 16);
        assert_eq!(c.months_elapsed(), 5);
        assert_eq!(c.game_days_elapsed(), 0.0);
        assert_eq!(c.date().to_string(), "1 Jun 2026 08:00");
    }

    #[test]
    fn rates_match_the_25_15_split() {
        assert!((DAY_RATE - 38.4).abs() < EPS);
        assert!((NIGHT_RATE - 32.0).abs() < EPS);
        assert!((REAL_SECONDS_PER_DAY - 2400.0).abs() < EPS);
    }

    #[test]
    fn one_game_day_is_exactly_40_real_minutes() {
        // In 60 Hz sim steps from the start time…
        let mut c = GameClock::default();
        let start = c.seconds_since_epoch();
        let dt = 1.0 / 60.0;
        for _ in 0..(40 * 60 * 60) {
            c.advance(dt);
        }
        assert!((c.seconds_since_epoch() - start - SECONDS_PER_DAY).abs() < 1e-3);
        assert_eq!(c.date(), date(2026, 6, 2, 8, 0));
        assert!((c.game_days_elapsed() - 1.0).abs() < 1e-7);
        // …and in one call, from any time of day.
        for h in [0u8, 4, 5, 12, 20, 21, 23] {
            let mut c = GameClock::at(date(2026, 6, 1, h, 30));
            let s0 = c.seconds_since_epoch();
            let added = c.advance(REAL_SECONDS_PER_DAY);
            assert!((added - SECONDS_PER_DAY).abs() < EPS, "from {h}:30");
            assert!((c.seconds_since_epoch() - s0 - SECONDS_PER_DAY).abs() < EPS);
        }
    }

    #[test]
    fn daylight_is_25_minutes_and_night_15() {
        let mut c = GameClock::at(date(2026, 6, 1, 5, 0));
        c.advance(REAL_SECONDS_DAYLIGHT);
        assert_eq!(c.date(), date(2026, 6, 1, 21, 0));
        c.advance(REAL_SECONDS_NIGHT);
        assert_eq!(c.date(), date(2026, 6, 2, 5, 0));
        // Just short of sunset is still daylight.
        let mut c = GameClock::at(date(2026, 6, 1, 5, 0));
        c.advance(REAL_SECONDS_DAYLIGHT - 1.0);
        assert!(c.is_daylight());
        assert_eq!(c.current_rate(), DAY_RATE);
        c.advance(2.0);
        assert!(!c.is_daylight());
        assert_eq!(c.current_rate(), NIGHT_RATE);
        // One real second across sunset: part at each rate.
        let s = date(2026, 6, 1, 21, 0).seconds_since_epoch();
        let mut d = GameClock::at(date(2026, 6, 1, 21, 0));
        d.seconds -= 0.5 * DAY_RATE;
        let added = d.advance(1.0);
        assert!((added - (0.5 * DAY_RATE + 0.5 * NIGHT_RATE)).abs() < EPS);
        assert!((d.seconds_since_epoch() - (s + 0.5 * NIGHT_RATE)).abs() < EPS);
    }

    #[test]
    fn month_rolls_over_after_three_days() {
        let mut c = GameClock::at(date(2026, 6, 3, 23, 59));
        c.add_minutes(1);
        assert_eq!(c.date(), date(2026, 7, 1, 0, 0));
        assert_eq!(c.months_elapsed(), 6);
        let mut c = GameClock::at(date(2026, 6, 1, 8, 0));
        c.add_days(3);
        assert_eq!(c.date(), date(2026, 7, 1, 8, 0));
        // Aug → Sep changes the season.
        let mut c = GameClock::at(date(2026, 8, 3, 12, 0));
        assert_eq!(c.season(), Season::Summer);
        c.add_days(1);
        assert_eq!(c.date(), date(2026, 9, 1, 12, 0));
        assert_eq!(c.season(), Season::Autumn);
    }

    #[test]
    fn year_rolls_over_after_36_days() {
        let mut c = GameClock::at(date(2026, 12, 3, 23, 59));
        assert_eq!(c.day_of_year(), 36);
        c.add_minutes(1);
        assert_eq!(c.date(), date(2027, 1, 1, 0, 0));
        assert_eq!(c.day_of_year(), 1);
        assert_eq!(c.season(), Season::Winter);
        assert_eq!(c.months_elapsed(), 12);
        let mut c = GameClock::default();
        c.add_months(12);
        assert_eq!(c.date(), date(2027, 6, 1, 8, 0));
        assert!((c.game_days_elapsed() - 36.0).abs() < EPS);
        // Advancing through a full game year takes 36 × 40 real minutes.
        let mut c = GameClock::default();
        c.advance(36.0 * REAL_SECONDS_PER_DAY);
        assert_eq!(c.date(), date(2027, 6, 1, 8, 0));
    }

    #[test]
    fn set_and_add_date_time() {
        let mut c = GameClock::default();
        c.set_date_time(date(2030, 2, 2, 19, 30)).unwrap();
        assert_eq!(c.date(), date(2030, 2, 2, 19, 30));
        assert_eq!(c.season(), Season::Winter);
        // Jumps do not count as elapsed time.
        assert_eq!(c.game_days_elapsed(), 0.0);
        c.set_time_of_day(6, 15).unwrap();
        assert_eq!(c.date(), date(2030, 2, 2, 6, 15));
        c.set_date(2026, 4, 3).unwrap();
        assert_eq!(c.date(), date(2026, 4, 3, 6, 15));
        assert_eq!(c.season(), Season::Spring);
        c.add_hours(20);
        assert_eq!(c.date(), date(2026, 5, 1, 2, 15));
        assert!((c.elapsed_game_seconds() - 20.0 * 3600.0).abs() < EPS);
        // Invalid input is refused and leaves the clock alone.
        let before = c;
        assert_eq!(c.set_date(2026, 4, 4), Err(TimeError::Day(4)));
        assert_eq!(c.set_date(2025, 4, 1), Err(TimeError::Year(2025)));
        assert_eq!(c.set_date(2026, 13, 1), Err(TimeError::Month(13)));
        assert_eq!(c.set_time_of_day(24, 0), Err(TimeError::Hour(24)));
        assert_eq!(c, before);
    }

    #[test]
    fn parse_launch_arg_formats() {
        assert_eq!(parse_date("2026-06-01"), Ok((2026, 6, 1)));
        assert_eq!(parse_date("2027-12-3"), Ok((2027, 12, 3)));
        assert!(parse_date("2026-06-04").is_err());
        assert!(parse_date("2026-06").is_err());
        assert!(parse_date("2025-06-01").is_err());
        assert_eq!(parse_time("19:30"), Ok((19, 30)));
        assert_eq!(parse_time("2:05"), Ok((2, 5)));
        assert!(parse_time("24:00").is_err());
        assert!(parse_time("1930").is_err());
    }

    #[test]
    fn time_scale_and_pause() {
        let mut c = GameClock::at(date(2026, 6, 1, 8, 0));
        c.set_time_scale(10.0);
        c.advance(60.0);
        // 600 real-equivalent seconds of daylight = 6.4 game hours.
        assert_eq!(c.date(), date(2026, 6, 1, 14, 24));
        c.set_paused(true);
        assert_eq!(c.advance(100.0), 0.0);
        assert_eq!(c.current_rate(), 0.0);
        c.set_paused(false);
        c.set_time_scale(0.0);
        assert_eq!(c.advance(100.0), 0.0);
        c.set_time_scale(f64::NAN);
        assert_eq!(c.time_scale(), 1.0);
    }

    #[test]
    fn seasons_by_month() {
        let expect = [
            Season::Winter,
            Season::Winter,
            Season::Spring,
            Season::Spring,
            Season::Spring,
            Season::Summer,
            Season::Summer,
            Season::Summer,
            Season::Autumn,
            Season::Autumn,
            Season::Autumn,
            Season::Winter,
        ];
        for (i, s) in expect.iter().enumerate() {
            assert_eq!(Season::from_month(i as u8 + 1), *s, "month {}", i + 1);
        }
        assert_eq!(month_short_name(6), "Jun");
        assert_eq!(month_name(12), "December");
    }

    #[test]
    fn sun_is_below_horizon_at_night_and_highest_near_noon() {
        let rise = sun_position(SUNRISE_HOUR);
        let set = sun_position(SUNSET_HOUR);
        assert!(rise.elevation_degrees().abs() < 0.01);
        assert!(set.elevation_degrees().abs() < 0.01);
        let mut best = (0.0, f32::MIN);
        for minute in 0..(24 * 60) {
            let h = minute as f64 / 60.0;
            let sun = sun_position(h);
            if is_daylight_hour(h) && h > SUNRISE_HOUR + 0.01 {
                assert!(sun.elevation > 0.0, "{h} should be day");
            }
            if !is_daylight_hour(h) && (h - SUNSET_HOUR).abs() > 0.01 {
                assert!(sun.elevation < 0.0, "{h} should be night");
            }
            if sun.elevation > best.1 {
                best = (h, sun.elevation);
            }
        }
        assert!(
            (best.0 - SOLAR_NOON_HOUR).abs() < 0.05,
            "peak at {}",
            best.0
        );
        let peak = best.1.to_degrees();
        assert!((60.0..63.0).contains(&peak), "peak {peak}");
        // Noon by the clock is within a few degrees of the peak.
        assert!(peak - sun_position(12.0).elevation_degrees() < 4.0);
        // Due south at solar noon, east-ish in the morning, west-ish in the
        // evening, north at the bottom of the night.
        assert!((sun_position(SOLAR_NOON_HOUR).azimuth_degrees() - 180.0).abs() < 0.1);
        let morning = sun_position(8.0).azimuth_degrees();
        let evening = sun_position(19.5).azimuth_degrees();
        assert!((60.0..120.0).contains(&morning), "08:00 az {morning}");
        assert!((260.0..300.0).contains(&evening), "19:30 az {evening}");
        let midnight = sun_position(1.0);
        assert!(midnight.elevation_degrees() < -14.0);
        assert!(midnight.azimuth_degrees() < 1.0 || midnight.azimuth_degrees() > 359.0);
        // Direction is a unit vector with y = sin(elevation).
        let d = sun_position(10.0).direction();
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-5);
        assert!(d[0] > 0.0, "morning sun is in the east (+X)");
    }

    #[test]
    fn serde_round_trip_skips_test_only_fields() {
        let mut c = GameClock::at(date(2027, 3, 2, 17, 45));
        c.advance(100.0);
        c.set_time_scale(50.0);
        c.set_paused(true);
        let json = serde_json::to_string(&c).unwrap();
        assert!(!json.contains("time_scale") && !json.contains("paused"));
        let back: GameClock = serde_json::from_str(&json).unwrap();
        assert_eq!(back.seconds_since_epoch(), c.seconds_since_epoch());
        assert_eq!(back.game_days_elapsed(), c.game_days_elapsed());
        assert_eq!(back.time_scale(), 1.0);
        assert!(!back.is_paused());
        // Old / hand-written files without `elapsed` still load.
        let old: GameClock = serde_json::from_str("{\"seconds\": 1296000.0}").unwrap();
        assert_eq!(old.date(), date(2026, 6, 1, 0, 0));
        let bad = GameClock::at(START_DATE);
        let mut broken = bad;
        broken.seconds = f64::NAN;
        broken.elapsed = -5.0;
        let fixed = broken.sanitized();
        assert_eq!(fixed.date(), START_DATE);
        assert_eq!(fixed.game_days_elapsed(), 0.0);
    }
}
