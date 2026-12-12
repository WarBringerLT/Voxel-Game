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
    fn contains(&self, p: [f32; 3]) -> bool {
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

/// Collision box of an implement (its folded body; booms and wings that
/// stick out when unfolded are left walk-through).
pub fn implement_box(
    spec: &crate::implements::ImplementSpec,
    state: &crate::implements::ImplementState,
) -> YawBox {
    let (s, c) = state.yaw.sin_cos();
    let fwd = [s, c];
    let right = [c, -s];
    let z0 = spec.z_range[0];
    let z1 = spec.hitch[2] - 20.0;
    let mid = (z0 + z1) * 0.5;
    YawBox {
        center: [state.pos[0] + fwd[0] * mid, state.pos[2] + fwd[1] * mid],
        fwd,
        right,
        half: [spec.half_width_closed, (z1 - z0) * 0.5],
        y0: state.pos[1] + 6.0,
        y1: state.pos[1] + spec.height,
    }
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
