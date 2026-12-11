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

    /// Unit right (horizontal); roll is always zero.
    ///
    /// Matches DirectX LH `normalize(cross(world_up, forward))`.
    pub fn right(self) -> Vec3 {
        let forward = self.forward();
        let mut right = Vec3::Y.cross(forward);
        if right.length_squared() < 1e-8 {
            // Looking straight up/down — fall back to yaw-only east.
            let (sy, cy) = self.yaw.sin_cos();
            right = Vec3::new(cy, 0.0, -sy);
        }
        right.normalize()
    }

    /// Unit camera up for a left-handed +Z-forward frame: `forward × right`.
    pub fn up(self) -> Vec3 {
        self.forward().cross(self.right()).normalize()
    }

    /// Primary-ray direction for a pixel in wgpu clip NDC (Y+ = up, matches
    /// fullscreen-triangle UV → `uv * 2 - 1`).
    pub fn primary_ray_dir(self, ndc_x: f32, ndc_y: f32, aspect: f32, fov_y_rad: f32) -> Vec3 {
        let half_v = (fov_y_rad * 0.5).tan();
        let half_h = half_v * aspect.max(0.01);
        (self.forward() + self.right() * (ndc_x * half_h) + self.up() * (ndc_y * half_v))
            .normalize()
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

#[cfg(test)]
mod framing_tests {
    use super::*;

    #[test]
    fn lh_up_points_skyward_when_level() {
        let cam = CameraSnapshot::new([0.0, 64.0, 0.0], 0.0, 0.0);
        let up = cam.up();
        assert!(
            up.y > 0.9,
            "level camera up must be +Y, got {up:?} (right×forward would be −Y)"
        );
        assert!(cam.forward().z > 0.9);
        assert!(cam.right().x > 0.9);
    }

    #[test]
    fn standing_pitch_zero_top_ray_looks_above_horizon() {
        let cam = CameraSnapshot::new([0.0, 63.992, -20.0], 0.0, 0.0);
        let aspect = 1920.0 / 1080.0;
        let fov = 70.0_f32.to_radians();
        let top = cam.primary_ray_dir(0.0, 1.0, aspect, fov);
        let center = cam.primary_ray_dir(0.0, 0.0, aspect, fov);
        let bottom = cam.primary_ray_dir(0.0, -1.0, aspect, fov);
        assert!(
            top.y > 0.3,
            "top FOV must look well above horizon at pitch=0, elev={}",
            top.y.asin().to_degrees()
        );
        assert!(
            center.y.abs() < 0.05,
            "center must be near level, elev={}",
            center.y.asin().to_degrees()
        );
        assert!(
            bottom.y < -0.3,
            "bottom FOV must look below horizon, elev={}",
            bottom.y.asin().to_degrees()
        );
        assert!(top.y > center.y && center.y > bottom.y);
    }

    #[test]
    fn basis_ray_matches_inv_view_proj_unproject() {
        let cam = CameraSnapshot::new([27.674, 63.992, 23.613], 0.025, -0.1);
        let aspect = 1920.0 / 1080.0;
        let fov = 70.0_f32.to_radians();
        let inv = cam.view_projection(aspect, fov).inverse();
        for (nx, ny) in [
            (0.0, 1.0),
            (0.0, 0.0),
            (0.0, -1.0),
            (0.5, 0.25),
            (-0.7, -0.5),
        ] {
            let near = inv * glam::Vec4::new(nx, ny, 0.0, 1.0);
            let far = inv * glam::Vec4::new(nx, ny, 1.0, 1.0);
            let p0 = near.truncate() / near.w;
            let p1 = far.truncate() / far.w;
            let from_inv = (p1 - p0).normalize();
            let from_basis = cam.primary_ray_dir(nx, ny, aspect, fov);
            let dot = from_inv.dot(from_basis);
            assert!(
                dot > 0.999,
                "basis vs inv_view_proj mismatch at ndc=({nx},{ny}): {from_basis:?} vs {from_inv:?} dot={dot}"
            );
        }
    }
}
