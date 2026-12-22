//! Skeleton anchors for one character, derived from its [`BodyParams`].
//!
//! All anchors are in character space (x right, y up, z forward, origin at
//! the feet). Each anchor is the rotation hinge of one part: the torso and
//! the head pivot at the hip centre / neck, arms at the shoulders and
//! elbows, legs at the hips and knees, and the foot rolls about the ankle
//! ([`CharacterRig::ANKLE_Y`]). [`crate::CharacterPose::part_matrices`]
//! composes them into per-part matrices.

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
    /// Left elbow joint (pivot between upper arm and forearm).
    pub elbow_l: Vec3,
    /// Right elbow joint.
    pub elbow_r: Vec3,
    /// Left hip joint (centre of the left leg's cross-section).
    pub hip_l: Vec3,
    /// Right hip joint.
    pub hip_r: Vec3,
    /// Left knee joint (pivot between thigh and shin).
    pub knee_l: Vec3,
    /// Right knee joint.
    pub knee_r: Vec3,
    /// Left ankle joint (the foot rolls about it inside the boot).
    pub ankle_l: Vec3,
    /// Right ankle joint.
    pub ankle_r: Vec3,
}

impl CharacterRig {
    /// Ankle height above the ground: the centre of the boot ellipsoid
    /// (see `humanoid::boot_inside`), shared by the rig and the body builder
    /// so the foot roll pivots inside the boot on every body.
    pub const ANKLE_Y: f32 = 2.2;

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
        // Mid-point joints for the two-segment limbs: the elbow halfway down
        // the arm column, the knee halfway down the leg column.
        let elbow_y = shoulder_y - body.arm_length / 2.0;
        let knee_y = hip_y / 2.0;
        Self {
            hip: Vec3::new(0.0, hip_y, 0.0),
            neck: Vec3::new(0.0, neck_y, 0.0),
            shoulder_l: Vec3::new(-shoulder_x, shoulder_y, 0.0),
            shoulder_r: Vec3::new(shoulder_x, shoulder_y, 0.0),
            elbow_l: Vec3::new(-shoulder_x, elbow_y, 0.0),
            elbow_r: Vec3::new(shoulder_x, elbow_y, 0.0),
            hip_l: Vec3::new(-leg_x, hip_y, 0.0),
            hip_r: Vec3::new(leg_x, hip_y, 0.0),
            knee_l: Vec3::new(-leg_x, knee_y, 0.0),
            knee_r: Vec3::new(leg_x, knee_y, 0.0),
            // The ankle sits inside the boot at its centre height, on the
            // same column as the hip and knee.
            ankle_l: Vec3::new(-leg_x, Self::ANKLE_Y, 0.0),
            ankle_r: Vec3::new(leg_x, Self::ANKLE_Y, 0.0),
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
        assert_eq!(rig.neck, Vec3::new(0.0, 56.0, 0.0));
        assert_eq!(rig.shoulder_r, Vec3::new(6.5, 54.0, 0.0));
        assert_eq!(rig.shoulder_l, Vec3::new(-6.5, 54.0, 0.0));
        // Leg x is hip_width/2 - limb_thickness/2 = 10/2 - 5.25/2 = 2.375
        assert_eq!(rig.hip_r, Vec3::new(2.375, 30.0, 0.0));
        assert_eq!(rig.hip_l, Vec3::new(-2.375, 30.0, 0.0));
        // Elbow: half the 26-unit arm column below the shoulder (y 54 → 41).
        assert_eq!(rig.elbow_r, Vec3::new(6.5, 41.0, 0.0));
        assert_eq!(rig.elbow_l, Vec3::new(-6.5, 41.0, 0.0));
        // Knee: half the 30-unit leg column below the hip (y 30 → 15).
        assert_eq!(rig.knee_r, Vec3::new(2.375, 15.0, 0.0));
        assert_eq!(rig.knee_l, Vec3::new(-2.375, 15.0, 0.0));
        // Ankle: boot centre height on the leg column (the foot rolls here).
        assert_eq!(rig.ankle_r, Vec3::new(2.375, CharacterRig::ANKLE_Y, 0.0));
        assert_eq!(rig.ankle_l, Vec3::new(-2.375, CharacterRig::ANKLE_Y, 0.0));
    }

    #[test]
    fn anchors_are_left_right_symmetric() {
        let rig = CharacterRig::from_body(&BodyParams::average());
        assert_eq!(rig.shoulder_l.x, -rig.shoulder_r.x);
        assert_eq!(rig.hip_l.x, -rig.hip_r.x);
        assert_eq!(rig.elbow_l.x, -rig.elbow_r.x);
        assert_eq!(rig.knee_l.x, -rig.knee_r.x);
        assert_eq!(rig.ankle_l.x, -rig.ankle_r.x);
        assert_eq!(rig.shoulder_l.y, rig.shoulder_r.y);
        assert_eq!(rig.hip_l.y, rig.hip_r.y);
        assert_eq!(rig.elbow_l.y, rig.elbow_r.y);
        assert_eq!(rig.knee_l.y, rig.knee_r.y);
        assert_eq!(rig.ankle_l.y, rig.ankle_r.y);
    }

    #[test]
    fn ankle_sits_between_knee_and_ground() {
        // The roll pivot must lie on the shin column below the knee, or the
        // foot would hinge in mid-air.
        let rig = CharacterRig::from_body(&BodyParams::average());
        assert!(rig.ankle_r.y > 0.0 && rig.ankle_r.y < rig.knee_r.y);
        assert_eq!(rig.ankle_r.x, rig.knee_r.x);
        assert_eq!(rig.ankle_r.z, 0.0);
    }

    #[test]
    fn mid_joints_split_their_limbs_in_half() {
        let body = BodyParams::average();
        let rig = CharacterRig::from_body(&body);
        // The elbow is the midpoint of the shoulder→wrist column (wrist =
        // shoulder − arm_length), the knee the midpoint of hip→ground: the
        // two segments of each limb are equal, so the gait reads symmetrically.
        let wrist_y = rig.shoulder_r.y - body.arm_length;
        assert!((rig.elbow_r.y - (rig.shoulder_r.y + wrist_y) / 2.0).abs() < 1e-3);
        assert!((rig.knee_r.y - rig.hip_r.y / 2.0).abs() < 1e-3);
        // Mid-joints share their limb's column x.
        assert_eq!(rig.elbow_r.x, rig.shoulder_r.x);
        assert_eq!(rig.knee_r.x, rig.hip_r.x);
    }
}
