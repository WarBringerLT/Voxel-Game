//! Input for one fixed tick, decoupled from winit so tests need no window.

/// Movement and look for a single simulation step (~1/60 s).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PlayerInput {
    /// Strafe: −1 (A) … +1 (D).
    pub move_x: f32,
    /// Forward/back along view yaw: −1 (S) … +1 (W).
    pub move_z: f32,
    /// Jump control this tick. The controller jumps once per press, and only
    /// while grounded. Holding the control must not retrigger on landing.
    pub jump: bool,
    pub sprint: bool,
    /// Raw mouse delta `(dx, dy)`; +y is down (device counts, used while cursor captured).
    pub look_delta: (f32, f32),
}

impl PlayerInput {
    /// Normalize diagonal WASD to unit length on the XZ plane.
    pub fn move_planar(&self) -> (f32, f32) {
        let x = self.move_x;
        let z = self.move_z;
        let len = (x * x + z * z).sqrt();
        if len <= f32::EPSILON {
            (0.0, 0.0)
        } else {
            (x / len, z / len)
        }
    }
}
