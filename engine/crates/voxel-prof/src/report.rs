//! The F3 timing table as coloured text lines.

use crate::{AVG_WINDOW, Counter, Gauge, Group, LEVELS, LOAD, Probe, Profiler};
use std::sync::atomic::Ordering;

/// Timers whose 5 s peak stays under this are listed by name only.
const QUIET_MS: f32 = 0.1;
/// Text columns before a list wraps.
const WIDTH: usize = 64;

/// "label: a, b, c" wrapped to [`WIDTH`] columns.
fn wrapped(label: &str, items: &[String], severity: Severity) -> Vec<Line> {
    let mut out = Vec::new();
    let mut text = format!("  {label}: ");
    let mut empty = true;
    for item in items {
        if !empty && text.len() + item.len() + 2 > WIDTH {
            out.push(Line {
                text: format!("{text},"),
                severity,
            });
            text = "    ".to_string();
            empty = true;
        }
        if !empty {
            text += ", ";
        }
        text += item;
        empty = false;
    }
    out.push(Line { text, severity });
    out
}

/// One 60 FPS frame / one sim tick.
const BUDGET_MS: f32 = 1000.0 / 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Section titles and notes.
    Title,
    /// Not running, or just waiting.
    Idle,
    Ok,
    Warn,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub severity: Severity,
}

/// Colour for a timer: `avg` per frame/tick and the worst single one.
fn rate(group: Group, avg: f32, peak: f32) -> Severity {
    let (warn_avg, bad_avg, warn_peak, bad_peak) = match group {
        Group::Gpu => (8.0, 13.0, 12.0, 25.0),
        Group::SimTotal => (6.0, 12.0, 12.0, 25.0),
        _ => (2.0, 6.0, 8.0, 20.0),
    };
    if avg >= bad_avg || peak >= bad_peak {
        Severity::Bad
    } else if avg >= warn_avg || peak >= warn_peak {
        Severity::Warn
    } else {
        Severity::Ok
    }
}

fn rate_frame(ms: f32) -> Severity {
    if ms >= 33.4 {
        Severity::Bad
    } else if ms >= 17.5 {
        Severity::Warn
    } else {
        Severity::Ok
    }
}

struct Row {
    name: &'static str,
    avg: f32,
    peak: f32,
    severity: Severity,
}

impl Profiler {
    /// What is holding the frame rate back right now, in one line.
    fn verdict(&self, frame_ms: f32) -> Line {
        let top = |group| {
            self.rows(group)
                .into_iter()
                .max_by(|a, b| a.avg.total_cmp(&b.avg))
        };
        let gpu: f32 = self.rows(Group::Gpu).iter().map(|r| r.avg).sum();
        let cpu: f32 = self.rows(Group::Render).iter().map(|r| r.avg).sum();
        let cap = LEVELS[Gauge::FpsCap as usize].load(Ordering::Relaxed);
        let cap_sleep = self.row(Probe::FrameCap).avg;
        let text = if cap > 0 && cap_sleep >= frame_ms * 0.4 {
            format!("FPS cap - Max FPS is {cap} (Video settings)")
        } else if frame_ms < 17.5 {
            "nothing, 60 FPS or better".to_string()
        } else if gpu >= cpu && gpu >= frame_ms * 0.6 {
            let name = top(Group::Gpu).map_or("", |r| r.name);
            format!("GPU - {name}")
        } else if cpu >= frame_ms * 0.5 {
            let name = top(Group::Render).map_or("", |r| r.name);
            format!("CPU - {name}")
        } else {
            "waiting on GPU / vsync / driver".to_string()
        };
        Line {
            text: format!("BOTTLENECK NOW: {text}"),
            severity: rate_frame(frame_ms),
        }
    }

    fn row(&self, probe: Probe) -> Row {
        let Some(last) = self.history.back().map(|r| r.end) else {
            return Row {
                name: probe.name(),
                avg: 0.0,
                peak: 0.0,
                severity: Severity::Idle,
            };
        };
        let group = probe.group();
        let sim = matches!(group, Group::Sim | Group::SimTotal);
        let (mut sum, mut units, mut peak, mut ran) = (0.0, 0u32, 0.0f32, false);
        for frame in &self.history {
            let slot = frame.slots[probe as usize];
            ran |= slot.calls > 0;
            // Sim rows are per tick, the rest per frame.
            peak = peak.max(if sim { slot.max_ms } else { slot.sum_ms });
            if last.saturating_duration_since(frame.end) <= AVG_WINDOW {
                sum += slot.sum_ms;
                units += match group {
                    Group::Sim | Group::SimTotal => frame.slots[Probe::SimTick as usize].calls,
                    // Timestamps arrive a few frames late.
                    Group::Gpu => slot.calls,
                    _ => 1,
                };
            }
        }
        let avg = if units > 0 { sum / units as f32 } else { 0.0 };
        let severity = match group {
            _ if !ran => Severity::Idle,
            Group::Wait => Severity::Idle,
            _ => rate(group, avg, peak),
        };
        Row {
            name: probe.name(),
            avg,
            peak,
            severity,
        }
    }

    /// Rows of one group, the worst first.
    fn rows(&self, group: Group) -> Vec<Row> {
        let mut rows: Vec<Row> = Probe::ALL
            .iter()
            .filter(|p| p.group() == group)
            .map(|&p| self.row(p))
            .collect();
        rows.sort_by(|a, b| b.peak.total_cmp(&a.peak));
        rows
    }

    pub fn lines(&self) -> Vec<Line> {
        let mut out = Vec::with_capacity(64);
        let line = |text: String, severity| Line { text, severity };
        let format = |r: &Row| Line {
            text: format!(
                "  {:<28}{:>7.2}{:>8.2}{:>6.0}%",
                r.name,
                r.avg,
                r.peak,
                r.avg / BUDGET_MS * 100.0
            ),
            severity: r.severity,
        };
        // Busy rows in full; idle or negligible ones just by name.
        let table = |out: &mut Vec<Line>, rows: &[Row]| {
            let (busy, quiet): (Vec<&Row>, Vec<&Row>) =
                rows.iter().partition(|r| r.peak >= QUIET_MS);
            out.extend(busy.into_iter().map(format));
            if !quiet.is_empty() {
                let names: Vec<String> = quiet.iter().map(|r| r.name.to_string()).collect();
                out.extend(wrapped("under 0.1 ms / idle", &names, Severity::Idle));
            }
        };
        let title = |name: &str| {
            line(
                format!("{name:<30}{:>7}{:>8}{:>7}", "avg ms", "peak 5s", "budget"),
                Severity::Title,
            )
        };

        let last = self.history.back().map(|r| r.end);
        let recent = || {
            self.history.iter().filter(move |r| {
                last.is_some_and(|l| l.saturating_duration_since(r.end) <= AVG_WINDOW)
            })
        };
        let frames = recent().count().max(1) as f32;
        let frame_avg = recent().map(|r| r.dt_ms).sum::<f32>() / frames;
        let frame_peak = self.history.iter().map(|r| r.dt_ms).fold(0.0, f32::max);

        out.push(self.verdict(frame_avg));
        out.push(title("RENDER CPU (sets your FPS)"));
        out.push(line(
            format!("  {:<28}{frame_avg:>7.2}{frame_peak:>8.2}", "Whole frame"),
            rate_frame(frame_peak),
        ));
        let render = self.rows(Group::Render);
        let measured: f32 = render.iter().map(|r| r.avg).sum();
        let waits = self.rows(Group::Wait);
        let waited: f32 = waits.iter().map(|r| r.avg).sum();
        let other = (frame_avg - measured - waited).max(0.0);
        table(&mut out, &render);
        table(&mut out, &waits);
        out.push(line(
            format!("  {:<28}{other:>7.2}", "Unmeasured (driver / OS)"),
            rate(Group::Render, other, 0.0),
        ));

        out.push(title("GPU"));
        let gpu = self.rows(Group::Gpu);
        if gpu.iter().all(|r| r.severity == Severity::Idle) {
            out.push(line(
                "  no GPU timestamps on this adapter".into(),
                Severity::Idle,
            ));
        } else {
            table(&mut out, &gpu);
        }

        out.push(title("GAME LOGIC (60 ticks/s)"));
        let totals: Vec<Row> = self.rows(Group::SimTotal);
        out.extend(totals.iter().map(format));
        let parts = self.rows(Group::Sim);
        table(&mut out, &parts);
        let tick = self.row(Probe::SimTick).avg;
        let other = (tick - parts.iter().map(|r| r.avg).sum::<f32>()).max(0.0);
        out.push(line(
            format!("  {:<28}{other:>7.2}", "Rest of the tick"),
            rate(Group::Sim, other, 0.0),
        ));

        let level = |g: Gauge| LEVELS[g as usize].load(Ordering::Relaxed);
        let span: f32 = recent().map(|r| r.dt_ms).sum::<f32>().max(1.0) / 1000.0;
        let per_s = |c: Counter| recent().map(|r| r.counts[c as usize]).sum::<u64>() as f32 / span;
        out.push(line("WORLD / LOADING".into(), Severity::Title));
        out.push(line(
            format!(
                "  bricks on GPU {}  stream queue {}  upload {:.0}/s {:.1} MB/s",
                level(Gauge::ResidentBricks),
                level(Gauge::StreamPending),
                per_s(Counter::UploadBricks),
                per_s(Counter::UploadBytes) / 1e6
            ),
            Severity::Ok,
        ));
        out.push(line(
            format!(
                "  field redraw queue {}  vehicles drawn {}  working tools {}  particles {}",
                level(Gauge::FieldPending),
                level(Gauge::Vehicles),
                level(Gauge::ActiveImplements),
                level(Gauge::Particles)
            ),
            Severity::Ok,
        ));
        if let Ok(load) = LOAD.lock()
            && !load.is_empty()
        {
            let total: f32 = load.iter().map(|s| s.1).sum();
            let mut slow = load.clone();
            slow.sort_by(|a, b| b.1.total_cmp(&a.1));
            let slow: Vec<String> = slow
                .iter()
                .take(3)
                .map(|(n, s)| format!("{n} {s:.1}s"))
                .collect();
            out.extend(wrapped(
                &format!("level load {total:.1}s"),
                &slow,
                Severity::Ok,
            ));
        }

        let spikes = &self.spikes;
        out.push(line(
            format!("LAG SPIKES (frames over 33 ms): {}", spikes.total),
            Severity::Title,
        ));
        if !spikes.culprits.is_empty() {
            let mut worst: Vec<_> = spikes.culprits.iter().collect();
            worst.sort_by(|a, b| b.1.cmp(a.1));
            let worst: Vec<String> = worst
                .iter()
                .take(3)
                .map(|(n, c)| format!("{n} x{c}"))
                .collect();
            out.extend(wrapped("most often", &worst, Severity::Bad));
        }
        for spike in spikes.recent.iter().rev() {
            let mut parts: Vec<String> = spike
                .parts
                .iter()
                .take(2)
                .chain(spike.gpu.iter().take(1))
                .chain(spike.sim.iter().take(2))
                .map(|(n, ms)| format!("{n} {ms:.0}"))
                .collect();
            parts.push(format!("unmeasured {:.0}", spike.unmeasured_ms));
            let label = format!("{:.0} ms", spike.frame_ms);
            out.extend(wrapped(&label, &parts, rate_frame(spike.frame_ms)));
        }
        out
    }
}
