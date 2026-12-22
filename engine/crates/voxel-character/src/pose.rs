//! Walk-cycle pose: one [`CharacterPose`] in, ten part matrices out.
//!
//! The pose is pure data (phase, amplitudes, lean); the game advances
//! `walk_phase` from speed and time. Matrices are in character space and
//! map each part's pivot-relative mesh onto the body: the game multiplies
//! by the character's world matrix to get instance transforms.
//!
//! Limbs are two-segment chains (upper arm + forearm, thigh + shin) so knees
//! and elbows can bend — the joint articulation is what separates a walk
//! from a rigid Minecraft-style swing. The child segment's matrix is
//! composed with its parent's, so a bent knee carries the shin (and the
//! foot roll about the ankle) along with it. Everything is procedural and
//! per-client: the same pose data drives local, remote and NPC bodies with
//! zero network cost.

use glam::{Mat4, Vec3};

use crate::rig::CharacterRig;

/// One of the ten posed parts, in [`PART_COUNT`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartKind {
    Head,
    Torso,
    ArmLUpper,
    ArmLFore,
    ArmRUpper,
    ArmRFore,
    LegLThigh,
    LegLShin,
    LegRThigh,
    LegRShin,
}

/// Number of posed parts (matches [`PartKind`]).
pub const PART_COUNT: usize = 10;

impl PartKind {
    /// All parts, in matrix-index order.
    pub const ALL: [PartKind; PART_COUNT] = [
        PartKind::Head,
        PartKind::Torso,
        PartKind::ArmLUpper,
        PartKind::ArmLFore,
        PartKind::ArmRUpper,
        PartKind::ArmRFore,
        PartKind::LegLThigh,
        PartKind::LegLShin,
        PartKind::LegRThigh,
        PartKind::LegRShin,
    ];

    /// Matrix index of this part (matches [`PART_COUNT`] order).
    pub const fn index(self) -> usize {
        match self {
            PartKind::Head => 0,
            PartKind::Torso => 1,
            PartKind::ArmLUpper => 2,
            PartKind::ArmLFore => 3,
            PartKind::ArmRUpper => 4,
            PartKind::ArmRFore => 5,
            PartKind::LegLThigh => 6,
            PartKind::LegLShin => 7,
            PartKind::LegRThigh => 8,
            PartKind::LegRShin => 9,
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
/// `speed * dt * cadence`), `swing_amplitude` (0..~0.7 rad, from speed) and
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
    /// The gait is a two-segment chain per limb. The thighs swing about the
    /// hips in opposite phases; the knees bend only through the swing phase
    /// (a rectified −cos that peaks at mid-swing, growing super-linearly
    /// with amplitude so a sprint kicks the heels up); the feet roll about
    /// the ankles at toe-off (+) and heel-strike (−); the shoulders pump the
    /// arms anti-phase to the legs with a small lag, and the elbows add a
    /// half-wave bend that peaks as the hand swings forward. The torso
    /// counter-yaws against the hips and the head cancels most of that and
    /// of the forward lean, so the gaze stays level. The body bobs at twice
    /// the leg frequency; speed adds a forward lean. Standing
    /// (`swing_amplitude ≈ 0`) replaces the cycle with a subtle breathing
    /// sway from `idle_sway`.
    pub fn part_matrices(&self, rig: &CharacterRig) -> [Mat4; PART_COUNT] {
        let swing = self.swing_amplitude.clamp(0.0, 1.2);
        let s = self.walk_phase.sin();
        let c = self.walk_phase.cos();
        // Forward lean grows with speed; idle breathing only while standing.
        let lean = self.pitch_lean + self.speed.max(0.0) * 0.0015;
        let idle = (1.0 - swing.min(1.0)) * self.idle_sway.sin();
        // Body is lowest when the legs are spread (s² peaks), highest as
        // they pass: a 2×-frequency bob scaled by the swing.
        let bob = -1.5 * swing * s * s;
        let hip = Vec3::new(0.0, rig.hip.y + bob, 0.0);

        // Torso: at the hips, pitched forward, with a slow idle roll and a
        // small counter-yaw against the legs.
        let torso_yaw = 0.12 * swing * s;
        let torso = Mat4::from_translation(hip)
            * Mat4::from_rotation_x(lean)
            * Mat4::from_rotation_z(idle * 0.02)
            * Mat4::from_rotation_y(torso_yaw);
        // Head rides the torso but cancels most of the lean and the yaw, so
        // the face stays level and forward while the body works.
        let head = torso
            * Mat4::from_translation(rig.neck - rig.hip)
            * Mat4::from_rotation_x(-0.6 * lean)
            * Mat4::from_rotation_y(-0.85 * torso_yaw);

        // Arms hang from the shoulders (torso-local), anti-phase to the
        // legs and a quarter-radian behind them; the forearm bends as the
        // hand swings forward, so the pump trails the shoulder swing.
        let sa = (self.walk_phase - 0.25).sin();
        let upper_r = torso
            * Mat4::from_translation(rig.shoulder_r - rig.hip)
            * Mat4::from_rotation_x(-0.8 * swing * sa + idle * 0.05);
        let fore_r = upper_r
            * Mat4::from_translation(rig.elbow_r - rig.shoulder_r)
            * Mat4::from_rotation_x(-swing * (0.10 + 0.45 * sa.max(0.0)));
        let upper_l = torso
            * Mat4::from_translation(rig.shoulder_l - rig.hip)
            * Mat4::from_rotation_x(0.8 * swing * sa - idle * 0.05);
        let fore_l = upper_l
            * Mat4::from_translation(rig.elbow_l - rig.shoulder_l)
            * Mat4::from_rotation_x(-swing * (0.10 + 0.45 * (-sa).max(0.0)));

        // Legs: the thigh swings about the hip, the knee bends through the
        // swing phase only (rectified −cos for the right leg, +cos for the
        // left — each peaks at its own mid-swing), and the foot rolls about
        // the ankle. Legs ignore torso pitch and yaw.
        let knee_gain = swing * (0.6 + 0.9 * swing);
        let knee_r = knee_gain * (-c).max(0.0);
        let knee_l = knee_gain * c.max(0.0);
        let roll = 0.35 * swing * s;
        let thigh_r =
            Mat4::from_translation(rig.hip_r + Vec3::Y * bob) * Mat4::from_rotation_x(swing * s);
        let thigh_l =
            Mat4::from_translation(rig.hip_l + Vec3::Y * bob) * Mat4::from_rotation_x(-swing * s);
        let shin_r = thigh_r
            * Mat4::from_translation(rig.knee_r - rig.hip_r)
            * Mat4::from_rotation_x(knee_r)
            * foot_roll(knee_r, rig.ankle_r, rig.knee_r, roll);
        let shin_l = thigh_l
            * Mat4::from_translation(rig.knee_l - rig.hip_l)
            * Mat4::from_rotation_x(knee_l)
            * foot_roll(knee_l, rig.ankle_l, rig.knee_l, -roll);

        // Mesh vertices are authored at `RES` cells per inch (see `RES`);
        // bake the unit scale into every matrix so character space stays in
        // inches. Right-multiplying leaves the translation columns alone.
        let inv_res = Mat4::from_scale(Vec3::splat(1.0 / crate::character::RES));
        let mut mats = [
            head, torso, upper_l, fore_l, upper_r, fore_r, thigh_l, shin_l, thigh_r, shin_r,
        ];
        for m in &mut mats {
            *m *= inv_res;
        }
        mats
    }
}

/// Foot roll about the ankle: the ankle is carried by the knee bend, so the
/// pivot point is the rotated ankle offset from the knee. Positive `roll`
/// lifts the heel and drops the toe (toe-off); negative is heel-strike.
fn foot_roll(knee_bend: f32, ankle: Vec3, knee: Vec3, roll: f32) -> Mat4 {
    let p = Mat4::from_rotation_x(knee_bend).transform_point3(ankle - knee);
    Mat4::from_translation(p) * Mat4::from_rotation_x(roll) * Mat4::from_translation(-p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::BodyParams;

    fn rig() -> CharacterRig {
        CharacterRig::from_body(&BodyParams::average())
    }

    /// A point `d` below a joint, in that joint's mesh-local frame.
    fn below(d: f32) -> Vec3 {
        Vec3::new(0.0, -d, 0.0)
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
        // Torso sits at the hip, head above it, thighs at the hips.
        assert!((mats[PartKind::Torso].w_axis[1] - 30.0).abs() < 1e-3);
        assert!((mats[PartKind::Head].w_axis[1] - 56.0).abs() < 1e-3);
        assert!((mats[PartKind::LegLThigh].w_axis[1] - 30.0).abs() < 1e-3);
        // Shins hang at the knees, forearms at the elbows.
        assert!((mats[PartKind::LegRShin].w_axis[1] - 15.0).abs() < 1e-3);
        assert!((mats[PartKind::ArmRFore].w_axis[1] - 41.0).abs() < 1e-3);
        // Meshes are authored at RES cells per inch; the baked scale brings
        // them back to character space (inches).
        let (scale, _, _) = mats[PartKind::Torso].to_scale_rotation_translation();
        assert!((scale.x - 1.0 / crate::character::RES).abs() < 1e-6);
        assert!((scale.y - scale.x).abs() < 1e-6 && (scale.z - scale.x).abs() < 1e-6);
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
        // translation). At phase π/2 the right thigh is fully back (−z),
        // the left forward (+z).
        let knee_r = mats[PartKind::LegRThigh].transform_point3(below(15.0));
        let knee_l = mats[PartKind::LegLThigh].transform_point3(below(15.0));
        assert!(knee_r.z < -1.0, "right knee should be behind");
        assert!(knee_l.z > 1.0, "left knee should be ahead");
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
        let elbow_r = mats[PartKind::ArmRUpper].transform_point3(below(13.0));
        let elbow_l = mats[PartKind::ArmLUpper].transform_point3(below(13.0));
        assert!(elbow_r.z > 0.5, "right elbow should be forward");
        assert!(elbow_l.z < -0.5, "left elbow should be back");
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
        // Highest when legs pass (phase 0 and π), lowest mid-spread (π/2).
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
        assert_eq!(base[PartKind::LegLThigh], breath[PartKind::LegLThigh]);
        assert_eq!(base[PartKind::LegRShin], breath[PartKind::LegRShin]);
    }

    #[test]
    fn knees_bend_only_in_the_swing_phase() {
        let rig = rig();
        let pose = CharacterPose {
            walk_phase: std::f32::consts::PI,
            swing_amplitude: 0.45,
            ..Default::default()
        };
        // Right leg mid-swing (phase π): the shin kicks back so the ankle
        // sits behind the knee.
        let mid = pose.part_matrices(&rig);
        let knee = mid[PartKind::LegRThigh].transform_point3(below(15.0));
        let ankle = mid[PartKind::LegRShin].transform_point3(below(12.8));
        assert!(
            ankle.z < knee.z - 1.0,
            "heel should kick up behind the knee, got ankle z {} vs knee z {}",
            ankle.z,
            knee.z
        );
        // Right leg mid-stance (phase 0): the leg is straight, ankle right
        // under the knee. The left leg is the one swinging there, so its
        // shin is the bent one.
        let stand = CharacterPose::default().part_matrices(&rig);
        let knee0 = stand[PartKind::LegRThigh].transform_point3(below(15.0));
        let ankle0 = stand[PartKind::LegRShin].transform_point3(below(12.8));
        assert!(
            (ankle0.z - knee0.z).abs() < 1e-3,
            "stance leg should be straight"
        );
        // The left leg is the stance leg at phase π: straight, ankle under
        // the knee (its own mid-swing is at phase 0).
        let ankle_l = mid[PartKind::LegLShin].transform_point3(below(12.8));
        let knee_l = mid[PartKind::LegLThigh].transform_point3(below(15.0));
        assert!(
            (ankle_l.z - knee_l.z).abs() < 1e-3,
            "left stance leg straight"
        );
        // At phase 0 the roles swap: the left knee is the bent one.
        let pass = CharacterPose {
            walk_phase: 0.0,
            swing_amplitude: 0.45,
            ..Default::default()
        }
        .part_matrices(&rig);
        let ankle_l0 = pass[PartKind::LegLShin].transform_point3(below(12.8));
        let knee_l0 = pass[PartKind::LegLThigh].transform_point3(below(15.0));
        assert!(
            ankle_l0.z < knee_l0.z - 1.0,
            "left heel should kick up at its mid-swing"
        );
    }

    #[test]
    fn elbows_bend_as_the_hands_swing_forward() {
        let rig = rig();
        let pose = CharacterPose {
            walk_phase: std::f32::consts::FRAC_PI_2,
            swing_amplitude: 0.45,
            ..Default::default()
        };
        // Right hand forward (phase π/2): the right forearm folds, so the
        // wrist ends up ahead of and above the straight-hang position.
        let forward = pose.part_matrices(&rig);
        let wrist_f = forward[PartKind::ArmRFore].transform_point3(below(13.0));
        let straight = CharacterPose::default().part_matrices(&rig);
        let wrist_s = straight[PartKind::ArmRFore].transform_point3(below(13.0));
        assert!(wrist_f.z > wrist_s.z + 0.5, "hand should fold forward");
        // Back-swing phase (3π/2): the right arm extends, elbow flexion
        // drops to its minimum.
        let back = CharacterPose {
            walk_phase: 3.0 * std::f32::consts::FRAC_PI_2,
            ..pose
        }
        .part_matrices(&rig);
        let wrist_b = back[PartKind::ArmRFore].transform_point3(below(13.0));
        assert!(wrist_b.z < wrist_f.z, "back swing should extend the arm");
    }

    #[test]
    fn foot_rolls_about_the_ankle() {
        let rig = rig();
        // The roll pivots exactly on the ankle: with no knee bend the pivot
        // is the raw ankle offset from the knee, and the point itself never
        // moves.
        let ankle_off = rig.ankle_r - rig.knee_r;
        let roll = foot_roll(0.0, rig.ankle_r, rig.knee_r, 0.3);
        assert!((roll.transform_point3(ankle_off) - ankle_off).length() < 1e-4);
        // Positive roll is toe-off: the toe (forward of the ankle) drops and
        // the heel lifts, measured in knee-local space.
        let toe = ankle_off + Vec3::new(0.0, -1.2, 3.0);
        let heel = ankle_off + Vec3::new(0.0, -1.3, -2.5);
        let toe_r = roll.transform_point3(toe);
        let heel_r = roll.transform_point3(heel);
        assert!(toe_r.y < toe.y - 0.2, "toe should drop at toe-off");
        assert!(heel_r.y > heel.y + 0.2, "heel should lift at toe-off");
        // Negative roll is heel-strike: the toe rises instead.
        let strike = foot_roll(0.0, rig.ankle_r, rig.knee_r, -0.3);
        assert!(strike.transform_point3(toe).y > toe.y + 0.2);
        assert!(strike.transform_point3(heel).y < heel.y - 0.2);
        // With a knee bend the pivot is the *rotated* ankle offset, so the
        // roll still hinges inside the boot while the knee carries the foot.
        let bend = 0.5;
        let p = Mat4::from_rotation_x(bend).transform_point3(ankle_off);
        let rolled = foot_roll(bend, rig.ankle_r, rig.knee_r, 0.3);
        assert!((rolled.transform_point3(p) - p).length() < 1e-4);
    }

    #[test]
    fn gait_is_periodic_and_symmetric() {
        let rig = rig();
        let a = CharacterPose {
            walk_phase: 1.3,
            swing_amplitude: 0.5,
            ..Default::default()
        }
        .part_matrices(&rig);
        let b = CharacterPose {
            walk_phase: 1.3 + std::f32::consts::TAU,
            swing_amplitude: 0.5,
            ..Default::default()
        }
        .part_matrices(&rig);
        for i in 0..PART_COUNT {
            let (ma, mb) = (a[i].to_cols_array(), b[i].to_cols_array());
            assert!(
                ma.iter().zip(mb).all(|(x, y)| (x - y).abs() < 1e-4),
                "part {i} not periodic"
            );
        }
        // Left/right mirror: swapping the phase by π swaps the legs'
        // matrices (the gait is symmetric left-to-right).
        let p1 = CharacterPose {
            walk_phase: 0.7,
            swing_amplitude: 0.5,
            ..Default::default()
        }
        .part_matrices(&rig);
        let p2 = CharacterPose {
            walk_phase: 0.7 + std::f32::consts::PI,
            swing_amplitude: 0.5,
            ..Default::default()
        }
        .part_matrices(&rig);
        // Left/right mirror: the left thigh at phase φ+π is the right thigh
        // at phase φ reflected across the sagittal plane. The x mirror
        // commutes with RotX and negates the hip offset, so the mirrored
        // right-thigh matrix equals the left-thigh matrix exactly.
        let rt = p1[PartKind::LegRThigh];
        let lp = p2[PartKind::LegLThigh];
        let m = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
        let mirrored = m * rt * m;
        let (ma, mb) = (mirrored.to_cols_array(), lp.to_cols_array());
        assert!(
            ma.iter().zip(mb).all(|(x, y)| (x - y).abs() < 1e-4),
            "legs should mirror across x"
        );
    }
}
