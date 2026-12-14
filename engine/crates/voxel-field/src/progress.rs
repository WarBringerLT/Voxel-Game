//! Per-field progress ledger (`docs/gameplay/STORY_AND_PROGRESSION.md` §5),
//! derived from the column state: nothing extra is stored or saved.

use std::collections::HashSet;

use crate::calendar::{calendar, month_of_day};
use crate::crop::CropKind;
use crate::map::{Cover, FieldMap, TILE, TILE_COLS};

/// Growth of the least advanced sowing of a field's main crop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrowthProgress {
    /// Stage `n` (1-based) of `stages`.
    pub stage: u8,
    pub stages: u8,
    /// Calendar month 1–12 it is ripe (the current month once ripe).
    pub ready_month: Option<u8>,
}

/// Where one field stands. Percentages are 0–100 of its field columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldProgress {
    pub columns: usize,
    /// Grass cut (collected or not) and not yet regrown or worked.
    pub mowed_pct: f32,
    /// Turned soil: ploughed, harrowed or already drilled.
    pub ploughed_pct: f32,
    /// A crop in the ground (drilled or standing).
    pub sown_pct: f32,
    /// Most common crop in the ground (`None`: nothing sown).
    pub crop: Option<CropKind>,
    /// `None` without a clock or a sowing.
    pub growth: Option<GrowthProgress>,
    /// Crops other than grass that have been harvested.
    pub harvested_pct: f32,
}

impl FieldMap {
    /// Progress of the field columns in `[x0, z0, x1, z1]` (max-exclusive),
    /// e.g. a `voxel_walkable_map::starter_field_rects` entry. `None` when
    /// the rectangle holds no field column.
    ///
    /// Visits every column (~3 M on a 0.2 ha field): call it about once a
    /// second or on demand, not every frame.
    pub fn field_progress(&self, rect: [i32; 4]) -> Option<FieldProgress> {
        self.field_progress_where(rect, |_, _| true)
    }

    /// [`field_progress`](Self::field_progress) over the columns of `rect`
    /// that `contains(x, z)` accepts (for a plot that is not a rectangle).
    pub fn field_progress_where(
        &self,
        [x0, z0, x1, z1]: [i32; 4],
        contains: impl Fn(i32, i32) -> bool,
    ) -> Option<FieldProgress> {
        if x0 >= x1 || z0 >= z1 {
            return None;
        }
        let (mut columns, mut mowed, mut ploughed, mut sown, mut harvested) = (0, 0, 0, 0, 0);
        let mut crops = [0usize; 8];
        let mut sowings: HashSet<u32> = HashSet::new();
        for tz in z0.div_euclid(TILE)..=(z1 - 1).div_euclid(TILE) {
            for tx in x0.div_euclid(TILE)..=(x1 - 1).div_euclid(TILE) {
                let Some(tile) = self.tiles.get(&(tx, tz)) else {
                    continue;
                };
                for i in 0..TILE_COLS {
                    let m = tile.meta[i];
                    let x = tx * TILE + i as i32 % TILE;
                    let z = tz * TILE + i as i32 / TILE;
                    if x < x0 || x >= x1 || z < z0 || z >= z1 || !contains(x, z) {
                        continue;
                    }
                    let (Some(crop), Some(cover)) =
                        (CropKind::from_u8(m & 7), Cover::from_u8((m >> 3) & 7))
                    else {
                        continue;
                    };
                    columns += 1;
                    match cover {
                        Cover::Harvested | Cover::Collected if crop == CropKind::Hay => mowed += 1,
                        Cover::Harvested | Cover::Collected => harvested += 1,
                        Cover::Ploughed | Cover::Harrowed => ploughed += 1,
                        Cover::Sown | Cover::Growing => {
                            ploughed += usize::from(cover == Cover::Sown);
                            sown += 1;
                            crops[crop as usize & 7] += 1;
                            if tile.sowing != 0 {
                                sowings.insert(tile.sowing);
                            }
                        }
                        Cover::Mud => {}
                    }
                }
            }
        }
        if columns == 0 {
            return None;
        }
        let pct = |n: usize| (n as f64 * 100.0 / columns as f64) as f32;
        let crop = (0..8u8)
            .max_by_key(|&k| crops[k as usize])
            .filter(|&k| crops[k as usize] > 0)
            .and_then(CropKind::from_u8);
        let growth = crop.zip(self.now()).and_then(|(crop, now)| {
            let state = sowings
                .iter()
                .map(|&s| self.sowings()[s as usize - 1])
                .filter(|s| s.crop == crop)
                .map(|s| s.state(now))
                .min_by(|a, b| a.progress.total_cmp(&b.progress))?;
            let stages = calendar(crop).stages;
            let days = f64::from(state.days_to_ripe);
            Some(GrowthProgress {
                stage: state.hud_stage(stages),
                stages,
                ready_month: days
                    .is_finite()
                    .then(|| month_of_day(now.calendar_day + days + 1e-3)),
            })
        });
        Some(FieldProgress {
            columns,
            mowed_pct: pct(mowed),
            ploughed_pct: pct(ploughed),
            sown_pct: pct(sown),
            crop,
            growth,
            harvested_pct: pct(harvested),
        })
    }
}

#[cfg(test)]
mod tests {
    use voxel_time::GameClock;

    use super::*;
    use crate::work::AttachmentKind;

    #[test]
    fn progress_follows_the_work_done() {
        let mut f = FieldMap::from_builtin();
        for x in 0..4 {
            f.register_column(x, 0, CropKind::Hay, Cover::Growing);
        }
        let rect = [0, 0, 4, 1];
        let mut clock = GameClock::default();
        clock.set_date(2026, 3, 1).unwrap();
        f.set_clock(&clock);
        f.apply_tool(0, 0, AttachmentKind::Mower, 0.0);
        let p = f.field_progress(rect).unwrap();
        assert_eq!((p.columns, p.mowed_pct, p.sown_pct), (4, 25.0, 75.0));
        assert_eq!(p.crop, Some(CropKind::Hay));
        assert_eq!(p.growth, None, "stock columns without a sowing");

        for x in 0..4 {
            f.apply_tool(x, 0, AttachmentKind::Plough, 0.0);
        }
        let p = f.field_progress(rect).unwrap();
        assert_eq!((p.ploughed_pct, p.mowed_pct, p.crop), (100.0, 0.0, None));

        f.set_seed_crop(Some(CropKind::Wheat));
        for x in 0..2 {
            assert!(f.apply_tool(x, 0, AttachmentKind::Seeder, 0.0));
        }
        let p = f.field_progress(rect).unwrap();
        assert_eq!((p.sown_pct, p.crop), (50.0, Some(CropKind::Wheat)));
        let growth = p.growth.unwrap();
        assert_eq!(growth.stage, 1);
        assert!(growth.ready_month.is_some());

        f.set_cover(0, 0, Cover::Harvested);
        assert_eq!(f.field_progress(rect).unwrap().harvested_pct, 25.0);
        assert_eq!(f.field_progress([10, 10, 12, 12]), None);
    }
}
