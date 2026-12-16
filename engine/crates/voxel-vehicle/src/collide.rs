//! Lets the player collide with vehicles.
//!
//! [`WithVehicles`] wraps the brick world for the player controller: solid
//! queries also hit each vehicle's body (a lower body box and a cab box,
//! rotated with the heading), so the player walks around a parked tractor
//! and can climb onto it, without the tractor ever being written into the
//! brick world.

use voxel_bricks::{Aabb, VoxelPos};
use voxel_player::SolidWorld;

use crate::sim::{DriveSpec, VehicleState};

/// One oriented collision box (yaw only) in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YawBox {
    pub center: [f32; 2],
    /// Unit heading (x, z) and its right vector.
    pub fwd: [f32; 2],
    pub right: [f32; 2],
    pub half: [f32; 2],
    pub y0: f32,
    pub y1: f32,
}

impl YawBox {
    /// True when world point `p` is inside the box.
    pub fn contains(&self, p: [f32; 3]) -> bool {
        if p[1] < self.y0 || p[1] >= self.y1 {
            return false;
        }
        let d = [p[0] - self.center[0], p[2] - self.center[1]];
        let r = d[0] * self.right[0] + d[1] * self.right[1];
        let f = d[0] * self.fwd[0] + d[1] * self.fwd[1];
        r.abs() <= self.half[0] && f.abs() <= self.half[1]
    }

    /// Separating-axis test against an axis-aligned box.
    fn overlaps(&self, a: &Aabb) -> bool {
        let (amin, amax) = (a.min, a.max);
        if amax[1] <= self.y0 || amin[1] >= self.y1 {
            return false;
        }
        let ac = [(amin[0] + amax[0]) * 0.5, (amin[2] + amax[2]) * 0.5];
        let ah = [(amax[0] - amin[0]) * 0.5, (amax[2] - amin[2]) * 0.5];
        let d = [self.center[0] - ac[0], self.center[1] - ac[1]];
        let axes = [[1.0, 0.0], [0.0, 1.0], self.right, self.fwd];
        for ax in axes {
            let proj_a = ah[0] * ax[0].abs() + ah[1] * ax[1].abs();
            let proj_b = self.half[0] * (self.right[0] * ax[0] + self.right[1] * ax[1]).abs()
                + self.half[1] * (self.fwd[0] * ax[0] + self.fwd[1] * ax[1]).abs();
            if (d[0] * ax[0] + d[1] * ax[1]).abs() > proj_a + proj_b {
                return false;
            }
        }
        true
    }
}

/// Collision boxes of a vehicle: lower body over the full footprint and the
/// cab above it.
pub fn vehicle_boxes(spec: &DriveSpec, state: &VehicleState) -> [YawBox; 2] {
    let [fx, fz] = state.forward_xz();
    let right = [fz, -fx];
    let body_mid = (spec.front_overhang - spec.rear_overhang) * 0.5;
    let at = |z: f32| [state.pos[0] + fx * z, state.pos[2] + fz * z];
    let base = state.pos[1];
    [
        YawBox {
            center: at(body_mid),
            fwd: [fx, fz],
            right,
            half: [
                spec.half_width + 8.0,
                (spec.front_overhang + spec.rear_overhang) * 0.5,
            ],
            y0: base,
            y1: base + 84.0,
        },
        YawBox {
            center: at(spec.wheelbase * 0.3),
            fwd: [fx, fz],
            right,
            half: [spec.half_width * 0.66, 42.0],
            y0: base + 84.0,
            y1: base + spec.height,
        },
    ]
}

/// Collision boxes of an implement in its current pose: one yaw box per
/// part, oriented with the part (a swung plough beam gets a diagonal box,
/// unfolded wings their own boxes), sized to the part's filled cubes.
/// Wheel spin is ignored so the boxes do not breathe while rolling.
pub fn implement_boxes(
    parts: &crate::articulated::Articulated,
    state: &crate::implements::ImplementState,
) -> Vec<YawBox> {
    use glam::Vec3;
    let mut pose = state.pose();
    pose.rolled = 0.0;
    let world = state.matrix() * glam::Mat4::from_translation(-Vec3::from(parts.origin));
    let deltas = parts.deltas(pose);
    let mut out = Vec::with_capacity(parts.parts.len());
    for (part, d) in parts.parts.iter().zip(deltas) {
        let Some((lo, hi)) = part.model.frame_bounds() else {
            continue;
        };
        let m = world * d;
        let axis = m.transform_vector3(Vec3::X);
        let len = (axis.x * axis.x + axis.z * axis.z).sqrt();
        let right = if len > 1e-3 {
            [axis.x / len, axis.z / len]
        } else {
            let (s, c) = state.yaw.sin_cos();
            [c, -s]
        };
        let fwd = [-right[1], right[0]];
        let mut r = [f32::MAX, f32::MIN];
        let mut f = [f32::MAX, f32::MIN];
        let mut y = [f32::MAX, f32::MIN];
        for corner in 0..8 {
            let p = Vec3::new(
                if corner & 1 == 0 { lo[0] } else { hi[0] } as f32,
                if corner & 2 == 0 { lo[1] } else { hi[1] } as f32,
                if corner & 4 == 0 { lo[2] } else { hi[2] } as f32,
            );
            let w = m.transform_point3(p);
            let pr = w.x * right[0] + w.z * right[1];
            let pf = w.x * fwd[0] + w.z * fwd[1];
            r = [r[0].min(pr), r[1].max(pr)];
            f = [f[0].min(pf), f[1].max(pf)];
            y = [y[0].min(w.y), y[1].max(w.y)];
        }
        let (cr, cf) = ((r[0] + r[1]) * 0.5, (f[0] + f[1]) * 0.5);
        out.push(YawBox {
            center: [right[0] * cr + fwd[0] * cf, right[1] * cr + fwd[1] * cf],
            fwd,
            right,
            half: [(r[1] - r[0]) * 0.5, (f[1] - f[0]) * 0.5],
            y0: y[0],
            y1: y[1],
        });
    }
    out
}

/// The brick world plus vehicle bodies, for player movement.
pub struct WithVehicles<'a, W: SolidWorld> {
    pub world: &'a W,
    pub boxes: &'a [YawBox],
}

impl<W: SolidWorld> SolidWorld for WithVehicles<'_, W> {
    fn box_hits_solid(&self, aabb: Aabb) -> bool {
        self.world.box_hits_solid(aabb) || self.boxes.iter().any(|b| b.overlaps(&aabb))
    }

    fn is_solid_at(&self, pos: VoxelPos) -> bool {
        self.world.is_solid_at(pos)
            || self
                .boxes
                .iter()
                .any(|b| b.contains([pos.x as f32 + 0.5, pos.y as f32 + 0.5, pos.z as f32 + 0.5]))
    }

    fn is_world_edge(&self, x: i32, z: i32) -> bool {
        self.world.is_world_edge(x, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tractor::tractor_spec;

    #[test]
    fn boxes_follow_heading() {
        let spec = tractor_spec();
        let s = VehicleState::parked(&spec, [0.0, 10.0, 0.0], std::f32::consts::FRAC_PI_2);
        let [body, _] = vehicle_boxes(&spec, &s);
        // Facing east: the nose is at +x.
        assert!(body.contains([spec.front_overhang - 5.0, 20.0, 0.0]));
        assert!(!body.contains([0.0, 20.0, spec.front_overhang - 5.0]));
        let a = Aabb {
            min: [100.0, 15.0, -5.0],
            max: [110.0, 80.0, 5.0],
        };
        assert!(body.overlaps(&a));
        let far = Aabb {
            min: [100.0, 15.0, 90.0],
            max: [110.0, 80.0, 100.0],
        };
        assert!(!body.overlaps(&far));
    }
}
