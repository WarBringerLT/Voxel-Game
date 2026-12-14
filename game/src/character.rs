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

/// Torso tip (radians per clamped downward-pitch unit) that presents the
/// chest to the first-person camera (CHARACTERS.md P3). The eye sits
/// directly above the body origin, so a level torso only ever shows the
/// flat top of the shoulders; tipping the torso back about the hips in
/// proportion to the downward pitch turns the chest up into the view.
const CHEST_TIP: f32 = 0.45;

/// Downward pitch (radians) at which the chest tip saturates. Pitch is
/// clamped to ±1.52 by the controller; saturating a little earlier keeps
/// the tip from growing to an extreme arch at the very bottom of the look.
const CHEST_TIP_PITCH: f32 = 1.2;

/// Walk-cycle speed lean the crate adds (radians per voxel/second), mirrored
/// here so [`chest_pitch_lean`] can cancel it — otherwise walking tips the
/// torso forward and looking down shows the spine instead of the chest.
const SPEED_LEAN: f32 = 0.0015;

/// Backward torso pitch (radians, negative = chest tips up toward the
/// first-person camera) for a camera at `look_pitch` moving at `speed`.
///
/// The eye sits directly above the body origin, so a level torso only ever
/// shows the flat top of the shoulders; tipping the torso back about the
/// hips in proportion to the downward pitch turns the chest up into the
/// view. The walk-cycle speed lean (forward, from the crate) is cancelled so
/// the tip is the same standing or walking — otherwise walking shows the
/// spine. The tip is torso-only (the crate applies `pitch_lean` to the
/// torso/head/arms), so the legs stay planted on the ground.
pub fn chest_pitch_lean(look_pitch: f32, speed: f32) -> f32 {
    let down = (-look_pitch).clamp(0.0, CHEST_TIP_PITCH);
    -down * CHEST_TIP - speed.max(0.0) * SPEED_LEAN
}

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

    #[test]
    fn chest_lean_is_zero_when_looking_level() {
        // Standing and looking level: no tip.
        assert_eq!(chest_pitch_lean(0.0, 0.0), 0.0);
        // Walking and looking level: the tip cancels the crate's speed lean,
        // leaving the net torso lean at zero.
        let lean = chest_pitch_lean(0.0, WALK_SPEED);
        assert!((lean + WALK_SPEED * SPEED_LEAN).abs() < 1e-6);
    }

    #[test]
    fn chest_lean_tips_back_when_looking_down() {
        // Looking down tips the torso back (negative = chest up).
        let down = chest_pitch_lean(-1.0, 0.0);
        assert!(down < 0.0, "down-look must tip back, got {down}");
        // Steeper look = more tip, saturating at CHEST_TIP_PITCH.
        let shallow = chest_pitch_lean(-0.5, 0.0);
        let steep = chest_pitch_lean(-1.0, 0.0);
        assert!(steep < shallow, "steeper look tips further back");
        let sat = chest_pitch_lean(-CHEST_TIP_PITCH - 1.0, 0.0);
        let at_sat = chest_pitch_lean(-CHEST_TIP_PITCH, 0.0);
        assert!((sat - at_sat).abs() < 1e-6, "tip saturates");
        // Looking up never tips (no negative tip from up-look).
        assert_eq!(chest_pitch_lean(1.0, 0.0), 0.0);
    }

    #[test]
    fn chest_lean_cancels_the_speed_lean() {
        // The crate adds speed * SPEED_LEAN forward; the tip cancels it so
        // the net torso lean depends only on the downward pitch.
        let standing = chest_pitch_lean(-0.8, 0.0);
        let walking = chest_pitch_lean(-0.8, WALK_SPEED);
        // Net lean (tip + crate speed lean) is identical standing or walking.
        let net_standing = standing + 0.0 * SPEED_LEAN;
        let net_walking = walking + WALK_SPEED * SPEED_LEAN;
        assert!((net_standing - net_walking).abs() < 1e-6);
        // And the net is a backward tip proportional to the down-look.
        assert!((net_standing - (-0.8 * CHEST_TIP)).abs() < 1e-6);
    }
}
