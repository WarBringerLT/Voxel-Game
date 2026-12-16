//! Rebindable actions, physical binding sources, and the pure input-shaping
//! maths (pedal pipeline, source merging, steering curve).
//!
//! Everything here is hardware-free so it is unit-tested without a device.
//! The gamepad backend produces raw values; the wheel-specific shaping
//! helpers are not connected to a physical wheel yet.
//!
//! # Conventions
//!
//! - Throttle / brake / clutch are `0.0..=1.0` (0 = released, 1 = full).
//! - Steering is `-1.0..=1.0` (-1 = full lock left, +1 = full lock right).
//! - Keyboard and gamepad / wheel inputs are never exclusive: throttle and
//!   brake combine with [`merge_pedal`] (max), steering with [`merge_steer`]
//!   (sum, clamped). See `docs/architecture/INPUT.md`.

use crate::PadButton;
use serde::{Deserialize, Serialize};

/// Everything that can be rebound: the 32 game actions plus the four analog
/// driving channels. The game maps its own `BindAction` onto these one-to-one
/// (see `game/src/settings.rs`); the analog channels are wheel / pedal only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingId {
    // On-foot movement.
    MoveForward,
    MoveBack,
    MoveLeft,
    MoveRight,
    Sprint,
    Jump,
    // System / debug.
    Pause,
    Overlay,
    Heatmap,
    CycleShadows,
    Map,
    DevMenu,
    // Vehicle.
    Interact,
    Engine,
    VehicleCamera,
    Hitch,
    Fold,
    SeedType,
    Header,
    Auger,
    LowerHeader,
    Dump,
    // World / menus.
    WaitRipe,
    FarmPanel,
    QuestLog,
    MenuUp,
    MenuDown,
    MenuUpAlt,
    MenuDownAlt,
    Confirm,
    ConfirmAlt,
    SettingsTab,
    // Analog driving channels (steering wheel / pedals).
    Accelerator,
    Brake,
    Clutch,
    Steer,
}

impl BindingId {
    /// All bindable ids, in UI order.
    pub const ALL: [BindingId; 36] = [
        BindingId::MoveForward,
        BindingId::MoveBack,
        BindingId::MoveLeft,
        BindingId::MoveRight,
        BindingId::Sprint,
        BindingId::Jump,
        BindingId::Pause,
        BindingId::Overlay,
        BindingId::Heatmap,
        BindingId::CycleShadows,
        BindingId::Map,
        BindingId::DevMenu,
        BindingId::Interact,
        BindingId::Engine,
        BindingId::VehicleCamera,
        BindingId::Hitch,
        BindingId::Fold,
        BindingId::SeedType,
        BindingId::Header,
        BindingId::Auger,
        BindingId::LowerHeader,
        BindingId::Dump,
        BindingId::WaitRipe,
        BindingId::FarmPanel,
        BindingId::QuestLog,
        BindingId::MenuUp,
        BindingId::MenuDown,
        BindingId::MenuUpAlt,
        BindingId::MenuDownAlt,
        BindingId::Confirm,
        BindingId::ConfirmAlt,
        BindingId::SettingsTab,
        BindingId::Accelerator,
        BindingId::Brake,
        BindingId::Clutch,
        BindingId::Steer,
    ];

    /// Human-readable label (English UI is locked; see `docs/ux/SETTINGS.md`).
    pub fn label(self) -> &'static str {
        match self {
            BindingId::MoveForward => "Move Forward",
            BindingId::MoveBack => "Move Back",
            BindingId::MoveLeft => "Move Left",
            BindingId::MoveRight => "Move Right",
            BindingId::Sprint => "Sprint",
            BindingId::Jump => "Jump",
            BindingId::Pause => "Pause",
            BindingId::Overlay => "Performance Overlay",
            BindingId::Heatmap => "Ray-step Heatmap",
            BindingId::CycleShadows => "Cycle Shadows",
            BindingId::Map => "Map",
            BindingId::DevMenu => "Developer Menu",
            BindingId::Interact => "Enter / Exit Vehicle",
            BindingId::Engine => "Vehicle Engine On / Off",
            BindingId::VehicleCamera => "Vehicle Camera",
            BindingId::Hitch => "Attach / Detach Implement or Header",
            BindingId::Fold => "Fold / Unfold Implement",
            BindingId::SeedType => "Seed Type (Seed Drill)",
            BindingId::Header => "Harvester Header On / Off",
            BindingId::Auger => "Harvester Unloading Auger",
            BindingId::LowerHeader => "Harvester Header Lower / Raise",
            BindingId::Dump => "Harvester Dump Tank",
            BindingId::WaitRipe => "Wait Until Ripe (House)",
            BindingId::FarmPanel => "Farm Panel",
            BindingId::QuestLog => "Quest Log",
            BindingId::MenuUp => "Menu Up",
            BindingId::MenuDown => "Menu Down",
            BindingId::MenuUpAlt => "Menu Up (alternate)",
            BindingId::MenuDownAlt => "Menu Down (alternate)",
            BindingId::Confirm => "Confirm",
            BindingId::ConfirmAlt => "Confirm (alternate)",
            BindingId::SettingsTab => "Next Settings Tab",
            BindingId::Accelerator => "Accelerator (throttle)",
            BindingId::Brake => "Brake / Reverse",
            BindingId::Clutch => "Clutch",
            BindingId::Steer => "Steering",
        }
    }

    /// `true` for the four analog driving channels, which are shaped by
    /// [`pedal_output`] / [`shape_steer`] rather than read as a digital press.
    pub fn is_analog(self) -> bool {
        matches!(
            self,
            BindingId::Accelerator | BindingId::Brake | BindingId::Clutch | BindingId::Steer
        )
    }
}

/// A physical control a [`BindingId`] can be bound to.
///
/// Stored directly in `settings.json` (serde). Keyboard keys keep the winit
/// `KeyCode` debug name (`"KeyW"`) so they match the existing `ControlBinds`
/// strings; gamepad / wheel codes are the raw device indices the backends
/// report.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Binding {
    /// Unbound.
    #[default]
    None,
    /// Keyboard key, stored as the winit `KeyCode` debug name (e.g. `"KeyW"`).
    Keyboard(String),
    /// Gamepad button, stored as the gilrs `Button` code. gilrs uses the Linux
    /// evdev codes as discriminants (`BTN_SOUTH = 0x130`), so this is `u16`,
    /// not `u8`. See [`crate::gilrs_backend`] for the code ↔ name helpers.
    GamepadButton(u16),
    /// Gamepad axis, stored as the gilrs `Axis` code (evdev `AXIS_*`).
    GamepadAxis(u16),
    /// Steering-wheel axis index (a `DIJOYSTATE2` slot: 0 = X, 1 = Y, …).
    WheelAxis(u8),
    /// Steering-wheel button index (0-based).
    WheelButton(u8),
    /// Steering-wheel POV hat direction (0..7; the backend reports 8 when the
    /// hat is neutral, which never binds).
    WheelHat(u8),
}

impl Binding {
    /// `true` when nothing is bound.
    pub fn is_empty(&self) -> bool {
        matches!(self, Binding::None)
    }

    /// Short label for the settings UI (English UI is locked).
    pub fn describe(&self) -> String {
        match self {
            Binding::None => "—".to_string(),
            Binding::Keyboard(key) => key.clone(),
            Binding::GamepadButton(b) => format!("Pad B{b}"),
            Binding::GamepadAxis(a) => format!("Pad A{a}"),
            Binding::WheelAxis(a) => format!("Wheel A{a}"),
            Binding::WheelButton(b) => format!("Wheel B{b}"),
            Binding::WheelHat(h) => format!("Hat {h}"),
        }
    }
}

/// The 12 logical pad actions a physical button can trigger, in menu order
/// (the same actions the wheel tab binds).
pub const PAD_ACTIONS: [PadButton; 12] = [
    PadButton::South,
    PadButton::East,
    PadButton::West,
    PadButton::North,
    PadButton::Start,
    PadButton::Select,
    PadButton::LeftShoulder,
    PadButton::RightShoulder,
    PadButton::DPadUp,
    PadButton::DPadDown,
    PadButton::DPadLeft,
    PadButton::DPadRight,
];

/// Maps one physical gamepad button to a logical action; the Controller tab
/// captures these. Pad counterpart of [`crate::wheel::WheelButtonBinding`]:
/// the sim thread remaps the pad snapshot with [`remap_pad_buttons`] before
/// merging it with wheel buttons (which are already logical).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PadButtonBinding {
    /// Logical action (same target space as wheel bindings).
    pub action: PadButton,
    /// Physical button reported by the gamepad backend.
    pub button: PadButton,
}

/// Stock mapping: every action on its default button.
pub fn default_pad_bindings() -> Vec<PadButtonBinding> {
    PAD_ACTIONS
        .iter()
        .map(|&action| PadButtonBinding {
            action,
            button: action,
        })
        .collect()
}

/// Physical → logical remap of pressed pad buttons. A physical button with
/// no binding is dropped, so rebinding an action moves it cleanly.
pub fn remap_pad_buttons(buttons: &[PadButton], bindings: &[PadButtonBinding]) -> Vec<PadButton> {
    buttons
        .iter()
        .filter_map(|&physical| {
            bindings
                .iter()
                .find(|binding| binding.button == physical)
                .map(|binding| binding.action)
        })
        .collect()
}

/// Binds `physical` to `action`. If another action held `physical`, it takes
/// the old button instead (swap, so no action is left unbound). Entries are
/// kept complete for hand-edited settings files.
pub fn rebind_pad_button(
    bindings: &mut Vec<PadButtonBinding>,
    action: PadButton,
    physical: PadButton,
) {
    let old = bindings
        .iter()
        .find(|binding| binding.action == action)
        .map_or(action, |binding| binding.button);
    for binding in bindings.iter_mut() {
        if binding.button == physical && binding.action != action {
            binding.button = old;
        }
    }
    match bindings.iter_mut().find(|binding| binding.action == action) {
        Some(target) => target.button = physical,
        None => bindings.push(PadButtonBinding {
            action,
            button: physical,
        }),
    }
    // Safety net: every action keeps an entry, on a button nobody holds yet
    // when possible.
    for stock in PAD_ACTIONS {
        if bindings.iter().any(|binding| binding.action == stock) {
            continue;
        }
        let free = PAD_ACTIONS
            .iter()
            .copied()
            .find(|candidate| !bindings.iter().any(|b| b.button == *candidate))
            .unwrap_or(stock);
        bindings.push(PadButtonBinding {
            action: stock,
            button: free,
        });
    }
}

/// Per-pedal calibration / shaping settings (`docs/ux/STEERING_WHEEL.md`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PedalConfig {
    /// Flip the axis. Some wheels report a pedal inverted (rest = 1).
    pub invert: bool,
    /// Calibrated rest position in the (post-invert) `0..1` space, subtracted
    /// so the pedal reads 0 when untouched. `0.0` by default, which leaves the
    /// pipeline exactly as specified; the calibration wizard fills it in.
    pub rest: f32,
    /// Band around the rest position that reads as zero, `0.0..=1.0`.
    /// Default ~0.02 (2%) kills sensor noise at rest.
    pub rest_deadzone: f32,
    /// Travel that maps to full effect, in percent. `100` = linear; `60` means
    /// 60% pedal travel already gives 100% effect.
    pub range_pct: f32,
}

impl Default for PedalConfig {
    fn default() -> Self {
        Self {
            invert: false,
            rest: 0.0,
            rest_deadzone: 0.02,
            range_pct: 100.0,
        }
    }
}

/// Raw → shaped pedal value. Pure, so it is unit-tested without hardware.
///
/// Order (fixed by `docs/ux/STEERING_WHEEL.md`): **invert → remove rest →
/// rest deadzone → range scale → clamp**. With the default `rest = 0.0` the
/// subtraction is a no-op, so the pipeline matches the spec exactly.
pub fn pedal_output(raw: f32, cfg: &PedalConfig) -> f32 {
    let v = if cfg.invert { 1.0 - raw } else { raw };
    let v = v - cfg.rest;
    let v = if v <= cfg.rest_deadzone { 0.0 } else { v };
    let span = (cfg.range_pct / 100.0).clamp(0.01, 1.0);
    (v / span).clamp(0.0, 1.0)
}

/// Combine a throttle or brake value across sources (keyboard, pad, wheel).
/// Max wins so pressing the gas on any device overrides coasting on another.
pub fn merge_pedal(a: f32, b: f32) -> f32 {
    a.max(b).clamp(0.0, 1.0)
}

/// Combine steering across sources. Sum, then clamp to `[-1, 1]` so keyboard
/// and wheel can both contribute without over-locking.
pub fn merge_steer(a: f32, b: f32) -> f32 {
    (a + b).clamp(-1.0, 1.0)
}

/// Steering shaping settings (`docs/ux/STEERING_WHEEL.md`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SteerConfig {
    /// Wheel rotation range in degrees. `900` is the Logitech G923 default;
    /// used for the on-screen degree readout and FFB scaling.
    pub max_angle_deg: f32,
    /// Multiplier around centre.
    pub sensitivity: f32,
    /// `0.0` = linear response, `1.0` = exponential (soft centre, sharp edges).
    pub linearity: f32,
    /// Centre deadzone, `0.0..=0.9`.
    pub deadzone: f32,
    /// Software auto-centre: pull the output back to zero when the wheel is
    /// near rest (mainly for gamepad sticks, which do not self-centre).
    pub auto_center: bool,
    /// Auto-centre speed: fraction of the offset removed per second.
    pub auto_center_rate: f32,
}

impl Default for SteerConfig {
    fn default() -> Self {
        Self {
            max_angle_deg: 900.0,
            sensitivity: 1.0,
            linearity: 0.0,
            deadzone: 0.0,
            auto_center: false,
            auto_center_rate: 4.0,
        }
    }
}

/// Shape a raw steer axis in `[-1, 1]`. Pure: the caller threads any state
/// (for [`auto_center`]) through.
///
/// Applies centre deadzone (rescaled so the edge still reaches ±1), then a
/// linear↔exponential curve blend, then sensitivity, then clamps.
pub fn shape_steer(raw: f32, cfg: &SteerConfig) -> f32 {
    let dz = cfg.deadzone.clamp(0.0, 0.9);
    let x = if raw.abs() <= dz {
        0.0
    } else {
        let mag = (raw.abs() - dz) / (1.0 - dz);
        mag * raw.signum()
    };
    // linearity 0 → linear, 1 → power-2 curve (soft centre, sharp edges).
    let lin = x;
    let curve = x.signum() * x.abs().powf(2.0);
    let blended =
        lin * (1.0 - cfg.linearity.clamp(0.0, 1.0)) + curve * cfg.linearity.clamp(0.0, 1.0);
    (blended * cfg.sensitivity).clamp(-1.0, 1.0)
}

/// Pull `value` toward zero at `rate` per second (software auto-centre).
/// Snaps to exactly `0.0` once it is within 0.001 so it never dithers.
pub fn auto_center(value: f32, rate: f32, dt: f32) -> f32 {
    if value == 0.0 {
        return 0.0;
    }
    let decay = (rate * dt).clamp(0.0, 1.0);
    let next = value * (1.0 - decay);
    if next.abs() < 0.001 { 0.0 } else { next }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_ids_are_unique_and_labelled() {
        let mut seen = std::collections::HashSet::new();
        for id in BindingId::ALL {
            assert!(seen.insert(id), "duplicate BindingId: {id:?}");
            assert!(!id.label().is_empty());
        }
        assert_eq!(BindingId::ALL.len(), 36);
    }

    #[test]
    fn only_driving_channels_are_analog() {
        assert!(BindingId::Accelerator.is_analog());
        assert!(BindingId::Brake.is_analog());
        assert!(BindingId::Clutch.is_analog());
        assert!(BindingId::Steer.is_analog());
        assert!(!BindingId::Jump.is_analog());
        assert!(!BindingId::Engine.is_analog());
    }

    #[test]
    fn pedal_defaults_are_linear_with_small_rest_deadzone() {
        let cfg = PedalConfig::default();
        assert!(!cfg.invert);
        assert!((cfg.rest_deadzone - 0.02).abs() < 1e-6);
        assert_eq!(cfg.range_pct, 100.0);
    }

    #[test]
    fn pedal_linear_full_range_is_passthrough() {
        let cfg = PedalConfig::default();
        for raw in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let out = pedal_output(raw, &cfg);
            assert!((out - raw).abs() < 1e-6, "raw {raw} → {out}");
        }
    }

    #[test]
    fn pedal_rest_deadzone_kills_noise() {
        let cfg = PedalConfig {
            rest_deadzone: 0.05,
            ..Default::default()
        };
        assert_eq!(pedal_output(0.0, &cfg), 0.0);
        assert_eq!(pedal_output(0.03, &cfg), 0.0);
        assert_eq!(pedal_output(0.05, &cfg), 0.0);
        // Just above the band passes through (linear range).
        assert!((pedal_output(0.06, &cfg) - 0.06).abs() < 1e-6);
    }

    #[test]
    fn pedal_range_scale_reaches_full_at_partial_travel() {
        // range 60 → 60% press = 100% effect.
        let cfg = PedalConfig {
            range_pct: 60.0,
            ..Default::default()
        };
        assert!((pedal_output(0.30, &cfg) - 0.5).abs() < 1e-6);
        assert!((pedal_output(0.60, &cfg) - 1.0).abs() < 1e-6);
        // Beyond the range saturates.
        assert_eq!(pedal_output(1.0, &cfg), 1.0);
    }

    #[test]
    fn pedal_invert_flips_the_axis() {
        let cfg = PedalConfig {
            invert: true,
            rest: 0.0,
            rest_deadzone: 0.0,
            range_pct: 100.0,
        };
        // A wheel that reports rest = 1, full = 0.
        assert!((pedal_output(1.0, &cfg) - 0.0).abs() < 1e-6);
        assert!((pedal_output(0.0, &cfg) - 1.0).abs() < 1e-6);
        assert!((pedal_output(0.25, &cfg) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn pedal_output_is_always_in_unit_range() {
        let cfg = PedalConfig {
            invert: true,
            rest: 0.0,
            rest_deadzone: 0.1,
            range_pct: 40.0,
        };
        for raw in [-0.5, 0.0, 0.2, 0.5, 1.0, 1.5] {
            let out = pedal_output(raw, &cfg);
            assert!((0.0..=1.0).contains(&out), "raw {raw} → {out}");
        }
    }

    #[test]
    fn pedal_rest_offset_is_removed() {
        // A pedal that rests at 0.15 and bottoms out at 0.95.
        let cfg = PedalConfig {
            invert: false,
            rest: 0.15,
            rest_deadzone: 0.02,
            range_pct: 80.0,
        };
        // At rest → 0.
        assert_eq!(pedal_output(0.15, &cfg), 0.0);
        assert_eq!(pedal_output(0.16, &cfg), 0.0); // inside deadzone
        // Half travel (0.15 + 0.4) → 0.4 / 0.8 = 0.5.
        assert!((pedal_output(0.55, &cfg) - 0.5).abs() < 1e-6);
        // Full travel → 1.0.
        assert!((pedal_output(0.95, &cfg) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn merge_pedal_takes_the_max() {
        assert_eq!(merge_pedal(0.0, 0.5), 0.5);
        assert_eq!(merge_pedal(0.8, 0.2), 0.8);
        assert_eq!(merge_pedal(0.0, 0.0), 0.0);
        // Clamped.
        assert_eq!(merge_pedal(1.5, 0.0), 1.0);
    }

    #[test]
    fn merge_steer_sums_and_clamps() {
        assert_eq!(merge_steer(0.5, 0.25), 0.75);
        assert_eq!(merge_steer(-0.5, 0.25), -0.25);
        assert_eq!(merge_steer(0.9, 0.9), 1.0);
        assert_eq!(merge_steer(-0.9, -0.9), -1.0);
    }

    #[test]
    fn steer_defaults_match_g923() {
        let cfg = SteerConfig::default();
        assert_eq!(cfg.max_angle_deg, 900.0);
        assert_eq!(cfg.sensitivity, 1.0);
        assert_eq!(cfg.linearity, 0.0);
        assert!(!cfg.auto_center);
    }

    #[test]
    fn shape_steer_linear_is_passthrough_outside_deadzone() {
        let cfg = SteerConfig::default();
        for raw in [-1.0, -0.5, 0.5, 1.0] {
            assert!((shape_steer(raw, &cfg) - raw).abs() < 1e-6, "raw {raw}");
        }
        assert_eq!(shape_steer(0.0, &cfg), 0.0);
    }

    #[test]
    fn shape_steer_deadzone_rescales_to_full_range() {
        let cfg = SteerConfig {
            deadzone: 0.2,
            ..Default::default()
        };
        // Inside the deadzone reads zero.
        assert_eq!(shape_steer(0.1, &cfg), 0.0);
        assert_eq!(shape_steer(-0.1, &cfg), 0.0);
        // Just outside maps to ~0 and the edge still reaches ±1.
        assert!(shape_steer(0.2, &cfg).abs() < 1e-6);
        assert!((shape_steer(1.0, &cfg) - 1.0).abs() < 1e-6);
        assert!((shape_steer(-1.0, &cfg) + 1.0).abs() < 1e-6);
        // Midpoint 0.6 → (0.6-0.2)/0.8 = 0.5.
        assert!((shape_steer(0.6, &cfg) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn shape_steer_sensitivity_scales_and_clamps() {
        let cfg = SteerConfig {
            sensitivity: 2.0,
            ..Default::default()
        };
        assert!((shape_steer(0.3, &cfg) - 0.6).abs() < 1e-6);
        assert_eq!(shape_steer(1.0, &cfg), 1.0);
    }

    #[test]
    fn shape_steer_linearity_softens_the_centre() {
        let linear = SteerConfig {
            linearity: 0.0,
            ..Default::default()
        };
        let soft = SteerConfig {
            linearity: 1.0,
            ..Default::default()
        };
        // At 0.5 the power curve gives 0.25, the linear gives 0.5.
        assert!((shape_steer(0.5, &linear) - 0.5).abs() < 1e-6);
        assert!((shape_steer(0.5, &soft) - 0.25).abs() < 1e-6);
        // Both agree at the edges.
        assert!((shape_steer(1.0, &soft) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn auto_center_decays_to_zero() {
        // Rate 4/s, dt 0.25 → remove 100% in one step from a small value.
        assert_eq!(auto_center(0.0, 4.0, 0.25), 0.0);
        let v = auto_center(0.5, 4.0, 0.1); // decay 0.4 → 0.3
        assert!((v - 0.3).abs() < 1e-6);
        // Decays all the way down.
        let mut v = 0.5;
        for _ in 0..100 {
            v = auto_center(v, 4.0, 0.1);
        }
        assert_eq!(v, 0.0);
    }

    #[test]
    fn binding_describe_is_stable() {
        assert_eq!(Binding::None.describe(), "—");
        assert_eq!(Binding::Keyboard("KeyW".into()).describe(), "KeyW");
        assert_eq!(Binding::GamepadButton(0).describe(), "Pad B0");
        assert_eq!(Binding::WheelAxis(0).describe(), "Wheel A0");
        assert!(Binding::None.is_empty());
        assert!(!Binding::GamepadButton(0).is_empty());
    }

    #[test]
    fn default_pad_bindings_cover_every_action_once() {
        let bindings = default_pad_bindings();
        assert_eq!(bindings.len(), PAD_ACTIONS.len());
        for action in PAD_ACTIONS {
            assert_eq!(
                bindings.iter().filter(|b| b.action == action).count(),
                1,
                "{action:?} bound once"
            );
            assert_eq!(
                bindings.iter().find(|b| b.action == action).unwrap().button,
                action,
                "{action:?} on its stock button"
            );
        }
    }

    #[test]
    fn rebind_swaps_buttons_so_no_action_is_lost() {
        let mut bindings = default_pad_bindings();
        // Confirm (South) moves to B; Back (East) takes A by the swap.
        rebind_pad_button(&mut bindings, PadButton::South, PadButton::East);
        assert_eq!(
            remap_pad_buttons(&[PadButton::East], &bindings),
            vec![PadButton::South]
        );
        assert_eq!(
            remap_pad_buttons(&[PadButton::South], &bindings),
            vec![PadButton::East]
        );
        // Every action keeps one entry and every button stays unique.
        for action in PAD_ACTIONS {
            assert_eq!(
                bindings.iter().filter(|b| b.action == action).count(),
                1,
                "{action:?} still bound"
            );
        }
        let buttons: Vec<PadButton> = bindings.iter().map(|b| b.button).collect();
        let unique: std::collections::HashSet<PadButton> = buttons.iter().copied().collect();
        assert_eq!(unique.len(), buttons.len(), "buttons stay unique");
    }

    #[test]
    fn remap_drops_buttons_with_no_binding() {
        let bindings = vec![PadButtonBinding {
            action: PadButton::South,
            button: PadButton::South,
        }];
        assert_eq!(
            remap_pad_buttons(&[PadButton::East, PadButton::South], &bindings),
            vec![PadButton::South]
        );
        assert!(remap_pad_buttons(&[PadButton::West], &bindings).is_empty());
    }

    #[test]
    fn rebind_fills_missing_actions_on_free_buttons() {
        // A hand-edited file with a single entry.
        let mut bindings = vec![PadButtonBinding {
            action: PadButton::South,
            button: PadButton::West,
        }];
        rebind_pad_button(&mut bindings, PadButton::South, PadButton::East);
        assert_eq!(bindings.len(), PAD_ACTIONS.len());
        assert_eq!(
            bindings
                .iter()
                .find(|b| b.action == PadButton::South)
                .unwrap()
                .button,
            PadButton::East
        );
        let buttons: Vec<PadButton> = bindings.iter().map(|b| b.button).collect();
        let unique: std::collections::HashSet<PadButton> = buttons.iter().copied().collect();
        assert_eq!(unique.len(), buttons.len(), "fill picks free buttons");
    }
}
