//! Driven attachment swaths. Worked width follows the attachment spec.

use std::ops::RangeInclusive;

use voxel_bricks::meters_to_voxels;

use crate::crop::CropKind;
use crate::map::{Cover, FieldMap};
use crate::{HARROW_WIDTH_M, PLOUGH_WIDTH_M};

/// Tool hitched behind a tractor (or similar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    None,
    Plough,
    Harrow,
    Cultivator,
    /// Seed drill: ploughed / harrowed soil → sown rows.
    Seeder,
    /// Fertilizer spreader / sprayer: marks columns fertilized.
    Fertilizer,
    /// Front mower: growing hay → harvested residue.
    Mower,
    /// Grass collector: harvested hay residue → collected stubble.
    Collector,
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
                if self.apply_tool(ix, iz, spec.kind, yaw) {
                    report.converted += 1;
                }
            }
        }
        report
    }

    /// Applies one tool to one column. `heading` (yaw, 0 = +Z) sets the
    /// direction of furrows / seed rows.
    pub fn apply_tool(&mut self, x: i32, z: i32, kind: AttachmentKind, heading: f32) -> bool {
        let Some(cover) = self.cover(x, z) else {
            return false;
        };
        let had_residue = self.residue(x, z) != 0;
        let along_x = heading.sin().abs() > heading.cos().abs();
        let next = match kind {
            AttachmentKind::None => return false,
            AttachmentKind::Fertilizer => return self.fertilize(x, z),
            // Like Farming Simulator: the plough turns any field over,
            // standing crops included.
            AttachmentKind::Plough => match cover {
                Cover::Growing
                | Cover::Harvested
                | Cover::Collected
                | Cover::Harrowed
                | Cover::Mud
                | Cover::Sown => Cover::Ploughed,
                Cover::Ploughed => return false,
            },
            AttachmentKind::Harrow => match cover {
                Cover::Ploughed | Cover::Mud => Cover::Harrowed,
                _ => return false,
            },
            AttachmentKind::Cultivator => match cover {
                Cover::Harvested
                | Cover::Collected
                | Cover::Ploughed
                | Cover::Mud
                | Cover::Sown => Cover::Harrowed,
                _ => return false,
            },
            AttachmentKind::Seeder => match cover {
                Cover::Ploughed | Cover::Harrowed => {
                    // Out-of-season seed is refused (the HUD says why).
                    let crop = self
                        .seed_crop()
                        .unwrap_or(self.cell(x, z).map_or(crate::CropKind::Wheat, |c| c.crop));
                    if !self.sowing_allowed(crop) {
                        return false;
                    }
                    Cover::Sown
                }
                _ => return false,
            },
            AttachmentKind::Mower => {
                let changed = self.mow_column(x, z);
                if changed {
                    self.push_work_event(x, z, kind, had_residue);
                }
                return changed;
            }
            AttachmentKind::Collector => {
                let changed = self.collect_column(x, z);
                if changed {
                    self.apply_residue_effect(x, z, kind);
                    self.push_work_event(x, z, kind, had_residue);
                }
                return changed;
            }
        };
        let changed = self.set_worked(x, z, next, along_x);
        if changed && kind == AttachmentKind::Seeder {
            if let Some(crop) = self.seed_crop() {
                // The column now holds what was sown, whatever grew there
                // before: one field can carry several crops side by side.
                self.assign_crop(x, z, crop);
            }
            self.note_sowing(x, z);
        }
        if changed {
            self.apply_residue_effect(x, z, kind);
            self.push_work_event(x, z, kind, had_residue);
        }
        changed
    }

    /// Cuts a growing hay column. Other crops stay standing.
    /// Deposits grass residue from the stage at the cut.
    pub fn mow_column(&mut self, x: i32, z: i32) -> bool {
        let amount = self
            .crop_status(x, z)
            .map(|s| crate::residue::residue_amount_for(Some(&s.state)))
            .unwrap_or(3);
        match self.cell(x, z) {
            Some(c) if c.crop == crate::CropKind::Hay && c.cover == Cover::Growing => {
                if !self.set_cover(x, z, Cover::Harvested) {
                    return false;
                }
                self.deposit_residue(x, z, crate::residue::ResidueKind::Grass, amount);
                self.note_mown(x, z);
                true
            }
            _ => false,
        }
    }

    /// Picks harvested hay residue into the collector. Other covers stay.
    /// Residue amount drops by the collector rule; scraps stay.
    pub fn collect_column(&mut self, x: i32, z: i32) -> bool {
        match self.cell(x, z) {
            Some(c) if c.crop == crate::CropKind::Hay && c.cover == Cover::Harvested => {
                self.set_cover(x, z, Cover::Collected)
            }
            _ => false,
        }
    }

    /// Works the ground swept by a tool bar moving from `prev` to `cur`
    /// (each the bar's two ends in world XZ). The swept quad is filled, so
    /// fast passes and turns leave no gaps; a bar that did not move works
    /// nothing.
    pub fn work_bar(
        &mut self,
        prev: [[f32; 2]; 2],
        cur: [[f32; 2]; 2],
        kind: AttachmentKind,
        heading: f32,
    ) -> WorkReport {
        let mut report = WorkReport::default();
        if kind == AttachmentKind::None {
            return report;
        }
        let Some((quad, xs, zs)) = bar_sweep(prev, cur) else {
            return report;
        };
        for iz in zs {
            for ix in xs.clone() {
                let p = [ix as f32 + 0.5, iz as f32 + 0.5];
                if !in_quad(&quad, p) && !near_segment(cur[0], cur[1], p, 0.75) {
                    continue;
                }
                report.touched += 1;
                if self.apply_tool(ix, iz, kind, heading) {
                    report.converted += 1;
                }
            }
        }
        report
    }

    /// Collects harvested hay along a bar sweep, stopping when `room_l` liters
    /// are used. Returns the work report and the liters taken.
    pub fn collect_bar(
        &mut self,
        prev: [[f32; 2]; 2],
        cur: [[f32; 2]; 2],
        heading: f32,
        room_l: f32,
    ) -> (WorkReport, f32) {
        let mut report = WorkReport::default();
        let mut taken = 0.0;
        if room_l < crate::HAY_LITERS_PER_COLUMN {
            return (report, taken);
        }
        let Some((quad, xs, zs)) = bar_sweep(prev, cur) else {
            return (report, taken);
        };
        for iz in zs {
            for ix in xs.clone() {
                if taken + crate::HAY_LITERS_PER_COLUMN > room_l + 1e-3 {
                    return (report, taken);
                }
                let p = [ix as f32 + 0.5, iz as f32 + 0.5];
                if !in_quad(&quad, p) && !near_segment(cur[0], cur[1], p, 0.75) {
                    continue;
                }
                report.touched += 1;
                // Yield follows the crop calendar (sowing month, ripeness,
                // withering); columns without a sowing give full liters.
                let factor = self.harvest_factor_at(ix, iz);
                if self.apply_tool(ix, iz, AttachmentKind::Collector, heading) {
                    report.converted += 1;
                    taken += crate::HAY_LITERS_PER_COLUMN * factor;
                }
            }
        }
        (report, taken)
    }

    /// Combines ripe standing crops along a header sweep, stopping before the
    /// tank would exceed `room_l` liters. Only `crops` (what the header
    /// takes) are cut; unripe crops, other crops and worked ground are left
    /// alone. A tank holds one crop, so after the first crop that yields
    /// anything the rest of the sweep cuts only that one. Withered crops are
    /// cut but give nothing.
    pub fn harvest_bar(
        &mut self,
        prev: [[f32; 2]; 2],
        cur: [[f32; 2]; 2],
        // Stubble keeps the sown row direction.
        _heading: f32,
        room_l: f32,
        crops: &[CropKind],
    ) -> HarvestReport {
        let mut report = HarvestReport::default();
        let Some((quad, xs, zs)) = bar_sweep(prev, cur) else {
            return report;
        };
        for iz in zs {
            for ix in xs.clone() {
                let p = [ix as f32 + 0.5, iz as f32 + 0.5];
                if !in_quad(&quad, p) && !near_segment(cur[0], cur[1], p, 0.75) {
                    continue;
                }
                report.work.touched += 1;
                let Some(cell) = self.cell(ix, iz) else {
                    continue;
                };
                if cell.cover != Cover::Growing
                    || !crops.contains(&cell.crop)
                    || report.crop.is_some_and(|c| c != cell.crop)
                {
                    continue;
                }
                let Some(per_column) = crate::liters_per_column(cell.crop) else {
                    continue;
                };
                // Stock columns without a sowing count as ripe.
                if self.crop_status(ix, iz).is_some_and(|s| !s.state.ripe) {
                    continue;
                }
                // Read before the cut: the column stops growing after it.
                let liters = per_column * self.harvest_factor_at(ix, iz);
                if report.liters + liters > room_l {
                    return report;
                }
                if self.harvest_column(ix, iz) {
                    report.work.converted += 1;
                    report.liters += liters;
                    if liters > 0.0 {
                        report.crop = Some(cell.crop);
                    }
                }
            }
        }
        report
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

/// What one [`FieldMap::harvest_bar`] sweep took.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HarvestReport {
    pub work: WorkReport,
    /// The crop in `liters`; `None` when nothing went into the tank.
    pub crop: Option<CropKind>,
    pub liters: f32,
}

/// Ground swept by a tool bar: the quad and the column ranges around it.
type BarSweep = ([[f32; 2]; 4], RangeInclusive<i32>, RangeInclusive<i32>);

/// `None` when the bar did not move or jumped too far to be a pass.
fn bar_sweep(prev: [[f32; 2]; 2], cur: [[f32; 2]; 2]) -> Option<BarSweep> {
    let quad = [prev[0], prev[1], cur[1], cur[0]];
    let moved = (cur[0][0] - prev[0][0]).abs()
        + (cur[0][1] - prev[0][1]).abs()
        + (cur[1][0] - prev[1][0]).abs()
        + (cur[1][1] - prev[1][1]).abs();
    if moved < 1e-3 {
        return None;
    }
    let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in quad {
        x0 = x0.min(p[0]);
        z0 = z0.min(p[1]);
        x1 = x1.max(p[0]);
        z1 = z1.max(p[1]);
    }
    // Huge jumps (teleports) are not a pass.
    if x1 - x0 > 2000.0 || z1 - z0 > 2000.0 {
        return None;
    }
    let xs = x0.floor() as i32..=x1.ceil() as i32;
    let zs = z0.floor() as i32..=z1.ceil() as i32;
    Some((quad, xs, zs))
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

/// Point inside a (possibly self-intersecting when turning on the spot)
/// quad: inside either triangle of its two diagonal splits.
fn in_quad(q: &[[f32; 2]; 4], p: [f32; 2]) -> bool {
    in_tri(q[0], q[1], q[2], p)
        || in_tri(q[0], q[2], q[3], p)
        || in_tri(q[0], q[1], q[3], p)
        || in_tri(q[1], q[2], q[3], p)
}

fn in_tri(a: [f32; 2], b: [f32; 2], c: [f32; 2], p: [f32; 2]) -> bool {
    let cross = |o: [f32; 2], u: [f32; 2], v: [f32; 2]| {
        (u[0] - o[0]) * (v[1] - o[1]) - (u[1] - o[1]) * (v[0] - o[0])
    };
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

fn near_segment(a: [f32; 2], b: [f32; 2], p: [f32; 2], r: f32) -> bool {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 > 0.0 {
        ((ap[0] * ab[0] + ap[1] * ab[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let d = [a[0] + ab[0] * t - p[0], a[1] + ab[1] * t - p[1]];
    d[0] * d[0] + d[1] * d[1] <= r * r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(n: i32) -> FieldMap {
        let mut f = FieldMap::from_builtin();
        for z in -n..n {
            for x in -n..n {
                f.register_column(x, z, CropKind::Wheat, Cover::Growing);
            }
        }
        f
    }

    #[test]
    fn bar_sweep_covers_the_swath_without_gaps() {
        let mut f = field(120);
        // 40-cube bar across X, moving north 30 cubes in uneven steps.
        let mut z = -20.0;
        for step in [3.0, 7.5, 0.5, 11.0, 8.0] {
            let prev = [[-20.0, z], [20.0, z]];
            z += step;
            let cur = [[-20.0, z], [20.0, z]];
            f.work_bar(prev, cur, AttachmentKind::Plough, 0.0);
        }
        for zz in -19..9 {
            for xx in -19..19 {
                assert_eq!(f.cover(xx, zz), Some(Cover::Ploughed), "gap at ({xx},{zz})");
            }
        }
        assert_eq!(f.cover(25, 0), Some(Cover::Growing));
        // Driving north ⇒ furrows along Z.
        assert!(!f.cell(0, 0).unwrap().rows_along_x);
    }

    #[test]
    fn farm_sim_order_plough_seed_fertilize() {
        let mut f = field(20);
        // Seeding standing crops does nothing.
        assert!(!f.apply_tool(0, 0, AttachmentKind::Seeder, 0.0));
        assert!(f.apply_tool(0, 0, AttachmentKind::Plough, 0.0));
        assert!(f.apply_tool(0, 0, AttachmentKind::Seeder, 1.57));
        let c = f.cell(0, 0).unwrap();
        assert_eq!(c.cover, Cover::Sown);
        assert!(c.rows_along_x, "rows follow the seeding pass (east)");
        assert!(f.apply_tool(0, 0, AttachmentKind::Fertilizer, 0.0));
        assert!(!f.apply_tool(0, 0, AttachmentKind::Fertilizer, 0.0), "once");
        let c = f.cell(0, 0).unwrap();
        assert!(c.fertilized && c.cover == Cover::Sown);
        // Ploughing again keeps the fertilizer, turns the seedbed over.
        assert!(f.apply_tool(0, 0, AttachmentKind::Plough, 0.0));
        let c = f.cell(0, 0).unwrap();
        assert!(c.fertilized && c.cover == Cover::Ploughed);
        assert_eq!(f.count_fertilized(), 1);
    }

    #[test]
    fn stationary_bar_works_nothing() {
        let mut f = field(20);
        let bar = [[-10.0, 0.0], [10.0, 0.0]];
        let r = f.work_bar(bar, bar, AttachmentKind::Plough, 0.0);
        assert_eq!(r.converted, 0);
    }

    #[test]
    fn header_cuts_only_wheat_within_the_tank_room() {
        let mut f = FieldMap::from_builtin();
        f.register_column(0, 0, CropKind::Wheat, Cover::Growing);
        f.register_column(1, 0, CropKind::Hay, Cover::Growing);
        f.register_column(2, 0, CropKind::Wheat, Cover::Ploughed);
        f.register_column(3, 0, CropKind::Wheat, Cover::Growing);
        let prev = [[0.0, -1.0], [4.0, -1.0]];
        let cur = [[0.0, 1.0], [4.0, 1.0]];
        let room = crate::WHEAT_LITERS_PER_COLUMN * 1.5;
        let r = f.harvest_bar(prev, cur, 0.0, room, &[CropKind::Wheat]);
        assert_eq!(r.work.converted, 1);
        assert_eq!(r.crop, Some(CropKind::Wheat));
        assert!(r.liters <= room);
        assert_eq!(f.cover(3, 0), Some(Cover::Growing), "tank full");
        let r = f.harvest_bar(prev, cur, 0.0, 10.0, &[CropKind::Wheat]);
        assert_eq!(r.work.converted, 1);
        assert_eq!(f.cover(1, 0), Some(Cover::Growing));
        assert_eq!(f.cover(2, 0), Some(Cover::Ploughed));
        let progress = f.field_progress([0, 0, 4, 1]).unwrap();
        assert_eq!(progress.harvested_pct, 50.0);
    }

    #[test]
    fn header_takes_only_its_crops_one_at_a_time() {
        let mut f = FieldMap::from_builtin();
        f.register_column(0, 0, CropKind::Sunflower, Cover::Growing);
        f.register_column(1, 0, CropKind::Wheat, Cover::Growing);
        let prev = [[0.0, -1.0], [2.0, -1.0]];
        let cur = [[0.0, 1.0], [2.0, 1.0]];
        let r = f.harvest_bar(prev, cur, 0.0, 10.0, &[CropKind::Sunflower]);
        assert_eq!((r.work.converted, r.crop), (1, Some(CropKind::Sunflower)));
        assert!((r.liters - crate::SUNFLOWER_LITERS_PER_COLUMN).abs() < 1e-6);
        assert_eq!(f.cover(1, 0), Some(Cover::Growing));
        f.register_column(0, 5, CropKind::Sunflower, Cover::Growing);
        f.register_column(1, 5, CropKind::Wheat, Cover::Growing);
        let prev = [[0.0, 4.0], [2.0, 4.0]];
        let cur = [[0.0, 6.0], [2.0, 6.0]];
        let both = [CropKind::Wheat, CropKind::Sunflower];
        let r = f.harvest_bar(prev, cur, 0.0, 10.0, &both);
        assert_eq!(r.work.converted, 1, "one crop per sweep");
    }

    #[test]
    fn mower_and_collector_change_hay_only() {
        let mut f = FieldMap::from_builtin();
        f.register_column(0, 0, CropKind::Hay, Cover::Growing);
        f.register_column(1, 0, CropKind::Wheat, Cover::Growing);
        f.register_column(2, 0, CropKind::Hay, Cover::Harvested);
        assert!(f.apply_tool(0, 0, AttachmentKind::Mower, 0.0));
        assert_eq!(f.cover(0, 0), Some(Cover::Harvested));
        assert!(!f.apply_tool(1, 0, AttachmentKind::Mower, 0.0));
        assert_eq!(f.cover(1, 0), Some(Cover::Growing));
        let prev = [[1.5, -1.0], [2.5, -1.0]];
        let cur = [[1.5, 1.0], [2.5, 1.0]];
        let (report, liters) = f.collect_bar(prev, cur, 0.0, 10.0);
        assert_eq!(report.converted, 1);
        assert!((liters - crate::HAY_LITERS_PER_COLUMN).abs() < 1e-4);
        assert_eq!(f.cover(2, 0), Some(Cover::Collected));
        assert!(f.apply_tool(0, 0, AttachmentKind::Plough, 0.0));
        assert_eq!(f.cover(0, 0), Some(Cover::Ploughed));
    }
}
