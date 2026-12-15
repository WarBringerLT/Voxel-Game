//! Crop calendar: sowing windows, growth by month, ripening and withering.
//!
//! Data lives in `assets/crops.toml` (embedded at build time); the contract
//! and the table are in `docs/architecture/CROPS_AND_SEASONS.md`.
//!
//! Time here is in **game days**. "Calendar days" are days since 1 Jan of
//! the clock's epoch (`GameClock::seconds_since_epoch() / 86 400`), so the
//! month of calendar day `d` is `(d / 3) % 12`. Growth only depends on the
//! sowing moment (calendar day + elapsed days) and the elapsed game days
//! since then: the crop's own calendar runs on from its sowing date, so a
//! calendar jump (`set_date`) changes nothing while time skips (`add_days`,
//! `add_months`) and normal play grow it.

use std::sync::OnceLock;

use serde::Deserialize;
use voxel_time::{DAYS_PER_MONTH, DAYS_PER_YEAR, MONTHS_PER_YEAR};

use crate::crop::CropKind;

/// Contents of `assets/crops.toml`, embedded at build time.
pub const CROPS_TOML: &str = include_str!("../../../../assets/crops.toml");

/// Yield lost per month a late sowing lies from the nearest best month.
pub const LATE_SOW_PENALTY_PER_MONTH: f32 = 0.20;
/// Lowest sowing factor a late month can give.
pub const LATE_SOW_FLOOR: f32 = 0.40;
/// Growth below this fraction still shows the drilled seed rows.
pub const EMERGE_PROGRESS: f32 = 0.08;

const MONTH_DAYS: f64 = DAYS_PER_MONTH as f64;

/// One crop's calendar (see the module docs for units).
#[derive(Debug, Clone, PartialEq)]
pub struct CropCalendar {
    pub kind: CropKind,
    /// Bit `m - 1` set for each best sowing month `m`.
    pub sow: u16,
    pub late_sow: u16,
    pub harvest: u16,
    /// Growth gained per month in the ground, Jan … Dec.
    pub growth: [f32; 12],
    pub growth_months: f32,
    pub ripe_months: f32,
    pub wither_months: f32,
    /// Stages on the field HUD.
    pub stages: u8,
}

#[derive(Debug, Deserialize)]
struct CropsFile {
    crop: Vec<CropRow>,
}

#[derive(Debug, Deserialize)]
struct CropRow {
    id: String,
    sow: Vec<u8>,
    #[serde(default)]
    late_sow: Vec<u8>,
    harvest: Vec<u8>,
    growth: [f32; 12],
    growth_months: f32,
    ripe_months: f32,
    wither_months: f32,
    stages: u8,
}

/// Error from a bad `crops.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarError(pub String);

impl std::fmt::Display for CalendarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "crops.toml: {}", self.0)
    }
}

impl std::error::Error for CalendarError {}

fn mask(months: &[u8], what: &str, id: &str) -> Result<u16, CalendarError> {
    let mut m = 0u16;
    for &month in months {
        if !(1..=12).contains(&month) {
            return Err(CalendarError(format!(
                "{id}: {what} month {month} not 1–12"
            )));
        }
        m |= 1 << (month - 1);
    }
    Ok(m)
}

fn kind_from_id(id: &str) -> Option<CropKind> {
    CropKind::SEEDS.into_iter().find(|k| k.id() == id)
}

/// Parses a crop calendar file. Every seed crop must appear exactly once.
pub fn parse_calendars(text: &str) -> Result<Vec<CropCalendar>, CalendarError> {
    let file: CropsFile = toml::from_str(text).map_err(|e| CalendarError(e.to_string()))?;
    let mut out: Vec<CropCalendar> = Vec::new();
    for row in file.crop {
        let kind = kind_from_id(&row.id)
            .ok_or_else(|| CalendarError(format!("unknown crop id {:?}", row.id)))?;
        if out.iter().any(|c| c.kind == kind) {
            return Err(CalendarError(format!("{} listed twice", row.id)));
        }
        let sow = mask(&row.sow, "sow", &row.id)?;
        let late_sow = mask(&row.late_sow, "late_sow", &row.id)?;
        if sow == 0 {
            return Err(CalendarError(format!("{}: no sowing month", row.id)));
        }
        if sow & late_sow != 0 {
            return Err(CalendarError(format!(
                "{}: month both sow and late_sow",
                row.id
            )));
        }
        let ok = |v: f32| v.is_finite() && v >= 0.0;
        if !row.growth.iter().all(|&g| ok(g) && g <= 4.0)
            || !(row.growth_months.is_finite() && row.growth_months > 0.0)
            || !ok(row.ripe_months)
            || !ok(row.wither_months)
        {
            return Err(CalendarError(format!("{}: bad growth numbers", row.id)));
        }
        let yearly: f32 = row.growth.iter().sum();
        if yearly <= 0.0 {
            return Err(CalendarError(format!("{}: never grows", row.id)));
        }
        out.push(CropCalendar {
            kind,
            sow,
            late_sow,
            harvest: mask(&row.harvest, "harvest", &row.id)?,
            growth: row.growth,
            growth_months: row.growth_months,
            ripe_months: row.ripe_months,
            wither_months: row.wither_months,
            stages: row.stages.clamp(1, 9),
        });
    }
    for kind in CropKind::SEEDS {
        if !out.iter().any(|c| c.kind == kind) {
            return Err(CalendarError(format!("{} missing", kind.id())));
        }
    }
    Ok(out)
}

/// The embedded calendars.
pub fn calendars() -> &'static [CropCalendar] {
    static CAL: OnceLock<Vec<CropCalendar>> = OnceLock::new();
    CAL.get_or_init(|| {
        parse_calendars(CROPS_TOML).unwrap_or_else(|e| panic!("embedded crops.toml: {e}"))
    })
}

/// Calendar of `kind` (`Other` uses wheat's).
pub fn calendar(kind: CropKind) -> &'static CropCalendar {
    let kind = if kind == CropKind::Other {
        CropKind::Wheat
    } else {
        kind
    };
    calendars()
        .iter()
        .find(|c| c.kind == kind)
        .unwrap_or(&calendars()[0])
}

/// Month 1–12 of calendar day `day`.
pub fn month_of_day(day: f64) -> u8 {
    let m = (day / MONTH_DAYS)
        .floor()
        .rem_euclid(MONTHS_PER_YEAR as f64) as u8;
    m + 1
}

/// Whether sowing in `month` is best, late (penalised) or refused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SowWindow {
    Best,
    /// Allowed with this yield factor.
    Late(f32),
    Refused,
}

impl CropCalendar {
    pub fn is_best_sow(&self, month: u8) -> bool {
        (1..=12).contains(&month) && self.sow & (1 << (month - 1)) != 0
    }

    pub fn is_late_sow(&self, month: u8) -> bool {
        (1..=12).contains(&month) && self.late_sow & (1 << (month - 1)) != 0
    }

    pub fn is_harvest(&self, month: u8) -> bool {
        (1..=12).contains(&month) && self.harvest & (1 << (month - 1)) != 0
    }

    /// Sowing rule for `month` (1–12).
    pub fn window(&self, month: u8) -> SowWindow {
        if self.is_best_sow(month) {
            SowWindow::Best
        } else if self.is_late_sow(month) {
            SowWindow::Late(self.late_factor(month))
        } else {
            SowWindow::Refused
        }
    }

    /// Yield factor for sowing in `month`; `None` when sowing is refused.
    ///
    /// Curve: best month 1.0; a late month loses
    /// [`LATE_SOW_PENALTY_PER_MONTH`] per month of distance to the nearest
    /// best month (around the year), never below [`LATE_SOW_FLOOR`].
    pub fn sow_factor(&self, month: u8) -> Option<f32> {
        match self.window(month) {
            SowWindow::Best => Some(1.0),
            SowWindow::Late(f) => Some(f),
            SowWindow::Refused => None,
        }
    }

    fn late_factor(&self, month: u8) -> f32 {
        let d = (1..=12u8)
            .filter(|&b| self.is_best_sow(b))
            .map(|b| {
                let diff = (i32::from(b) - i32::from(month)).rem_euclid(12);
                diff.min(12 - diff)
            })
            .min()
            .unwrap_or(6);
        (1.0 - LATE_SOW_PENALTY_PER_MONTH * d as f32).max(LATE_SOW_FLOOR)
    }

    /// Short month list such as "Sep, Oct, Mar".
    pub fn months_label(mask: u16) -> String {
        (1..=12u8)
            .filter(|m| mask & (1 << (m - 1)) != 0)
            .map(voxel_time::month_short_name)
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn rate(&self, month: u8) -> f64 {
        f64::from(self.growth[(month as usize - 1).min(11)])
    }

    /// Growth (in growth months) gained in the ground from calendar day
    /// `start` for `span` days.
    pub fn growth_between(&self, start: f64, span: f64) -> f64 {
        self.walk_forward(start, span, f64::INFINITY).0
    }

    /// Walks forward from `start` for at most `span` days, stopping early
    /// when growth reaches `target`. Returns (growth, days walked).
    fn walk_forward(&self, start: f64, span: f64, target: f64) -> (f64, f64) {
        let mut t = start;
        let end = start + span.max(0.0);
        let mut grown = 0.0;
        // A whole year grows at least something (checked on parse), so this
        // stops within a few years even for a far target.
        let max_steps = (span / MONTH_DAYS).ceil() as usize + 2;
        for _ in 0..max_steps.min(12 * 400) {
            if t >= end {
                break;
            }
            let next = ((t / MONTH_DAYS).floor() + 1.0) * MONTH_DAYS;
            let seg = next.min(end) - t;
            let rate = self.rate(month_of_day(t));
            let gain = rate * seg / MONTH_DAYS;
            if grown + gain >= target && rate > 0.0 {
                let need = (target - grown) * MONTH_DAYS / rate;
                return (target, t + need - start);
            }
            grown += gain;
            t = next.min(end);
        }
        (grown, t - start)
    }

    /// Game days from sowing on calendar day `sown_day` until ripe.
    pub fn days_to_ripe_from_sowing(&self, sown_day: f64) -> f64 {
        let target = f64::from(self.growth_months);
        let (g, days) = self.walk_forward(sown_day, 4.0 * DAYS_PER_YEAR as f64, target);
        if g >= target { days } else { f64::INFINITY }
    }

    /// Days to sow before calendar day `now` so the crop holds `growth`
    /// growth months at `now` (inverse of [`growth_between`](Self::growth_between)).
    pub fn span_for_growth(&self, now: f64, growth: f64) -> f64 {
        let mut t = now;
        let mut left = growth.max(0.0);
        let mut span = 0.0;
        for _ in 0..(12 * 4) {
            if left <= 0.0 {
                break;
            }
            let start = ((t / MONTH_DAYS).ceil() - 1.0) * MONTH_DAYS;
            let seg = t - start;
            let rate = self.rate(month_of_day(start + 1e-6));
            let gain = rate * seg / MONTH_DAYS;
            if gain >= left && rate > 0.0 {
                span += left * MONTH_DAYS / rate;
                break;
            }
            left -= gain;
            span += seg;
            t = start;
        }
        span
    }

    /// State of a crop sown on calendar day `sown_day`, `span` game days later.
    pub fn state(&self, sown_day: f64, span: f64, sow_factor: f32) -> CropState {
        let span = span.max(0.0);
        let target = f64::from(self.growth_months);
        let ripe_after = self.days_to_ripe_from_sowing(sown_day);
        let now_day = sown_day + span;
        let month = month_of_day(now_day);
        if span < ripe_after {
            let grown = self.growth_between(sown_day, span);
            let progress = (grown / target).clamp(0.0, 0.9999) as f32;
            return CropState {
                progress,
                ripe: false,
                withered: false,
                days_to_ripe: (ripe_after - span) as f32,
                yield_factor: sow_factor,
                dormant: self.rate(month) <= 0.0,
            };
        }
        let since = (span - ripe_after) / MONTH_DAYS;
        let ripe = f64::from(self.ripe_months);
        let wither = f64::from(self.wither_months);
        let fade = if since <= ripe {
            1.0
        } else if wither <= 0.0 {
            0.0
        } else {
            (1.0 - (since - ripe) / wither).clamp(0.0, 1.0)
        };
        CropState {
            progress: 1.0,
            ripe: true,
            withered: fade <= 0.0,
            days_to_ripe: 0.0,
            yield_factor: sow_factor * fade as f32,
            dormant: false,
        }
    }
}

/// Snapshot of one sown crop at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropState {
    /// 0 at sowing → 1 when ripe.
    pub progress: f32,
    /// Ready to harvest (also while withering).
    pub ripe: bool,
    /// Left too long: yield is 0.
    pub withered: bool,
    /// Game days until ripe (0 once ripe).
    pub days_to_ripe: f32,
    /// Sowing factor × withering (what a harvest now would give, 0–1).
    pub yield_factor: f32,
    /// This month gives no growth (winter).
    pub dormant: bool,
}

impl CropState {
    /// Visual stage: 0 = seed rows, 1 seedling, 2 growing, 3 mature, 4 ripe.
    pub fn visual_stage(&self) -> u8 {
        visual_stage(self.progress, self.ripe)
    }

    /// What the field's plants look like now: 0 = seed rows,
    /// 1 ..= [`GROWTH_STEPS`] growing a little taller each step,
    /// [`RIPE_STEP`] the final ripe form.
    pub fn visual_step(&self) -> u8 {
        if self.ripe {
            RIPE_STEP
        } else if self.progress < EMERGE_PROGRESS {
            0
        } else {
            let t = (self.progress - EMERGE_PROGRESS) / (1.0 - EMERGE_PROGRESS);
            ((t * f32::from(GROWTH_STEPS)) as u8 + 1).min(GROWTH_STEPS)
        }
    }

    /// HUD stage `n` of `stages` (1-based). The last stage means ripe, so a
    /// crop still growing stops one short of it.
    pub fn hud_stage(&self, stages: u8) -> u8 {
        if self.ripe {
            stages
        } else {
            ((self.progress * stages as f32).floor() as u8 + 1)
                .clamp(1, stages.saturating_sub(1).max(1))
        }
    }

    /// Multiplier on harvested amount now: ripe crops give their yield
    /// factor, unripe ones that fraction scaled by growth progress.
    pub fn harvest_factor(&self) -> f32 {
        if self.ripe {
            self.yield_factor
        } else {
            self.yield_factor * self.progress
        }
    }
}

/// Height steps a crop grows through between emerging and ripening.
pub const GROWTH_STEPS: u8 = 32;
/// [`CropState::visual_step`] of a ripe crop.
pub const RIPE_STEP: u8 = GROWTH_STEPS + 1;

/// Growth fraction a growing step (1 ..= [`GROWTH_STEPS`]) stands for.
pub fn step_progress(step: u8) -> f32 {
    let n = f32::from(step.clamp(1, GROWTH_STEPS) - 1);
    EMERGE_PROGRESS + (1.0 - EMERGE_PROGRESS) * n / f32::from(GROWTH_STEPS)
}

/// Visual stage for a growth fraction (see [`CropState::visual_stage`]).
pub fn visual_stage(progress: f32, ripe: bool) -> u8 {
    if ripe {
        4
    } else if progress < EMERGE_PROGRESS {
        0
    } else if progress < 0.3 {
        1
    } else if progress < 0.6 {
        2
    } else {
        3
    }
}

/// Growth fraction the stock map's generated stage stands for on 1 Jun
/// (0 seedling … 3 ripe). Each sits inside its visual stage band.
pub fn stock_progress(stage_index: u32) -> f32 {
    match stage_index {
        0 => 0.12,
        1 => 0.35,
        2 => 0.70,
        _ => 1.0,
    }
}

/// Game days in a calendar year (36).
pub fn days_per_year() -> f64 {
    DAYS_PER_YEAR as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month_start(month: u8) -> f64 {
        // 2026 → year 0 of the epoch.
        (month as f64 - 1.0) * MONTH_DAYS
    }

    #[test]
    fn embedded_table_parses_and_covers_every_seed() {
        assert_eq!(calendars().len(), CropKind::SEEDS.len());
        for kind in CropKind::SEEDS {
            let c = calendar(kind);
            assert_eq!(c.kind, kind);
            assert!(c.sow != 0);
            assert!(c.harvest != 0);
        }
        assert_eq!(calendar(CropKind::Other).kind, CropKind::Wheat);
    }

    #[test]
    fn wheat_sowing_windows_match_the_table() {
        let w = calendar(CropKind::Wheat);
        assert_eq!(w.window(9), SowWindow::Best);
        assert_eq!(w.window(10), SowWindow::Best);
        assert_eq!(w.window(3), SowWindow::Best);
        assert_eq!(w.window(6), SowWindow::Refused);
        assert_eq!(w.window(1), SowWindow::Refused);
        assert_eq!(CropCalendar::months_label(w.sow), "Mar, Sep, Oct");
    }

    #[test]
    fn yield_curve_penalises_late_months() {
        let w = calendar(CropKind::Wheat);
        assert_eq!(w.sow_factor(10), Some(1.0));
        // Nov is 1 month from Oct, Apr 1 month from Mar.
        assert!((w.sow_factor(11).unwrap() - 0.8).abs() < 1e-6);
        assert!((w.sow_factor(4).unwrap() - 0.8).abs() < 1e-6);
        assert_eq!(w.sow_factor(7), None);
        let s = calendar(CropKind::Sunflower);
        // Jun is 1 month after May.
        assert!((s.sow_factor(6).unwrap() - 0.8).abs() < 1e-6);
        // A made-up far month bottoms out at the floor.
        let mut far = s.clone();
        far.late_sow |= 1 << 11; // Dec, 7 months from May
        assert!((far.sow_factor(12).unwrap() - LATE_SOW_FLOOR).abs() < 1e-6);
    }

    #[test]
    fn best_window_sowings_ripen_inside_the_harvest_window() {
        for c in calendars() {
            for month in 1..=12u8 {
                if !c.is_best_sow(month) {
                    continue;
                }
                // First and last moment of the sowing month.
                for sown in [month_start(month), month_start(month) + MONTH_DAYS - 0.01] {
                    let ripe = sown + c.days_to_ripe_from_sowing(sown);
                    assert!(ripe.is_finite(), "{:?} never ripens", c.kind);
                    // Ripening exactly on 1 Jul is ready in July.
                    let m = month_of_day(ripe + 1e-6);
                    assert!(
                        c.is_harvest(m),
                        "{:?} sown in month {month} ripens in month {m}",
                        c.kind
                    );
                }
            }
        }
    }

    #[test]
    fn wheat_sown_in_september_is_ready_on_1_july() {
        let w = calendar(CropKind::Wheat);
        let sep = month_start(9);
        let days = w.days_to_ripe_from_sowing(sep);
        let jul_next = days_per_year() + month_start(7);
        assert!((sep + days - jul_next).abs() < 1e-6, "{days}");
        // Midway through the winter it is dormant and only partly grown.
        let jan = days_per_year() + month_start(1) + 1.0;
        let s = w.state(sep, jan - sep, 1.0);
        assert!(s.dormant && !s.ripe);
        assert!((s.progress - 0.2).abs() < 1e-3, "{}", s.progress);
    }

    #[test]
    fn growth_stage_follows_elapsed_time() {
        let c = calendar(CropKind::Potato);
        let apr = month_start(4);
        let at = |span: f64| c.state(apr, span, 1.0);
        assert_eq!(at(0.0).visual_stage(), 0);
        assert_eq!(at(0.5).visual_stage(), 0); // 4 % grown: seed rows
        assert_eq!(at(1.0).visual_stage(), 1);
        assert_eq!(at(4.0).visual_stage(), 2); // 1.33 / 4 months
        assert_eq!(at(9.0).visual_stage(), 3); // 3 / 4
        assert_eq!(at(12.0).visual_stage(), 4); // ripe 1 Aug
        assert!(at(12.0).ripe);
        assert_eq!(at(11.0).days_to_ripe, 1.0);
        assert_eq!(at(0.0).hud_stage(4), 1);
        assert_eq!(at(12.0).hud_stage(4), 4);
        // Stages only go up with time.
        let mut last = 0.0;
        for k in 0..200 {
            let p = at(k as f64 * 0.1).progress;
            assert!(p >= last);
            last = p;
        }
    }

    #[test]
    fn ripe_crops_wither_after_their_window() {
        let c = calendar(CropKind::Wheat); // ripe 1 month, wither 1 month
        let sep = month_start(9);
        let ripe = c.days_to_ripe_from_sowing(sep);
        let at = |extra: f64| c.state(sep, ripe + extra, 0.8);
        assert_eq!(at(1.0).yield_factor, 0.8);
        assert!((at(MONTH_DAYS * 1.5).yield_factor - 0.4).abs() < 1e-4);
        let gone = at(MONTH_DAYS * 2.0 + 0.1);
        assert!(gone.withered && gone.ripe);
        assert_eq!(gone.yield_factor, 0.0);
        assert_eq!(gone.harvest_factor(), 0.0);
    }

    #[test]
    fn span_for_growth_inverts_growth_between() {
        for c in calendars() {
            for now in [15.0, 16.5, 30.0, 40.0] {
                for g in [0.3, 1.0, 2.5] {
                    let span = c.span_for_growth(now, g);
                    let back = c.growth_between(now - span, span);
                    assert!((back - g).abs() < 1e-6, "{:?} {now} {g}: {back}", c.kind);
                }
            }
        }
    }

    #[test]
    fn bad_tables_are_rejected() {
        assert!(parse_calendars("crop = []").is_err());
        let one = CROPS_TOML.replace("sow = [9, 10, 3]", "sow = [13]");
        assert!(parse_calendars(&one).is_err());
        let twice = CROPS_TOML.replace("id = \"carrot\"", "id = \"wheat\"");
        assert!(parse_calendars(&twice).is_err());
    }
}
