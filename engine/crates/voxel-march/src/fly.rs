//! Fly-cam stub until WP-P00 lands (I01 may use this for early screenshots).

use voxel_engine::input::{InputState, KeyCode};

use crate::camera::CameraSnapshot;

/// WASD + mouse look in cube space, no collision (Stage 1 fly-cam only).
#[derive(Debug, Clone)]
pub struct FlyCamera {
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Cubes per second.
    pub move_speed: f32,
    /// Radians per mouse pixel while the cursor is captured.
    pub look_sensitivity: f32,
    pub pitch_limit: f32,
}

impl Default for FlyCamera {
    fn default() -> Self {
        Self {
            eye: CameraSnapshot::TEST_OVER_SLAB.eye,
            yaw: CameraSnapshot::TEST_OVER_SLAB.yaw,
            pitch: CameraSnapshot::TEST_OVER_SLAB.pitch,
            move_speed: 48.0,
            look_sensitivity: 0.002,
            pitch_limit: 1.45,
        }
    }
}

impl FlyCamera {
    pub fn integrate(&mut self, input: &InputState, dt: f32) {
        if input.cursor_captured() {
            let (dx, dy) = input.mouse_delta();
            self.yaw += dx * self.look_sensitivity;
            self.pitch = (self.pitch - dy * self.look_sensitivity)
                .clamp(-self.pitch_limit, self.pitch_limit);
        }

        let forward = CameraSnapshot::new(self.eye, self.yaw, self.pitch).forward();
        let right = CameraSnapshot::new(self.eye, self.yaw, self.pitch).right();
        let move_x = input.axis(KeyCode::KeyA, KeyCode::KeyD);
        let move_z = input.axis(KeyCode::KeyS, KeyCode::KeyW);
        let move_y = input.axis(KeyCode::KeyQ, KeyCode::KeyE);

        let delta =
            (right * move_x + forward * move_z + glam::Vec3::Y * move_y) * self.move_speed * dt;
        self.eye[0] += delta.x;
        self.eye[1] += delta.y;
        self.eye[2] += delta.z;
    }

    pub fn snapshot(&self) -> CameraSnapshot {
        CameraSnapshot::new(self.eye, self.yaw, self.pitch)
    }
}
