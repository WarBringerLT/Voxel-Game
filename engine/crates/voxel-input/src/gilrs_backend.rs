//! `gilrs` backend: Xbox-style gamepads (and DualShock / DualSense) on every
//! platform.
//!
//! `gilrs` exposes normalized button and axis variants.
//! We store those codes as `u16` in [`crate::bindings::Binding`] (they exceed
//! `u8`: `BTN_SOUTH = 0x130`, `BTN_DPAD_UP = 0x220`).
//!
//! # Analog triggers
//!
//! "Half trigger = half throttle" works because `gilrs` reports triggers as
//! *buttons with an analog value* ([`gilrs::ButtonData::value`], `0.0..=1.0`),
//! not as digital presses. We read those values directly.
//!

use std::collections::BTreeMap;

use gilrs::{Axis, Button, GamepadId, Gilrs};

use crate::bindings::Binding;
use crate::{DeviceKind, DeviceSnapshot, PadButton};

/// Every gamepad button `gilrs` can report, in UI order.
pub const ALL_BUTTONS: &[Button] = &[
    Button::South,
    Button::East,
    Button::North,
    Button::West,
    Button::C,
    Button::Z,
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::Mode,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

/// Every gamepad axis `gilrs` can report.
pub const ALL_AXES: &[Axis] = &[
    Axis::LeftStickX,
    Axis::LeftStickY,
    Axis::LeftZ,
    Axis::RightStickX,
    Axis::RightStickY,
    Axis::RightZ,
    Axis::DPadX,
    Axis::DPadY,
];

/// Stable `u16` code for a `gilrs` button (its evdev discriminant).
#[inline]
pub fn button_code(b: Button) -> u16 {
    b as u16
}

/// Stable `u16` code for a `gilrs` axis (its evdev discriminant).
#[inline]
pub fn axis_code(a: Axis) -> u16 {
    a as u16
}

/// Resolve a stored button code back to a `gilrs` [`Button`].
pub fn button_from_code(code: u16) -> Option<Button> {
    ALL_BUTTONS
        .iter()
        .copied()
        .find(|b| button_code(*b) == code)
}

/// Resolve a stored axis code back to a `gilrs` [`Axis`].
pub fn axis_from_code(code: u16) -> Option<Axis> {
    ALL_AXES.iter().copied().find(|a| axis_code(*a) == code)
}

/// Friendly Xbox-style name for a button (English UI is locked).
pub fn button_name(b: Button) -> &'static str {
    match b {
        Button::South => "A",
        Button::East => "B",
        Button::North => "Y",
        Button::West => "X",
        Button::C => "C",
        Button::Z => "Z",
        Button::LeftTrigger => "LT",
        Button::RightTrigger => "RT",
        Button::LeftTrigger2 => "LT2",
        Button::RightTrigger2 => "RT2",
        Button::Select => "Select",
        Button::Start => "Start",
        Button::Mode => "Guide",
        Button::LeftThumb => "L3",
        Button::RightThumb => "R3",
        Button::DPadUp => "D-Up",
        Button::DPadDown => "D-Down",
        Button::DPadLeft => "D-Left",
        Button::DPadRight => "D-Right",
        Button::Unknown => "?",
    }
}

/// Friendly name for an axis.
pub fn axis_name(a: Axis) -> &'static str {
    match a {
        Axis::LeftStickX => "L-Stick X",
        Axis::LeftStickY => "L-Stick Y",
        Axis::LeftZ => "L2",
        Axis::RightStickX => "R-Stick X",
        Axis::RightStickY => "R-Stick Y",
        Axis::RightZ => "R2",
        Axis::DPadX => "D-Pad X",
        Axis::DPadY => "D-Pad Y",
        Axis::Unknown => "?",
    }
}

/// Friendly name for a stored button code, if it is a known button.
pub fn button_name_by_code(code: u16) -> Option<&'static str> {
    button_from_code(code).map(button_name)
}

/// Friendly name for a stored axis code, if it is a known axis.
pub fn axis_name_by_code(code: u16) -> Option<&'static str> {
    axis_from_code(code).map(axis_name)
}

/// A control that is currently active, for rebind capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveControl {
    /// A button, by evdev code.
    Button(u16),
    /// An axis, by evdev code.
    Axis(u16),
}

/// One polled gamepad, reduced to the channels the game cares about plus a full
/// control snapshot for rebinding.
///
/// Analog channels are **raw** (already normalized by `gilrs` to `0..1` /
/// `-1..1`); the game shapes them with [`crate::bindings::PedalConfig`] /
/// [`crate::bindings::SteerConfig`].
#[derive(Debug, Clone)]
pub struct GamepadState {
    /// `gilrs` handle for this pad (stable for the life of the `Gilrs` context).
    pub id: GamepadId,
    /// Product name as the OS / SDL mapping reports it.
    pub name: String,
    /// Whether the pad is still connected.
    pub connected: bool,
    /// Steering, `-1.0..=1.0` (left stick X).
    pub steer: f32,
    /// Accelerator, `0.0..=1.0` (right trigger, analog).
    pub throttle: f32,
    /// Brake / reverse, `0.0..=1.0` (left trigger, analog).
    pub brake: f32,
    /// Clutch — gamepads have none, so this is always `0.0`.
    pub clutch: f32,
    /// Analog button values (`0.0..=1.0`), keyed by evdev code. Triggers are
    /// included here with their analog value.
    pub buttons: BTreeMap<u16, f32>,
    /// Axis values (`-1.0..=1.0`), keyed by evdev code.
    pub axes: BTreeMap<u16, f32>,
}

impl GamepadState {
    /// `true` when the button with this evdev code is pressed past half travel.
    pub fn is_button_pressed(&self, code: u16) -> bool {
        self.buttons.get(&code).copied().unwrap_or(0.0) > 0.5
    }

    /// Analog value of a button (`0.0..=1.0`), 0 when absent.
    pub fn button_value(&self, code: u16) -> f32 {
        self.buttons.get(&code).copied().unwrap_or(0.0)
    }

    /// Value of an axis (`-1.0..=1.0`), 0 when absent.
    pub fn axis_value(&self, code: u16) -> f32 {
        self.axes.get(&code).copied().unwrap_or(0.0)
    }

    /// `true` when this pad currently satisfies a gamepad binding. Used by the
    /// rebind system to read a bound action each frame.
    pub fn binding_active(&self, binding: &Binding) -> bool {
        match binding {
            Binding::GamepadButton(code) => self.is_button_pressed(*code),
            Binding::GamepadAxis(code) => self.axis_value(*code).abs() > 0.5,
            _ => false,
        }
    }

    /// The first currently-active control (buttons before axes), for rebind
    /// capture. Returns `None` when nothing is pressed / deflected.
    pub fn active_control(&self) -> Option<ActiveControl> {
        for (&code, &value) in &self.buttons {
            if value > 0.5 {
                return Some(ActiveControl::Button(code));
            }
        }
        for (&code, &value) in &self.axes {
            if value.abs() > 0.5 {
                return Some(ActiveControl::Axis(code));
            }
        }
        None
    }

    /// The default analog snapshot for this pad (left stick steer, triggers for
    /// gas / brake). The game merges this with the keyboard.
    pub fn snapshot(&self) -> DeviceSnapshot {
        DeviceSnapshot {
            kind: DeviceKind::Gamepad,
            name: self.name.clone(),
            steer: self.steer,
            walk_forward: self.axis_value(axis_code(Axis::LeftStickY)),
            look_x: self.axis_value(axis_code(Axis::RightStickX)),
            look_y: self.axis_value(axis_code(Axis::RightStickY)),
            throttle: self.throttle,
            brake: self.brake,
            clutch: self.clutch,
            connected: self.connected,
            buttons: [
                (Button::South, PadButton::South),
                (Button::East, PadButton::East),
                (Button::West, PadButton::West),
                (Button::North, PadButton::North),
                (Button::Start, PadButton::Start),
                (Button::Select, PadButton::Select),
                (Button::LeftTrigger, PadButton::LeftShoulder),
                (Button::RightTrigger, PadButton::RightShoulder),
                (Button::DPadUp, PadButton::DPadUp),
                (Button::DPadDown, PadButton::DPadDown),
                (Button::DPadLeft, PadButton::DPadLeft),
                (Button::DPadRight, PadButton::DPadRight),
            ]
            .into_iter()
            .filter_map(|(button, action)| {
                self.is_button_pressed(button_code(button))
                    .then_some(action)
            })
            .collect(),
        }
    }
}

/// Owns the `gilrs` context and the per-frame [`GamepadState`] list.
///
/// `gilrs` updates its cached state as events are pulled off its queue, so
/// [`poll`](Self::poll) drains events before reading state. If `gilrs` fails to
/// start (no input backend), the backend degrades to "no gamepads" instead of
/// panicking.
pub struct GilrsBackend {
    gilrs: Option<Gilrs>,
    gamepads: Vec<GamepadState>,
}

impl GilrsBackend {
    /// Start `gilrs`. Returns a backend that reports no gamepads if `gilrs`
    /// cannot initialize.
    pub fn new() -> Self {
        match Gilrs::new() {
            Ok(gilrs) => Self {
                gilrs: Some(gilrs),
                gamepads: Vec::new(),
            },
            Err(err) => {
                log::warn!("gilrs could not start; gamepad support disabled: {err}");
                Self {
                    gilrs: None,
                    gamepads: Vec::new(),
                }
            }
        }
    }

    /// Drain `gilrs` events and rebuild the gamepad state list. Call once per
    /// frame from the main thread.
    pub fn poll(&mut self) {
        let Some(gilrs) = self.gilrs.as_mut() else {
            return;
        };
        // Pull every pending event so gilrs refreshes its cached state.
        while gilrs.next_event().is_some() {}

        self.gamepads.clear();
        for (id, gp) in gilrs.gamepads() {
            self.gamepads.push(read_gamepad(id, &gp));
        }
    }

    /// All gamepads seen this frame (connected ones).
    pub fn gamepads(&self) -> &[GamepadState] {
        &self.gamepads
    }

    /// Lowercased product names of connected pads, for de-duplicating wheels
    /// that `gilrs` already enumerated.
    pub fn connected_names(&self) -> Vec<String> {
        self.gamepads
            .iter()
            .filter(|g| g.connected)
            .map(|g| g.name.to_lowercase())
            .collect()
    }
}

impl Default for GilrsBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// Copy one `gilrs` gamepad's state into a [`GamepadState`].
fn read_gamepad(id: GamepadId, gp: &gilrs::Gamepad<'_>) -> GamepadState {
    let mut buttons = BTreeMap::new();
    for &b in ALL_BUTTONS {
        // `button_data` is `None` for controls the device lacks → 0.0.
        let value = gp.button_data(b).map(|d| d.value()).unwrap_or(0.0);
        buttons.insert(button_code(b), value);
    }

    let mut axes = BTreeMap::new();
    for &a in ALL_AXES {
        let value = gp.axis_data(a).map(|d| d.value()).unwrap_or(0.0);
        axes.insert(axis_code(a), value);
    }

    // Default analog channels: left stick steers, triggers are gas / brake.
    let steer = axes
        .get(&axis_code(Axis::LeftStickX))
        .copied()
        .unwrap_or(0.0);
    let throttle = buttons
        .get(&button_code(Button::RightTrigger2))
        .copied()
        .unwrap_or(0.0);
    let brake = buttons
        .get(&button_code(Button::LeftTrigger2))
        .copied()
        .unwrap_or(0.0);

    GamepadState {
        id,
        name: gp.name().to_string(),
        connected: gp.is_connected(),
        steer,
        throttle,
        brake,
        clutch: 0.0,
        buttons,
        axes,
    }
}
