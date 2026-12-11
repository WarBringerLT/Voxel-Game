//! Camera pose passed to the renderer (ENGINE.md heading + eye position).

/// First-person camera: eye in voxel units plus yaw and pitch in radians.
///
/// Yaw 0 faces north (+Z); pitch 0 is level, positive looks up. No roll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraPose {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

impl CameraPose {
    /// Unit look direction from yaw and pitch (left-handed, +Y up, +Z north).
    pub fn forward(&self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [sy * cp, sp, cy * cp]
    }

    /// Horizontal right unit vector (yaw only).
    pub fn right(&self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        [cy, 0.0, -sy]
    }
}
