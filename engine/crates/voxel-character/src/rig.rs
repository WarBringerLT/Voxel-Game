//! Skeleton anchors for one character, derived from its [`BodyParams`].
//!
//! All anchors are in character space (x right, y up, z forward, origin at
//! the feet). Each anchor is the rotation hinge of one part: the torso and
//! the head pivot at the hip centre / neck, arms at the shoulders, legs at
//! the hips. [`crate::CharacterPose::part_matrices`] composes them into
//! per-part matrices.

use glam::Vec3;

use crate::character::{BodyParams, CharacterDef};

/// Joint anchors of one character (character space, voxels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterRig {
    /// Hip centre: torso pivot and leg spread reference.
    pub hip: Vec3,
    /// Base of the skull: head pivot.
    pub neck: Vec3,
    /// Left shoulder joint (inner-top edge of the left arm).
    pub shoulder_l: Vec3,
    /// Right shoulder joint.
    pub shoulder_r: Vec3,
    /// Left hip joint (centre of the left leg's cross-section).
    pub hip_l: Vec3,
    /// Right hip joint.
    pub hip_r: Vec3,
}

impl CharacterRig {
    /// Anchors for one character definition.
    pub fn from_def(def: &CharacterDef) -> Self {
        Self::from_body(&def.body)
    }

    /// Anchors for a set of body proportions.
    pub fn from_body(body: &BodyParams) -> Self {
        let hip_y = body.leg_length;
        let torso_h = (body.height - body.head_size - body.leg_length).max(8.0);
        let neck_y = hip_y + torso_h;
        let shoulder_y = neck_y - 2.0;
        let torso_half = body.shoulder_width / 2.0;
        // Arms hang just outside the torso; the joint is the inner-top edge.
        let shoulder_x = torso_half + 0.5;
        // Legs sit under the pelvis, flush with its outer edge.
        let leg_x = body.hip_width / 2.0 - body.limb_thickness() / 2.0;
        Self {
            hip: Vec3::new(0.0, hip_y, 0.0),
            neck: Vec3::new(0.0, neck_y, 0.0),
            shoulder_l: Vec3::new(-shoulder_x, shoulder_y, 0.0),
            shoulder_r: Vec3::new(shoulder_x, shoulder_y, 0.0),
            hip_l: Vec3::new(-leg_x, hip_y, 0.0),
            hip_r: Vec3::new(leg_x, hip_y, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::BodyParams;

    #[test]
    fn anchors_follow_body_params() {
        let body = BodyParams::average();
        let rig = CharacterRig::from_body(&body);
        assert_eq!(rig.hip, Vec3::new(0.0, 30.0, 0.0));
        assert_eq!(rig.neck, Vec3::new(0.0, 57.0, 0.0));
        assert_eq!(rig.shoulder_r, Vec3::new(6.5, 55.0, 0.0));
        assert_eq!(rig.shoulder_l, Vec3::new(-6.5, 55.0, 0.0));
        assert_eq!(rig.hip_r, Vec3::new(3.0, 30.0, 0.0));
        assert_eq!(rig.hip_l, Vec3::new(-3.0, 30.0, 0.0));
    }

    #[test]
    fn anchors_are_left_right_symmetric() {
        let rig = CharacterRig::from_body(&BodyParams::average());
        assert_eq!(rig.shoulder_l.x, -rig.shoulder_r.x);
        assert_eq!(rig.hip_l.x, -rig.hip_r.x);
        assert_eq!(rig.shoulder_l.y, rig.shoulder_r.y);
        assert_eq!(rig.hip_l.y, rig.hip_r.y);
    }
}
