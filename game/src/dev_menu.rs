//! F8 developer menu: time and date, vehicles, teleport, money and debug
//! toggles, and weather controls.
//!
//! Contract and controls: `docs/ux/DEV_MENU.md`. The menu is in every build
//! but opens only on its own key (**F8**, `BindAction::DevMenu`, rebindable
//! on Settings → Controls) or the `--dev-menu` / `--ui-screen dev-menu`
//! launch arguments. Opening it frees the mouse like the map; the world and
//! the game clock keep running unless "Pause time" is on.
//!
//! Shape (easy to extend): each tab is a list of [`DevRow`]s, each row a
//! label plus [`DevButton`]s that carry a [`DevAction`]. Rows are rebuilt
//! from the play session every tick while the menu is open
//! ([`build_rows`]); [`layout`] places them (shared by drawing and mouse
//! hits); [`apply`] performs an action and returns the status line. To add
//! a control: add a `DevAction` variant, a button in the tab's row builder,
//! and its arm in `apply`.
//!
//! This is a child module of `session` so it can reach `WalkablePlay`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use voxel_bricks::{VOXEL_SIZE_M, VoxelPos};
use voxel_engine::app::StepContext;
use voxel_engine::input::{KeyCode, MouseButton};
use voxel_player::PlayerController;
use voxel_time::{GameClock, GameDate, TimeError};
use voxel_vehicle::{ImplementKind, TractorKind};
use voxel_weather::{Weather, WeatherKind};

use super::WalkablePlay;
use crate::profile::format_money;
use crate::settings::{BindAction, ControlBinds, GameSettings};
use crate::theme::{self, Icon};
use crate::ui_draw::UiDraw;

/// Opens the menu on this tab as soon as play starts (`--dev-menu`,
/// `--ui-screen dev-menu`, `--dev-tab`).
pub static DEV_MENU_START: OnceLock<DevTab> = OnceLock::new();
/// PPM path for a `--ui-screen dev-menu` capture (taken once play shows).
pub static DEV_MENU_CAPTURE: OnceLock<String> = OnceLock::new();

/// Cubes per metre (one cube is one inch).
const CUBES_PER_M: f32 = 1.0 / VOXEL_SIZE_M;
/// Spawn distance in front of the player on foot (≈ 7 m).
pub const SPAWN_AHEAD_M: f32 = 7.0;
/// Spawn distance in front of the tractor's rear axle while driving.
pub const SPAWN_AHEAD_DRIVING_M: f32 = 13.0;
/// Ground footprint sampled under a spawned machine: half width / half
/// length (cubes, ≈ 2.5 m × 5 m). Large enough for every tractor and
/// implement in the catalog folded for transport.
pub const FOOTPRINT_HALF_W: f32 = 100.0;
pub const FOOTPRINT_HALF_L: f32 = 200.0;
/// How far the ground search climbs or drops from the start height (cubes,
/// ≈ 15 m).
pub const GROUND_REACH: i32 = 600;

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DevTab {
    #[default]
    Time,
    Vehicles,
    Teleport,
    Misc,
    Weather,
}

impl DevTab {
    pub const ALL: [DevTab; 5] = [
        DevTab::Time,
        DevTab::Vehicles,
        DevTab::Teleport,
        DevTab::Misc,
        DevTab::Weather,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DevTab::Time => "Time & date",
            DevTab::Vehicles => "Vehicles",
            DevTab::Teleport => "Teleport",
            DevTab::Misc => "Money & misc",
            DevTab::Weather => "Weather",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            DevTab::Time => "time",
            DevTab::Vehicles => "vehicles",
            DevTab::Teleport => "teleport",
            DevTab::Misc => "misc",
            DevTab::Weather => "weather",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "money" => Some(DevTab::Misc),
            _ => Self::ALL.into_iter().find(|t| t.id() == id),
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }

    fn offset(self, by: isize) -> Self {
        let n = Self::ALL.len() as isize;
        Self::ALL[((self.index() as isize + by).rem_euclid(n)) as usize]
    }
}

/// Everything a dev-menu button can do.
#[derive(Debug, Clone, PartialEq)]
pub enum DevAction {
    // Time & date (all through the `GameClock` API).
    AddHours(u32),
    AddDays(u32),
    AddMonths(u32),
    /// Skip forward to the next `HH:00` (counts as elapsed time).
    SkipToHour(u8),
    /// Move the "Set time" draft.
    TimeStep {
        hours: i32,
        minutes: i32,
    },
    /// Jump to the draft time of day (calendar jump).
    ApplyTime,
    /// Move the "Set date" draft.
    DateStep {
        years: i32,
        months: i32,
        days: i32,
    },
    /// Jump to the draft date (calendar jump, keeps the time).
    ApplyDate,
    /// Reset both drafts to the clock now.
    DraftFromClock,
    TimeScale(f64),
    TogglePause,
    // Vehicles.
    SpawnTractor(TractorKind),
    SpawnImplement(ImplementKind),
    SpawnCombine,
    /// Row of `voxel_vehicle::HEADERS`.
    SpawnHeader(usize),
    RecoverTractor,
    BringImplement(usize),
    /// Sets every machine's condition to this percent.
    SetCondition(u8),
    DespawnSpawned,
    // Teleport.
    Teleport(TeleportTarget),
    CoordStep {
        dx_m: f32,
        dz_m: f32,
    },
    CoordFromPlayer,
    TeleportCoord,
    // Money & misc.
    AddMoney(i64),
    ToggleOverlay,
    ToggleLodTint,
    ToggleParticles,
    ToggleResidue,
    ResidueKind(u8),
    ResidueAmount(i8),
    ResidueRadius(i32),
    PaintResidue,
    ClearResidue,
    /// Weather tab; the id is defined by [`weather_rows`].
    Weather(u32),
    /// Host checkbox: let other players use this menu (off by default).
    AllowGuestDev(bool),
    /// Wire form of "Apply" for a guest: jump to this time of day (the
    /// draft lives in the guest's own menu).
    ApplyTimeOf {
        hour: u8,
        minute: u8,
    },
    /// Wire form of "Apply" for a guest: jump to this date.
    ApplyDateOf {
        year: i32,
        month: u8,
        day: u8,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DevButton {
    pub text: String,
    pub action: DevAction,
    /// Drawn highlighted (current speed, a toggle that is on).
    pub on: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowStyle {
    Heading,
    Info,
    Buttons,
    /// Boxed notice across the tab (`ok`: calm blue, else amber).
    Banner {
        ok: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct DevRow {
    pub label: String,
    pub style: RowStyle,
    pub buttons: Vec<DevButton>,
}

impl DevRow {
    pub fn heading(text: impl Into<String>) -> Self {
        Self {
            label: text.into(),
            style: RowStyle::Heading,
            buttons: Vec::new(),
        }
    }

    pub fn info(text: impl Into<String>) -> Self {
        Self {
            label: text.into(),
            style: RowStyle::Info,
            buttons: Vec::new(),
        }
    }

    pub fn buttons(label: impl Into<String>, buttons: Vec<DevButton>) -> Self {
        Self {
            label: label.into(),
            style: RowStyle::Buttons,
            buttons,
        }
    }
}

pub fn btn(text: impl Into<String>, action: DevAction) -> DevButton {
    DevButton {
        text: text.into(),
        action,
        on: false,
    }
}

fn toggle(text: impl Into<String>, action: DevAction, on: bool) -> DevButton {
    DevButton {
        text: text.into(),
        action,
        on,
    }
}

/// "Set time" / "Set date" values waiting for Apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeDraft {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl From<GameDate> for TimeDraft {
    fn from(d: GameDate) -> Self {
        Self {
            year: d.year,
            month: d.month,
            day: d.day,
            hour: d.hour,
            minute: d.minute,
        }
    }
}

impl Default for TimeDraft {
    fn default() -> Self {
        voxel_time::START_DATE.into()
    }
}

impl TimeDraft {
    /// Hours and minutes wrap around the day (23:59 + 1 min = 00:00).
    pub fn step_time(&mut self, hours: i32, minutes: i32) {
        let total = self.hour as i32 * 60 + self.minute as i32 + hours * 60 + minutes;
        let t = total.rem_euclid(24 * 60);
        self.hour = (t / 60) as u8;
        self.minute = (t % 60) as u8;
    }

    /// Day and month wrap inside their ranges; the year clamps to
    /// 2026–9999.
    pub fn step_date(&mut self, years: i32, months: i32, days: i32) {
        let dpm = voxel_time::DAYS_PER_MONTH as i32;
        self.day = ((self.day as i32 - 1 + days).rem_euclid(dpm) + 1) as u8;
        self.month = ((self.month as i32 - 1 + months).rem_euclid(12) + 1) as u8;
        self.year = (self.year + years).clamp(voxel_time::EPOCH_YEAR, 9999);
    }

    pub fn time_label(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn date_label(&self) -> String {
        format!(
            "{} {} {}",
            self.day,
            voxel_time::month_short_name(self.month),
            self.year
        )
    }
}

/// The clock operations the menu uses. `GameClock` implements it; tests use
/// a recorder to check which operation each button calls.
pub trait ClockOps {
    fn date(&self) -> GameDate;
    fn add_minutes(&mut self, minutes: u32);
    fn add_hours(&mut self, hours: u32);
    fn add_days(&mut self, days: u32);
    fn add_months(&mut self, months: u32);
    fn set_time_of_day(&mut self, hour: u8, minute: u8) -> Result<(), TimeError>;
    fn set_date(&mut self, year: i32, month: u8, day: u8) -> Result<(), TimeError>;
    fn time_scale(&self) -> f64;
    fn set_time_scale(&mut self, scale: f64);
    fn is_paused(&self) -> bool;
    fn set_paused(&mut self, paused: bool);
}

impl ClockOps for GameClock {
    fn date(&self) -> GameDate {
        GameClock::date(self)
    }
    fn add_minutes(&mut self, minutes: u32) {
        GameClock::add_minutes(self, minutes)
    }
    fn add_hours(&mut self, hours: u32) {
        GameClock::add_hours(self, hours)
    }
    fn add_days(&mut self, days: u32) {
        GameClock::add_days(self, days)
    }
    fn add_months(&mut self, months: u32) {
        GameClock::add_months(self, months)
    }
    fn set_time_of_day(&mut self, hour: u8, minute: u8) -> Result<(), TimeError> {
        GameClock::set_time_of_day(self, hour, minute)
    }
    fn set_date(&mut self, year: i32, month: u8, day: u8) -> Result<(), TimeError> {
        GameClock::set_date(self, year, month, day)
    }
    fn time_scale(&self) -> f64 {
        GameClock::time_scale(self)
    }
    fn set_time_scale(&mut self, scale: f64) {
        GameClock::set_time_scale(self, scale)
    }
    fn is_paused(&self) -> bool {
        GameClock::is_paused(self)
    }
    fn set_paused(&mut self, paused: bool) {
        GameClock::set_paused(self, paused)
    }
}

/// Minutes from `now` forward to the next `hour:00` (a full day when it is
/// exactly that time now).
pub fn minutes_until(now: GameDate, hour: u8) -> u32 {
    let day = 24 * 60;
    let now_min = now.hour as u32 * 60 + now.minute as u32;
    let target = (hour as u32 % 24) * 60;
    let d = (target + day - now_min) % day;
    if d == 0 { day } else { d }
}

/// Applies a time / date action. `None` when `action` is not one.
pub fn apply_time_action(
    action: &DevAction,
    clock: &mut impl ClockOps,
    draft: &mut TimeDraft,
) -> Option<String> {
    let msg = match *action {
        DevAction::AddHours(h) => {
            clock.add_hours(h);
            format!("Skipped {h} h → {}", clock.date())
        }
        DevAction::AddDays(d) => {
            clock.add_days(d);
            format!("Skipped {d} day(s) → {}", clock.date())
        }
        DevAction::AddMonths(m) => {
            clock.add_months(m);
            format!("Skipped {m} month(s) → {}", clock.date())
        }
        DevAction::SkipToHour(h) => {
            let minutes = minutes_until(clock.date(), h);
            clock.add_minutes(minutes);
            format!(
                "Skipped {}h {:02}m → {}",
                minutes / 60,
                minutes % 60,
                clock.date()
            )
        }
        DevAction::TimeStep { hours, minutes } => {
            draft.step_time(hours, minutes);
            format!("Set time: {} (Apply to jump)", draft.time_label())
        }
        DevAction::ApplyTime => match clock.set_time_of_day(draft.hour, draft.minute) {
            Ok(()) => format!(
                "Time set to {} (calendar jump, not counted as played)",
                draft.time_label()
            ),
            Err(e) => format!("Could not set time: {e}"),
        },
        DevAction::DateStep {
            years,
            months,
            days,
        } => {
            draft.step_date(years, months, days);
            format!("Set date: {} (Apply to jump)", draft.date_label())
        }
        DevAction::ApplyTimeOf { hour, minute } => match clock.set_time_of_day(hour, minute) {
            Ok(()) => {
                format!("Time set to {hour:02}:{minute:02} (calendar jump, not counted as played)")
            }
            Err(e) => format!("Could not set time: {e}"),
        },
        DevAction::ApplyDateOf { year, month, day } => match clock.set_date(year, month, day) {
            Ok(()) => format!(
                "Date set to {year:04}-{month:02}-{day:02} (calendar jump, not counted as played)"
            ),
            Err(e) => format!("Could not set date: {e}"),
        },
        DevAction::ApplyDate => match clock.set_date(draft.year, draft.month, draft.day) {
            Ok(()) => format!(
                "Date set to {} (calendar jump, not counted as played)",
                draft.date_label()
            ),
            Err(e) => format!("Could not set date: {e}"),
        },
        DevAction::DraftFromClock => {
            *draft = clock.date().into();
            "Drafts reset to the clock".to_string()
        }
        DevAction::TimeScale(s) => {
            clock.set_time_scale(s);
            format!("Time speed ×{}", scale_label(clock.time_scale()))
        }
        DevAction::TogglePause => {
            let paused = !clock.is_paused();
            clock.set_paused(paused);
            if paused {
                "Time paused".to_string()
            } else {
                "Time running".to_string()
            }
        }
        _ => return None,
    };
    Some(msg)
}

fn scale_label(s: f64) -> String {
    if (s - s.round()).abs() < 1e-6 {
        format!("{}", s.round() as i64)
    } else {
        format!("{s:.2}")
    }
}

/// Time speeds offered on the Time tab.
pub const TIME_SCALES: [f64; 4] = [1.0, 10.0, 60.0, 600.0];
/// Preset "skip to" hours.
pub const PRESET_HOURS: [u8; 6] = [6, 8, 12, 18, 21, 0];

/// Rows of the Time & date tab.
pub fn time_rows(clock: &impl ClockOps, draft: &TimeDraft) -> Vec<DevRow> {
    let scale = clock.time_scale();
    let paused = clock.is_paused();
    vec![
        DevRow::heading("Skip forward (counts as played time)"),
        DevRow::buttons(
            "Skip",
            vec![
                btn("+1 hour", DevAction::AddHours(1)),
                btn("+6 hours", DevAction::AddHours(6)),
                btn("+1 day", DevAction::AddDays(1)),
                btn("+1 month", DevAction::AddMonths(1)),
                btn("Next morning 06:00", DevAction::SkipToHour(6)),
            ],
        ),
        DevRow::buttons(
            "Skip to",
            PRESET_HOURS
                .iter()
                .map(|&h| btn(format!("{h:02}:00"), DevAction::SkipToHour(h)))
                .collect(),
        ),
        DevRow::heading("Set (calendar jump, not counted as played)"),
        DevRow::buttons(
            format!("Time  {}", draft.time_label()),
            vec![
                btn(
                    "-1 h",
                    DevAction::TimeStep {
                        hours: -1,
                        minutes: 0,
                    },
                ),
                btn(
                    "+1 h",
                    DevAction::TimeStep {
                        hours: 1,
                        minutes: 0,
                    },
                ),
                btn(
                    "-10 min",
                    DevAction::TimeStep {
                        hours: 0,
                        minutes: -10,
                    },
                ),
                btn(
                    "+10 min",
                    DevAction::TimeStep {
                        hours: 0,
                        minutes: 10,
                    },
                ),
                btn(
                    "-1 min",
                    DevAction::TimeStep {
                        hours: 0,
                        minutes: -1,
                    },
                ),
                btn(
                    "+1 min",
                    DevAction::TimeStep {
                        hours: 0,
                        minutes: 1,
                    },
                ),
                btn("Apply time", DevAction::ApplyTime),
            ],
        ),
        DevRow::buttons(
            format!("Date  {}", draft.date_label()),
            vec![
                btn(
                    "Day -",
                    DevAction::DateStep {
                        years: 0,
                        months: 0,
                        days: -1,
                    },
                ),
                btn(
                    "Day +",
                    DevAction::DateStep {
                        years: 0,
                        months: 0,
                        days: 1,
                    },
                ),
                btn(
                    "Month -",
                    DevAction::DateStep {
                        years: 0,
                        months: -1,
                        days: 0,
                    },
                ),
                btn(
                    "Month +",
                    DevAction::DateStep {
                        years: 0,
                        months: 1,
                        days: 0,
                    },
                ),
                btn(
                    "Year -",
                    DevAction::DateStep {
                        years: -1,
                        months: 0,
                        days: 0,
                    },
                ),
                btn(
                    "Year +",
                    DevAction::DateStep {
                        years: 1,
                        months: 0,
                        days: 0,
                    },
                ),
                btn("Apply date", DevAction::ApplyDate),
                btn("Now", DevAction::DraftFromClock),
            ],
        ),
        DevRow::heading("Clock"),
        DevRow::buttons(
            format!("Speed  ×{}", scale_label(scale)),
            TIME_SCALES
                .iter()
                .map(|&s| {
                    toggle(
                        format!("×{}", scale_label(s)),
                        DevAction::TimeScale(s),
                        (scale - s).abs() < 1e-6,
                    )
                })
                .collect(),
        ),
        DevRow::buttons(
            if paused {
                "Time  paused"
            } else {
                "Time  running"
            },
            vec![toggle(
                if paused { "Resume time" } else { "Pause time" },
                DevAction::TogglePause,
                paused,
            )],
        ),
    ]
}

/// A place the Teleport tab can send the player (cubes).
#[derive(Debug, Clone, PartialEq)]
pub struct TeleportTarget {
    pub label: String,
    pub x: f32,
    pub z: f32,
}

/// Teleport list: spawn area, then shops, then plots by number.
/// `plots` is `(plot number, centre x / z in cubes)` from the map meta.
pub fn teleport_targets(
    spawn: [f32; 3],
    shops: &[(&str, [f32; 3])],
    plots: &[(u16, [f32; 2])],
) -> Vec<TeleportTarget> {
    let mut out = vec![TeleportTarget {
        label: "Farmyard spawn".into(),
        x: spawn[0],
        z: spawn[2],
    }];
    for (name, feet) in shops {
        out.push(TeleportTarget {
            label: (*name).to_string(),
            x: feet[0],
            z: feet[2],
        });
    }
    let mut sorted: Vec<_> = plots.to_vec();
    sorted.sort_by_key(|p| p.0);
    for (number, c) in sorted {
        out.push(TeleportTarget {
            label: format!("{number}"),
            x: c[0],
            z: c[1],
        });
    }
    out
}

// ---------------------------------------------------------------------------
// Spawn placement math
// ---------------------------------------------------------------------------

/// Where a machine spawned `distance_m` in front of `feet` (facing `yaw`,
/// 0 = north / +Z, π/2 = east / +X) goes: `(x, z)` in cubes and the
/// machine's yaw, side-on to the viewer so the whole machine is in view.
pub fn spawn_spot(feet: [f32; 3], yaw: f32, distance_m: f32) -> ([f32; 2], f32) {
    let d = distance_m * CUBES_PER_M;
    let (s, c) = yaw.sin_cos();
    (
        [feet[0] + s * d, feet[2] + c * d],
        yaw + std::f32::consts::FRAC_PI_2,
    )
}

/// Ground columns under a machine centred on `centre` facing `yaw`: a 3 × 5
/// grid over `half_w` × `half_l` cubes.
pub fn footprint(centre: [f32; 2], yaw: f32, half_w: f32, half_l: f32) -> Vec<[i32; 2]> {
    let (s, c) = yaw.sin_cos();
    let mut out = Vec::with_capacity(15);
    for i in -1..=1 {
        for j in -2..=2 {
            let lx = i as f32 * half_w;
            let lz = j as f32 * half_l * 0.5;
            // Frame → world: x' = x cos + z sin, z' = -x sin + z cos.
            let x = centre[0] + lx * c + lz * s;
            let z = centre[1] - lx * s + lz * c;
            out.push([x.floor() as i32, z.floor() as i32]);
        }
    }
    out
}

/// Top solid cube of the ground column at `(x, z)` near `from_y`: climbs
/// out of solid ground (a slope or bank ahead), or drops to the first
/// solid below. `None` when nothing is within `reach` (a hole, unloaded
/// map) or the column is solid all the way up (inside a wall).
pub fn ground_top(
    is_solid: &impl Fn(i32, i32, i32) -> bool,
    x: i32,
    z: i32,
    from_y: i32,
    reach: i32,
) -> Option<i32> {
    if is_solid(x, from_y, z) {
        let mut y = from_y;
        while y < from_y + reach {
            if !is_solid(x, y + 1, z) {
                return Some(y);
            }
            y += 1;
        }
        None
    } else {
        (from_y - reach..from_y).rev().find(|&y| is_solid(x, y, z))
    }
}

/// Height (cubes) a machine rests at over `samples`: one above the highest
/// ground top, so no wheel or body starts inside the terrain. `None` when
/// any column has no ground in reach.
pub fn resting_y(
    is_solid: &impl Fn(i32, i32, i32) -> bool,
    samples: &[[i32; 2]],
    from_y: i32,
    reach: i32,
) -> Option<f32> {
    let mut best: Option<i32> = None;
    for s in samples {
        let top = ground_top(is_solid, s[0], s[1], from_y, reach)?;
        best = Some(best.map_or(top, |b| b.max(top)));
    }
    best.map(|y| y as f32 + 1.0)
}

// ---------------------------------------------------------------------------
// Menu state, input and layout
// ---------------------------------------------------------------------------

/// Who is using the menu (decides what the buttons may do).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DevAccess {
    /// Single player: everything works.
    #[default]
    Full,
    /// Hosting: everything works and the "allow other players" checkbox
    /// shows `allow_guests`.
    Host { allow_guests: bool },
    /// Guest, and the host has allowed it: actions are applied by the host.
    GuestAllowed,
    /// Guest, host has not allowed it: read-only.
    GuestLocked,
}

impl DevAccess {
    /// True when button clicks may produce actions.
    pub fn can_act(self) -> bool {
        self != DevAccess::GuestLocked
    }
}

pub const GUEST_LOCKED_BANNER: &str =
    "The host has not allowed other players to use the developer menu.";
pub const GUEST_ALLOWED_BANNER: &str = "Changes are applied by the host.";
pub const ALLOW_GUESTS_LABEL: &str = "Allow other players to use the developer menu";

/// Menu state. Lives in the play session; cloned into each snapshot.
#[derive(Debug, Clone, Default)]
pub struct DevMenu {
    /// Set by the session each tick (multiplayer role + host checkbox).
    pub access: DevAccess,
    pub open: bool,
    pub tab: DevTab,
    /// Rows of the current tab (rebuilt every tick while open).
    pub rows: Vec<DevRow>,
    /// Selected `(row, button)`.
    pub sel: (usize, usize),
    pub hover: Option<(usize, usize)>,
    pub hover_tab: Option<DevTab>,
    pub pressed: bool,
    pub scroll: f32,
    /// Last action's result.
    pub status: String,
    /// Date / time / speed line under the title.
    pub header: String,
    pub draft: TimeDraft,
    /// Teleport coordinate target `(x, z)` in cubes.
    pub coord: [f32; 2],
    pub surface: (u32, u32),
}

/// What the input step asks the session to do.
#[derive(Debug, Clone, PartialEq)]
pub enum DevInput {
    None,
    Close,
    Action(DevAction),
}

impl DevMenu {
    pub fn open_menu(&mut self, clock: &GameClock, feet: [f32; 3]) {
        // Defense in depth (R1.7 / D4): production never opens the developer
        // menu, even if a caller slips past the session's F8 gate.
        if !crate::build_mode::dev_menu_gate(crate::build_mode::is_production()) {
            log::warn!("developer menu is disabled in production mode");
            return;
        }
        self.open = true;
        self.draft = clock.date().into();
        self.coord = [feet[0], feet[2]];
        self.hover = None;
        self.status = "Ready. Actions apply at once and are not undone.".into();
        log::info!("developer menu opened ({})", self.tab.label());
    }

    pub fn close(&mut self) {
        self.open = false;
        self.hover = None;
        log::info!("developer menu closed");
    }

    pub fn set_access(&mut self, access: DevAccess) {
        self.access = access;
    }

    pub fn set_tab(&mut self, tab: DevTab) {
        if self.tab != tab {
            self.tab = tab;
            self.sel = (0, 0);
            self.scroll = 0.0;
        }
    }

    /// New rows for this tick; keeps the selection on a button row.
    pub fn set_rows(&mut self, rows: Vec<DevRow>) {
        self.rows = rows;
        // Role rows go on top of every tab.
        match self.access {
            DevAccess::Host { allow_guests } => self.rows.insert(
                0,
                DevRow::buttons(
                    "Multiplayer",
                    vec![toggle(
                        ALLOW_GUESTS_LABEL,
                        DevAction::AllowGuestDev(!allow_guests),
                        allow_guests,
                    )],
                ),
            ),
            DevAccess::GuestLocked => self.rows.insert(
                0,
                DevRow {
                    label: GUEST_LOCKED_BANNER.into(),
                    style: RowStyle::Banner { ok: false },
                    buttons: Vec::new(),
                },
            ),
            DevAccess::GuestAllowed => self.rows.insert(
                0,
                DevRow {
                    label: GUEST_ALLOWED_BANNER.into(),
                    style: RowStyle::Banner { ok: true },
                    buttons: Vec::new(),
                },
            ),
            DevAccess::Full => {}
        }
        let has = |r: &DevRow| !r.buttons.is_empty();
        if !self.rows.get(self.sel.0).is_some_and(has) {
            self.sel = (self.rows.iter().position(has).unwrap_or(0), 0);
        }
        if let Some(r) = self.rows.get(self.sel.0) {
            self.sel.1 = self.sel.1.min(r.buttons.len().saturating_sub(1));
        }
        self.clamp_scroll();
    }

    fn move_row(&mut self, down: bool) {
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        let mut i = self.sel.0;
        for _ in 0..n {
            i = if down { (i + 1) % n } else { (i + n - 1) % n };
            if !self.rows[i].buttons.is_empty() {
                self.sel = (i, self.sel.1.min(self.rows[i].buttons.len() - 1));
                break;
            }
        }
        self.scroll_to_selection();
    }

    fn move_col(&mut self, right: bool) {
        let Some(row) = self.rows.get(self.sel.0) else {
            return;
        };
        let n = row.buttons.len();
        if n == 0 {
            return;
        }
        self.sel.1 = if right {
            (self.sel.1 + 1) % n
        } else {
            (self.sel.1 + n - 1) % n
        };
    }

    fn clamp_scroll(&mut self) {
        let l = layout(self.surface, &self.rows, 0.0);
        let max = (l.content_h - l.content[3]).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    fn scroll_to_selection(&mut self) {
        let l = layout(self.surface, &self.rows, 0.0);
        let Some(r) = l.rows.get(self.sel.0) else {
            return;
        };
        let top = r.y - l.content[1];
        let bottom = top + r.h;
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + l.content[3] {
            self.scroll = bottom - l.content[3];
        }
        self.clamp_scroll();
    }

    /// Keyboard and mouse for one tick. F8 itself is handled by the session.
    pub fn tick_input(&mut self, step: &StepContext<'_>, binds: &ControlBinds) -> DevInput {
        let input = step.input;
        self.pressed = input.mouse_button_down(MouseButton::Left);
        if input.key_pressed(binds.key(BindAction::Pause)) || input.key_pressed(KeyCode::Escape) {
            return DevInput::Close;
        }
        let shift = input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight);
        if input.key_pressed(binds.key(BindAction::SettingsTab)) {
            self.set_tab(self.tab.offset(if shift { -1 } else { 1 }));
            return DevInput::None;
        }
        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
        ];
        for (k, key) in digits.into_iter().enumerate() {
            if input.key_pressed(key) {
                self.set_tab(DevTab::ALL[k]);
                return DevInput::None;
            }
        }
        if input.key_pressed(binds.key(BindAction::MenuUp))
            || input.key_pressed(binds.key(BindAction::MenuUpAlt))
        {
            self.move_row(false);
        }
        if input.key_pressed(binds.key(BindAction::MenuDown))
            || input.key_pressed(binds.key(BindAction::MenuDownAlt))
        {
            self.move_row(true);
        }
        if input.key_pressed(KeyCode::ArrowLeft) {
            self.move_col(false);
        }
        if input.key_pressed(KeyCode::ArrowRight) {
            self.move_col(true);
        }
        let wheel = input.scroll_delta().1;
        if wheel != 0.0 {
            self.scroll -= wheel * 40.0;
            self.clamp_scroll();
        }
        let l = layout(self.surface, &self.rows, self.scroll);
        let cursor = input.cursor_position();
        self.hover = cursor.and_then(|(x, y)| hit_button(&l, x, y));
        self.hover_tab = cursor.and_then(|(x, y)| hit_tab(&l, x, y));
        let click = input.mouse_button_pressed(MouseButton::Left);
        if let Some(tab) = self.hover_tab
            && click
        {
            self.set_tab(tab);
            return DevInput::None;
        }
        if let Some(h) = self.hover {
            self.sel = h;
        }
        let activate = input.key_pressed(binds.key(BindAction::Confirm))
            || input.key_pressed(binds.key(BindAction::ConfirmAlt))
            || (self.hover.is_some() && click);
        if activate
            && self.access.can_act()
            && let Some(b) = self
                .rows
                .get(self.sel.0)
                .and_then(|r| r.buttons.get(self.sel.1))
        {
            return DevInput::Action(b.action.clone());
        }
        DevInput::None
    }
}

/// `[x, y, w, h]` in screen pixels.
pub type Rect = [f32; 4];

#[derive(Debug, Clone, PartialEq)]
pub struct RowLayout {
    /// Top of the row on screen (scrolled).
    pub y: f32,
    pub h: f32,
    pub buttons: Vec<Rect>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DevLayout {
    pub board: Rect,
    pub tabs: Vec<Rect>,
    /// Scrolling row area.
    pub content: Rect,
    /// Full height of all rows (unscrolled).
    pub content_h: f32,
    pub rows: Vec<RowLayout>,
}

const BTN_H: f32 = 28.0;
const BTN_GAP: f32 = 8.0;
const LINE_GAP: f32 = 6.0;
const BTN_TEXT: f32 = 14.0;
const TAB_TEXT: f32 = 16.0;

/// The board: fills small windows (800 × 600 → 760 × 560), capped at
/// 960 × 800 on large ones.
pub fn board_rect(screen: (u32, u32)) -> Rect {
    let (sw, sh) = (screen.0 as f32, screen.1 as f32);
    let w = (sw - 40.0).clamp(300.0, 960.0);
    let h = (sh - 40.0).clamp(300.0, 800.0);
    [((sw - w) * 0.5).floor(), ((sh - h) * 0.5).floor(), w, h]
}

/// Button width for `text` (generous estimate of the 14 px face).
pub fn button_width(text: &str) -> f32 {
    22.0 + 7.8 * text.chars().count() as f32
}

fn tab_width(text: &str) -> f32 {
    24.0 + 9.0 * text.chars().count() as f32
}

fn label_width(board_w: f32) -> f32 {
    (board_w * 0.24).clamp(150.0, 230.0)
}

pub fn layout(screen: (u32, u32), rows: &[DevRow], scroll: f32) -> DevLayout {
    let board = board_rect(screen);
    let [bx, by, bw, bh] = board;
    let mut tabs = Vec::new();
    let mut tx = bx + 32.0;
    for tab in DevTab::ALL {
        let w = tab_width(tab.label());
        tabs.push([tx, by + 92.0, w, 30.0]);
        tx += w + 10.0;
    }
    let content = [bx + 28.0, by + 134.0, bw - 56.0, bh - 134.0 - 80.0];
    let x0 = content[0] + 8.0 + label_width(bw);
    let x1 = content[0] + content[2] - 8.0;
    let mut y = 0.0;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let (h, buttons) = match row.style {
            RowStyle::Heading => (if y > 0.0 { 38.0 } else { 30.0 }, Vec::new()),
            RowStyle::Info => (26.0, Vec::new()),
            RowStyle::Banner { .. } => (44.0, Vec::new()),
            RowStyle::Buttons => {
                let mut rects = Vec::with_capacity(row.buttons.len());
                let (mut cx, mut line) = (x0, 0.0f32);
                for b in &row.buttons {
                    let extra = if matches!(b.action, DevAction::AllowGuestDev(_)) {
                        28.0
                    } else {
                        0.0
                    };
                    let w = (button_width(&b.text) + extra).min(x1 - x0);
                    if cx + w > x1 && cx > x0 {
                        line += 1.0;
                        cx = x0;
                    }
                    rects.push([cx, line * (BTN_H + LINE_GAP), w, BTN_H]);
                    cx += w + BTN_GAP;
                }
                ((line + 1.0) * (BTN_H + LINE_GAP) + 2.0, rects)
            }
        };
        let top = content[1] + y - scroll;
        out.push(RowLayout {
            y: top,
            h,
            buttons: buttons
                .into_iter()
                .map(|r| [r[0], top + r[1], r[2], r[3]])
                .collect(),
        });
        y += h;
    }
    DevLayout {
        board,
        tabs,
        content,
        content_h: y,
        rows: out,
    }
}

impl DevLayout {
    /// True when row `i` is fully inside the scrolling area (only those
    /// are drawn and clickable).
    pub fn row_visible(&self, i: usize) -> bool {
        self.rows.get(i).is_some_and(|r| {
            r.y >= self.content[1] - 0.5 && r.y + r.h <= self.content[1] + self.content[3] + 0.5
        })
    }
}

fn inside(r: Rect, x: f32, y: f32) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}

pub fn hit_button(l: &DevLayout, x: f32, y: f32) -> Option<(usize, usize)> {
    for (i, row) in l.rows.iter().enumerate() {
        if !l.row_visible(i) {
            continue;
        }
        if let Some(j) = row.buttons.iter().position(|r| inside(*r, x, y)) {
            return Some((i, j));
        }
    }
    None
}

pub fn hit_tab(l: &DevLayout, x: f32, y: f32) -> Option<DevTab> {
    l.tabs
        .iter()
        .position(|r| inside(*r, x, y))
        .map(|i| DevTab::ALL[i])
}

// ---------------------------------------------------------------------------
// Drawing (notice-board style, like the shop and settings screens)
// ---------------------------------------------------------------------------

const GOLD: [f32; 4] = theme::GOLD;
const CREAM: [f32; 4] = theme::INK;
const MUTED: [f32; 4] = theme::MUTED;
const HILITE: [f32; 4] = theme::GOLD;
const TAB_ON: [f32; 4] = theme::rgb(92, 116, 110, 0.7);
const TAB_HOVER: [f32; 4] = theme::rgb(92, 116, 110, 0.35);
const RULE: [f32; 4] = theme::rgb(150, 132, 88, 0.55);

pub fn draw_dev_menu(ui: &mut UiDraw, screen: (u32, u32), menu: &DevMenu) {
    if !menu.open {
        return;
    }
    theme::scrim(ui, screen, 0.35);
    let l = layout(screen, &menu.rows, menu.scroll);
    let [x, y, w, h] = l.board;
    ui.notice_board(x, y, w, h);
    theme::accent(ui, (x, y, w, h), 1.0, theme::GOLD);
    theme::icon(ui, Icon::Gear, [x + 46.0, y + 40.0], 30.0);
    ui.text(true, 26.0, x + 68.0, y + 26.0, "Developer menu", GOLD);
    let key = "F8";
    let kw = ui.text_width(false, 14.0, key);
    ui.rounded_rect(
        x + w - 44.0 - kw,
        y + 30.0,
        kw + 14.0,
        24.0,
        6.0,
        theme::WELL,
    );
    ui.text(false, 14.0, x + w - 37.0 - kw, y + 34.0, key, MUTED);
    ui.text(false, 15.0, x + 32.0, y + 62.0, &menu.header, theme::WARN);
    for (i, tab) in DevTab::ALL.into_iter().enumerate() {
        let r = l.tabs[i];
        let on = tab == menu.tab;
        let hover = menu.hover_tab == Some(tab);
        if on {
            ui.rounded_rect(r[0], r[1], r[2], r[3], 6.0, TAB_ON);
            ui.rect(r[0] + 6.0, r[1] + r[3] - 3.0, r[2] - 12.0, 3.0, GOLD);
        } else if hover {
            ui.rounded_rect(r[0], r[1], r[2], r[3], 6.0, TAB_HOVER);
        }
        let label = tab.label();
        let tw = ui.text_width(on, TAB_TEXT, label);
        let color = if on || hover { HILITE } else { CREAM };
        ui.text(
            on,
            TAB_TEXT,
            r[0] + (r[2] - tw) * 0.5,
            r[1] + 6.0,
            label,
            color,
        );
    }
    let c = l.content;
    ui.rect(c[0], c[1] - 8.0, c[2], 2.0, RULE);
    for (i, row) in menu.rows.iter().enumerate() {
        if !l.row_visible(i) {
            continue;
        }
        let rl = &l.rows[i];
        match row.style {
            RowStyle::Heading => {
                ui.text(true, 16.0, c[0] + 8.0, rl.y + rl.h - 24.0, &row.label, GOLD);
            }
            RowStyle::Info => {
                ui.text(false, 14.0, c[0] + 8.0, rl.y + 4.0, &row.label, MUTED);
            }
            RowStyle::Banner { ok } => {
                let fill = if ok {
                    theme::rgb(40, 84, 120, 0.8)
                } else {
                    theme::rgb(120, 78, 24, 0.85)
                };
                ui.rounded_rect(c[0] + 4.0, rl.y + 2.0, c[2] - 20.0, rl.h - 8.0, 8.0, fill);
                theme::icon(
                    ui,
                    if ok { Icon::Info } else { Icon::Lock },
                    [c[0] + 26.0, rl.y + rl.h * 0.5 - 2.0],
                    22.0,
                );
                ui.text(true, 15.0, c[0] + 46.0, rl.y + 11.0, &row.label, CREAM);
            }
            RowStyle::Buttons => {
                let row_sel = menu.sel.0 == i && menu.access.can_act();
                ui.text(
                    row_sel,
                    15.0,
                    c[0] + 8.0,
                    rl.y + 6.0,
                    &row.label,
                    if row_sel { HILITE } else { CREAM },
                );
                for (j, b) in row.buttons.iter().enumerate() {
                    let r = rl.buttons[j];
                    let locked = !menu.access.can_act();
                    let sel = menu.sel == (i, j) && !locked;
                    let hover = menu.hover == Some((i, j)) && !locked;
                    let bg = if locked {
                        theme::rgb(44, 52, 54, 0.7)
                    } else if sel && menu.pressed {
                        theme::rgb(150, 112, 40, 1.0)
                    } else if sel || hover {
                        theme::rgb(84, 112, 104, 1.0)
                    } else if b.on {
                        theme::rgb(52, 104, 62, 0.9)
                    } else {
                        theme::rgb(62, 76, 80, 0.9)
                    };
                    ui.rounded_rect(r[0], r[1], r[2], r[3], 6.0, bg);
                    if sel {
                        ui.rect(r[0] + 5.0, r[1] + r[3] - 2.0, r[2] - 10.0, 2.0, GOLD);
                    } else if b.on {
                        ui.rect(r[0] + 5.0, r[1] + r[3] - 2.0, r[2] - 10.0, 2.0, theme::GOOD);
                    }
                    let tw = ui.text_width(sel, BTN_TEXT, &b.text);
                    let color = if locked {
                        theme::fade(MUTED, 0.7)
                    } else if sel || hover {
                        HILITE
                    } else {
                        CREAM
                    };
                    let mut shift = 0.0;
                    if matches!(b.action, DevAction::AllowGuestDev(_)) {
                        let (bx, by) = (r[0] + 10.0, r[1] + r[3] * 0.5 - 8.0);
                        ui.rounded_rect(bx, by, 16.0, 16.0, 3.0, theme::rgb(10, 15, 18, 1.0));
                        ui.rounded_rect(
                            bx + 1.0,
                            by + 1.0,
                            14.0,
                            14.0,
                            2.0,
                            theme::rgb(120, 140, 140, 0.9),
                        );
                        ui.rounded_rect(
                            bx + 2.0,
                            by + 2.0,
                            12.0,
                            12.0,
                            2.0,
                            theme::rgb(14, 20, 24, 1.0),
                        );
                        if b.on {
                            theme::icon(ui, Icon::Check, [bx + 8.0, by + 8.0], 18.0);
                        }
                        shift = 14.0;
                    }
                    ui.text(
                        sel,
                        BTN_TEXT,
                        r[0] + ((r[2] - tw) * 0.5).max(4.0) + shift,
                        r[1] + 6.0,
                        &b.text,
                        color,
                    );
                }
            }
        }
    }
    let max_scroll = (l.content_h - c[3]).max(0.0);
    if max_scroll > 0.5 {
        // Scroll bar on the right edge of the row area.
        let track = [c[0] + c[2] - 4.0, c[1], 4.0, c[3]];
        ui.rect(track[0], track[1], track[2], track[3], theme::WELL);
        let frac = c[3] / l.content_h;
        let th = (track[3] * frac).max(24.0);
        let ty = track[1] + (track[3] - th) * (menu.scroll / max_scroll);
        ui.rect(track[0], ty, track[2], th, theme::fade(GOLD, 0.8));
    }
    ui.rect(c[0], c[1] + c[3] + 6.0, c[2], 2.0, RULE);
    ui.text(false, 15.0, x + 32.0, y + h - 66.0, &menu.status, CREAM);
    ui.text(
        false,
        13.0,
        x + 32.0,
        y + h - 40.0,
        "F8 / Esc close · Tab or 1-5 section · arrows move · Enter or click runs",
        MUTED,
    );
}

// ---------------------------------------------------------------------------
// Wire form (guest actions travel to the host)
// ---------------------------------------------------------------------------

/// Compact binary form of an action: tag byte + little-endian fields.
/// (`TractorKind` / `ImplementKind` live in the engine and have no serde, so
/// kinds go by their index in `ALL`.)
#[allow(dead_code)]
pub fn encode_action(action: &DevAction) -> Option<Vec<u8>> {
    use DevAction::*;
    let mut b: Vec<u8> = Vec::with_capacity(16);
    match action {
        AddHours(n) => {
            b.tag(0).and_u32(*n);
        }
        AddDays(n) => {
            b.tag(1).and_u32(*n);
        }
        AddMonths(n) => {
            b.tag(2).and_u32(*n);
        }
        SkipToHour(h) => b.extend([3, *h]),
        TimeStep { hours, minutes } => {
            b.tag(4).and_i32(*hours).and_i32(*minutes);
        }
        ApplyTime => b.push(5),
        DateStep {
            years,
            months,
            days,
        } => {
            b.tag(6).and_i32(*years).and_i32(*months).and_i32(*days);
        }
        ApplyDate => b.push(7),
        DraftFromClock => b.push(8),
        TimeScale(s) => {
            b.push(9);
            b.extend(s.to_le_bytes());
        }
        TogglePause => b.push(10),
        SpawnTractor(k) => {
            let i = TractorKind::ALL.iter().position(|x| x == k)?;
            b.extend([11, i as u8]);
        }
        SpawnImplement(k) => {
            let i = ImplementKind::ALL.iter().position(|x| x == k)?;
            b.extend([12, i as u8]);
        }
        SpawnCombine => b.push(13),
        SpawnHeader(i) => {
            b.tag(14).and_u32(u32::try_from(*i).ok()?);
        }
        RecoverTractor => b.push(15),
        BringImplement(i) => {
            b.tag(16).and_u32(u32::try_from(*i).ok()?);
        }
        SetCondition(p) => b.extend([17, *p]),
        DespawnSpawned => b.push(18),
        Teleport(t) => {
            let label = t.label.as_bytes();
            let len = u8::try_from(label.len()).ok()?;
            b.push(19);
            b.extend(t.x.to_le_bytes());
            b.extend(t.z.to_le_bytes());
            b.push(len);
            b.extend(label);
        }
        CoordStep { dx_m, dz_m } => {
            b.push(20);
            b.extend(dx_m.to_le_bytes());
            b.extend(dz_m.to_le_bytes());
        }
        CoordFromPlayer => b.push(21),
        TeleportCoord => b.push(22),
        AddMoney(n) => {
            b.push(23);
            b.extend(n.to_le_bytes());
        }
        ToggleOverlay => b.push(24),
        ToggleLodTint => b.push(25),
        ToggleParticles => b.push(26),
        ToggleResidue => b.push(27),
        ResidueKind(k) => b.extend([28, *k]),
        ResidueAmount(a) => b.extend([29, *a as u8]),
        ResidueRadius(r) => {
            b.tag(30).and_i32(*r);
        }
        PaintResidue => b.push(31),
        ClearResidue => b.push(32),
        Weather(id) => {
            b.tag(33).and_u32(*id);
        }
        AllowGuestDev(on) => b.extend([34, u8::from(*on)]),
        ApplyTimeOf { hour, minute } => b.extend([35, *hour, *minute]),
        ApplyDateOf { year, month, day } => {
            b.tag(36).and_i32(*year);
            b.extend([*month, *day]);
        }
    }
    Some(b)
}

/// Small helpers so the encoder reads as one line per variant.
#[allow(dead_code)]
trait PushExt {
    fn tag(&mut self, t: u8) -> &mut Self;
    fn and_u32(&mut self, v: u32) -> &mut Self;
    fn and_i32(&mut self, v: i32) -> &mut Self;
}

impl PushExt for Vec<u8> {
    fn tag(&mut self, t: u8) -> &mut Self {
        self.push(t);
        self
    }
    fn and_u32(&mut self, v: u32) -> &mut Self {
        self.extend(v.to_le_bytes());
        self
    }
    fn and_i32(&mut self, v: i32) -> &mut Self {
        self.extend(v.to_le_bytes());
        self
    }
}

/// Inverse of [`encode_action`]; `None` for anything malformed (the host
/// never trusts a guest's bytes).
#[allow(dead_code)]
pub fn decode_action(bytes: &[u8]) -> Option<DevAction> {
    use DevAction::*;
    let (&tag, mut r) = bytes.split_first()?;
    fn take<const N: usize>(r: &mut &[u8]) -> Option<[u8; N]> {
        let (head, rest) = r.split_first_chunk::<N>()?;
        *r = rest;
        Some(*head)
    }
    let u32_ = |r: &mut &[u8]| take::<4>(r).map(u32::from_le_bytes);
    let i32_ = |r: &mut &[u8]| take::<4>(r).map(i32::from_le_bytes);
    let f32_ = |r: &mut &[u8]| take::<4>(r).map(f32::from_le_bytes);
    let action = match tag {
        0 => AddHours(u32_(&mut r)?),
        1 => AddDays(u32_(&mut r)?),
        2 => AddMonths(u32_(&mut r)?),
        3 => SkipToHour(take::<1>(&mut r)?[0]),
        4 => TimeStep {
            hours: i32_(&mut r)?,
            minutes: i32_(&mut r)?,
        },
        5 => ApplyTime,
        6 => DateStep {
            years: i32_(&mut r)?,
            months: i32_(&mut r)?,
            days: i32_(&mut r)?,
        },
        7 => ApplyDate,
        8 => DraftFromClock,
        9 => {
            let s = f64::from_le_bytes(take::<8>(&mut r)?);
            s.is_finite().then_some(())?;
            TimeScale(s)
        }
        10 => TogglePause,
        11 => SpawnTractor(*TractorKind::ALL.get(take::<1>(&mut r)?[0] as usize)?),
        12 => SpawnImplement(*ImplementKind::ALL.get(take::<1>(&mut r)?[0] as usize)?),
        13 => SpawnCombine,
        14 => SpawnHeader(u32_(&mut r)? as usize),
        15 => RecoverTractor,
        16 => BringImplement(u32_(&mut r)? as usize),
        17 => SetCondition(take::<1>(&mut r)?[0]),
        18 => DespawnSpawned,
        19 => {
            let x = f32_(&mut r)?;
            let z = f32_(&mut r)?;
            let len = take::<1>(&mut r)?[0] as usize;
            let label = std::str::from_utf8(r.get(..len)?).ok()?.to_string();
            r = &r[len..];
            (x.is_finite() && z.is_finite()).then_some(())?;
            Teleport(TeleportTarget { label, x, z })
        }
        20 => {
            let dx_m = f32_(&mut r)?;
            let dz_m = f32_(&mut r)?;
            (dx_m.is_finite() && dz_m.is_finite()).then_some(())?;
            CoordStep { dx_m, dz_m }
        }
        21 => CoordFromPlayer,
        22 => TeleportCoord,
        23 => AddMoney(i64::from_le_bytes(take::<8>(&mut r)?)),
        24 => ToggleOverlay,
        25 => ToggleLodTint,
        26 => ToggleParticles,
        27 => ToggleResidue,
        28 => ResidueKind(take::<1>(&mut r)?[0]),
        29 => ResidueAmount(take::<1>(&mut r)?[0] as i8),
        30 => ResidueRadius(i32_(&mut r)?),
        31 => PaintResidue,
        32 => ClearResidue,
        33 => Weather(u32_(&mut r)?),
        34 => AllowGuestDev(take::<1>(&mut r)?[0] != 0),
        35 => {
            let [hour, minute] = take::<2>(&mut r)?;
            (hour < 24 && minute < 60).then_some(())?;
            ApplyTimeOf { hour, minute }
        }
        36 => {
            let year = i32_(&mut r)?;
            let [month, day] = take::<2>(&mut r)?;
            ApplyDateOf { year, month, day }
        }
        _ => return None,
    };
    r.is_empty().then_some(action)
}

// ---------------------------------------------------------------------------
// Session glue
// ---------------------------------------------------------------------------

/// What the glue needs from the boot session besides `WalkablePlay`.
pub struct DevEnv<'a> {
    pub overlay: &'a AtomicBool,
    pub settings: &'a Mutex<GameSettings>,
    pub sensitivity: f32,
}

fn header(clock: &GameClock) -> String {
    format!(
        "{} · {} · speed ×{}{} · played {:.2} game days",
        clock.date(),
        clock.season(),
        scale_label(clock.time_scale()),
        if clock.is_paused() { " (paused)" } else { "" },
        clock.game_days_elapsed()
    )
}

fn shop_list() -> Vec<(&'static str, [f32; 3])> {
    [
        crate::shop::ShopKind::Seeds,
        crate::shop::ShopKind::Tractors,
        crate::shop::ShopKind::Attachments,
    ]
    .into_iter()
    .map(|k| (k.title(), k.stand().feet))
    .collect()
}

fn play_targets(play: &WalkablePlay) -> Vec<TeleportTarget> {
    let plots: Vec<(u16, [f32; 2])> = play
        .map_data
        .plots
        .plots
        .iter()
        .map(|p| (p.number, p.center))
        .collect();
    teleport_targets(play.spawn.0, &shop_list(), &plots)
}

/// Feet and heading of whoever the player is (on foot, or the tractor).
fn viewer(play: &WalkablePlay) -> ([f32; 3], f32) {
    // Host applying an allowed guest's action: spawn near that guest.
    if let Some(actor) = play.dev_actor {
        return actor;
    }
    if let Some(s) = play.machinery.driven_state() {
        (s.pos, s.yaw)
    } else {
        (play.player.feet_position(), play.player.yaw())
    }
}

/// A safe spot on the ground in front of the player for a machine.
fn place_ahead(play: &WalkablePlay) -> Result<([f32; 3], f32), String> {
    let (feet, yaw) = viewer(play);
    let distance = if play.dev_actor.is_none() && play.machinery.driven_state().is_some() {
        SPAWN_AHEAD_DRIVING_M
    } else {
        SPAWN_AHEAD_M
    };
    let (xz, machine_yaw) = spawn_spot(feet, yaw, distance);
    place_at(play, xz, machine_yaw, feet[1])
}

fn place_at(
    play: &WalkablePlay,
    xz: [f32; 2],
    yaw: f32,
    near_y: f32,
) -> Result<([f32; 3], f32), String> {
    let samples = footprint(xz, yaw, FOOTPRINT_HALF_W, FOOTPRINT_HALF_L);
    let is_solid = |x: i32, y: i32, z: i32| play.world.is_solid_at(VoxelPos::new(x, y, z));
    let from = near_y.floor() as i32 + 40;
    resting_y(&is_solid, &samples, from, GROUND_REACH)
        .map(|y| ([xz[0], y, xz[1]], yaw))
        .ok_or_else(|| "No ground there (wall, hole or outside the loaded map)".to_string())
}

fn teleport(play: &mut WalkablePlay, label: &str, x: f32, z: f32, env: &DevEnv<'_>) -> String {
    let Some(top) = play.world.max_solid_y(x.floor() as i32, z.floor() as i32) else {
        return format!("No ground at {label} (outside the loaded map)");
    };
    if play.machinery.tractor.occupied {
        play.machinery.tractor.state.speed = 0.0;
        play.player = play.machinery.tractor.exit(&play.world, env.sensitivity);
    }
    if let Some(c) = play.machinery.combine.as_mut().filter(|c| c.occupied) {
        c.h.state.speed = 0.0;
        play.player = c.exit(&play.world, env.sensitivity);
    }
    let (yaw, pitch) = (play.player.yaw(), play.player.pitch());
    let mut player = PlayerController::with_default_config([x, top as f32 + 1.0, z], yaw);
    player.set_mouse_sensitivity_scale(env.sensitivity);
    player.snap_to_world(&play.world);
    player.set_look(yaw, pitch);
    play.player = player;
    let feet = play.player.feet_position();
    play.streamer.update(feet);
    log::info!("dev teleport → {label} at {feet:?}");
    format!(
        "Teleported to {label} ({:.0} m, {:.0} m)",
        x * VOXEL_SIZE_M,
        z * VOXEL_SIZE_M
    )
}

fn implement_labels(play: &WalkablePlay) -> Vec<String> {
    let mut seen: Vec<(ImplementKind, usize)> = Vec::new();
    play.machinery
        .implements
        .iter()
        .map(|i| {
            let kind = i.spec.kind;
            let n = match seen.iter_mut().find(|(k, _)| *k == kind) {
                Some((_, n)) => {
                    *n += 1;
                    *n
                }
                None => {
                    seen.push((kind, 1));
                    1
                }
            };
            if n == 1 {
                kind.name().to_string()
            } else {
                format!("{} {n}", kind.name())
            }
        })
        .collect()
}

fn vehicle_rows(play: &WalkablePlay) -> Vec<DevRow> {
    let spawned = play.machinery.dev_spawned_count();
    let mut rows = vec![
        DevRow::heading("Spawn in front of you"),
        DevRow::buttons(
            "Tractors",
            TractorKind::ALL
                .iter()
                .map(|&k| {
                    btn(
                        voxel_vehicle::tractor_def(k).name,
                        DevAction::SpawnTractor(k),
                    )
                })
                .collect(),
        ),
        DevRow::buttons(
            "Implements",
            ImplementKind::ALL
                .iter()
                .map(|&k| btn(k.name(), DevAction::SpawnImplement(k)))
                .collect(),
        ),
        DevRow::buttons("Combine", vec![btn("Harvester", DevAction::SpawnCombine)]),
    ];
    // Three per line, so new header rows keep fitting.
    let headers: Vec<DevButton> = voxel_vehicle::HEADERS
        .iter()
        .enumerate()
        .map(|(i, h)| btn(h.name.replace(" header", ""), DevAction::SpawnHeader(i)))
        .collect();
    for (i, line) in headers.chunks(3).enumerate() {
        let label = if i == 0 { "Headers" } else { "" };
        rows.push(DevRow::buttons(label, line.to_vec()));
    }
    rows.extend([
        DevRow::info("Spawned tractors are parked models; only the farm tractor drives."),
        DevRow::heading("Recover"),
        DevRow::buttons(
            "Farm tractor",
            vec![btn(
                if play.machinery.tractor.occupied {
                    "Put upright here"
                } else {
                    "Upright + bring to me"
                },
                DevAction::RecoverTractor,
            )],
        ),
        DevRow::buttons(
            "Bring implement",
            implement_labels(play)
                .into_iter()
                .enumerate()
                .map(|(k, name)| btn(name, DevAction::BringImplement(k)))
                .collect(),
        ),
    ]);
    rows.push(DevRow::heading("Condition"));
    rows.push(DevRow::buttons(
        "All machines",
        vec![
            btn("100%", DevAction::SetCondition(100)),
            btn("50%", DevAction::SetCondition(50)),
            btn("15%", DevAction::SetCondition(15)),
            btn("5%", DevAction::SetCondition(5)),
        ],
    ));
    rows.push(DevRow::info(
        "Under 20% an attachment's yield drops; under 10% it refuses to work until repaired at the garage.",
    ));
    rows.push(DevRow::buttons(
        format!("Spawned  {spawned}"),
        vec![btn("Despawn all spawned", DevAction::DespawnSpawned)],
    ));
    rows
}

fn teleport_rows(play: &WalkablePlay) -> Vec<DevRow> {
    let targets = play_targets(play);
    let feet = play.player.feet_position();
    let mut rows = vec![DevRow::info(format!(
        "You are at x {:.1} m, z {:.1} m (height {:.1} m)",
        feet[0] * VOXEL_SIZE_M,
        feet[2] * VOXEL_SIZE_M,
        feet[1] * VOXEL_SIZE_M
    ))];
    let shops = shop_list().len();
    rows.push(DevRow::buttons(
        "Spawn area",
        vec![btn(
            targets[0].label.clone(),
            DevAction::Teleport(targets[0].clone()),
        )],
    ));
    rows.push(DevRow::buttons(
        "Shops",
        targets[1..=shops]
            .iter()
            .map(|t| btn(t.label.clone(), DevAction::Teleport(t.clone())))
            .collect(),
    ));
    let plots = &targets[shops + 1..];
    if plots.is_empty() {
        rows.push(DevRow::info("No numbered field plots on this map."));
    } else {
        rows.push(DevRow::buttons(
            "Field plots",
            plots
                .iter()
                .map(|t| {
                    let target = TeleportTarget {
                        label: format!("plot {}", t.label),
                        ..t.clone()
                    };
                    btn(t.label.clone(), DevAction::Teleport(target))
                })
                .collect(),
        ));
    }
    let selected = play.map_view.selected;
    match play
        .map_data
        .plots
        .plots
        .iter()
        .find(|p| p.number == selected && selected != 0)
    {
        Some(p) => rows.push(DevRow::buttons(
            "Map marker",
            vec![btn(
                format!("Selected plot {}", p.number),
                DevAction::Teleport(TeleportTarget {
                    label: format!("plot {}", p.number),
                    x: p.center[0],
                    z: p.center[1],
                }),
            )],
        )),
        None => rows.push(DevRow::info(
            "Map marker: click a plot on the M map to select it, then come back.",
        )),
    }
    let c = play.dev.coord;
    let step =
        |label: &str, dx: f32, dz: f32| btn(label, DevAction::CoordStep { dx_m: dx, dz_m: dz });
    rows.push(DevRow::heading("Coordinates"));
    rows.push(DevRow::buttons(
        format!("X (east)  {:.0} m", c[0] * VOXEL_SIZE_M),
        vec![
            step("-100", -100.0, 0.0),
            step("-10", -10.0, 0.0),
            step("-1", -1.0, 0.0),
            step("+1", 1.0, 0.0),
            step("+10", 10.0, 0.0),
            step("+100", 100.0, 0.0),
        ],
    ));
    rows.push(DevRow::buttons(
        format!("Z (north)  {:.0} m", c[1] * VOXEL_SIZE_M),
        vec![
            step("-100", 0.0, -100.0),
            step("-10", 0.0, -10.0),
            step("-1", 0.0, -1.0),
            step("+1", 0.0, 1.0),
            step("+10", 0.0, 10.0),
            step("+100", 0.0, 100.0),
        ],
    ));
    rows.push(DevRow::buttons(
        "Go",
        vec![
            btn("Teleport to X / Z", DevAction::TeleportCoord),
            btn("Use my position", DevAction::CoordFromPlayer),
        ],
    ));
    rows
}

fn misc_rows(play: &WalkablePlay, env: &DevEnv<'_>) -> Vec<DevRow> {
    let overlay = env.overlay.load(Ordering::Relaxed);
    let tint = env
        .settings
        .lock()
        .map(|s| s.lod_debug_tint)
        .unwrap_or(false);
    vec![
        DevRow::heading("Money"),
        DevRow::buttons(
            format!("Wallet  {}", format_money(play.money_pence)),
            vec![
                btn("+£1,000", DevAction::AddMoney(100_000)),
                btn("+£10,000", DevAction::AddMoney(1_000_000)),
                btn("+£100,000", DevAction::AddMoney(10_000_000)),
            ],
        ),
        DevRow::heading("Debug views"),
        DevRow::buttons(
            "Perf overlay (F3)",
            vec![toggle(
                if overlay { "On" } else { "Off" },
                DevAction::ToggleOverlay,
                overlay,
            )],
        ),
        DevRow::buttons(
            "LOD debug tint",
            vec![toggle(
                if tint { "On" } else { "Off" },
                DevAction::ToggleLodTint,
                tint,
            )],
        ),
        DevRow::heading("Field residue"),
        DevRow::buttons(
            "Particles",
            vec![toggle(
                if play.particles_on { "On" } else { "Off" },
                DevAction::ToggleParticles,
                play.particles_on,
            )],
        ),
        DevRow::buttons(
            "Residue slabs",
            vec![toggle(
                if play.residue_visible { "On" } else { "Off" },
                DevAction::ToggleResidue,
                play.residue_visible,
            )],
        ),
        DevRow::buttons(
            format!(
                "Paint kind {} amount {} radius {}",
                play.residue_kind, play.residue_amount, play.residue_radius
            ),
            vec![
                btn("Grass", DevAction::ResidueKind(1)),
                btn("Hay", DevAction::ResidueKind(2)),
                btn("Straw", DevAction::ResidueKind(3)),
                btn("Amt −", DevAction::ResidueAmount(-1)),
                btn("Amt +", DevAction::ResidueAmount(1)),
                btn("R −", DevAction::ResidueRadius(-2)),
                btn("R +", DevAction::ResidueRadius(2)),
                btn("Paint", DevAction::PaintResidue),
                btn("Clear", DevAction::ClearResidue),
            ],
        ),
        DevRow::info(residue_cursor_line(play)),
        DevRow::info(format!(
            "Particles live {} · spawns/frame {} · dirty bricks {} · restamp {:.2} ms",
            play.particles.live(),
            play.particles.spawned_frame,
            play.fields.residue_bricks_queued(),
            play.fields.last_residue_restamp_ms(),
        )),
        DevRow::info("Fly / noclip: not available (the player controller has no fly mode)."),
    ]
}

fn residue_cursor_line(play: &WalkablePlay) -> String {
    let feet = play.player.feet_position();
    let x = feet[0].floor() as i32;
    let z = feet[2].floor() as i32;
    let byte = play.fields.residue(x, z);
    format!(
        "Under feet ({x}, {z}): residue byte {byte} ({} amount {})",
        voxel_field::residue_kind(byte).label(),
        voxel_field::residue_amount(byte),
    )
}

/// Rows for the current tab, from the live session.
pub(super) fn build_rows(play: &WalkablePlay, env: &DevEnv<'_>) -> Vec<DevRow> {
    match play.dev.tab {
        DevTab::Time => time_rows(&play.clock, &play.dev.draft),
        DevTab::Vehicles => vehicle_rows(play),
        DevTab::Teleport => teleport_rows(play),
        DevTab::Misc => misc_rows(play, env),
        DevTab::Weather => dev_weather_rows(play),
    }
}

/// Rebuilds the header and rows (call every tick while open).
pub(super) fn refresh(play: &mut WalkablePlay, env: &DevEnv<'_>) {
    let rows = build_rows(play, env);
    play.dev.header = header(&play.clock);
    play.dev.set_rows(rows);
}

/// Performs `action` on the session; returns the status line.
pub(super) fn apply(play: &mut WalkablePlay, action: DevAction, env: &DevEnv<'_>) -> String {
    if let Some(msg) = apply_time_action(&action, &mut play.clock, &mut play.dev.draft) {
        log::info!("dev menu: {msg}");
        return msg;
    }
    let msg = match action {
        DevAction::SpawnTractor(kind) => match place_ahead(play) {
            Ok((pos, yaw)) => {
                play.machinery.spawn_dev_tractor(kind, pos, yaw);
                format!("{} spawned", voxel_vehicle::tractor_def(kind).name)
            }
            Err(e) => e,
        },
        DevAction::SpawnImplement(kind) => match place_ahead(play) {
            Ok((pos, yaw)) => {
                play.machinery.spawn_dev_implement(kind, pos, yaw);
                format!("{} spawned", kind.name())
            }
            Err(e) => e,
        },
        DevAction::SpawnCombine => match place_ahead(play) {
            Ok((pos, yaw)) => play.machinery.spawn_dev_combine(pos, yaw),
            Err(e) => e,
        },
        DevAction::SpawnHeader(row) => match (voxel_vehicle::HEADERS.get(row), place_ahead(play)) {
            (Some(spec), Ok((pos, yaw))) => {
                play.machinery.spawn_dev_header(spec, pos, yaw);
                format!("{} spawned", spec.name)
            }
            (_, Err(e)) => e,
            (None, _) => "No such header".to_string(),
        },
        DevAction::RecoverTractor => {
            let placed = if play.dev_actor.is_none() && play.machinery.tractor.occupied {
                let s = &play.machinery.tractor.state;
                place_at(play, [s.pos[0], s.pos[2]], s.yaw, s.pos[1])
            } else {
                place_ahead(play)
            };
            match placed {
                Ok((pos, yaw)) => {
                    play.machinery.recover_tractor(pos, yaw);
                    "Tractor upright and stopped (implements unhitched)".to_string()
                }
                Err(e) => e,
            }
        }
        DevAction::SetCondition(pct) => {
            let n = play.machinery.set_condition_all(f32::from(pct) / 100.0);
            format!("Condition set to {pct}% on {n} machines")
        }
        DevAction::BringImplement(k) => match place_ahead(play) {
            Ok((pos, yaw)) => {
                play.machinery.bring_implement(k, pos, yaw);
                "Implement moved in front of you".to_string()
            }
            Err(e) => e,
        },
        DevAction::DespawnSpawned => {
            let n = play.machinery.despawn_dev();
            format!("Despawned {n} spawned machine(s)")
        }
        DevAction::Teleport(t) => teleport(play, &t.label, t.x, t.z, env),
        DevAction::CoordStep { dx_m, dz_m } => {
            play.dev.coord[0] += dx_m * CUBES_PER_M;
            play.dev.coord[1] += dz_m * CUBES_PER_M;
            format!(
                "Target x {:.0} m, z {:.0} m",
                play.dev.coord[0] * VOXEL_SIZE_M,
                play.dev.coord[1] * VOXEL_SIZE_M
            )
        }
        DevAction::CoordFromPlayer => {
            let f = play.player.feet_position();
            play.dev.coord = [f[0], f[2]];
            "Target set to your position".to_string()
        }
        DevAction::TeleportCoord => {
            let [x, z] = play.dev.coord;
            teleport(play, "the target", x, z, env)
        }
        DevAction::AddMoney(pence) => {
            // Money belongs to the farm (host's own, or the guest's whose
            // action this is).
            let result = match play.dev_actor_name.clone() {
                Some(who) => play.economy.dev_add_money_for(&who, pence),
                None => {
                    let id = play.economy.request(crate::economy::EconCommand::Farm(
                        voxel_farms::Command::DevAddMoney { pence },
                    ));
                    play.economy
                        .take_result(id)
                        .unwrap_or_else(|| Err("Not applied.".into()))
                }
            };
            play.money_pence = play.economy.balance_pence();
            match (result, play.dev_actor_name.is_some()) {
                (Ok(_), true) => format!("Added {} to your farm", format_money(pence)),
                (Ok(_), false) => format!(
                    "Added {} · farm money {}",
                    format_money(pence),
                    format_money(play.money_pence)
                ),
                (Err(e), _) => e,
            }
        }
        DevAction::ToggleOverlay => {
            let on = !env.overlay.load(Ordering::Relaxed);
            env.overlay.store(on, Ordering::Relaxed);
            format!("Perf overlay {}", if on { "on" } else { "off" })
        }
        DevAction::ToggleLodTint => match env.settings.lock() {
            Ok(mut s) => {
                s.lod_debug_tint = !s.lod_debug_tint;
                s.save();
                format!(
                    "LOD debug tint {}",
                    if s.lod_debug_tint { "on" } else { "off" }
                )
            }
            Err(_) => "Settings are busy".to_string(),
        },
        DevAction::ToggleParticles => {
            play.particles_on = !play.particles_on;
            play.particles.set_enabled(play.particles_on);
            format!("Particles {}", if play.particles_on { "on" } else { "off" })
        }
        DevAction::ToggleResidue => {
            play.residue_visible = !play.residue_visible;
            play.fields.set_residue_visible(play.residue_visible);
            format!(
                "Residue slabs {}",
                if play.residue_visible { "on" } else { "off" }
            )
        }
        DevAction::ResidueKind(k) => {
            play.residue_kind = k.clamp(1, 3);
            format!("Residue kind {}", play.residue_kind)
        }
        DevAction::ResidueAmount(d) => {
            let next = (play.residue_amount as i16 + d as i16).clamp(1, 3) as u8;
            play.residue_amount = next;
            format!("Residue amount {}", play.residue_amount)
        }
        DevAction::ResidueRadius(d) => {
            play.residue_radius = (play.residue_radius + d).clamp(1, 32);
            format!("Residue radius {}", play.residue_radius)
        }
        DevAction::PaintResidue => {
            let feet = viewer(play).0;
            let byte = voxel_field::pack_residue(
                voxel_field::ResidueKind::from_u8(play.residue_kind),
                play.residue_amount,
            );
            let n = play.fields.paint_residue_radius(
                feet[0].floor() as i32,
                feet[2].floor() as i32,
                play.residue_radius,
                byte,
            );
            format!("Painted residue on {n} columns")
        }
        DevAction::ClearResidue => {
            let feet = viewer(play).0;
            let n = play.fields.paint_residue_radius(
                feet[0].floor() as i32,
                feet[2].floor() as i32,
                play.residue_radius,
                0,
            );
            format!("Cleared residue on {n} columns")
        }
        DevAction::Weather(id) => dev_weather_actions(play, id),
        // The session applies the checkbox (it owns the farm settings).
        DevAction::AllowGuestDev(on) => {
            if on {
                "Other players may use this menu".into()
            } else {
                "Other players can no longer use this menu".into()
            }
        }
        // Time actions returned above.
        _ => String::new(),
    };
    log::info!("dev menu: {msg}");
    msg
}

// ---------------------------------------------------------------------------
// Weather (voxel-weather dev API, docs/architecture/WEATHER.md)
// ---------------------------------------------------------------------------

/// Intensity of a "light" weather button.
const WEATHER_LIGHT: f32 = 0.35;
/// Intensity of a "heavy" weather button.
const WEATHER_HEAVY: f32 = 1.0;
/// `DevAction::Weather` ids: `100 + kind * 10 + heavy` set the weather
/// (kind = index in `WeatherKind::ALL`, Clear has one button),
/// `200 + cm` sets the snow depth, `300 + n` the wetness (0 or 1),
/// `400` toggles the hold.
const WX_SET: u32 = 100;
const WX_SNOW: u32 = 200;
const WX_WET: u32 = 300;
const WX_LOCK: u32 = 400;
/// Snow-depth buttons (cm).
const WX_SNOW_STEPS: [u32; 3] = [0, 10, 30];

fn weather_set_id(kind: WeatherKind, heavy: bool) -> u32 {
    let k = WeatherKind::ALL
        .iter()
        .position(|&w| w == kind)
        .unwrap_or(0) as u32;
    WX_SET + k * 10 + u32::from(heavy)
}

/// Rows of the Weather tab from the save's weather and clock.
pub fn weather_rows(weather: &Weather, clock: &GameClock) -> Vec<DevRow> {
    let s = weather.sample(clock);
    let locked = weather.is_locked();
    let mut rows = vec![
        DevRow::heading("Now"),
        DevRow::info(format!(
            "{}  {:.0} °C · cloud {:.0} % · rain {:.0} % · snow {:.0} %",
            s.kind,
            s.temperature_c,
            s.cloud * 100.0,
            s.rain * 100.0,
            s.snow * 100.0
        )),
        DevRow::info(format!(
            "Ground: wet {:.0} % · snow {:.1} cm{}",
            s.wetness * 100.0,
            s.snow_depth_cm,
            if locked { " · held" } else { "" }
        )),
        DevRow::heading("Set weather (lasts 6 game hours unless held)"),
    ];
    for kind in WeatherKind::ALL {
        let current = s.kind == kind;
        let buttons = if kind == WeatherKind::Clear {
            vec![toggle(
                "Clear",
                DevAction::Weather(weather_set_id(kind, false)),
                current,
            )]
        } else {
            vec![
                toggle(
                    "Light",
                    DevAction::Weather(weather_set_id(kind, false)),
                    false,
                ),
                toggle(
                    "Heavy",
                    DevAction::Weather(weather_set_id(kind, true)),
                    false,
                ),
            ]
        };
        let label = if current {
            format!("{} (now)", kind.name())
        } else {
            kind.name().to_string()
        };
        rows.push(DevRow::buttons(label, buttons));
    }
    rows.push(DevRow::heading("Ground"));
    rows.push(DevRow::buttons(
        "Snow depth",
        WX_SNOW_STEPS
            .iter()
            .map(|&cm| btn(format!("{cm} cm"), DevAction::Weather(WX_SNOW + cm)))
            .collect(),
    ));
    rows.push(DevRow::buttons(
        "Wetness",
        vec![
            btn("Dry", DevAction::Weather(WX_WET)),
            btn("Soaked", DevAction::Weather(WX_WET + 1)),
        ],
    ));
    rows.push(DevRow::buttons(
        "Hold current weather",
        vec![toggle(
            if locked { "On" } else { "Off" },
            DevAction::Weather(WX_LOCK),
            locked,
        )],
    ));
    rows.push(DevRow::heading("Forecast"));
    for day in weather.forecast_days(clock, 3) {
        let mut line = format!(
            "{} {}  {}  {:.0}–{:.0} °C",
            day.date.day,
            day.date.month_short(),
            day.kind,
            day.temp_min_c,
            day.temp_max_c
        );
        if day.rain_hours > 0 {
            line.push_str(&format!(" · rain {} h", day.rain_hours));
        }
        if day.snow_hours > 0 {
            line.push_str(&format!(" · snow {} h", day.snow_hours));
        }
        if day.snow_depth_cm > 0.05 {
            line.push_str(&format!(" · {:.0} cm lying", day.snow_depth_cm));
        }
        rows.push(DevRow::info(line));
    }
    rows
}

/// Applies Weather-tab button `id`; returns the status line.
pub fn apply_weather_action(weather: &mut Weather, id: u32) -> String {
    match id {
        WX_LOCK => {
            let on = !weather.is_locked();
            weather.set_locked(on);
            format!("Weather hold {}", if on { "on" } else { "off" })
        }
        _ if (WX_WET..WX_WET + 2).contains(&id) => {
            let w = (id - WX_WET) as f32;
            weather.set_wetness(w);
            format!("Ground wetness {:.0} %", w * 100.0)
        }
        _ if (WX_SNOW..WX_WET).contains(&id) => {
            let cm = (id - WX_SNOW) as f32;
            weather.set_snow_depth_cm(cm);
            format!("Snow depth {:.0} cm", weather.snow_depth_cm())
        }
        _ if (WX_SET..WX_SNOW).contains(&id) => {
            let k = ((id - WX_SET) / 10) as usize;
            let heavy = (id - WX_SET) % 10 == 1;
            match WeatherKind::ALL.get(k).copied() {
                Some(WeatherKind::Clear) => {
                    weather.clear();
                    "Weather: Clear".to_string()
                }
                Some(kind) => {
                    let intensity = if heavy { WEATHER_HEAVY } else { WEATHER_LIGHT };
                    weather.set_weather(kind, intensity);
                    format!(
                        "Weather: {} ({})",
                        kind.name(),
                        if heavy { "heavy" } else { "light" }
                    )
                }
                None => format!("Unknown weather button {id}"),
            }
        }
        _ => format!("Unknown weather button {id}"),
    }
}

/// Rows of the Weather tab.
pub(super) fn dev_weather_rows(play: &WalkablePlay) -> Vec<DevRow> {
    weather_rows(&play.weather, &play.clock)
}

/// Applies Weather-tab button `id` to the session; returns the status line.
pub(super) fn dev_weather_actions(play: &mut WalkablePlay, id: u32) -> String {
    apply_weather_action(&mut play.weather, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records which clock operation each action called.
    #[derive(Default)]
    struct Recorder {
        clock: GameClock,
        calls: Vec<String>,
    }

    impl ClockOps for Recorder {
        fn date(&self) -> GameDate {
            self.clock.date()
        }
        fn add_minutes(&mut self, m: u32) {
            self.calls.push(format!("add_minutes({m})"));
            self.clock.add_minutes(m);
        }
        fn add_hours(&mut self, h: u32) {
            self.calls.push(format!("add_hours({h})"));
            self.clock.add_hours(h);
        }
        fn add_days(&mut self, d: u32) {
            self.calls.push(format!("add_days({d})"));
            self.clock.add_days(d);
        }
        fn add_months(&mut self, m: u32) {
            self.calls.push(format!("add_months({m})"));
            self.clock.add_months(m);
        }
        fn set_time_of_day(&mut self, h: u8, m: u8) -> Result<(), TimeError> {
            self.calls.push(format!("set_time_of_day({h},{m})"));
            self.clock.set_time_of_day(h, m)
        }
        fn set_date(&mut self, y: i32, m: u8, d: u8) -> Result<(), TimeError> {
            self.calls.push(format!("set_date({y},{m},{d})"));
            self.clock.set_date(y, m, d)
        }
        fn time_scale(&self) -> f64 {
            self.clock.time_scale()
        }
        fn set_time_scale(&mut self, s: f64) {
            self.calls.push(format!("set_time_scale({s})"));
            self.clock.set_time_scale(s);
        }
        fn is_paused(&self) -> bool {
            self.clock.is_paused()
        }
        fn set_paused(&mut self, p: bool) {
            self.calls.push(format!("set_paused({p})"));
            self.clock.set_paused(p);
        }
    }

    fn run(actions: &[DevAction]) -> (Recorder, TimeDraft) {
        let mut rec = Recorder::default();
        let mut draft = TimeDraft::from(rec.clock.date());
        for a in actions {
            assert!(
                apply_time_action(a, &mut rec, &mut draft).is_some(),
                "{a:?}"
            );
        }
        (rec, draft)
    }

    #[test]
    fn skips_call_the_add_ops_and_count_as_played() {
        let (rec, _) = run(&[
            DevAction::AddHours(1),
            DevAction::AddHours(6),
            DevAction::AddDays(1),
            DevAction::AddMonths(1),
        ]);
        assert_eq!(
            rec.calls,
            [
                "add_hours(1)",
                "add_hours(6)",
                "add_days(1)",
                "add_months(1)"
            ]
        );
        // 7 h + 1 day + 1 month (3 days) of played time.
        let played = rec.clock.game_days_elapsed();
        assert!((played - (7.0 / 24.0 + 4.0)).abs() < 1e-6, "{played}");
    }

    #[test]
    fn next_morning_skips_forward_to_six() {
        // New saves start at 08:00: next 06:00 is 22 h ahead.
        let (rec, _) = run(&[DevAction::SkipToHour(6)]);
        assert_eq!(rec.calls, ["add_minutes(1320)"]);
        let d = rec.clock.date();
        assert_eq!((d.day, d.hour, d.minute), (2, 6, 0));
        assert!((rec.clock.game_days_elapsed() - 22.0 / 24.0).abs() < 1e-6);
    }

    #[test]
    fn minutes_until_wraps_and_never_returns_zero() {
        let at = |h, m| GameDate::new(2026, 6, 1, h, m).unwrap();
        assert_eq!(minutes_until(at(8, 0), 12), 240);
        assert_eq!(minutes_until(at(23, 30), 0), 30);
        assert_eq!(minutes_until(at(6, 0), 6), 24 * 60);
        assert_eq!(minutes_until(at(6, 1), 6), 24 * 60 - 1);
    }

    #[test]
    fn set_time_and_date_use_the_set_ops_from_the_draft() {
        let (rec, draft) = run(&[
            DevAction::TimeStep {
                hours: -9,
                minutes: 0,
            },
            DevAction::TimeStep {
                hours: 0,
                minutes: -1,
            },
            DevAction::ApplyTime,
            DevAction::DateStep {
                years: 1,
                months: -6,
                days: 2,
            },
            DevAction::ApplyDate,
        ]);
        // 08:00 − 9 h − 1 min wraps to 22:59 the same day.
        assert_eq!(draft.time_label(), "22:59");
        assert_eq!((draft.year, draft.month, draft.day), (2027, 12, 3));
        assert_eq!(rec.calls, ["set_time_of_day(22,59)", "set_date(2027,12,3)"]);
        let d = rec.clock.date();
        assert_eq!(
            (d.year, d.month, d.day, d.hour, d.minute),
            (2027, 12, 3, 22, 59)
        );
        // Calendar jumps are not played time.
        assert_eq!(rec.clock.game_days_elapsed(), 0.0);
    }

    #[test]
    fn date_draft_wraps_day_month_and_clamps_year() {
        let mut d = TimeDraft::default();
        d.step_date(-5, 0, 0);
        assert_eq!(d.year, voxel_time::EPOCH_YEAR);
        d.day = 3;
        d.step_date(0, 0, 1);
        assert_eq!(d.day, 1);
        d.month = 1;
        d.step_date(0, -1, 0);
        assert_eq!(d.month, 12);
    }

    #[test]
    fn speed_and_pause_use_the_clock_switches() {
        let (rec, _) = run(&[
            DevAction::TimeScale(600.0),
            DevAction::TogglePause,
            DevAction::TogglePause,
        ]);
        assert_eq!(
            rec.calls,
            [
                "set_time_scale(600)",
                "set_paused(true)",
                "set_paused(false)"
            ]
        );
        assert_eq!(rec.clock.time_scale(), 600.0);
    }

    #[test]
    fn non_time_actions_are_left_to_the_session() {
        let mut rec = Recorder::default();
        let mut draft = TimeDraft::default();
        assert!(apply_time_action(&DevAction::AddMoney(1), &mut rec, &mut draft).is_none());
        assert!(rec.calls.is_empty());
    }

    #[test]
    fn time_rows_offer_every_requested_control() {
        let rec = Recorder::default();
        let rows = time_rows(&rec, &TimeDraft::default());
        let actions: Vec<&DevAction> = rows
            .iter()
            .flat_map(|r| r.buttons.iter().map(|b| &b.action))
            .collect();
        for want in [
            DevAction::AddHours(1),
            DevAction::AddHours(6),
            DevAction::AddDays(1),
            DevAction::AddMonths(1),
            DevAction::SkipToHour(6),
            DevAction::ApplyTime,
            DevAction::ApplyDate,
            DevAction::TogglePause,
        ] {
            assert!(actions.contains(&&want), "{want:?}");
        }
        for h in PRESET_HOURS {
            assert!(actions.contains(&&DevAction::SkipToHour(h)));
        }
        for s in TIME_SCALES {
            assert!(actions.contains(&&DevAction::TimeScale(s)));
        }
        // ×1 is highlighted as the current speed.
        let speed = rows.iter().find(|r| r.label.starts_with("Speed")).unwrap();
        assert!(speed.buttons[0].on && !speed.buttons[1].on);
    }

    #[test]
    fn teleport_targets_list_spawn_shops_then_plots_by_number() {
        let shops = [
            ("Seeds", [10.0, 5.0, 20.0]),
            ("Tractors", [30.0, 5.0, 40.0]),
        ];
        let plots = [
            (3u16, [300.0, -30.0]),
            (1, [100.0, -10.0]),
            (2, [200.0, -20.0]),
        ];
        let t = teleport_targets([1.0, 2.0, 3.0], &shops, &plots);
        let labels: Vec<&str> = t.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Farmyard spawn", "Seeds", "Tractors", "1", "2", "3"]
        );
        assert_eq!((t[0].x, t[0].z), (1.0, 3.0));
        assert_eq!((t[2].x, t[2].z), (30.0, 40.0));
        assert_eq!((t[3].x, t[3].z), (100.0, -10.0));
        assert_eq!((t[5].x, t[5].z), (300.0, -30.0));
    }

    #[test]
    fn spawn_spot_is_in_front_and_side_on() {
        let ([x, z], yaw) = spawn_spot([0.0, 0.0, 0.0], 0.0, 7.0);
        assert!(x.abs() < 1e-3);
        assert!((z - 7.0 / VOXEL_SIZE_M).abs() < 1e-2, "{z}");
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        // Facing east (+X).
        let ([x, z], _) = spawn_spot([100.0, 0.0, 50.0], std::f32::consts::FRAC_PI_2, 1.0);
        assert!((x - (100.0 + CUBES_PER_M)).abs() < 1e-2 && (z - 50.0).abs() < 1e-2);
    }

    #[test]
    fn footprint_covers_the_rotated_box() {
        let f = footprint([0.0, 0.0], 0.0, 100.0, 200.0);
        assert_eq!(f.len(), 15);
        assert!(f.contains(&[-100, -200]) && f.contains(&[100, 200]) && f.contains(&[0, 0]));
        // Turned 90°: the long side runs along X.
        let f = footprint([0.0, 0.0], std::f32::consts::FRAC_PI_2, 100.0, 200.0);
        let max_x = f.iter().map(|p| p[0]).max().unwrap();
        let max_z = f.iter().map(|p| p[1]).max().unwrap();
        assert!(
            (199..=200).contains(&max_x) && (99..=100).contains(&max_z),
            "{f:?}"
        );
    }

    #[test]
    fn ground_search_climbs_out_of_banks_and_drops_onto_ground() {
        // Ground top at y = 10 for x < 5, a bank up to y = 30 for x >= 5.
        let world = |x: i32, y: i32, _z: i32| y <= if x < 5 { 10 } else { 30 };
        assert_eq!(ground_top(&world, 0, 0, 20, 100), Some(10));
        assert_eq!(ground_top(&world, 6, 0, 20, 100), Some(30));
        assert_eq!(ground_top(&world, 6, 0, 20, 5), None);
        let air = |_: i32, _: i32, _: i32| false;
        assert_eq!(ground_top(&air, 0, 0, 20, 100), None);
        // The machine rests on the highest column under it.
        let samples = [[0, 0], [6, 0]];
        assert_eq!(resting_y(&world, &samples, 20, 100), Some(31.0));
        assert_eq!(resting_y(&world, &[[0, 0]], 20, 100), Some(11.0));
        assert_eq!(resting_y(&air, &samples, 20, 100), None);
    }

    #[test]
    fn layout_fits_800x600_and_1080p() {
        let rec = Recorder::default();
        let rows = time_rows(&rec, &TimeDraft::default());
        for screen in [(800, 600), (1920, 1080)] {
            let l = layout(screen, &rows, 0.0);
            let [bx, by, bw, bh] = l.board;
            assert!(bx >= 0.0 && by >= 0.0);
            assert!(bx + bw <= screen.0 as f32 && by + bh <= screen.1 as f32);
            let tabs_end = l.tabs.last().map(|r| r[0] + r[2]).unwrap();
            assert!(tabs_end <= bx + bw - 24.0, "{screen:?} tabs {tabs_end}");
            for row in &l.rows {
                for b in &row.buttons {
                    assert!(b[0] + b[2] <= bx + bw - 28.0, "{screen:?} {b:?}");
                }
            }
        }
        // 1080p shows the whole Time tab without scrolling.
        let l = layout((1920, 1080), &rows, 0.0);
        assert!(
            l.content_h <= l.content[3],
            "{} > {}",
            l.content_h,
            l.content[3]
        );
    }

    #[test]
    fn keyboard_selection_skips_rows_without_buttons_and_scrolls() {
        let rec = Recorder::default();
        let mut m = DevMenu {
            surface: (800, 600),
            ..DevMenu::default()
        };
        m.set_rows(time_rows(&rec, &TimeDraft::default()));
        assert_eq!(m.sel.0, 1, "first button row, after the heading");
        for _ in 0..20 {
            m.move_row(true);
            assert!(!m.rows[m.sel.0].buttons.is_empty());
            let l = layout(m.surface, &m.rows, m.scroll);
            assert!(l.row_visible(m.sel.0), "row {} hidden", m.sel.0);
        }
        // Mouse hits find the same button the layout drew.
        let l = layout(m.surface, &m.rows, m.scroll);
        let r = l.rows[m.sel.0].buttons[0];
        assert_eq!(hit_button(&l, r[0] + 2.0, r[1] + 2.0), Some((m.sel.0, 0)));
        assert_eq!(
            hit_tab(&l, l.tabs[2][0] + 1.0, l.tabs[2][1] + 1.0),
            Some(DevTab::Teleport)
        );
    }

    #[test]
    fn tabs_parse_and_cycle() {
        assert_eq!(DevTab::parse("vehicles"), Some(DevTab::Vehicles));
        assert_eq!(DevTab::parse("money"), Some(DevTab::Misc));
        assert_eq!(DevTab::parse("nope"), None);
        assert_eq!(DevTab::Weather.offset(1), DevTab::Time);
        assert_eq!(DevTab::Time.offset(-1), DevTab::Weather);
    }

    #[test]
    fn weather_buttons_drive_the_weather_dev_api() {
        let clock = GameClock::default();
        let mut w = Weather::new(7, &clock);
        let rows = weather_rows(&w, &clock);
        let ids: Vec<u32> = rows
            .iter()
            .flat_map(|r| r.buttons.iter())
            .filter_map(|b| match b.action {
                DevAction::Weather(id) => Some(id),
                _ => None,
            })
            .collect();
        // Clear + 4 kinds × light / heavy + 3 snow depths + 2 wetness + hold.
        assert_eq!(ids.len(), 1 + 8 + 3 + 2 + 1);
        let forecast = rows.iter().position(|r| r.label == "Forecast").unwrap();
        assert_eq!(rows.len() - forecast - 1, 3, "3-day forecast");
        for &id in &ids {
            assert!(!apply_weather_action(&mut w.clone(), id).starts_with("Unknown"));
        }
        assert!(apply_weather_action(&mut w, 999).starts_with("Unknown"));

        apply_weather_action(&mut w, weather_set_id(WeatherKind::Snow, true));
        let s = w.sample(&clock);
        assert_eq!(s.kind, WeatherKind::Snow);
        assert!(s.snow > 0.5, "heavy snow falls: {s:?}");
        apply_weather_action(&mut w, weather_set_id(WeatherKind::Rain, false));
        let s = w.sample(&clock);
        assert_eq!(s.kind, WeatherKind::Rain);
        assert!(s.rain > 0.0 && s.rain < 0.6, "light rain: {s:?}");
        apply_weather_action(&mut w, weather_set_id(WeatherKind::Clear, false));
        assert_eq!(w.sample(&clock).kind, WeatherKind::Clear);

        apply_weather_action(&mut w, WX_SNOW + 30);
        assert_eq!(w.snow_depth_cm(), 30.0);
        apply_weather_action(&mut w, WX_SNOW);
        assert_eq!(w.snow_depth_cm(), 0.0);
        apply_weather_action(&mut w, WX_WET + 1);
        assert_eq!(w.wetness(), 1.0);
        apply_weather_action(&mut w, WX_WET);
        assert_eq!(w.wetness(), 0.0);

        assert!(!w.is_locked());
        assert_eq!(apply_weather_action(&mut w, WX_LOCK), "Weather hold on");
        assert!(w.is_locked());
        apply_weather_action(&mut w, WX_LOCK);
        assert!(!w.is_locked());
    }

    #[test]
    fn actions_round_trip_on_the_wire() {
        let all = [
            DevAction::AddHours(5),
            DevAction::SkipToHour(18),
            DevAction::TimeStep {
                hours: -2,
                minutes: 30,
            },
            DevAction::DateStep {
                years: 1,
                months: -3,
                days: 4,
            },
            DevAction::TimeScale(60.0),
            DevAction::SpawnTractor(TractorKind::Titan),
            DevAction::SpawnImplement(ImplementKind::Sprayer),
            DevAction::SpawnHeader(3),
            DevAction::Teleport(TeleportTarget {
                label: "Plot 12".into(),
                x: 123.5,
                z: -40.25,
            }),
            DevAction::CoordStep {
                dx_m: 1.5,
                dz_m: -2.0,
            },
            DevAction::AddMoney(-5_000),
            DevAction::ResidueAmount(-3),
            DevAction::ResidueRadius(7),
            DevAction::Weather(142),
            DevAction::AllowGuestDev(true),
            DevAction::ApplyDate,
            DevAction::TogglePause,
        ];
        for a in all {
            let bytes = encode_action(&a).expect("encodes");
            assert!(bytes.len() <= 40, "{a:?} is compact");
            assert_eq!(decode_action(&bytes), Some(a));
        }
    }

    #[test]
    fn malformed_action_bytes_are_rejected() {
        assert_eq!(decode_action(&[]), None);
        assert_eq!(decode_action(&[200]), None);
        assert_eq!(decode_action(&[0, 1, 2]), None, "truncated");
        assert_eq!(decode_action(&[5, 0]), None, "trailing byte");
        assert_eq!(decode_action(&[11, 99]), None, "unknown tractor");
        let nan = {
            let mut v = vec![9];
            v.extend(f64::NAN.to_le_bytes());
            v
        };
        assert_eq!(decode_action(&nan), None);
        // Label length longer than the data.
        assert_eq!(decode_action(&[19, 0, 0, 0, 0, 0, 0, 0, 0, 9, b'a']), None);
    }

    #[test]
    fn host_gets_the_checkbox_guests_get_banners() {
        let clock = GameClock::default();
        let mut m = DevMenu {
            surface: (1600, 900),
            ..DevMenu::default()
        };
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        let plain = m.rows.len();
        assert!(!m.rows.iter().any(|r| r.label == "Multiplayer"));

        m.set_access(DevAccess::Host {
            allow_guests: false,
        });
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        assert_eq!(m.rows.len(), plain + 1);
        let b = &m.rows[0].buttons[0];
        assert_eq!(b.text, ALLOW_GUESTS_LABEL);
        assert_eq!(b.action, DevAction::AllowGuestDev(true));
        assert!(!b.on, "off by default");
        m.set_access(DevAccess::Host { allow_guests: true });
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        assert_eq!(m.rows[0].buttons[0].action, DevAction::AllowGuestDev(false));
        assert!(m.rows[0].buttons[0].on);

        m.set_access(DevAccess::GuestLocked);
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        assert_eq!(m.rows[0].label, GUEST_LOCKED_BANNER);
        m.set_access(DevAccess::GuestAllowed);
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        assert_eq!(m.rows[0].label, GUEST_ALLOWED_BANNER);
    }

    #[test]
    fn locked_guests_produce_no_actions() {
        use voxel_engine::app::AppHandle;
        use voxel_engine::input::InputCollector;
        use voxel_engine::threads::Workers;
        let workers = Workers::start(1).expect("workers");
        let app = AppHandle::detached();
        let clock = GameClock::default();
        let binds = ControlBinds::default();
        let mut m = DevMenu {
            surface: (1600, 900),
            tab: DevTab::Time,
            open: true,
            ..DevMenu::default()
        };
        m.set_access(DevAccess::GuestLocked);
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        let l = layout(m.surface, &m.rows, 0.0);
        let (i, j) = m
            .rows
            .iter()
            .enumerate()
            .find_map(|(i, r)| (!r.buttons.is_empty()).then_some((i, 0)))
            .unwrap();
        let r = l.rows[i].buttons[j];
        let click = |at: [f32; 2]| {
            let mut c = InputCollector::default();
            c.cursor_moved(at[0], at[1]);
            c.mouse_button(MouseButton::Left, true);
            c.take_tick()
        };
        let input = click([r[0] + 3.0, r[1] + 3.0]);
        let step = StepContext {
            dt: 1.0 / 60.0,
            tick: 0,
            input: &input,
            app: &app,
            workers: &workers,
        };
        assert_eq!(m.tick_input(&step, &binds), DevInput::None);
        m.set_access(DevAccess::GuestAllowed);
        m.set_rows(time_rows(&clock, &TimeDraft::default()));
        let l = layout(m.surface, &m.rows, 0.0);
        let r = l.rows[i].buttons[j];
        let input = click([r[0] + 3.0, r[1] + 3.0]);
        let step = StepContext {
            dt: 1.0 / 60.0,
            tick: 0,
            input: &input,
            app: &app,
            workers: &workers,
        };
        assert!(matches!(m.tick_input(&step, &binds), DevInput::Action(_)));
        let _ = workers.shutdown();
    }
}
