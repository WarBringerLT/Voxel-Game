//! Fixed-step clock for the simulation thread.

use std::time::Duration;

/// Turns elapsed wall time into a number of fixed simulation steps.
///
/// ```
/// use std::time::Duration;
/// use voxel_engine::app::FixedStep;
///
/// let mut clock = FixedStep::new(60);
/// assert_eq!(clock.advance(Duration::from_millis(10)), 0); // not a full step yet
/// assert_eq!(clock.advance(Duration::from_millis(10)), 1); // 20 ms banked, one 16.67 ms step due
/// assert_eq!(clock.advance(Duration::from_millis(40)), 2); // remainder carries over
/// ```
#[derive(Debug, Clone)]
pub struct FixedStep {
    step: Duration,
    accumulated: Duration,
    max_catch_up: u32,
    dropped: Duration,
}

impl FixedStep {
    /// Steps a stalled simulation may run back to back before the backlog is
    /// dropped. Without a limit, a simulation slower than real time would
    /// fall further behind on every iteration.
    pub const MAX_CATCH_UP_STEPS: u32 = 8;

    /// A clock that steps `hz` times per second. `hz` must not be zero.
    pub fn new(hz: u32) -> Self {
        assert!(hz > 0, "simulation rate must be at least 1 Hz");
        Self {
            step: Duration::from_secs(1) / hz,
            accumulated: Duration::ZERO,
            max_catch_up: Self::MAX_CATCH_UP_STEPS,
            dropped: Duration::ZERO,
        }
    }

    /// Length of one step.
    pub fn step(&self) -> Duration {
        self.step
    }

    /// Adds `elapsed` wall time and returns how many steps are now due, at
    /// most [`Self::MAX_CATCH_UP_STEPS`]. Time beyond that limit is dropped:
    /// the simulation slows down instead of spiralling.
    pub fn advance(&mut self, elapsed: Duration) -> u32 {
        self.accumulated += elapsed;
        let due = self.accumulated.as_nanos() / self.step.as_nanos();
        let steps = due.min(u128::from(self.max_catch_up)) as u32;
        self.accumulated -= self.step * steps;
        if self.accumulated >= self.step {
            let remainder =
                Duration::from_nanos((self.accumulated.as_nanos() % self.step.as_nanos()) as u64);
            self.dropped += self.accumulated - remainder;
            self.accumulated = remainder;
        }
        steps
    }

    /// Wall time until the next step is due.
    pub fn until_next(&self) -> Duration {
        self.step.saturating_sub(self.accumulated)
    }

    /// Total wall time dropped because the simulation could not keep up.
    pub fn dropped(&self) -> Duration {
        self.dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn one_second_at_60_hz_is_60_steps_however_it_is_sliced() {
        for slice_ms in [1, 3, 7, 16, 17, 33, 100] {
            let mut clock = FixedStep::new(60);
            let mut steps = 0;
            let mut elapsed = 0;
            while elapsed < 1000 {
                let slice = slice_ms.min(1000 - elapsed);
                steps += clock.advance(MS * slice);
                elapsed += slice;
            }
            // 1 s / 60 is rounded down to whole nanoseconds, so the 60th step
            // is due a few nanoseconds before the second ends.
            assert_eq!(steps, 60, "slice {slice_ms} ms");
            assert_eq!(clock.dropped(), Duration::ZERO);
        }
    }

    #[test]
    fn remainder_carries_between_calls() {
        let mut clock = FixedStep::new(50); // 20 ms
        assert_eq!(clock.advance(MS * 19), 0);
        assert_eq!(clock.until_next(), MS);
        assert_eq!(clock.advance(MS), 1);
        assert_eq!(clock.until_next(), MS * 20);
        assert_eq!(clock.advance(MS * 45), 2);
        assert_eq!(clock.until_next(), MS * 15);
    }

    #[test]
    fn a_long_stall_is_capped_and_the_backlog_is_dropped() {
        let mut clock = FixedStep::new(100); // 10 ms
        let steps = clock.advance(Duration::from_secs(2) + MS * 3);
        assert_eq!(steps, FixedStep::MAX_CATCH_UP_STEPS);
        // 2003 ms arrived, 80 ms ran, 3 ms stays banked, the rest is dropped.
        assert_eq!(clock.dropped(), MS * 1920);
        assert_eq!(clock.until_next(), MS * 7);
        assert_eq!(clock.advance(MS * 7), 1);
    }

    #[test]
    #[should_panic(expected = "at least 1 Hz")]
    fn zero_hz_is_rejected() {
        let _ = FixedStep::new(0);
    }
}
