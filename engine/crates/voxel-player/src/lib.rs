//! First-person player controller (WP-P00): gravity, walk/sprint, jump,
//! auto-step, swept capsule-sized AABB vs solids, and camera pose.
//!
//! # Integration (WP-E04 / I01)
//!
//! On each fixed tick, build a [`PlayerInput`] from [`InputState`](https://docs.rs/voxel_engine/latest/voxel_engine/input/struct.InputState.html)
//! and call [`PlayerController::fixed_update`]. Pass [`PlayerController::camera_pose`] to the
//! renderer snapshot ([`SimView`](https://docs.rs/voxel_engine/latest/voxel_engine/app/struct.SimView.html)).
//!
//! ```ignore
//! let mut player = PlayerController::with_default_config([0.0, 40.0, 0.0], 0.0);
//! let input = PlayerInput {
//!     move_z: step.input.axis(KeyCode::KeyS, KeyCode::KeyW),
//!     move_x: step.input.axis(KeyCode::KeyA, KeyCode::KeyD),
//!     jump: step.input.key_pressed(KeyCode::Space),
//!     sprint: step.input.key_down(KeyCode::ShiftLeft),
//!     look_delta: step.input.mouse_delta(),
//! };
//! player.fixed_update(step.dt, &input, &brick_map);
//! let pose = player.camera_pose();
//! ```

mod collision;
mod config;
mod controller;
mod input;
mod pose;
mod world;

pub use collision::{
    CollisionResult, is_grounded, move_horizontal_with_step, resolve_penetration, snap_to_support,
    stick_to_ground, support_feet_y,
};
pub use config::{JUMP_HEIGHT_M, JUMP_HEIGHT_VOXELS, JUMP_VELOCITY, PLAYER_HEIGHT_M, PlayerConfig};
pub use controller::PlayerController;
pub use input::PlayerInput;
pub use pose::CameraPose;
pub use world::SolidWorld;

#[cfg(test)]
mod tests;
