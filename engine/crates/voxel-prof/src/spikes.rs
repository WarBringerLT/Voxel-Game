//! Catches long frames and notes which timers filled them.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};

use crate::{FrameRecord, Group, Probe};

/// A frame at least this long (under 30 FPS) is a spike.
pub(crate) const SPIKE_MS: f32 = 33.4;
/// Frames ignored after entering play (first-use GPU work).
pub(crate) const WARMUP_FRAMES: u32 = 90;
const KEEP: usize = 3;

#[derive(Debug, Clone)]
pub struct Spike {
    pub frame_ms: f32,
    /// Seconds into play.
    pub at_s: f32,
    /// Biggest render-thread and wait timers in the frame.
    pub parts: Vec<(&'static str, f32)>,
    /// Frame time no timer covers.
    pub unmeasured_ms: f32,
    /// Slow game-logic timers and GPU passes seen during the frame.
    pub sim: Vec<(&'static str, f32)>,
    pub gpu: Vec<(&'static str, f32)>,
}

impl Spike {
    pub(crate) fn text(&self) -> String {
        let list = |v: &[(&str, f32)]| {
            v.iter()
                .map(|(n, ms)| format!("{n} {ms:.1}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut s = format!(
            "SPIKE t={:.1}s frame {:.0} ms | render: {} | unmeasured {:.1}",
            self.at_s,
            self.frame_ms,
            list(&self.parts),
            self.unmeasured_ms
        );
        if !self.gpu.is_empty() {
            s += &format!(" | gpu: {}", list(&self.gpu));
        }
        if !self.sim.is_empty() {
            s += &format!(" | game logic: {}", list(&self.sim));
        }
        s
    }
}

#[derive(Default)]
pub(crate) struct Spikes {
    pub recent: VecDeque<Spike>,
    pub total: u32,
    /// Spikes per biggest contributor.
    pub culprits: BTreeMap<&'static str, u32>,
    play_frames: u32,
    play_ms: f32,
    log: Option<Sender<String>>,
}

impl Spikes {
    /// Lines are written on their own thread so a slow disk (or a virus
    /// scanner) cannot add a hitch of its own.
    pub fn open_log(&mut self, path: PathBuf) {
        let (tx, rx) = channel::<String>();
        let spawned = std::thread::Builder::new()
            .name("vx-prof-log".into())
            .spawn(move || {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let mut file = match std::fs::File::create(&path) {
                    Ok(file) => file,
                    Err(error) => {
                        log::warn!("no spike log at {}: {error}", path.display());
                        return;
                    }
                };
                log::info!("frame spikes are written to {}", path.display());
                for line in rx {
                    let _ = writeln!(file, "{line}");
                }
            });
        if spawned.is_ok() {
            self.log = Some(tx);
        }
    }

    /// Clears spike tallies and warm-up counters (keeps the log channel).
    pub(crate) fn reset(&mut self) {
        self.recent.clear();
        self.total = 0;
        self.culprits.clear();
        self.play_frames = 0;
        self.play_ms = 0.0;
    }

    pub fn check(&mut self, frame: &FrameRecord, in_play: bool) {
        if !in_play {
            self.play_frames = 0;
            return;
        }
        self.play_frames = self.play_frames.saturating_add(1);
        self.play_ms += frame.dt_ms;
        if self.play_frames <= WARMUP_FRAMES || frame.dt_ms < SPIKE_MS {
            return;
        }
        let top = |groups: &[Group], min: f32, n: usize| {
            let mut v: Vec<(&'static str, f32)> = Probe::ALL
                .iter()
                .filter(|p| groups.contains(&p.group()))
                .map(|&p| (p.name(), frame.slots[p as usize].sum_ms))
                .filter(|&(_, ms)| ms >= min)
                .collect();
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            v.truncate(n);
            v
        };
        let measured: f32 = Probe::ALL
            .iter()
            .filter(|p| matches!(p.group(), Group::Render | Group::Wait))
            .map(|&p| frame.slots[p as usize].sum_ms)
            .sum();
        let spike = Spike {
            frame_ms: frame.dt_ms,
            at_s: self.play_ms / 1000.0,
            parts: top(&[Group::Render, Group::Wait], 0.5, 4),
            unmeasured_ms: (frame.dt_ms - measured).max(0.0),
            sim: top(&[Group::Sim, Group::SimTotal], 4.0, 4),
            gpu: top(&[Group::Gpu], 4.0, 3),
        };
        let culprit = match spike.parts.first() {
            Some(&(name, ms)) if ms >= spike.unmeasured_ms => name,
            _ => "unmeasured (driver / OS)",
        };
        *self.culprits.entry(culprit).or_default() += 1;
        self.total += 1;
        let line = spike.text();
        log::debug!("{line}");
        if let Some(log) = &self.log {
            let _ = log.send(line);
        }
        self.recent.push_back(spike);
        while self.recent.len() > KEEP {
            self.recent.pop_front();
        }
    }
}
