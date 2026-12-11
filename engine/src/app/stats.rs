//! Frame-time and tick-time statistics.

use std::time::Duration;

/// Live statistics for a HUD or the title bar. Cheap to copy.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameStats {
    /// Frames presented so far.
    pub frames: u64,
    /// Time between the last two presents, in milliseconds.
    pub frame_ms: f32,
    /// Mean frame time over the recent window (up to
    /// [`RECENT_FRAMES`] frames).
    pub avg_frame_ms: f32,
    /// Worst frame time in the recent window.
    pub max_frame_ms: f32,
    /// `1000 / avg_frame_ms`, or 0 before two frames have been presented.
    pub fps: f32,
    /// CPU time the last frame spent in the render hook and the submit. It
    /// leaves out waiting for the swapchain, so with VSync on it shows the
    /// headroom that `frame_ms` hides.
    pub render_ms: f32,
    /// Simulation ticks finished so far.
    pub sim_ticks: u64,
    /// CPU time of the last simulation tick, in milliseconds.
    pub sim_ms: f32,
}

/// Number of frames in the recent window of [`FrameStats`].
pub const RECENT_FRAMES: usize = 120;

/// Summary of a series of durations, in milliseconds. Written at process exit
/// for unattended runs on the reference PC.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TimeSummary {
    /// Number of measurements.
    pub count: u64,
    pub avg_ms: f32,
    pub min_ms: f32,
    pub max_ms: f32,
    /// Median.
    pub p50_ms: f32,
    /// 99th percentile: 1 % of measurements were slower than this.
    pub p99_ms: f32,
}

/// Collects one series of durations and summarises it.
///
/// Keeps every sample up to a cap (about 2.4 hours at 120 fps); past the cap
/// only count, mean, minimum and maximum keep updating, and the percentiles
/// describe the samples kept.
#[derive(Debug, Clone, Default)]
pub(crate) struct TimeSeries {
    samples: Vec<f32>,
    count: u64,
    sum_ms: f64,
    min_ms: f32,
    max_ms: f32,
    last_ms: f32,
    recent: Vec<f32>,
    recent_next: usize,
}

impl TimeSeries {
    const MAX_SAMPLES: usize = 1 << 20;

    pub fn record(&mut self, duration: Duration) {
        let ms = duration.as_secs_f32() * 1000.0;
        if self.count == 0 {
            self.min_ms = ms;
            self.max_ms = ms;
        } else {
            self.min_ms = self.min_ms.min(ms);
            self.max_ms = self.max_ms.max(ms);
        }
        self.count += 1;
        self.sum_ms += f64::from(ms);
        self.last_ms = ms;
        if self.samples.len() < Self::MAX_SAMPLES {
            self.samples.push(ms);
        }
        if self.recent.len() < RECENT_FRAMES {
            self.recent.push(ms);
        } else {
            self.recent[self.recent_next] = ms;
        }
        self.recent_next = (self.recent_next + 1) % RECENT_FRAMES;
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn last_ms(&self) -> f32 {
        self.last_ms
    }

    /// Mean and maximum over the recent window.
    pub fn recent(&self) -> (f32, f32) {
        if self.recent.is_empty() {
            return (0.0, 0.0);
        }
        let sum: f32 = self.recent.iter().sum();
        let max = self.recent.iter().copied().fold(0.0, f32::max);
        (sum / self.recent.len() as f32, max)
    }

    pub fn summary(&self) -> TimeSummary {
        if self.count == 0 {
            return TimeSummary::default();
        }
        let mut sorted = self.samples.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        TimeSummary {
            count: self.count,
            avg_ms: (self.sum_ms / self.count as f64) as f32,
            min_ms: self.min_ms,
            max_ms: self.max_ms,
            p50_ms: percentile(&sorted, 0.50),
            p99_ms: percentile(&sorted, 0.99),
        }
    }
}

/// Nearest-rank percentile of an ascending slice.
fn percentile(sorted: &[f32], fraction: f64) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (fraction * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

/// Everything the render and sim threads measure, behind one mutex.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatsCollector {
    pub frames: u64,
    pub frame_times: TimeSeries,
    pub render_times: TimeSeries,
    pub sim_times: TimeSeries,
}

impl StatsCollector {
    pub fn live(&self) -> FrameStats {
        let (avg_frame_ms, max_frame_ms) = self.frame_times.recent();
        FrameStats {
            frames: self.frames,
            frame_ms: self.frame_times.last_ms(),
            avg_frame_ms,
            max_frame_ms,
            fps: if avg_frame_ms > 0.0 {
                1000.0 / avg_frame_ms
            } else {
                0.0
            },
            render_ms: self.render_times.last_ms(),
            sim_ticks: self.sim_times.count(),
            sim_ms: self.sim_times.last_ms(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(ms: impl IntoIterator<Item = u64>) -> TimeSeries {
        let mut series = TimeSeries::default();
        for value in ms {
            series.record(Duration::from_millis(value));
        }
        series
    }

    #[test]
    fn summary_of_one_to_a_hundred() {
        let summary = series(1..=100).summary();
        assert_eq!(summary.count, 100);
        assert_eq!(summary.min_ms, 1.0);
        assert_eq!(summary.max_ms, 100.0);
        assert_eq!(summary.avg_ms, 50.5);
        assert_eq!(summary.p50_ms, 50.0);
        assert_eq!(summary.p99_ms, 99.0);
    }

    #[test]
    fn empty_and_single_sample_summaries() {
        assert_eq!(TimeSeries::default().summary(), TimeSummary::default());
        let summary = series([7]).summary();
        assert_eq!(
            (
                summary.min_ms,
                summary.max_ms,
                summary.p50_ms,
                summary.p99_ms
            ),
            (7.0, 7.0, 7.0, 7.0)
        );
    }

    #[test]
    fn recent_window_forgets_old_frames() {
        let mut frames = series(std::iter::repeat_n(100, 10));
        assert_eq!(frames.recent(), (100.0, 100.0));
        for _ in 0..RECENT_FRAMES {
            frames.record(Duration::from_millis(10));
        }
        assert_eq!(frames.recent(), (10.0, 10.0));
        // The run summary still remembers the slow start.
        assert_eq!(frames.summary().max_ms, 100.0);
    }

    #[test]
    fn live_stats_derive_fps_from_the_recent_mean() {
        let mut collector = StatsCollector::default();
        assert_eq!(collector.live().fps, 0.0);

        collector.frames = 3;
        collector.frame_times = series([20, 20]);
        collector.render_times = series([2, 4]);
        collector.sim_times = series([1, 1, 3]);
        let live = collector.live();
        assert_eq!(live.frames, 3);
        assert_eq!(live.frame_ms, 20.0);
        assert_eq!(live.avg_frame_ms, 20.0);
        assert_eq!(live.fps, 50.0);
        assert_eq!(live.render_ms, 4.0);
        assert_eq!(live.sim_ticks, 3);
        assert_eq!(live.sim_ms, 3.0);
    }
}
