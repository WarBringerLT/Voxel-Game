//! Walk-cycle pose: one [`CharacterPose`] in, six part matrices out.
//!
//! The pose is pure data (phase, amplitudes, lean); the game advances
//! `walk_phase` from speed and time. Matrices are in character space and
//! map each part's pivot-relative mesh onto the body: the game multiplies
//! by the character's world matrix to get instance transforms.

use glam::{Mat4, Vec3};

use crate::rig::CharacterRig;

/// One of the six posed parts, in [`PART_COUNT`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartKind {
    Head,
    Torso,
    ArmL,
    ArmR,
    LegL,
    LegR,
}

/// Number of posed parts (matches [`PartKind`]).
pub const PART_COUNT: usize = 6;

impl PartKind {
    /// All parts, in matrix-index order.
    pub const ALL: [PartKind; PART_COUNT] = [
        PartKind::Head,
        PartKind::Torso,
        PartKind::ArmL,
        PartKind::ArmR,
        PartKind::LegL,
        PartKind::LegR,
    ];
}

impl PartKind {
    /// Matrix index of this part (matches [`PART_COUNT`] order).
    pub const fn index(self) -> usize {
        match self {
            PartKind::Head => 0,
            PartKind::Torso => 1,
            PartKind::ArmL => 2,
            PartKind::ArmR => 3,
            PartKind::LegL => 4,
            PartKind::LegR => 5,
        }
    }
}

impl core::ops::Index<PartKind> for [Mat4; PART_COUNT] {
    type Output = Mat4;
    fn index(&self, kind: PartKind) -> &Self::Output {
        &self[kind.index()]
    }
}

/// Pose inputs for one character this frame.
///
/// Defaults are a standing pose; the game sets `walk_phase` (advance by
/// `speed * dt * cadence`), `swing_amplitude` (0..~0.6 rad, from speed) and
/// `speed` (voxels/second, adds a slight forward lean). `idle_sway` is a
/// slow phase (radians) that breathes the body while standing still.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterPose {
    /// Walk-cycle phase in radians.
    pub walk_phase: f32,
    /// Leg swing amplitude in radians (0 = standing).
    pub swing_amplitude: f32,
    /// Forward speed in voxels per second (drives the lean).
    pub speed: f32,
    /// Extra torso pitch in radians (crouch, hill lean).
    pub pitch_lean: f32,
    /// Idle breathing phase in radians (used only while standing).
    pub idle_sway: f32,
}

impl Default for CharacterPose {
    fn default() -> Self {
        Self {
            walk_phase: 0.0,
            swing_amplitude: 0.0,
            speed: 0.0,
            pitch_lean: 0.0,
            idle_sway: 0.0,
        }
    }
}

impl CharacterPose {
    /// Per-part matrices in character space, indexed by [`PartKind`].
    ///
    /// Legs swing about the X axis at the hips (opposite phases), arms are
    /// anti-phase to the legs at ~0.8× amplitude, the body bobs at twice
    /// the leg frequency, and speed adds a small forward lean. Standing
    /// (`swing_amplitude ≈ 0`) replaces the cycle with a subtle breathing
    /// sway from `idle_sway`.
    pub fn part_matrices(&self, rig: &CharacterRig) -> [Mat4; PART_COUNT] {
        let swing = self.swing_amplitude.clamp(0.0, 1.2);
        let s = self.walk_phase.sin();
        // Forward lean grows with speed; idle breathing only while standing.
        let lean = self.pitch_lean + self.speed.max(0.0) * 0.0015;
        let idle = (1.0 - swing.min(1.0)) * self.idle_sway.sin();
        // Body is lowest when the legs are spread (s² peaks), highest as
        // they pass: a 2×-frequency bob scaled by the swing.
        let bob = -1.5 * swing * s * s;
        let hip = Vec3::new(0.0, rig.hip.y + bob, 0.0);

        // Torso: at the hips, pitched forward, with a slow idle roll.
        let torso = Mat4::from_translation(hip)
            * Mat4::from_rotation_x(lean)
            * Mat4::from_rotation_z(idle * 0.02);
        // Head rides the torso: same pitch, offset to the neck.
        let head = torso * Mat4::from_translation(rig.neck - rig.hip);
        // Arms hang from the shoulders (torso-local), anti-phase to the legs.
        let arm_r = torso
            * Mat4::from_translation(rig.shoulder_r - rig.hip)
            * Mat4::from_rotation_x(-0.8 * swing * s + idle * 0.05);
        let arm_l = torso
            * Mat4::from_translation(rig.shoulder_l - rig.hip)
            * Mat4::from_rotation_x(0.8 * swing * s - idle * 0.05);
        // Legs swing about the hips, opposite phases; they ignore torso pitch.
        let leg_r =
            Mat4::from_translation(rig.hip_r + Vec3::Y * bob) * Mat4::from_rotation_x(swing * s);
        let leg_l =
            Mat4::from_translation(rig.hip_l + Vec3::Y * bob) * Mat4::from_rotation_x(-swing * s);

        [head, torso, arm_l, arm_r, leg_l, leg_r]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::BodyParams;

    fn rig() -> CharacterRig {
        CharacterRig::from_body(&BodyParams::average())
    }

    #[test]
    fn default_pose_is_upright() {
        let mats = CharacterPose::default().part_matrices(&rig());
        for m in mats {
            // Standing: no rotation, translations only.
            let (_, rot, _) = m.to_scale_rotation_translation();
            assert!(
                rot.x.abs() < 1e-4
                    && rot.y.abs() < 1e-4
                    && rot.z.abs() < 1e-4
                    && (rot.w - 1.0).abs() < 1e-4,
                "default pose should not rotate"
            );
        }
        // Torso sits at the hip, head above it, feet on the ground.
        assert!((mats[PartKind::Torso].w_axis[1] - 30.0).abs() < 1e-3);
        assert!((mats[PartKind::Head].w_axis[1] - 57.0).abs() < 1e-3);
        assert!((mats[PartKind::LegL].w_axis[1] - 30.0).abs() < 1e-3);
    }

    #[test]
    fn legs_swing_in_opposite_phases() {
        let pose = CharacterPose {
            walk_phase: std::f32::consts::FRAC_PI_2,
            swing_amplitude: 0.5,
            ..Default::default()
        };
        let mats = pose.part_matrices(&rig());
        // Mesh-local points hang below each hip hinge; RotX about x swings
        // them fore/aft (the x offset is already baked into the hip
        // translation). At phase π/2 the right leg is fully back (−z), the
        // left forward (+z).
        let foot_r = mats[PartKind::LegR].transform_point3(Vec3::new(0.0, -20.0, 0.0));
        let foot_l = mats[PartKind::LegL].transform_point3(Vec3::new(0.0, -20.0, 0.0));
        assert!(foot_r.z < -1.0, "right foot should be behind");
        assert!(foot_l.z > 1.0, "left foot should be ahead");
    }

    #[test]
    fn arms_are_anti_phase_to_legs() {
        let pose = CharacterPose {
            walk_phase: std::f32::consts::FRAC_PI_2,
            swing_amplitude: 0.5,
            ..Default::default()
        };
        let mats = pose.part_matrices(&rig());
        // Mesh-local points hang below each shoulder hinge. Right leg back
        // ⇒ right hand forward (+z), left hand back (−z).
        let hand_r = mats[PartKind::ArmR].transform_point3(Vec3::new(0.0, -26.0, 0.0));
        let hand_l = mats[PartKind::ArmL].transform_point3(Vec3::new(0.0, -26.0, 0.0));
        assert!(hand_r.z > 0.5, "right hand should be forward");
        assert!(hand_l.z < -0.5, "left hand should be back");
    }

    #[test]
    fn body_bobs_at_twice_leg_frequency() {
        let rig = rig();
        let pose = CharacterPose {
            swing_amplitude: 0.5,
            ..Default::default()
        };
        let y = |phase: f32| {
            let p = CharacterPose {
                walk_phase: phase,
                ..pose
            };
            p.part_matrices(&rig)[PartKind::Torso].w_axis[1]
        };
        // Highest when legs pass (phase 0 and π), lowest mid-swing (π/2).
        assert!(y(0.0) > y(std::f32::consts::FRAC_PI_2));
        assert!(y(std::f32::consts::PI) > y(std::f32::consts::FRAC_PI_2));
        assert!((y(0.0) - y(std::f32::consts::PI)).abs() < 1e-4);
    }

    #[test]
    fn speed_adds_forward_lean() {
        let rig = rig();
        let upright = CharacterPose::default().part_matrices(&rig);
        let running = CharacterPose {
            speed: 40.0,
            ..Default::default()
        }
        .part_matrices(&rig);
        // A point above the hips moves forward (+z) when leaning.
        let head_u = upright[PartKind::Head].transform_point3(Vec3::new(0.0, 60.0, 0.0));
        let head_r = running[PartKind::Head].transform_point3(Vec3::new(0.0, 60.0, 0.0));
        assert!(head_r.z > head_u.z);
    }

    #[test]
    fn idle_sway_breathes_while_standing() {
        let rig = rig();
        let base = CharacterPose {
            idle_sway: 0.0,
            ..Default::default()
        }
        .part_matrices(&rig);
        let breath = CharacterPose {
            idle_sway: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        }
        .part_matrices(&rig);
        // Torso pitch differs with the breathing phase; legs stay put.
        assert!((base[PartKind::Torso].w_axis[1] - breath[PartKind::Torso].w_axis[1]).abs() < 1e-3);
        assert_ne!(base[PartKind::Torso], breath[PartKind::Torso]);
        assert_eq!(base[PartKind::LegL], breath[PartKind::LegL]);
    }
}
