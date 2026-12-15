//! Input shaping and Windows gamepad / DirectInput wheel polling.
//!
//! Force feedback is not implemented: no forces are transmitted to hardware.

pub mod bindings;
pub mod calibration;
#[cfg(windows)]
pub mod directinput_backend;
pub mod ffb;
#[cfg(windows)]
pub mod gilrs_backend;
pub mod presets;
pub mod wheel;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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

/// Polls connected pads on Windows and reads the latest wheel-worker result.
/// On other platforms leaves keyboard input untouched.
pub struct InputManager {
    #[cfg(windows)]
    gilrs: gilrs_backend::GilrsBackend,
    #[cfg(windows)]
    wheels: Option<directinput_backend::DirectInputBackend>,
    cached_wheels: Vec<wheel::WheelState>,
}

impl InputManager {
    pub fn new(hwnd: Option<isize>) -> Self {
        #[cfg(not(windows))]
        let _ = hwnd;
        Self {
            #[cfg(windows)]
            gilrs: gilrs_backend::GilrsBackend::new(),
            #[cfg(windows)]
            wheels: hwnd.map(directinput_backend::DirectInputBackend::new),
            cached_wheels: Vec::new(),
        }
    }

    pub fn poll(&mut self) {
        #[cfg(windows)]
        {
            self.gilrs.poll();
            if let Some(backend) = &self.wheels
                && let Some(snapshot) = backend.snapshots()
            {
                self.cached_wheels = snapshot;
            }
        }
    }

    pub fn primary(&self) -> DeviceSnapshot {
        #[cfg(windows)]
        if let Some(pad) = self.gilrs.gamepads().iter().find(|p| p.connected) {
            return pad.snapshot();
        }
        DeviceSnapshot::default()
    }

    pub fn wheels(&self) -> &[wheel::WheelState] {
        &self.cached_wheels
    }
}

impl Default for InputManager {
    fn default() -> Self {
        Self::new(None)
    }
}
