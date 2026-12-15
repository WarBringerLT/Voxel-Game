//! Force-feedback planning and the command contract for the device backend.
//! The Windows DirectInput worker (`directinput_backend`) consumes
//! [`FfbCommand`]s and issues torque; everything here stays pure so the
//! mapping is unit-tested without hardware.
//!
//! See `docs/ux/STEERING_WHEEL.md` and `docs/architecture/INPUT.md`.

use serde::{Deserialize, Serialize};

/// Simulation signals the game publishes each tick while driving.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FfbState {
    /// Engine running → idle vibration scaled by [`rpm_frac`](Self::rpm_frac).
    pub engine_on: bool,
    /// Engine speed, `0.0..=1.0`.
    pub rpm_frac: f32,
    /// Plowing / tilling / harvesting → shake.
    pub plowing_active: bool,
    /// Collision impulse this tick, `0.0..=1.0` (0 = none).
    pub impact_impulse: f32,
}

/// One tick's force-feedback intent. The simulation thread writes this into
/// the shared slot; the DirectInput worker consumes it.
///
/// `device_id` must match [`crate::wheel::WheelState::id`] (the lowercased
/// HID path). An empty or unknown id stops all effects.
#[derive(Debug, Clone, PartialEq)]
pub struct FfbCommand {
    /// Target wheel; empty until the engine binds it to a connected device.
    pub device_id: String,
    /// False when the window is unfocused, the player is not driving, or
    /// [`FfbSettings::enabled`] is off.
    pub active: bool,
    pub state: FfbState,
    pub settings: FfbSettings,
    /// When the simulation published this command. The worker treats a
    /// command older than [`STALE_AFTER`] as stale — the player left play —
    /// and stops all effects, so a stale `active` can never run forever.
    pub published: std::time::Instant,
}

/// A command this old is considered stale (the simulation stopped
/// publishing, e.g. the player returned to the menu).
pub const STALE_AFTER: std::time::Duration = std::time::Duration::from_millis(250);

/// Shared slot for [`FfbCommand`]: the simulation writes, the DirectInput
/// worker reads. `None` means "nothing published yet" — effects stay stopped.
pub type FfbSlot = std::sync::Arc<std::sync::Mutex<Option<FfbCommand>>>;

/// User-facing FFB settings (Wheel tab), `docs/ux/STEERING_WHEEL.md`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FfbSettings {
    /// Master switch.
    pub enabled: bool,
    /// Overall strength, `0.0..=1.0`.
    pub strength: f32,
    /// Device torque scale the backend multiplies absolute forces by.
    pub max_torque: f32,
    /// Centering spring (resists turning away from centre), `0.0..=1.0`.
    pub stiffness: f32,
    /// Damping (resists fast steering motion), `0.0..=1.0`.
    pub damping: f32,
    /// Engine-on idle rumble.
    pub idle_rumble: bool,
    /// Plow / till / harvest shake.
    pub plow_shake: bool,
    /// Collision impact kick.
    pub impact_kick: bool,
}

impl Default for FfbSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 0.7,
            max_torque: 100.0,
            stiffness: 0.3,
            damping: 0.2,
            idle_rumble: true,
            plow_shake: true,
            impact_kick: true,
        }
    }
}

/// The effect plan for one tick: normalized magnitudes (the backend scales by
/// [`FfbSettings::max_torque`] and the device's own range) plus the rumble
/// frequency. All magnitudes are `0.0..=1.0`; `0.0` means "do not run".
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EffectPlan {
    /// Collision impact kick.
    pub impact: f32,
    /// Centering spring coefficient.
    pub spring: f32,
    /// Damper coefficient.
    pub damper: f32,
    /// Friction coefficient.
    pub friction: f32,
    /// Rumble / shake magnitude.
    pub rumble: f32,
    /// Rumble frequency in Hz.
    pub rumble_hz: f32,
}

/// Map the simulation's desired state + user settings to an [`EffectPlan`].
/// Pure, so it is unit-tested without a device.
///
/// - Idle rumble grows with engine speed while the engine is on.
/// - Plowing adds shake and a little friction (draft resistance).
/// - A collision impulse becomes a brief constant-force kick.
/// - Spring and damping are continuous reaction forces, always set when
///   enabled (the device applies them against the actual wheel motion).
pub fn effect_plan(state: &FfbState, settings: &FfbSettings) -> EffectPlan {
    let mut plan = EffectPlan::default();
    if !settings.enabled {
        return plan;
    }
    let master = settings.strength.clamp(0.0, 1.0);

    if settings.idle_rumble && state.engine_on {
        let rpm = state.rpm_frac.clamp(0.0, 1.0);
        plan.rumble = plan.rumble.max(master * (0.15 + 0.35 * rpm));
        plan.rumble_hz = 20.0 + 40.0 * rpm;
    }

    if settings.plow_shake && state.plowing_active {
        plan.rumble = plan.rumble.max(master * 0.5);
        plan.rumble_hz = plan.rumble_hz.max(30.0);
        plan.friction = plan.friction.max(master * 0.3);
    }

    if settings.impact_kick {
        plan.impact = state.impact_impulse.clamp(0.0, 1.0) * master;
    }

    plan.spring = master * settings.stiffness.clamp(0.0, 1.0);
    plan.damper = master * settings.damping.clamp(0.0, 1.0);
    plan
}

/// Future force-feedback backend interface; no implementation opens a device.
pub trait FfbBackend: Send {
    /// Whether a real device is attached and effects can be created.
    fn available(&self) -> bool;

    /// Push this tick's desired state. Implementations rate-limit and decay
    /// internally; the caller may call this every tick.
    fn update(&mut self, state: &FfbState, settings: &FfbSettings);

    /// Release all effects (device disconnect, window close).
    fn shutdown(&mut self);
}

/// No-op backend for devices / platforms without FFB. Always "unavailable",
/// so callers can treat it as "no force feedback" without branching.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullFfb;

impl FfbBackend for NullFfb {
    fn available(&self) -> bool {
        false
    }

    fn update(&mut self, _state: &FfbState, _settings: &FfbSettings) {}

    fn shutdown(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_settings_produce_an_empty_plan() {
        let state = FfbState {
            engine_on: true,
            rpm_frac: 1.0,
            plowing_active: true,
            impact_impulse: 1.0,
        };
        let settings = FfbSettings {
            enabled: false,
            ..Default::default()
        };
        assert_eq!(effect_plan(&state, &settings), EffectPlan::default());
    }

    #[test]
    fn idle_rumble_grows_with_rpm() {
        let settings = FfbSettings::default();
        let off = effect_plan(&FfbState::default(), &settings);
        assert_eq!(off.rumble, 0.0);

        let low = effect_plan(
            &FfbState {
                engine_on: true,
                rpm_frac: 0.0,
                ..Default::default()
            },
            &settings,
        );
        let high = effect_plan(
            &FfbState {
                engine_on: true,
                rpm_frac: 1.0,
                ..Default::default()
            },
            &settings,
        );
        assert!(low.rumble > 0.0);
        assert!(high.rumble > low.rumble);
        assert!(high.rumble_hz > low.rumble_hz);
    }

    #[test]
    fn engine_off_means_no_idle_rumble() {
        let settings = FfbSettings::default();
        let state = FfbState {
            engine_on: false,
            rpm_frac: 1.0,
            ..Default::default()
        };
        assert_eq!(effect_plan(&state, &settings).rumble, 0.0);
    }

    #[test]
    fn plowing_adds_shake_and_friction() {
        let settings = FfbSettings::default();
        let idle = effect_plan(
            &FfbState {
                engine_on: true,
                rpm_frac: 0.5,
                ..Default::default()
            },
            &settings,
        );
        let plow = effect_plan(
            &FfbState {
                engine_on: true,
                rpm_frac: 0.5,
                plowing_active: true,
                ..Default::default()
            },
            &settings,
        );
        assert!(plow.rumble > idle.rumble);
        assert!(plow.friction > 0.0);
        assert!(plow.rumble_hz >= idle.rumble_hz);
    }

    #[test]
    fn impact_becomes_a_kick() {
        let settings = FfbSettings::default();
        let state = FfbState {
            impact_impulse: 0.8,
            ..Default::default()
        };
        let plan = effect_plan(&state, &settings);
        assert!((plan.impact - 0.8 * settings.strength).abs() < 1e-6);
        // Clamped.
        let state = FfbState {
            impact_impulse: 5.0,
            ..Default::default()
        };
        assert!(effect_plan(&state, &settings).impact <= 1.0);
    }

    #[test]
    fn spring_and_damping_track_settings() {
        let settings = FfbSettings {
            stiffness: 0.5,
            damping: 0.25,
            strength: 1.0,
            ..Default::default()
        };
        let plan = effect_plan(&FfbState::default(), &settings);
        assert!((plan.spring - 0.5).abs() < 1e-6);
        assert!((plan.damper - 0.25).abs() < 1e-6);
    }

    #[test]
    fn strength_scales_everything() {
        let state = FfbState {
            engine_on: true,
            rpm_frac: 1.0,
            plowing_active: true,
            impact_impulse: 1.0,
        };
        let half = FfbSettings {
            strength: 0.5,
            ..Default::default()
        };
        let full = FfbSettings {
            strength: 1.0,
            ..Default::default()
        };
        let ph = effect_plan(&state, &half);
        let pf = effect_plan(&state, &full);
        assert!(ph.rumble < pf.rumble);
        assert!(ph.impact < pf.impact);
        assert!(ph.spring < pf.spring);
    }

    #[test]
    fn null_ffb_is_never_available() {
        let mut ffb = NullFfb;
        assert!(!ffb.available());
        ffb.update(&FfbState::default(), &FfbSettings::default());
        ffb.shutdown();
    }
}
