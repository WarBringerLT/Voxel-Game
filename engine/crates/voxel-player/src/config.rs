//! Tuning values in voxel units (1 cube = 1 inch). Metres in docs are converted
//! with [`voxel_bricks::meters_to_voxels`].

use voxel_bricks::meters_to_voxels;

/// Standing capsule height. Jump apex is half of this, authored once.
pub const PLAYER_HEIGHT_M: f32 = 1.7;
/// Jump apex from flat ground: half the standing height (0.85 m).
pub const JUMP_HEIGHT_M: f32 = 0.85;
/// [`JUMP_HEIGHT_M`] in voxel units (1 cube = 0.0254 m).
pub const JUMP_HEIGHT_VOXELS: f32 = 33.464_567;
/// Launch speed for [`JUMP_HEIGHT_M`] under 9.81 m/s², in voxels/s.
/// Computed once: `sqrt(2 * 9.81 * 0.85) / 0.0254`. Not derived at runtime.
pub const JUMP_VELOCITY: f32 = 160.777_5;

/// Default player dimensions and movement tuning ([PHYSICS.md] realistic scale).
///
/// [PHYSICS.md]: https://github.com/WarBringerLT/Voxel-Game/blob/main/docs/architecture/PHYSICS.md
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerConfig {
    /// Capsule radius in voxel units (~0.35 m).
    pub capsule_radius: f32,
    /// Total standing height in voxel units (~1.7 m), including end caps.
    pub capsule_height: f32,
    /// Eye height above feet (~1.6 m).
    pub eye_height: f32,
    /// Maximum auto-step (and downhill ground-follow) in voxel units (~25 cm:
    /// a stair riser / kerb; voxel slopes and terraces walk smoothly).
    pub step_height: f32,
    /// Apex height of a jump from flat ground (half the standing height).
    pub jump_height: f32,
    /// Vertical launch speed for [`jump_height`](Self::jump_height). Hard-coded
    /// on the realistic default; tests may override it with a custom jump.
    pub jump_speed: f32,
    /// Walk speed along the ground (m/s → voxels/s).
    pub walk_speed: f32,
    /// Sprint speed along the ground (m/s → voxels/s).
    pub sprint_speed: f32,
    /// Gravity magnitude (m/s² → voxels/s²).
    pub gravity: f32,
    /// Yaw change per raw mouse count (radians).
    pub mouse_yaw_sensitivity: f32,
    /// Pitch change per raw mouse count (radians); +y mouse is down.
    pub mouse_pitch_sensitivity: f32,
    /// Minimum and maximum pitch (radians).
    pub pitch_min: f32,
    pub pitch_max: f32,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self::realistic_scale()
    }
}

impl PlayerConfig {
    /// Sizes and speeds from [PHYSICS.md](docs/architecture/PHYSICS.md) defaults.
    pub fn realistic_scale() -> Self {
        let capsule_radius = meters_to_voxels(0.35);
        let capsule_height = meters_to_voxels(PLAYER_HEIGHT_M);
        let eye_height = meters_to_voxels(1.6);
        let gravity = meters_to_voxels(9.81);
        Self {
            capsule_radius,
            capsule_height,
            eye_height,
            step_height: meters_to_voxels(0.25).round(),
            jump_height: JUMP_HEIGHT_VOXELS,
            jump_speed: JUMP_VELOCITY,
            walk_speed: meters_to_voxels(4.5),
            sprint_speed: meters_to_voxels(7.0),
            gravity,
            mouse_yaw_sensitivity: 0.0025,
            mouse_pitch_sensitivity: 0.0025,
            pitch_min: -1.52,
            pitch_max: 1.52,
        }
    }

    /// Vertical launch speed stored on this config. The realistic default is
    /// [`JUMP_VELOCITY`], authored once from half the standing height.
    pub fn jump_velocity(&self) -> f32 {
        self.jump_speed
    }

    /// Half-extents of the upright collision box that encloses the capsule.
    pub fn collider_half_extents(&self) -> [f32; 3] {
        [
            self.capsule_radius,
            self.capsule_height * 0.5,
            self.capsule_radius,
        ]
    }

    /// World-space AABB for a body whose feet sit at `feet` (bottom centre).
    pub fn collider_at_feet(&self, feet: [f32; 3]) -> voxel_bricks::Aabb {
        self.body_aabb(feet, false)
    }

    /// Collision query bounds. A tiny upward bias avoids half-open voxel faces
    /// counting as overlap when the feet sit exactly on a floor top. Keep this
    /// bias small — large values let a downward sweep embed past the surface
    /// without the next query seeing a hit.
    pub fn body_aabb(&self, feet: [f32; 3], for_solid_query: bool) -> voxel_bricks::Aabb {
        let half = self.collider_half_extents();
        let centre = [feet[0], feet[1] + half[1], feet[2]];
        let mut aabb = voxel_bricks::Aabb::from_center_half_extents(centre, half);
        if for_solid_query {
            aabb.min[1] += 0.001;
        }
        aabb
    }
}
