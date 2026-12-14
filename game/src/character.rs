//! Sim-side player character (CHARACTERS.md P3).
//!
//! The session owns one [`CharacterBody`]: the selected catalog id plus the
//! walk-cycle accumulators. The renderer uploads the meshes once when the id
//! changes and poses the body every frame from [`CharacterBody::pose`].

use voxel_character::{CharacterCatalog, CharacterPose};

/// Normal walk speed in voxels per second (matches `PlayerConfig::walk_speed`:
/// 4.5 m/s at 0.0254 m per voxel).
const WALK_SPEED: f32 = 4.5 / voxel_bricks::VOXEL_SIZE_M;

/// Walk-cycle phase radians per voxel travelled. Tuned so a normal walk
/// lands near 1.6 strides per second and a sprint near 2.5.
const CADENCE: f32 = 0.055;

/// Idle breathing rate (radians per second).
const IDLE_RATE: f32 = 1.7;

/// How fast amplitude / speed ease toward their targets (per second).
const EASE_RATE: f32 = 9.0;

/// The player's body: catalog id + walk-cycle state.
#[derive(Debug, Clone)]
pub struct CharacterBody {
    /// Catalog id (1..=8); 1 is the default.
    pub id: u8,
    /// Walk-cycle phase (radians).
    walk_phase: f32,
    /// Smoothed leg-swing amplitude (radians).
    swing: f32,
    /// Smoothed horizontal speed (voxels per second).
    speed: f32,
    /// Idle breathing phase (radians).
    idle_sway: f32,
}

impl CharacterBody {
    /// New body for `id`, falling back to the default character when the id
    /// is not in the catalog.
    pub fn new(id: u8) -> Self {
        let id = CharacterCatalog::def(id).map_or(1, |def| def.id);
        Self {
            id,
            walk_phase: 0.0,
            swing: 0.0,
            speed: 0.0,
            idle_sway: 0.0,
        }
    }

    /// Advances the cycle. `speed` is the horizontal speed in voxels per
    /// second; `dt` the sim step. Amplitude and speed ease toward their
    /// targets so starting and stopping does not snap.
    pub fn advance(&mut self, speed: f32, dt: f32) {
        let walk = (speed / WALK_SPEED).clamp(0.0, 1.5);
        let target_swing = walk * 0.45;
        let ease = (dt * EASE_RATE).min(1.0);
        self.swing += (target_swing - self.swing) * ease;
        self.speed += (speed - self.speed) * ease;
        self.walk_phase += speed * dt * CADENCE;
        self.idle_sway += dt * IDLE_RATE;
    }

    /// This frame's pose. `pitch_lean` is left to the caller (camera pitch).
    pub fn pose(&self) -> CharacterPose {
        CharacterPose {
            walk_phase: self.walk_phase,
            swing_amplitude: self.swing,
            speed: self.speed,
            pitch_lean: 0.0,
            idle_sway: self.idle_sway,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_falls_back_to_the_default_character() {
        assert_eq!(CharacterBody::new(1).id, 1);
        assert_eq!(CharacterBody::new(8).id, 8);
        assert_eq!(CharacterBody::new(99).id, 1);
        assert_eq!(CharacterBody::new(0).id, 1);
    }

    #[test]
    fn standing_still_keeps_the_swing_at_zero() {
        let mut body = CharacterBody::new(1);
        for _ in 0..120 {
            body.advance(0.0, 1.0 / 60.0);
        }
        let pose = body.pose();
        assert_eq!(pose.swing_amplitude, 0.0);
        assert_eq!(pose.speed, 0.0);
        assert_eq!(pose.walk_phase, 0.0);
        // Idle breathing still advances so the body is not frozen.
        assert!(pose.idle_sway > 0.0);
    }

    #[test]
    fn walking_advances_the_phase_and_swing() {
        let mut body = CharacterBody::new(1);
        let dt = 1.0 / 60.0;
        for _ in 0..60 {
            body.advance(WALK_SPEED, dt);
        }
        let pose = body.pose();
        assert!(pose.walk_phase > 0.0);
        // One second at walk speed: ~1.6 strides (2π per stride).
        let strides = pose.walk_phase / std::f32::consts::TAU;
        assert!((0.9..1.9).contains(&strides), "strides = {strides}");
        // Amplitude eases toward 0.45 at walk speed.
        assert!((0.3..0.46).contains(&pose.swing_amplitude));
        assert!(pose.speed > 0.0);
    }

    #[test]
    fn sprinting_swing_more_than_walking() {
        let mut walk = CharacterBody::new(1);
        let mut sprint = CharacterBody::new(1);
        let dt = 1.0 / 60.0;
        for _ in 0..120 {
            walk.advance(WALK_SPEED, dt);
            sprint.advance(WALK_SPEED * 1.6, dt);
        }
        assert!(sprint.pose().swing_amplitude > walk.pose().swing_amplitude);
    }
}
