//! Rolling frame-time window and derived FPS numbers.
//!
//! # Definitions (locked for this overlay)
//!
//! | Label | Meaning |
//! |---|---|
//! | **FPS** | Frames counted in the window ÷ window span (seconds). Same as 1000 / mean frame ms when the window is full of contiguous frames. |
//! | **Low avg (1%)** | Mean of the *slowest* `max(1, ceil(n×0.01))` frame times in the window, converted to FPS (`1000 / mean_ms`). This is the usual “1% lows” average, not a single percentile sample. |
//! | **High avg (99%)** | Mean of the *fastest* `max(1, ceil(n×0.01))` frame times in the window, as FPS. |
//! | **Frame** | Mean frame time in the window, milliseconds. |
//!
//! **Window:** frames whose end timestamps fall inside the last
//! [`WINDOW`] of wall time (default **1.0 s**). Older samples are dropped on
//! each push. Need at least one sample to report numbers; with fewer than
//! [`MIN_SAMPLES_FOR_PERCENTILES`] samples, low/high avg equal the plain FPS.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Rolling window length for FPS / percentile averages.
pub const WINDOW: Duration = Duration::from_millis(1000);

/// Below this count, low/high avg fall back to the plain average FPS.
pub const MIN_SAMPLES_FOR_PERCENTILES: usize = 50;

/// Fraction of samples used for low avg (slowest) and high avg (fastest).
pub const TAIL_FRACTION: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameStats {
    /// Average FPS over the window (frames / span).
    pub fps: f32,
    /// 1% low average FPS (slowest tail).
    pub low_avg_fps: f32,
    /// 99% high average FPS (fastest tail).
    pub high_avg_fps: f32,
    /// Mean frame time in milliseconds.
    pub frame_ms: f32,
    /// Number of frames currently in the window.
    pub samples: usize,
    /// Span of the window in milliseconds (last_end − first_end, or 0).
    pub window_ms: f32,
}

impl FrameStats {
    pub const EMPTY: Self = Self {
        fps: 0.0,
        low_avg_fps: 0.0,
        high_avg_fps: 0.0,
        frame_ms: 0.0,
        samples: 0,
        window_ms: 0.0,
    };
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    /// Instant when this frame ended (after present / after timing).
    end: Instant,
    duration: Duration,
}

/// Ring of recent frame durations.
#[derive(Debug, Clone)]
pub struct FrameTimeWindow {
    samples: VecDeque<Sample>,
    window: Duration,
}

impl Default for FrameTimeWindow {
    fn default() -> Self {
        Self::new(WINDOW)
    }
}

impl FrameTimeWindow {
    pub fn new(window: Duration) -> Self {
        Self {
            samples: VecDeque::with_capacity(256),
            window,
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Records a frame that ended at `end` and lasted `duration`.
    pub fn push(&mut self, end: Instant, duration: Duration) {
        self.samples.push_back(Sample { end, duration });
        self.evict(end);
    }

    /// Convenience: frame ended `now`, lasted `duration`.
    pub fn push_now(&mut self, duration: Duration) {
        self.push(Instant::now(), duration);
    }

    fn evict(&mut self, now: Instant) {
        while let Some(front) = self.samples.front() {
            if now.saturating_duration_since(front.end) > self.window {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn stats(&self) -> FrameStats {
        compute_stats(self.samples.iter().map(|s| s.duration), self.span())
    }

    fn span(&self) -> Duration {
        match (self.samples.front(), self.samples.back()) {
            (Some(first), Some(last)) => last.end.saturating_duration_since(first.end),
            _ => Duration::ZERO,
        }
    }
}

/// Pure function used by tests: `durations` in chronological order, `span` =
/// wall time covering them (may be zero for a single sample).
pub fn compute_stats(durations: impl IntoIterator<Item = Duration>, span: Duration) -> FrameStats {
    let mut ms: Vec<f64> = durations
        .into_iter()
        .map(|d| d.as_secs_f64() * 1000.0)
        .collect();
    let n = ms.len();
    if n == 0 {
        return FrameStats::EMPTY;
    }

    let sum_ms: f64 = ms.iter().sum();
    let mean_ms = sum_ms / n as f64;

    // Prefer frames/span when we have a real wall span; otherwise 1000/mean.
    let fps = if span > Duration::from_millis(1) && n > 1 {
        n as f64 / span.as_secs_f64()
    } else if mean_ms > 0.0 {
        1000.0 / mean_ms
    } else {
        0.0
    };

    let (low_avg, high_avg) = if n < MIN_SAMPLES_FOR_PERCENTILES {
        (fps, fps)
    } else {
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let tail = ((n as f64) * TAIL_FRACTION).ceil() as usize;
        let tail = tail.max(1).min(n);
        // Slowest frames = highest ms = end of sorted list.
        let slow_mean = mean(&ms[n - tail..]);
        let fast_mean = mean(&ms[..tail]);
        (
            if slow_mean > 0.0 {
                1000.0 / slow_mean
            } else {
                0.0
            },
            if fast_mean > 0.0 {
                1000.0 / fast_mean
            } else {
                0.0
            },
        )
    };

    FrameStats {
        fps: fps as f32,
        low_avg_fps: low_avg as f32,
        high_avg_fps: high_avg as f32,
        frame_ms: mean_ms as f32,
        samples: n,
        window_ms: span.as_secs_f64() as f32 * 1000.0,
    }
}

fn mean(slice: &[f64]) -> f64 {
    if slice.is_empty() {
        0.0
    } else {
        slice.iter().sum::<f64>() / slice.len() as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(v: u64) -> Duration {
        Duration::from_millis(v)
    }

    #[test]
    fn empty_window_is_zero() {
        assert_eq!(compute_stats([], Duration::ZERO), FrameStats::EMPTY);
    }

    #[test]
    fn single_16ms_frame_is_62_5_fps() {
        // 1000/16 = 62.5
        let s = compute_stats([ms(16)], Duration::ZERO);
        assert!((s.fps - 62.5).abs() < 0.01);
        assert!((s.frame_ms - 16.0).abs() < 0.01);
        assert_eq!(s.samples, 1);
        // Below MIN_SAMPLES_FOR_PERCENTILES → low/high == fps
        assert!((s.low_avg_fps - s.fps).abs() < 0.01);
        assert!((s.high_avg_fps - s.fps).abs() < 0.01);
    }

    #[test]
    fn hundred_equal_frames_fps_from_span() {
        // 100 frames over exactly 1.0 s → 100 FPS, 10 ms mean.
        let durations = vec![ms(10); 100];
        let s = compute_stats(durations, Duration::from_secs(1));
        assert!((s.fps - 100.0).abs() < 0.01, "fps={}", s.fps);
        assert!((s.frame_ms - 10.0).abs() < 0.01);
        // All equal → low/high == avg
        assert!((s.low_avg_fps - 100.0).abs() < 0.01);
        assert!((s.high_avg_fps - 100.0).abs() < 0.01);
    }

    #[test]
    fn one_percent_lows_and_highs_hand_computed() {
        // 100 samples: 99 × 10 ms + 1 × 20 ms.
        // Tail size = ceil(100*0.01) = 1.
        // Low avg = 1000/20 = 50 FPS.
        // High avg = 1000/10 = 100 FPS.
        // Mean ms = (99*10 + 20)/100 = 10.1 → fps from span 100/1s = 100.
        let mut durations = vec![ms(10); 99];
        durations.push(ms(20));
        let s = compute_stats(durations, Duration::from_secs(1));
        assert!((s.fps - 100.0).abs() < 0.01);
        assert!((s.frame_ms - 10.1).abs() < 0.01);
        assert!((s.low_avg_fps - 50.0).abs() < 0.01, "low={}", s.low_avg_fps);
        assert!(
            (s.high_avg_fps - 100.0).abs() < 0.01,
            "high={}",
            s.high_avg_fps
        );
    }

    #[test]
    fn one_percent_tail_with_200_samples() {
        // 200 samples: 198 × 8 ms, 2 × 40 ms.
        // Tail = ceil(200*0.01) = 2.
        // Low avg mean ms = 40 → 25 FPS.
        // High avg mean ms = 8 → 125 FPS.
        let mut durations = vec![ms(8); 198];
        durations.push(ms(40));
        durations.push(ms(40));
        let s = compute_stats(durations, Duration::from_millis(1600));
        // 200 / 1.6 s = 125 FPS
        assert!((s.fps - 125.0).abs() < 0.01, "fps={}", s.fps);
        assert!((s.low_avg_fps - 25.0).abs() < 0.01, "low={}", s.low_avg_fps);
        assert!(
            (s.high_avg_fps - 125.0).abs() < 0.01,
            "high={}",
            s.high_avg_fps
        );
    }

    #[test]
    fn window_evicts_old_samples() {
        let mut w = FrameTimeWindow::new(Duration::from_millis(100));
        let t0 = Instant::now();
        w.push(t0, ms(10));
        w.push(t0 + ms(50), ms(10));
        w.push(t0 + ms(150), ms(10)); // evicts the first (150-0 > 100)
        assert_eq!(w.len(), 2);
    }
}
