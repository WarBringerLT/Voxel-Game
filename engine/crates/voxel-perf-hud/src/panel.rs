//! Formats the overlay lines. Labels state units and denominators in-panel
//! where space allows so a screenshot is self-explanatory.

use crate::sample::{HostSample, MetricValue};
use crate::stats::FrameStats;

/// Extra display fields the game fills in (not measured by this crate alone).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DisplayInfo {
    /// Selected wgpu adapter name (e.g. "NVIDIA GeForce RTX 3060 Laptop GPU").
    pub adapter_name: String,
    /// Backbuffer / surface width × height in pixels.
    pub width: u32,
    pub height: u32,
}

/// CPU-side cost of the last overlay update + encode, for the Overlay line.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OverlayCost {
    /// Wall time spent building text + recording draw commands (not GPU time).
    pub cpu_micros: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PanelModel {
    pub frames: FrameStats,
    pub host: HostSample,
    pub display: DisplayInfo,
    pub cost: OverlayCost,
    /// When false the renderer draws nothing (F3 off).
    pub enabled: bool,
}

impl PanelModel {
    /// Builds the multi-line panel text (English, monospace).
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::with_capacity(10);
        if !self.enabled {
            return lines;
        }

        let f = &self.frames;
        if f.samples == 0 {
            lines.push("FPS   —".into());
            lines.push("Low   —  (1% avg)   High  —  (99% avg)".into());
            lines.push("Frame — ms".into());
        } else {
            lines.push(format!("FPS   {:>6.1}", f.fps));
            lines.push(format!(
                "Low   {:>6.1} (1% avg)  High {:>6.1} (99% avg)",
                f.low_avg_fps, f.high_avg_fps
            ));
            lines.push(format!(
                "Frame {:>6.2} ms   (window 1.0 s, n={})",
                f.frame_ms, f.samples
            ));
        }

        lines.push(format!(
            "CPU   process {:>5}   system {:>5}   (% of all logical CPUs / machine)",
            fmt_pct(self.host.cpu_process_pct),
            fmt_pct(self.host.cpu_system_pct),
        ));
        lines.push(format!(
            "RAM   process {:>7}   ({}) of system {}",
            fmt_mib(self.host.ram_process_mib),
            fmt_pct(self.host.ram_process_pct_of_system),
            fmt_mib(self.host.ram_system_total_mib),
        ));
        lines.push(format!(
            "GPU   util {:>5}   VRAM {} / {}",
            fmt_pct(self.host.gpu_util_pct),
            fmt_mib(self.host.vram_used_mib),
            fmt_mib(self.host.vram_total_mib),
        ));

        let adapter = if self.display.adapter_name.is_empty() {
            "—"
        } else {
            truncate(&self.display.adapter_name, 42)
        };
        lines.push(format!("GPU   adapter {adapter}"));

        if self.display.width > 0 && self.display.height > 0 {
            lines.push(format!(
                "Res   {}×{}   Overlay {:>5.2} ms (CPU encode)",
                self.display.width,
                self.display.height,
                self.cost.cpu_micros as f64 / 1000.0,
            ));
        } else {
            lines.push(format!(
                "Res   —   Overlay {:>5.2} ms (CPU encode)",
                self.cost.cpu_micros as f64 / 1000.0,
            ));
        }

        lines.push("F3 toggles this panel".into());
        lines
    }
}

fn fmt_pct(v: MetricValue) -> String {
    match v {
        MetricValue::Value(x) => format!("{x:>4.1}%"),
        MetricValue::Na => " n/a".into(),
    }
}

fn fmt_mib(v: MetricValue) -> String {
    match v {
        MetricValue::Value(x) => format!("{x:.0} MiB"),
        MetricValue::Na => "n/a".into(),
    }
}

fn truncate(s: &str, max_chars: usize) -> &str {
    if s.chars().count() <= max_chars {
        s
    } else {
        // Keep ASCII path simple: byte truncate only when all chars are 1 byte.
        if s.is_ascii() { &s[..max_chars] } else { s }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::HostSample;
    use crate::stats::FrameStats;
    use std::time::Instant;

    #[test]
    fn disabled_panel_has_no_lines() {
        let model = PanelModel {
            frames: FrameStats::EMPTY,
            host: HostSample::unavailable(),
            display: DisplayInfo::default(),
            cost: OverlayCost::default(),
            enabled: false,
        };
        assert!(model.lines().is_empty());
    }

    #[test]
    fn labels_spell_out_na_and_percentiles() {
        let model = PanelModel {
            frames: FrameStats {
                fps: 60.0,
                low_avg_fps: 45.0,
                high_avg_fps: 72.0,
                frame_ms: 16.67,
                samples: 60,
                window_ms: 1000.0,
            },
            host: HostSample {
                cpu_process_pct: MetricValue::Value(8.5),
                cpu_system_pct: MetricValue::Value(22.0),
                ram_process_mib: MetricValue::Value(512.0),
                ram_process_pct_of_system: MetricValue::Value(3.2),
                ram_system_total_mib: MetricValue::Value(16384.0),
                gpu_util_pct: MetricValue::Na,
                vram_used_mib: MetricValue::Na,
                vram_total_mib: MetricValue::Na,
                taken_at: Instant::now(),
            },
            display: DisplayInfo {
                adapter_name: "llvmpipe".into(),
                width: 1920,
                height: 1080,
            },
            cost: OverlayCost { cpu_micros: 120 },
            enabled: true,
        };
        let text = model.lines().join("\n");
        assert!(text.contains("1% avg"));
        assert!(text.contains("99% avg"));
        assert!(text.contains("n/a"));
        assert!(text.contains("process"));
        assert!(text.contains("1920×1080"));
        assert!(text.contains("F3"));
    }
}
