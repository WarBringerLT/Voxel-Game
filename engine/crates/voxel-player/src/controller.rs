//! [`PlayerController`] fixed-step integration.

use crate::collision::{
    CollisionResult, is_grounded, move_and_collide, move_horizontal_with_step, resolve_penetration,
    snap_to_support, stick_to_ground,
};
use crate::config::PlayerConfig;
use crate::input::PlayerInput;
use crate::pose::CameraPose;
use crate::world::SolidWorld;

/// Capsule player with gravity, walk/sprint, jump, auto-step, and FP look.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerController {
    feet: [f32; 3],
    velocity: [f32; 3],
    yaw: f32,
    pitch: f32,
    grounded: bool,
    /// Jump stays consumed until the jump control is released.
    jump_held: bool,
    config: PlayerConfig,
    /// Camera lag after an auto-step / ground-follow (voxels, decays to 0) so
    /// climbing a 25 cm step doesn't pop the view.
    eye_smooth: f32,
}

impl PlayerController {
    pub fn new(feet: [f32; 3], yaw: f32, config: PlayerConfig) -> Self {
        Self {
            feet,
            velocity: [0.0; 3],
            yaw,
            pitch: 0.0,
            grounded: false,
            jump_held: false,
            config,
            eye_smooth: 0.0,
        }
    }

    pub fn with_default_config(feet: [f32; 3], yaw: f32) -> Self {
        Self::new(feet, yaw, PlayerConfig::default())
    }

    /// Place the capsule on solid under `feet` (spawn / teleport). Updates grounded.
    pub fn snap_to_world(&mut self, world: &impl SolidWorld) {
        resolve_penetration(&mut self.feet, &self.config, world);
        snap_to_support(&mut self.feet, &self.config, world);
        self.grounded = is_grounded(&self.feet, &self.config, world);
        if self.grounded {
            self.velocity[1] = 0.0;
        }
    }

    pub fn config(&self) -> &PlayerConfig {
        &self.config
    }

    /// Scales the default look speeds. `1.0` is the shipped feel. Negative
    /// values invert look. `0.0` freezes look.
    pub fn set_mouse_sensitivity_scale(&mut self, scale: f32) {
        let base = PlayerConfig::default();
        self.config.mouse_yaw_sensitivity = base.mouse_yaw_sensitivity * scale;
        self.config.mouse_pitch_sensitivity = base.mouse_pitch_sensitivity * scale;
    }

    pub fn feet_position(&self) -> [f32; 3] {
        self.feet
    }

    pub fn velocity(&self) -> [f32; 3] {
        self.velocity
    }

    pub fn is_grounded(&self) -> bool {
        self.grounded
    }

    /// Sets look angles directly (teleport / scripted camera / tests).
    pub fn set_look(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw;
        self.pitch = pitch.clamp(self.config.pitch_min, self.config.pitch_max);
    }

    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    /// Eye position and look angles for the renderer snapshot.
    pub fn camera_pose(&self) -> CameraPose {
        CameraPose {
            eye: [
                self.feet[0],
                self.feet[1] + self.config.eye_height + self.eye_smooth,
                self.feet[2],
            ],
            yaw: self.yaw,
            pitch: self.pitch,
        }
    }

    /// Advance one fixed step (typically `dt = 1/60`).
    pub fn fixed_update(&mut self, dt: f32, input: &PlayerInput, world: &impl SolidWorld) {
        resolve_penetration(&mut self.feet, &self.config, world);
        self.apply_look(input);
        self.apply_horizontal_velocity(input);
        self.apply_jump(input);
        self.velocity[1] -= self.config.gravity * dt;

        let was_grounded = self.grounded;
        let y_before = self.feet[1];
        let horizontal = [self.velocity[0] * dt, 0.0, self.velocity[2] * dt];
        move_horizontal_with_step(
            &mut self.feet,
            &self.config,
            world,
            horizontal[0],
            horizontal[2],
        );

        // Apply the full gravity step. [`move_and_collide`] segments the sweep
        // so thin floors are not tunnelled; a 1-cube cap made falling a glide.
        let vertical = self.velocity[1] * dt;
        let result = move_and_collide(&mut self.feet, &self.config, world, [0.0, vertical, 0.0]);
        self.apply_vertical_velocity_result(result);
        if self.velocity[1] <= 0.0 {
            snap_to_support(&mut self.feet, &self.config, world);
            // Walking downhill: stay on the ground instead of hopping off
            // every voxel terrace.
            if was_grounded && !is_grounded(&self.feet, &self.config, world) {
                stick_to_ground(&mut self.feet, &self.config, world, self.config.step_height);
            }
        }
        // Absorb step-ups / drops into a short camera ease (~60 ms).
        let dy = self.feet[1] - y_before;
        if was_grounded && dy.abs() > 0.5 && dy.abs() <= self.config.step_height + 0.5 {
            self.eye_smooth -= dy;
        }
        self.eye_smooth *= (-dt * 16.0).exp();
        if self.eye_smooth.abs() < 0.01 {
            self.eye_smooth = 0.0;
        }
        self.grounded = is_grounded(&self.feet, &self.config, world);
        if self.grounded && self.velocity[1] < 0.0 {
            self.velocity[1] = 0.0;
        }
    }

    fn apply_look(&mut self, input: &PlayerInput) {
        let (dx, dy) = input.look_delta;
        self.yaw += dx * self.config.mouse_yaw_sensitivity;
        self.pitch -= dy * self.config.mouse_pitch_sensitivity;
        self.pitch = self
            .pitch
            .clamp(self.config.pitch_min, self.config.pitch_max);
    }

    fn apply_horizontal_velocity(&mut self, input: &PlayerInput) {
        let (mx, mz) = input.move_planar();
        if mx == 0.0 && mz == 0.0 {
            self.velocity[0] = 0.0;
            self.velocity[2] = 0.0;
            return;
        }
        let speed = if input.sprint {
            self.config.sprint_speed
        } else {
            self.config.walk_speed
        };
        let (sy, cy) = self.yaw.sin_cos();
        let forward = [sy, 0.0, cy];
        let right = [cy, 0.0, -sy];
        let wish = [
            forward[0] * mz + right[0] * mx,
            0.0,
            forward[2] * mz + right[2] * mx,
        ];
        self.velocity[0] = wish[0] * speed;
        self.velocity[2] = wish[2] * speed;
    }

    fn apply_jump(&mut self, input: &PlayerInput) {
        let pressed = input.jump && !self.jump_held;
        self.jump_held = input.jump;
        if pressed && self.grounded {
            self.velocity[1] = self.config.jump_velocity();
            self.grounded = false;
        }
    }

    fn apply_vertical_velocity_result(&mut self, result: CollisionResult) {
        if result.hit_floor && self.velocity[1] < 0.0 {
            self.velocity[1] = 0.0;
        }
        if result.hit_ceiling && self.velocity[1] > 0.0 {
            self.velocity[1] = 0.0;
        }
    }
}
