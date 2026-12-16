//! Multi-part vehicles: parts hinged on parents, posed by a fold state
//! (0 = closed / transport, 1 = open / working), rolling wheels and
//! steering.
//!
//! Every part is authored in its vehicle's frame (x right, y up, z forward)
//! at one pose, with its hinge point. Motions say how the part moves away
//! from the authored pose as the fold state changes; each motion runs in a
//! window of the fold range, so folding is staged (a plough swings out
//! first and then lowers; it lifts first when closing).

use glam::{Mat4, Vec3};

use crate::model::VoxelModel;

/// One stage of a part's fold animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    /// Rotation about the part's hinge, radians at fold 0 → at fold 1.
    RotX {
        closed: f32,
        open: f32,
    },
    RotY {
        closed: f32,
        open: f32,
    },
    RotZ {
        closed: f32,
        open: f32,
    },
    /// Translation (cubes) at fold 0 → at fold 1.
    Move {
        closed: [f32; 3],
        open: [f32; 3],
    },
}

/// A motion and the part of the fold range (`t0..t1`) it runs in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub motion: Motion,
    pub t0: f32,
    pub t1: f32,
    /// True = driven by `PoseInput::aux` instead of `fold`.
    pub aux: bool,
}

impl Stage {
    pub fn new(motion: Motion, t0: f32, t1: f32) -> Self {
        Self {
            motion,
            t0,
            t1,
            aux: false,
        }
    }

    fn matrix(&self, fold: f32) -> Mat4 {
        let span = (self.t1 - self.t0).max(1e-4);
        let p = ((fold - self.t0) / span).clamp(0.0, 1.0);
        // Hydraulics ease in and out.
        let p = p * p * (3.0 - 2.0 * p);
        let lerp = |a: f32, b: f32| a + (b - a) * p;
        match self.motion {
            Motion::RotX { closed, open } => Mat4::from_rotation_x(lerp(closed, open)),
            Motion::RotY { closed, open } => Mat4::from_rotation_y(lerp(closed, open)),
            Motion::RotZ { closed, open } => Mat4::from_rotation_z(lerp(closed, open)),
            Motion::Move { closed, open } => Mat4::from_translation(Vec3::new(
                lerp(closed[0], open[0]),
                lerp(closed[1], open[1]),
                lerp(closed[2], open[2]),
            )),
        }
    }
}

/// Runtime-driven joints besides folding.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Joint {
    /// Rolls with the vehicle (radius in cubes): rotates about X.
    pub wheel_radius: Option<f32>,
    /// Turns with the steering angle about Y.
    pub steers: bool,
}

/// One rigid part.
#[derive(Debug, Clone)]
pub struct Part {
    pub name: &'static str,
    pub model: VoxelModel,
    /// Hinge in the vehicle frame (authored pose).
    pub hinge: [f32; 3],
    pub parent: Option<usize>,
    pub stages: Vec<Stage>,
    pub joint: Joint,
    /// Draw the vehicle's ground contact shadow under this part.
    pub casts_shadow: bool,
}

impl Part {
    pub fn new(name: &'static str, model: VoxelModel, hinge: [f32; 3]) -> Self {
        Self {
            name,
            model,
            hinge,
            parent: None,
            stages: Vec::new(),
            joint: Joint::default(),
            casts_shadow: false,
        }
    }

    pub fn child_of(mut self, parent: usize) -> Self {
        self.parent = Some(parent);
        self
    }

    pub fn stage(mut self, motion: Motion, t0: f32, t1: f32) -> Self {
        self.stages.push(Stage::new(motion, t0, t1));
        self
    }

    /// A stage driven by the auxiliary channel (`PoseInput::aux`).
    pub fn aux_stage(mut self, motion: Motion, t0: f32, t1: f32) -> Self {
        let mut st = Stage::new(motion, t0, t1);
        st.aux = true;
        self.stages.push(st);
        self
    }

    pub fn wheel(mut self, radius: f32) -> Self {
        self.joint.wheel_radius = Some(radius);
        self
    }

    pub fn steering(mut self) -> Self {
        self.joint.steers = true;
        self
    }

    pub fn shadow(mut self) -> Self {
        self.casts_shadow = true;
        self
    }
}

/// Inputs that pose an articulated vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PoseInput {
    pub fold: f32,
    /// Distance rolled (cubes), for wheel spin.
    pub rolled: f32,
    /// Steering angle (radians, + = right).
    pub steer: f32,
    /// Second animation channel (e.g. a collector's discharge elevator), 0..1.
    pub aux: f32,
}

/// Parts of one vehicle, parents before children.
#[derive(Debug, Clone, Default)]
pub struct Articulated {
    pub parts: Vec<Part>,
    /// Authoring-frame point that is the vehicle's reference (origin of
    /// its drive frame). Implements author at their origin (zero); the
    /// tractor authors in model-grid cells.
    pub origin: [f32; 3],
}

impl Articulated {
    pub fn push(&mut self, part: Part) -> usize {
        if let Some(p) = part.parent {
            assert!(p < self.parts.len(), "parents come first");
        }
        self.parts.push(part);
        self.parts.len() - 1
    }

    /// Per part: the transform taking the part's authored vehicle-frame
    /// points to its posed vehicle-frame position.
    pub fn deltas(&self, pose: PoseInput) -> Vec<Mat4> {
        let mut out: Vec<Mat4> = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            let h = Vec3::from(part.hinge);
            let mut local = Mat4::IDENTITY;
            for stage in &part.stages {
                local *= stage.matrix(if stage.aux { pose.aux } else { pose.fold });
            }
            if part.joint.steers {
                // Steer +right turns the wheel's front (+z) toward +x.
                local *= Mat4::from_rotation_y(pose.steer);
            }
            if let Some(r) = part.joint.wheel_radius {
                local *= Mat4::from_rotation_x(pose.rolled / r.max(1.0));
            }
            let own = Mat4::from_translation(h) * local * Mat4::from_translation(-h);
            let parent = part.parent.map_or(Mat4::IDENTITY, |p| out[p]);
            out.push(parent * own);
        }
        out
    }

    /// Per part: drive-frame matrix for its mesh (vertices are
    /// hinge-relative).
    pub fn part_matrices(&self, pose: PoseInput) -> Vec<Mat4> {
        let origin = Mat4::from_translation(-Vec3::from(self.origin));
        self.deltas(pose)
            .into_iter()
            .zip(&self.parts)
            .map(|(d, p)| origin * d * Mat4::from_translation(Vec3::from(p.hinge)))
            .collect()
    }

    /// A point authored on part `index`, posed, in the drive frame.
    pub fn posed_point(&self, index: usize, point: [f32; 3], pose: PoseInput) -> [f32; 3] {
        let d = self.deltas(pose)[index];
        (d.transform_point3(Vec3::from(point)) - Vec3::from(self.origin)).to_array()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hinged_child_follows_its_parent() {
        let mut a = Articulated::default();
        let base = a.push(
            Part::new(
                "base",
                VoxelModel::new([1, 1, 1], [0.0; 3]),
                [0.0, 0.0, 0.0],
            )
            .stage(
                Motion::RotY {
                    closed: 0.0,
                    open: std::f32::consts::FRAC_PI_2,
                },
                0.0,
                1.0,
            ),
        );
        a.push(
            Part::new(
                "tip",
                VoxelModel::new([1, 1, 1], [0.0; 3]),
                [10.0, 0.0, 0.0],
            )
            .child_of(base)
            .stage(
                Motion::Move {
                    closed: [0.0, 5.0, 0.0],
                    open: [0.0; 3],
                },
                0.5,
                1.0,
            ),
        );
        let closed = a.posed_point(1, [20.0, 0.0, 0.0], PoseInput::default());
        assert!((closed[1] - 5.0).abs() < 1e-4 && (closed[0] - 20.0).abs() < 1e-4);
        let open = a.posed_point(
            1,
            [20.0, 0.0, 0.0],
            PoseInput {
                fold: 1.0,
                ..PoseInput::default()
            },
        );
        // Rotated a quarter turn about Y: +x → −z.
        assert!(open[0].abs() < 1e-3 && (open[2] + 20.0).abs() < 1e-3 && open[1].abs() < 1e-4);
    }

    #[test]
    fn wheels_roll_forward() {
        let mut a = Articulated::default();
        a.push(Part::new("w", VoxelModel::new([1, 1, 1], [0.0; 3]), [0.0, 10.0, 0.0]).wheel(10.0));
        let p = a.posed_point(
            0,
            [0.0, 20.0, 0.0],
            PoseInput {
                rolled: 10.0 * std::f32::consts::FRAC_PI_2,
                ..PoseInput::default()
            },
        );
        assert!(p[2] > 9.9, "top of the wheel moves forward: {p:?}");
    }
}
