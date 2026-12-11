//! Camera pose handed to the marcher (from WP-P00 or a fly-cam stub).

use glam::{Mat4, Vec3};

/// First-person / fly camera in **cube units** with ENGINE heading convention.
///
/// WP-P00 should copy the player's eye, yaw, and pitch into this struct each
/// simulation tick. Yaw 0 faces north (+Z); pitch 0 is level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraSnapshot {
    /// Eye position in cube space (1.0 = one inch).
    pub eye: [f32; 3],
    /// Compass bearing in radians.
    pub yaw: f32,
    /// Look angle in radians; positive = up.
    pub pitch: f32,
}

impl CameraSnapshot {
    /// Default fly-cam over a small test slab (useful for smoke runs).
    pub const TEST_OVER_SLAB: Self = Self {
        eye: [16.0, 24.0, -32.0],
        yaw: 0.0,
        pitch: -0.35,
    };

    pub const fn new(eye: [f32; 3], yaw: f32, pitch: f32) -> Self {
        Self { eye, yaw, pitch }
    }

    /// Same fields as `voxel_player::CameraPose` (WP-P00 → I01 → E06).
    pub const fn from_pose(eye: [f32; 3], yaw: f32, pitch: f32) -> Self {
        Self::new(eye, yaw, pitch)
    }

    pub fn eye_vec3(self) -> Vec3 {
        Vec3::from_array(self.eye)
    }

    /// Unit forward per ENGINE.md (north at yaw 0).
    pub fn forward(self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, sp, cy * cp).normalize()
    }

    /// Unit right; roll is always zero.
    pub fn right(self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cy, 0.0, -sy).normalize()
    }

    pub fn up(self) -> Vec3 {
        self.right().cross(self.forward()).normalize()
    }

    /// Left-handed view matrix (cube space).
    pub fn view_matrix(self) -> Mat4 {
        Mat4::look_to_lh(self.eye_vec3(), self.forward(), Vec3::Y)
    }

    /// Left-handed perspective for wgpu (depth 0 = near, 1 = far).
    pub fn projection_matrix(self, aspect: f32, fov_y_rad: f32) -> Mat4 {
        Mat4::perspective_lh(fov_y_rad, aspect.max(0.01), 0.05, 8192.0)
    }

    pub fn view_projection(self, aspect: f32, fov_y_rad: f32) -> Mat4 {
        self.projection_matrix(aspect, fov_y_rad) * self.view_matrix()
    }

    /// Interpolates eye (linear) and yaw/pitch (linear on scalars). Good enough
    /// between 60 Hz simulation ticks when `alpha` comes from `SimView`.
    pub fn lerp(self, other: Self, alpha: f32) -> Self {
        let a = 1.0 - alpha;
        Self {
            eye: [
                self.eye[0] * a + other.eye[0] * alpha,
                self.eye[1] * a + other.eye[1] * alpha,
                self.eye[2] * a + other.eye[2] * alpha,
            ],
            yaw: self.yaw * a + other.yaw * alpha,
            pitch: self.pitch * a + other.pitch * alpha,
        }
    }
}

/// Simulation snapshots expose a camera for the marcher.
pub trait MarchView: Send + Sync + 'static {
    fn march_camera(&self) -> CameraSnapshot;
}

impl MarchView for CameraSnapshot {
    fn march_camera(&self) -> CameraSnapshot {
        *self
    }
}

impl MarchView for () {
    fn march_camera(&self) -> CameraSnapshot {
        CameraSnapshot::TEST_OVER_SLAB
    }
}
