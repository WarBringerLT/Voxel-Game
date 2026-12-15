//! Hardware-independent input shaping and Windows gamepad polling.
//!
//! Wheel discovery and force feedback are not yet implemented. No forces are
//! transmitted to hardware. Calibration and FFB planning are pure helpers.

pub mod bindings;
pub mod calibration;
pub mod ffb;
#[cfg(windows)]
pub mod gilrs_backend;
pub mod presets;

/// Kind of connected input device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DeviceKind {
    #[default]
    KeyboardMouse,
    Gamepad,
    Wheel,
    Other,
}

/// Normalized analog input. Missing devices return the default (all zero).
#[derive(Debug, Clone, Default)]
pub struct DeviceSnapshot {
    pub kind: DeviceKind,
    pub name: String,
    pub steer: f32,
    /// Left stick Y; positive is forward.
    pub walk_forward: f32,
    pub look_x: f32,
    pub look_y: f32,
    pub throttle: f32,
    pub brake: f32,
    pub clutch: f32,
    pub connected: bool,
    /// Pressed face, shoulder, start and D-pad buttons.
    pub buttons: Vec<PadButton>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadButton {
    South,
    East,
    West,
    North,
    Start,
    Select,
    LeftShoulder,
    RightShoulder,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

/// Polls connected pads on Windows. On other platforms leaves keyboard input
/// untouched until a platform-specific backend is available.
pub struct InputManager {
    #[cfg(windows)]
    gilrs: gilrs_backend::GilrsBackend,
}

impl InputManager {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            gilrs: gilrs_backend::GilrsBackend::new(),
        }
    }

    pub fn poll(&mut self) {
        #[cfg(windows)]
        self.gilrs.poll();
    }

    pub fn primary(&self) -> DeviceSnapshot {
        #[cfg(windows)]
        if let Some(pad) = self.gilrs.gamepads().iter().find(|p| p.connected) {
            return pad.snapshot();
        }
        DeviceSnapshot::default()
    }
}

impl Default for InputManager {
    fn default() -> Self {
        Self::new()
    }
}
