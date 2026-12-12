//! Driven attachment swaths. Worked width follows the attachment spec.

use voxel_bricks::meters_to_voxels;

use crate::map::{Cover, FieldMap};
use crate::{HARROW_WIDTH_M, PLOUGH_WIDTH_M};

/// Tool hitched behind a tractor (or similar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    None,
    Plough,
    Harrow,
    Cultivator,
}

/// Working width and which cover the tool writes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttachmentSpec {
    pub kind: AttachmentKind,
    /// Full working width in voxel cubes. The whole field is worked only by
    /// driving this width over every column.
    pub width_cubes: f32,
    /// Distance behind the hitch, cubes.
    pub hitch_back_cubes: f32,
}

impl AttachmentSpec {
    pub fn plough() -> Self {
        Self {
            kind: AttachmentKind::Plough,
            width_cubes: meters_to_voxels(PLOUGH_WIDTH_M),
            hitch_back_cubes: meters_to_voxels(1.6),
        }
    }

    pub fn harrow() -> Self {
        Self {
            kind: AttachmentKind::Harrow,
            width_cubes: meters_to_voxels(HARROW_WIDTH_M),
            hitch_back_cubes: meters_to_voxels(1.4),
        }
    }

    pub fn cultivator() -> Self {
        Self {
            kind: AttachmentKind::Cultivator,
            width_cubes: meters_to_voxels(3.5),
            hitch_back_cubes: meters_to_voxels(1.5),
        }
    }
}

/// Tractor pose used to stamp a swath along the driven segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrivePose {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
}

/// Columns converted by one drive step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WorkReport {
    pub touched: usize,
    pub converted: usize,
}

impl FieldMap {
    /// Apply the attached tool along the segment `from` → `to`.
    /// No attachment means tyres may sink / kick dirt, but cover does not change.
    pub fn drive_work(
        &mut self,
        from: DrivePose,
        to: DrivePose,
        spec: AttachmentSpec,
    ) -> WorkReport {
        if spec.kind == AttachmentKind::None || spec.width_cubes <= 0.0 {
            return WorkReport::default();
        }
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let dist = (dx * dx + dz * dz).sqrt();
        let steps = dist.ceil().max(1.0) as i32;
        let mut report = WorkReport::default();
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = from.x + dx * t;
            let z = from.z + dz * t;
            let yaw = lerp_yaw(from.yaw, to.yaw, t);
            report = add_report(report, self.stamp_swath(x, z, yaw, spec));
        }
        report
    }

    fn stamp_swath(&mut self, x: f32, z: f32, yaw: f32, spec: AttachmentSpec) -> WorkReport {
        let back = spec.hitch_back_cubes;
        let cx = x - yaw.sin() * back;
        let cz = z - yaw.cos() * back;
        let right_x = yaw.cos();
        let right_z = -yaw.sin();
        let half = spec.width_cubes * 0.5;
        let min_x = (cx - half - 1.0).floor() as i32;
        let max_x = (cx + half + 1.0).ceil() as i32;
        let min_z = (cz - half - 1.0).floor() as i32;
        let max_z = (cz + half + 1.0).ceil() as i32;
        let mut report = WorkReport::default();
        for iz in min_z..=max_z {
            for ix in min_x..=max_x {
                let ox = ix as f32 + 0.5 - cx;
                let oz = iz as f32 + 0.5 - cz;
                let across = ox * right_x + oz * right_z;
                if across.abs() > half {
                    continue;
                }
                report.touched += 1;
                if self.apply_tool(ix, iz, spec.kind) {
                    report.converted += 1;
                }
            }
        }
        report
    }

    fn apply_tool(&mut self, x: i32, z: i32, kind: AttachmentKind) -> bool {
        let Some(cover) = self.cover(x, z) else {
            return false;
        };
        let next = match kind {
            AttachmentKind::None => return false,
            AttachmentKind::Plough => match cover {
                Cover::Harvested | Cover::Harrowed | Cover::Mud => Cover::Ploughed,
                _ => return false,
            },
            AttachmentKind::Harrow => match cover {
                Cover::Ploughed | Cover::Mud => Cover::Harrowed,
                _ => return false,
            },
            AttachmentKind::Cultivator => match cover {
                Cover::Harvested | Cover::Ploughed | Cover::Mud => Cover::Harrowed,
                _ => return false,
            },
        };
        self.set_cover(x, z, next)
    }

    /// Drive a straight pass covering `[x0, x1)` at `z`, useful for tests / demo.
    pub fn work_rect(
        &mut self,
        x0: i32,
        x1: i32,
        z: i32,
        yaw: f32,
        spec: AttachmentSpec,
    ) -> WorkReport {
        let from = DrivePose {
            x: x0 as f32,
            z: z as f32,
            yaw,
        };
        let to = DrivePose {
            x: x1 as f32,
            z: z as f32,
            yaw,
        };
        self.drive_work(from, to, spec)
    }
}

fn lerp_yaw(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn add_report(a: WorkReport, b: WorkReport) -> WorkReport {
    WorkReport {
        touched: a.touched + b.touched,
        converted: a.converted + b.converted,
    }
}
