//! The pedal calibration wizard (`docs/ux/STEERING_WHEEL.md`): a pure state
//! machine the Wheel tab drives. No hardware, no timing — the caller feeds it
//! one sample of raw pedal values per tick and it walks through
//! *rest → press accelerator → press brake → press clutch → done*, recording
//! each pedal's rest position, travel and noise so it can emit a
//! [`PedalConfig`].
//!
//! The wizard is direction-agnostic: it records the min and max each pedal
//! reaches, so an inverted pedal calibrates the same as a normal one.

use crate::bindings::PedalConfig;

/// Which pedal a [`CalibrationStep`] is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationStep {
    /// Hold the wheel still; we sample the rest position and noise.
    Rest,
    /// Press the accelerator to the floor, then release.
    PressAccelerator,
    /// Press the brake to the floor, then release.
    PressBrake,
    /// Press the clutch to the floor, then release (skipped when the wheel has
    /// no clutch).
    PressClutch,
    /// Finished; call [`CalibrationWizard::finish`].
    Done,
}

/// Samples for one pedal.
#[derive(Debug, Clone, Copy, Default)]
struct PedalSamples {
    /// Lowest raw value seen (in the press step).
    min: f32,
    /// Highest raw value seen (in the press step).
    max: f32,
    /// Lowest raw value seen while at rest.
    rest_min: f32,
    /// Highest raw value seen while at rest.
    rest_max: f32,
    /// Whether the press step has seen a value above [`PRESS_THRESHOLD`].
    armed: bool,
    /// Whether the press step saw a release after arming (full travel captured).
    done: bool,
}

/// Number of rest samples before the wizard advances.
const REST_SAMPLES: usize = 30;
/// A press counts once the pedal passes this.
const PRESS_THRESHOLD: f32 = 0.6;
/// A release counts once the pedal drops back below this.
const RELEASE_THRESHOLD: f32 = 0.2;

/// The calibration wizard. Feed it raw pedal values (`[accel, brake, clutch]`,
/// each `0.0..=1.0`) once per tick.
#[derive(Debug, Clone)]
pub struct CalibrationWizard {
    step: CalibrationStep,
    has_clutch: bool,
    rest_count: usize,
    samples: [PedalSamples; 3],
}

impl CalibrationWizard {
    /// Start a wizard for a wheel with or without a clutch pedal.
    pub fn new(has_clutch: bool) -> Self {
        Self {
            step: CalibrationStep::Rest,
            has_clutch,
            rest_count: 0,
            samples: [PedalSamples::default(); 3],
        }
    }

    /// The current step.
    pub fn step(&self) -> CalibrationStep {
        self.step
    }

    /// `true` once the wizard has reached [`CalibrationStep::Done`].
    pub fn is_done(&self) -> bool {
        self.step == CalibrationStep::Done
    }

    /// Feed one tick of raw pedal values, `[accel, brake, clutch]`.
    pub fn feed(&mut self, raw: [f32; 3]) {
        if self.step == CalibrationStep::Done {
            return;
        }
        match self.step {
            CalibrationStep::Rest => {
                for (i, s) in self.samples.iter_mut().enumerate() {
                    let v = raw[i].clamp(0.0, 1.0);
                    if self.rest_count == 0 {
                        s.rest_min = v;
                        s.rest_max = v;
                    } else {
                        s.rest_min = s.rest_min.min(v);
                        s.rest_max = s.rest_max.max(v);
                    }
                }
                self.rest_count += 1;
                if self.rest_count >= REST_SAMPLES {
                    self.step = CalibrationStep::PressAccelerator;
                }
            }
            CalibrationStep::PressAccelerator => self.feed_press(0, raw[0]),
            CalibrationStep::PressBrake => self.feed_press(1, raw[1]),
            CalibrationStep::PressClutch => self.feed_press(2, raw[2]),
            CalibrationStep::Done => {}
        }
    }

    fn feed_press(&mut self, idx: usize, value: f32) {
        let v = value.clamp(0.0, 1.0);
        let s = &mut self.samples[idx];
        s.min = s.min.min(v);
        s.max = s.max.max(v);
        let rest = (s.rest_min + s.rest_max) * 0.5;
        if (v - rest).abs() >= PRESS_THRESHOLD {
            s.armed = true;
        }
        if s.armed && (v - rest).abs() <= RELEASE_THRESHOLD {
            s.done = true;
        }
        if s.done {
            self.advance(idx);
        }
    }

    fn advance(&mut self, finished: usize) {
        self.step = match finished {
            0 => CalibrationStep::PressBrake,
            1 => {
                if self.has_clutch {
                    CalibrationStep::PressClutch
                } else {
                    CalibrationStep::Done
                }
            }
            _ => CalibrationStep::Done,
        };
    }

    /// Turn the collected samples into per-pedal configs. Call once
    /// [`is_done`](Self::is_done) is `true`. Returns `[accel, brake, clutch]`.
    pub fn finish(&self) -> [PedalConfig; 3] {
        self.samples.map(|s| pedal_config(&s))
    }
}

/// One pedal's samples → a [`PedalConfig`].
fn pedal_config(s: &PedalSamples) -> PedalConfig {
    let rest_mid = (s.rest_min + s.rest_max) * 0.5;
    // A pedal that rests high reads inverted.
    let invert = rest_mid > 0.5;
    // Rest position in the post-invert space.
    let rest = if invert { 1.0 - rest_mid } else { rest_mid };
    // Travel is direction-agnostic.
    let travel = (s.max - s.min).clamp(0.0, 1.0);
    // Full physical travel should map to 100% effect; keep a sane floor so a
    // barely-moved pedal does not amplify noise.
    let range_pct = (travel * 100.0).clamp(10.0, 100.0);
    // Noise band at rest, plus the calibrated rest itself, with a small margin.
    let noise = (s.rest_max - s.rest_min).max(0.0);
    let rest_deadzone = (noise + 0.01).clamp(0.02, 0.2);
    PedalConfig {
        invert,
        rest,
        rest_deadzone,
        range_pct,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feed `value` on pedal `idx` for `n` ticks.
    fn feed_n(w: &mut CalibrationWizard, idx: usize, value: f32, n: usize) {
        for _ in 0..n {
            let mut raw = [0.0f32; 3];
            raw[idx] = value;
            w.feed(raw);
        }
    }

    /// Run the whole rest phase.
    fn pass_rest(w: &mut CalibrationWizard) {
        for _ in 0..REST_SAMPLES {
            w.feed([0.0; 3]);
        }
    }

    #[test]
    fn starts_at_rest_and_advances_after_samples() {
        let mut w = CalibrationWizard::new(true);
        assert_eq!(w.step(), CalibrationStep::Rest);
        assert!(!w.is_done());
        pass_rest(&mut w);
        assert_eq!(w.step(), CalibrationStep::PressAccelerator);
    }

    #[test]
    fn press_then_release_advances_through_the_chain() {
        let mut w = CalibrationWizard::new(true);
        pass_rest(&mut w);
        // Accelerator: press to 1.0, hold, release.
        feed_n(&mut w, 0, 1.0, 10);
        assert_eq!(w.step(), CalibrationStep::PressAccelerator); // still holding
        feed_n(&mut w, 0, 0.0, 5);
        assert_eq!(w.step(), CalibrationStep::PressBrake);
        // Brake.
        feed_n(&mut w, 1, 1.0, 10);
        feed_n(&mut w, 1, 0.0, 5);
        assert_eq!(w.step(), CalibrationStep::PressClutch);
        // Clutch.
        feed_n(&mut w, 2, 1.0, 10);
        feed_n(&mut w, 2, 0.0, 5);
        assert_eq!(w.step(), CalibrationStep::Done);
        assert!(w.is_done());
    }

    #[test]
    fn clutch_step_is_skipped_without_a_clutch() {
        let mut w = CalibrationWizard::new(false);
        pass_rest(&mut w);
        feed_n(&mut w, 0, 1.0, 10);
        feed_n(&mut w, 0, 0.0, 5);
        assert_eq!(w.step(), CalibrationStep::PressBrake);
        feed_n(&mut w, 1, 1.0, 10);
        feed_n(&mut w, 1, 0.0, 5);
        // No clutch → straight to done.
        assert_eq!(w.step(), CalibrationStep::Done);
    }

    #[test]
    fn a_partial_press_does_not_advance() {
        let mut w = CalibrationWizard::new(true);
        pass_rest(&mut w);
        // Never reaches PRESS_THRESHOLD.
        feed_n(&mut w, 0, 0.3, 50);
        assert_eq!(w.step(), CalibrationStep::PressAccelerator);
    }

    #[test]
    fn finish_reports_invert_and_travel() {
        let mut w = CalibrationWizard::new(true);
        pass_rest(&mut w);
        // Normal pedal: rest ~0.02, full press ~0.98.
        feed_n(&mut w, 0, 0.98, 10);
        feed_n(&mut w, 0, 0.02, 5);
        let cfg = w.finish()[0];
        assert!(!cfg.invert);
        assert!(cfg.rest < 0.05);
        assert!(cfg.range_pct > 90.0);
    }

    #[test]
    fn finish_detects_an_inverted_pedal() {
        let mut w = CalibrationWizard::new(true);
        // Rest high (~0.98), press low (~0.02).
        for _ in 0..REST_SAMPLES {
            let mut raw = [0.98f32; 3];
            raw[0] = 0.98;
            w.feed(raw);
        }
        feed_n(&mut w, 0, 0.02, 10);
        feed_n(&mut w, 0, 0.98, 5);
        let cfg = w.finish()[0];
        assert!(cfg.invert);
        // Rest in post-invert space is near 0.
        assert!(cfg.rest < 0.05);
        assert!(cfg.range_pct > 90.0);
    }

    #[test]
    fn finish_range_is_clamped_to_a_sane_band() {
        let mut w = CalibrationWizard::new(true);
        pass_rest(&mut w);
        // Tiny travel (0.5 → 0.55): range must not amplify noise.
        feed_n(&mut w, 0, 0.55, 10);
        feed_n(&mut w, 0, 0.5, 5);
        let cfg = w.finish()[0];
        assert!(cfg.range_pct >= 10.0);
        assert!(cfg.range_pct <= 100.0);
    }

    #[test]
    fn feeding_after_done_is_ignored() {
        let mut w = CalibrationWizard::new(false);
        pass_rest(&mut w);
        feed_n(&mut w, 0, 1.0, 10);
        feed_n(&mut w, 0, 0.0, 5);
        feed_n(&mut w, 1, 1.0, 10);
        feed_n(&mut w, 1, 0.0, 5);
        assert!(w.is_done());
        // Further feeds change nothing.
        let before = w.finish();
        feed_n(&mut w, 0, 0.7, 100);
        assert_eq!(before, w.finish());
    }
}
