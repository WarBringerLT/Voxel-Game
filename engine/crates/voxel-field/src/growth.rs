//! Crop growth on the game calendar: sowings, stage stamps, save format.
//!
//! Contract: `docs/architecture/CROPS_AND_SEASONS.md`.
//!
//! * Each 16 × 16-column tile that holds sown or growing columns points at
//!   one [`Sowing`] (crop, sowing moment, sowing-window yield factor).
//!   Tiles sown in the same game hour share a sowing, so the per-tick
//!   update walks a few hundred sowings, not every tile.
//! * Growth is a pure function of the sowing and the clock's **elapsed**
//!   game days (`GameClock::game_days_elapsed`): time skips grow crops,
//!   calendar jumps and backwards date sets do not un-grow them, and a
//!   paused clock grows nothing.
//! * Crops grow taller in [`GROWTH_STEPS`](crate::GROWTH_STEPS) small steps
//!   and take their ripe form at the end. When a sowing reaches a new step
//!   its tiles queue for a re-stamp. The tile nearest the player is always
//!   next; [`FieldMap::stamp_budgeted`] stamps a couple per tick, more
//!   while tiles near the player are waiting.
//! * Mown grass regrows [`GRASS_REGROW_DAYS`] after the cut, outside
//!   Nov–Mar, until the column is ploughed or harrowed (timer per tile).
//! * Without a clock ([`FieldMap::set_clock`] never called) sowing is not
//!   checked and nothing grows: the old stock behaviour.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use voxel_blocks::AIR;
use voxel_bricks::{BrickMap, VoxelPos};
use voxel_time::GameClock;
use voxel_walkable_map::{
    CropLook, GrowthStage, MAX_FLORA_HEIGHT, PlantRecipe, TALL_REACH, is_tall_crop, tall_cell,
    tall_site, tall_wobble,
};

use crate::calendar::{
    CropState, RIPE_STEP, calendar, month_of_day, step_progress, stock_progress,
};
use crate::crop::{CropKind, CropPalette};
use crate::map::{
    Cover, FERTILIZED, FieldMap, NO_GROUND, ROWS_ALONG_X, TILE, TILE_COLS, hash01, pack, tile_key,
};
use crate::near_queue::NearQueue;
use crate::stamp::{SEED_ROW_SPACING, clear_flora, strip_worked_raise};

/// `Tile::shown` when the voxels may match no stage (forces a re-stamp).
pub const SHOWN_UNKNOWN: u8 = 0xFF;
/// Columns sown within this many game days share one sowing (1 game hour).
pub const SAME_SOWING_DAYS: f64 = 1.0 / 24.0;
/// Sowings are re-checked after this many elapsed game days (15 game min).
const UPDATE_EVERY_DAYS: f64 = 1.0 / 96.0;
/// Game days from a cut until mown grass stands again.
pub const GRASS_REGROW_DAYS: f64 = 2.0;
/// Hollow tall-crop interiors only this far (cubes) inside a field.
const INTERIOR_REACH: i32 = 56;
/// Growth tiles this close to the player (cubes, about 30 m) are caught up
/// faster than the far ones.
const NEAR_REACH: f32 = 1200.0;
/// Extra time per tick for catching up those near tiles.
const NEAR_BUDGET: Duration = Duration::from_millis(3);
/// Cap on near tiles per tick, so the GPU upload can follow.
const NEAR_TILES: usize = 12;
/// On foot, interior stalks are stamped this far round the player (about 10 m).
pub const DETAIL_REACH: f32 = 400.0;
/// Extra distance before they are taken out again.
const DETAIL_MARGIN: f32 = 96.0;
/// Time per tick for adding stalks.
const DETAIL_BUDGET: Duration = Duration::from_millis(3);
/// Tiles per tick that lose their stalks behind the player.
const DETAIL_DROPS: usize = 8;
/// Cubes of tall plant kept below the top of the stalk in a hollow tile.
const TALL_COLLAR: i32 = 6;
/// A plant with its stalk hollowed still shows this many cubes in one run.
const ROOTLESS_RUN: i32 = 5;
/// Cubes of stalk kept under the head of a hollow interior column.
const STEM_COLLAR: i32 = 4;

/// The clock as growth sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrowthNow {
    /// Monotonic game days (`GameClock::game_days_elapsed`).
    pub elapsed_days: f64,
    /// Calendar days since 1 Jan of the epoch year.
    pub calendar_day: f64,
}

impl GrowthNow {
    pub fn from_clock(clock: &GameClock) -> Self {
        Self {
            elapsed_days: clock.game_days_elapsed(),
            calendar_day: clock.seconds_since_epoch() / voxel_time::SECONDS_PER_DAY,
        }
    }

    /// Calendar month 1–12.
    pub fn month(&self) -> u8 {
        month_of_day(self.calendar_day)
    }
}

/// One sowing: everything growth needs to know about a sown area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sowing {
    pub crop: CropKind,
    /// `GrowthNow::elapsed_days` when sown (negative for the stock farm).
    pub sown_elapsed: f64,
    /// Calendar day when sown.
    pub sown_day: f64,
    /// Sowing-window yield factor (1.0 best month).
    pub factor: f32,
    /// Created for the stock map's pre-grown fields (keeps their plants).
    pub stock: bool,
    /// [`CropState::visual_step`] last computed.
    pub(crate) stage: u8,
}

impl Sowing {
    /// Crop state at `now`.
    pub fn state(&self, now: GrowthNow) -> CropState {
        calendar(self.crop).state(
            self.sown_day,
            now.elapsed_days - self.sown_elapsed,
            self.factor,
        )
    }
}

/// What the field HUD shows for one column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropStatus {
    pub crop: CropKind,
    pub state: CropState,
    /// HUD stage count for this crop.
    pub stages: u8,
    /// Sowing-window factor alone.
    pub sow_factor: f32,
    /// Still drilled seed rows (not emerged).
    pub sown_only: bool,
}

/// Growth bookkeeping held by [`FieldMap`].
#[derive(Debug, Clone, Default)]
pub(crate) struct Growth {
    now: Option<GrowthNow>,
    pub(crate) sowings: Vec<Sowing>,
    /// Tiles that were given each sowing (may hold stale keys; filtered on use).
    pub(crate) tiles_of: Vec<Vec<(i32, i32)>>,
    queue: NearQueue,
    last_update: Option<f64>,
    pub(crate) force: bool,
    /// Tiles given a sowing since the last update (streamed in or restored).
    /// Only these are checked, instead of forcing a pass over every sowing's
    /// tiles (that pass grew with the explored world: ~110 ms per tick).
    pub(crate) fresh: Vec<(i32, i32)>,
    focus: [f32; 2],
    refused: Option<(CropKind, u8)>,
    last_new: Option<usize>,
    /// Tiles that may hold mown grass waiting to regrow.
    pub(crate) mown: BTreeSet<(i32, i32)>,
    /// Where the player walks; stalks near it are never left out.
    detail: Option<[f32; 2]>,
    /// Interior tiles stamped as tops only.
    pub(crate) hollowed: HashSet<(i32, i32)>,
    /// Interior tiles given full stalks because the player is near.
    pub(crate) detailed: HashSet<(i32, i32)>,
    /// Tall-crop tiles beside worked ground, to drop overhangs left behind.
    pub(crate) trim: BTreeSet<(i32, i32)>,
    /// Tall plant shapes by (crop, step, variant, face).
    shapes: HashMap<(u8, u8, u8, u8), Arc<PlantRecipe>>,
    /// Regrown columns whose plants are not stamped yet (in the dirty queue).
    pub(crate) regrown: HashSet<(i32, i32)>,
}

/// Counts from [`FieldMap::load_growth_bytes`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldLoadStats {
    pub tiles: usize,
    pub columns: usize,
    pub sowings: usize,
}

impl FieldMap {
    /// Feeds the game clock. Turns on sowing windows and growth.
    pub fn set_clock(&mut self, clock: &GameClock) {
        self.set_now(GrowthNow::from_clock(clock));
    }

    pub fn set_now(&mut self, now: GrowthNow) {
        self.growth.now = Some(now);
    }

    pub fn now(&self) -> Option<GrowthNow> {
        self.growth.now
    }

    /// Where the player is (cubes): stage re-stamps start nearest it.
    pub fn set_growth_focus(&mut self, x: f32, z: f32) {
        self.growth.focus = [x, z];
    }

    /// Feet of a player on foot (cubes), or `None` while driving. Interior
    /// stalks are stamped within [`DETAIL_REACH`] of it and left out beyond.
    pub fn set_detail_focus(&mut self, focus: Option<[f32; 2]>) {
        self.growth.detail = focus;
    }

    fn near_detail(&self, key: (i32, i32), reach: f32) -> bool {
        let Some([px, pz]) = self.growth.detail else {
            return false;
        };
        let centre = |t: i32| (t * TILE + TILE / 2) as f32;
        (centre(key.0) - px).hypot(centre(key.1) - pz) <= reach
    }

    /// Adds the stalks of hollow tiles the player has come near (nearest
    /// first) and removes them again from tiles left behind.
    pub(crate) fn update_stem_detail(&mut self, world: &mut BrickMap) {
        let started = Instant::now();
        if let Some([px, pz]) = self.growth.detail {
            let at = (
                (px.floor() as i32).div_euclid(TILE),
                (pz.floor() as i32).div_euclid(TILE),
            );
            let rings = DETAIL_REACH as i32 / TILE + 1;
            'fill: for ring in 0..=rings {
                for dz in -ring..=ring {
                    for dx in -ring..=ring {
                        let key = (at.0 + dx, at.1 + dz);
                        if dx.abs().max(dz.abs()) != ring
                            || !self.growth.hollowed.contains(&key)
                            || !self.near_detail(key, DETAIL_REACH)
                        {
                            continue;
                        }
                        self.set_lower_stems(world, key, true);
                        self.growth.hollowed.remove(&key);
                        self.growth.detailed.insert(key);
                        if started.elapsed() >= DETAIL_BUDGET {
                            break 'fill;
                        }
                    }
                }
            }
        }
        let far: Vec<(i32, i32)> = self
            .growth
            .detailed
            .iter()
            .copied()
            .filter(|&k| !self.near_detail(k, DETAIL_REACH + DETAIL_MARGIN))
            .take(DETAIL_DROPS)
            .collect();
        for key in far {
            self.set_lower_stems(world, key, false);
            self.growth.detailed.remove(&key);
            self.growth.hollowed.insert(key);
        }
    }

    /// Writes (`show`) or removes the stalks under the tops of tile `key`.
    fn set_lower_stems(&mut self, world: &mut BrickMap, key: (i32, i32), show: bool) {
        let Some(tile) = self.tiles.get(&key) else {
            return;
        };
        let (meta, stage, sowing) = (tile.meta, tile.shown, tile.sowing);
        if stage == 0 || stage == SHOWN_UNKNOWN || sowing == 0 {
            return;
        }
        let fallback = self.growth.sowings[sowing as usize - 1].crop;
        let mut tall = Vec::new();
        for (i, &m) in meta.iter().enumerate() {
            if m == 0 || (m >> 3) & 7 != Cover::Growing as u8 {
                continue;
            }
            let crop = CropKind::from_u8(m & 7).unwrap_or(fallback);
            if is_tall_crop(crop.map_crop()) {
                if !tall.contains(&crop) {
                    tall.push(crop);
                }
                continue;
            }
            let x = key.0 * TILE + i as i32 % TILE;
            let z = key.1 * TILE + i as i32 / TILE;
            let Some(top) = world.max_solid_y(x, z) else {
                continue;
            };
            let look = column_look(&self.palette, x, z, crop, stage);
            let below = (look.stem_h.max(1) - STEM_COLLAR).max(0);
            // Only columns that hold a plant have a top to stand under.
            let planted = self
                .palette
                .is_crop(world.get(VoxelPos::new(x, top + below + 1, z)));
            if !look.hollow || !planted {
                continue;
            }
            for y in 1..=below {
                let id = if show { look.stem_at(y) } else { AIR };
                world.set(VoxelPos::new(x, top + y, z), id);
            }
        }
        for crop in tall {
            self.stamp_tall(world, key, crop, stage, Stalks::Lower(show));
        }
    }

    /// Stamps the parts of tall plants that fall on tile `key`'s standing
    /// columns of `crop`, including plants rooted in neighbouring tiles.
    fn stamp_tall(
        &mut self,
        world: &mut BrickMap,
        key: (i32, i32),
        crop: CropKind,
        stage: u8,
        stalks: Stalks,
    ) -> usize {
        let Some(tile) = self.tiles.get(&key) else {
            return 0;
        };
        let meta = tile.meta;
        let (x0, z0) = (key.0 * TILE, key.1 * TILE);
        // Soil top of each column this stamp may write.
        let mut tops = [None; TILE_COLS];
        let mut cols = 0;
        for (i, &m) in meta.iter().enumerate() {
            let standing = m != 0 && (m >> 3) & 7 == Cover::Growing as u8;
            if !standing || CropKind::from_u8(m & 7) != Some(crop) {
                continue;
            }
            let (x, z) = (x0 + i as i32 % TILE, z0 + i as i32 / TILE);
            let Some(mut top) = world.max_solid_y(x, z) else {
                continue;
            };
            if !matches!(stalks, Stalks::Lower(_)) {
                top = strip_worked_raise(world, &self.palette, x, z, top);
                clear_flora(world, &self.palette, x, z, top);
            }
            tops[i] = Some(top);
            cols += 1;
        }
        if cols == 0 {
            return 0;
        }
        let kind = crop.map_crop();
        let cell = tall_cell(kind);
        let cells = |from: i32| {
            (from - TALL_REACH).div_euclid(cell)..=(from + TILE - 1 + TALL_REACH).div_euclid(cell)
        };
        for cz in cells(z0) {
            for cx in cells(x0) {
                let site = tall_site(kind, cx, cz);
                let rooted = self.cell(site.x, site.z).is_some_and(|c| {
                    c.crop == crop && matches!(c.cover, Cover::Growing | Cover::Sown)
                });
                if !rooted {
                    continue;
                }
                let shape = self.tall_shape(crop, stage, site.variant, site.face);
                let below = (shape.stem_h - TALL_COLLAR).max(0);
                for cube in &shape.cubes[..shape.len as usize] {
                    let x = site.x + i32::from(cube.dx) - x0;
                    let z = site.z + i32::from(cube.dz) - z0;
                    if !(0..TILE).contains(&x) || !(0..TILE).contains(&z) {
                        continue;
                    }
                    let Some(top) = tops[(z * TILE + x) as usize] else {
                        continue;
                    };
                    let dy = i32::from(cube.dy);
                    let low = shape.hollow && dy <= below;
                    let pos = VoxelPos::new(x0 + x, top + dy, z0 + z);
                    match stalks {
                        Stalks::Full => {}
                        Stalks::TopsOnly if low => continue,
                        Stalks::TopsOnly => {}
                        Stalks::Lower(_) if !low => continue,
                        Stalks::Lower(false) => {
                            if world.get(pos) == cube.id {
                                world.set(pos, AIR);
                            }
                            continue;
                        }
                        Stalks::Lower(true) => {}
                    }
                    if world.get(pos) == AIR {
                        world.set(pos, cube.id);
                    }
                }
            }
        }
        cols
    }

    fn tall_shape(&mut self, crop: CropKind, step: u8, variant: u8, face: u8) -> Arc<PlantRecipe> {
        let blocks = self.palette.stage_blocks;
        self.growth
            .shapes
            .entry((crop as u8, step, variant, face))
            .or_insert_with(|| {
                let (kind, wobble, face) = (crop.map_crop(), tall_wobble(variant), u32::from(face));
                Arc::new(if step >= RIPE_STEP {
                    PlantRecipe::build(kind, GrowthStage::Ripe, blocks, wobble, face)
                } else {
                    PlantRecipe::growing_tall(kind, step_progress(step), blocks, wobble, face)
                })
            })
            .clone()
    }

    /// Re-stamps a tall-crop tile beside worked ground, so no part of a cut
    /// plant is left hanging in it.
    pub(crate) fn trim_tall(&mut self, world: &mut BrickMap, key: (i32, i32)) {
        let Some(tile) = self.tiles.get(&key) else {
            return;
        };
        let (stage, sowing) = (tile.shown, tile.sowing);
        if stage == 0 || stage == SHOWN_UNKNOWN || sowing == 0 {
            return;
        }
        let crop = self.growth.sowings[sowing as usize - 1].crop;
        if is_tall_crop(crop.map_crop()) {
            self.stamp_tall(world, key, crop, stage, Stalks::Full);
        }
    }

    pub fn sowings(&self) -> &[Sowing] {
        &self.growth.sowings
    }

    /// Tiles waiting for a growth re-stamp.
    pub fn growth_pending(&self) -> usize {
        self.growth.queue.len()
    }

    /// The last refused sowing (crop, month), cleared by reading it.
    pub fn take_sow_refusal(&mut self) -> Option<(CropKind, u8)> {
        self.growth.refused.take()
    }

    /// Whether `crop` may be sown this month. Refusals are remembered for
    /// [`take_sow_refusal`](Self::take_sow_refusal). Always true without a clock.
    pub(crate) fn sowing_allowed(&mut self, crop: CropKind) -> bool {
        let Some(now) = self.growth.now else {
            return true;
        };
        let month = now.month();
        let ok = calendar(crop).sow_factor(month).is_some();
        if !ok {
            self.growth.refused = Some((crop, month));
        }
        ok
    }

    /// Records that column `(x, z)` was just sown.
    pub(crate) fn note_sowing(&mut self, x: i32, z: i32) {
        let Some(now) = self.growth.now else {
            return;
        };
        let Some(cell) = self.cell(x, z) else {
            return;
        };
        let crop = cell.crop;
        let cal = calendar(crop);
        let factor = cal
            .sow_factor(now.month())
            .unwrap_or(crate::calendar::LATE_SOW_FLOOR);
        let (key, _) = tile_key(x, z);
        let g = &mut self.growth;
        let Some(tile) = self.tiles.get_mut(&key) else {
            return;
        };
        if tile.sowing != 0 {
            let s = &g.sowings[tile.sowing as usize - 1];
            if !s.stock
                && s.crop == crop
                && (now.elapsed_days - s.sown_elapsed).abs() <= SAME_SOWING_DAYS
            {
                return;
            }
        }
        let reuse = g.last_new.filter(|&i| {
            let s = &g.sowings[i];
            s.crop == crop
                && s.factor == factor
                && (now.elapsed_days - s.sown_elapsed).abs() <= SAME_SOWING_DAYS
        });
        let idx = reuse.unwrap_or_else(|| {
            g.sowings.push(Sowing {
                crop,
                sown_elapsed: now.elapsed_days,
                sown_day: now.calendar_day,
                factor,
                stock: false,
                stage: 0,
            });
            g.tiles_of.push(Vec::new());
            g.sowings.len() - 1
        });
        g.last_new = Some(idx);
        tile.sowing = idx as u32 + 1;
        tile.shown = 0;
        tile.touched = true;
        g.tiles_of[idx].push(key);
    }

    /// Gives the stock map's growing tiles a sowing that matches their
    /// generated stage at `start` (the new-game moment, 1 Jun). `stage_at(x,
    /// z, crop)` returns the generated stage index (0 seedling … 3 ripe) at
    /// a tile centre, or `None` to leave the tile static. Tiles keep their
    /// voxels until their stage changes. Returns the tiles given a sowing.
    pub fn seed_stock_growth(
        &mut self,
        start: GrowthNow,
        stage_at: impl Fn(i32, i32, CropKind) -> Option<u32>,
    ) -> usize {
        let mut made: HashMap<(CropKind, u32), usize> = HashMap::new();
        let g = &mut self.growth;
        let mut n = 0;
        let mut keys: Vec<(i32, i32)> = self.tiles.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            let Some(tile) = self.tiles.get_mut(&key) else {
                continue;
            };
            if tile.sowing != 0 {
                continue;
            }
            let mut votes = [0u32; 8];
            for &m in &tile.meta {
                if m != 0 && (m >> 3) & 7 == Cover::Growing as u8 {
                    votes[(m & 7) as usize] += 1;
                }
            }
            let Some(crop) = (1..8)
                .max_by_key(|&k| votes[k])
                .filter(|&k| votes[k] > 0)
                .and_then(|k| CropKind::from_u8(k as u8))
            else {
                continue;
            };
            let (cx, cz) = (key.0 * TILE + TILE / 2, key.1 * TILE + TILE / 2);
            let Some(stage) = stage_at(cx, cz, crop) else {
                continue;
            };
            let stage = stage.min(3);
            let idx = *made.entry((crop, stage)).or_insert_with(|| {
                g.sowings.push(stock_sowing(crop, stage, start));
                g.tiles_of.push(Vec::new());
                g.sowings.len() - 1
            });
            tile.sowing = idx as u32 + 1;
            tile.shown = g.sowings[idx].stage;
            g.tiles_of[idx].push(key);
            n += 1;
        }
        n
    }

    /// Re-evaluates sowings against the clock (cheap: at most every 15
    /// game minutes, and only sowings whose visual stage changed queue
    /// their tiles). Returns the tiles queued.
    pub fn update_growth(&mut self) -> usize {
        let Some(now) = self.growth.now else {
            return 0;
        };
        let (mut queued, stale) = self.queue_fresh(now);
        let due = self.growth.force
            || !stale.is_empty()
            || self
                .growth
                .last_update
                .is_none_or(|t| (now.elapsed_days - t).abs() >= UPDATE_EVERY_DAYS);
        if !due {
            return queued;
        }
        self.regrow_mown(now);
        let g = &mut self.growth;
        let force = std::mem::take(&mut g.force);
        g.last_update = Some(now.elapsed_days);
        for idx in 0..g.sowings.len() {
            let stage = g.sowings[idx].state(now).visual_step();
            if stage == g.sowings[idx].stage && !force && !stale.contains(&idx) {
                continue;
            }
            g.sowings[idx].stage = stage;
            let mut list = std::mem::take(&mut g.tiles_of[idx]);
            list.sort_unstable();
            list.dedup();
            list.retain(|k| {
                self.tiles
                    .get(k)
                    .is_some_and(|t| t.sowing == idx as u32 + 1)
            });
            for &k in &list {
                if let Some(t) = self.tiles.get_mut(&k)
                    && t.shown != stage
                    && !t.queued
                {
                    t.queued = true;
                    g.queue.push(k);
                    queued += 1;
                }
            }
            g.tiles_of[idx] = list;
        }
        queued
    }

    /// Queues re-stamps for the tiles in `fresh` whose shown stage differs
    /// from their sowing's. Returns tiles queued and the sowings whose own
    /// stage is out of date (those get a full pass in `update_growth`).
    fn queue_fresh(&mut self, now: GrowthNow) -> (usize, Vec<usize>) {
        let g = &mut self.growth;
        if g.fresh.is_empty() {
            return (0, Vec::new());
        }
        let fresh = std::mem::take(&mut g.fresh);
        let mut stale = Vec::new();
        let mut queued = 0;
        for key in fresh {
            let Some(t) = self.tiles.get_mut(&key) else {
                continue;
            };
            let Some(idx) = (t.sowing as usize).checked_sub(1) else {
                continue;
            };
            let Some(sowing) = g.sowings.get(idx) else {
                continue;
            };
            if sowing.state(now).visual_step() != sowing.stage {
                if !stale.contains(&idx) {
                    stale.push(idx);
                }
                continue;
            }
            if t.shown != sowing.stage && !t.queued {
                t.queued = true;
                g.queue.push(key);
                queued += 1;
            }
        }
        (queued, stale)
    }

    /// Starts the regrowth timer when a grass column is cut.
    pub(crate) fn note_mown(&mut self, x: i32, z: i32) {
        let (key, i) = tile_key(x, z);
        let at = self.growth.now.map(|n| n.elapsed_days);
        if let Some(tile) = self.tiles.get_mut(&key)
            && tile.meta[i] & 7 == CropKind::Hay as u8
        {
            tile.mown_at = at;
            self.growth.mown.insert(key);
        }
    }

    /// Stands mown grass back up where its time has come. Ploughed and
    /// harrowed columns are no longer mown grass, so they never regrow.
    fn regrow_mown(&mut self, now: GrowthNow) {
        let dormant = matches!(now.month(), 11 | 12 | 1..=3);
        let keys: Vec<(i32, i32)> = self.growth.mown.iter().copied().collect();
        let mut sowing = None;
        let mut cleared = false;
        for key in keys {
            let Some(tile) = self.tiles.get_mut(&key) else {
                self.growth.mown.remove(&key);
                continue;
            };
            if !tile.meta.iter().any(|&m| is_mown(m)) {
                tile.mown_at = None;
                self.growth.mown.remove(&key);
                continue;
            }
            // No time yet (cut without a clock, or an old save): start now.
            let Some(at) = tile.mown_at else {
                tile.mown_at = Some(now.elapsed_days);
                continue;
            };
            if dormant || now.elapsed_days - at < GRASS_REGROW_DAYS {
                continue;
            }
            // The tile gets a fresh ripe sowing unless something else in
            // it still depends on the old one.
            let fresh = tile
                .meta
                .iter()
                .all(|&m| match Cover::from_u8((m >> 3) & 7) {
                    Some(Cover::Sown) => false,
                    Some(Cover::Growing) => m & 7 == CropKind::Hay as u8,
                    _ => true,
                });
            for i in 0..TILE_COLS {
                let m = tile.meta[i];
                if !is_mown(m) {
                    continue;
                }
                tile.meta[i] =
                    (m & (FERTILIZED | ROWS_ALONG_X)) | pack(CropKind::Hay, Cover::Growing);
                cleared |= tile.residue[i] != 0;
                tile.residue[i] = 0;
                let x = key.0 * TILE + i as i32 % TILE;
                let z = key.1 * TILE + i as i32 / TILE;
                self.growth.regrown.insert((x, z));
                self.dirty.push_back((x, z));
            }
            tile.touched = true;
            tile.mown_at = None;
            self.growth.mown.remove(&key);
            if fresh {
                let g = &mut self.growth;
                let idx = *sowing.get_or_insert_with(|| {
                    g.sowings.push(Sowing {
                        stock: false,
                        ..stock_sowing(CropKind::Hay, 3, now)
                    });
                    g.tiles_of.push(Vec::new());
                    g.sowings.len() - 1
                });
                tile.sowing = idx as u32 + 1;
                // A loaded tile still owes its other columns a re-stamp.
                if tile.shown != SHOWN_UNKNOWN {
                    tile.shown = g.sowings[idx].stage;
                }
                g.tiles_of[idx].push(key);
            }
        }
        if cleared {
            self.invalidate_residue_tiles();
        }
    }

    /// Puts the standing grass back on one regrown column.
    pub(crate) fn stamp_regrown(&mut self, world: &mut BrickMap, x: i32, z: i32, rows_x: bool) {
        stamp_drilled_plant(
            world,
            &self.palette,
            x,
            z,
            CropKind::Hay,
            RIPE_STEP,
            rows_x,
            false,
        );
        self.set_ground(x, z, i32::MIN);
    }

    /// Stamps up to `max_tiles` queued growth tiles. Returns columns written.
    pub fn stamp_growth_tiles(&mut self, world: &mut BrickMap, max_tiles: usize) -> usize {
        let mut cols = 0;
        for _ in 0..max_tiles {
            let Some(key) = self.growth.queue.pop(self.growth.focus) else {
                break;
            };
            cols += self.stamp_growth_tile(world, key);
        }
        cols
    }

    /// Catches up the tiles around the player within a small time budget.
    pub(crate) fn stamp_near_growth(&mut self, world: &mut BrickMap) -> usize {
        let started = Instant::now();
        let mut cols = 0;
        for _ in 0..NEAR_TILES {
            let focus = self.growth.focus;
            if started.elapsed() >= NEAR_BUDGET || !self.growth.queue.any_within(focus, NEAR_REACH)
            {
                break;
            }
            cols += self.stamp_growth_tiles(world, 1);
        }
        cols
    }

    fn tile_interior(&self, key: (i32, i32)) -> bool {
        let (cx, cz) = (key.0 * TILE + TILE / 2, key.1 * TILE + TILE / 2);
        [
            (INTERIOR_REACH, 0),
            (-INTERIOR_REACH, 0),
            (0, INTERIOR_REACH),
            (0, -INTERIOR_REACH),
        ]
        .into_iter()
        .all(|(dx, dz)| {
            matches!(
                self.cover(cx + dx, cz + dz),
                Some(Cover::Growing | Cover::Sown)
            )
        })
    }

    fn stamp_growth_tile(&mut self, world: &mut BrickMap, key: (i32, i32)) -> usize {
        let Some(tile) = self.tiles.get(&key) else {
            return 0;
        };
        let sowing = tile.sowing;
        let mut meta = tile.meta;
        let mut ground = tile.ground;
        if sowing == 0 {
            if let Some(t) = self.tiles.get_mut(&key) {
                t.queued = false;
            }
            return 0;
        }
        let s = self.growth.sowings[sowing as usize - 1];
        let stage = s.stage;
        let interior = self.tile_interior(key) && !self.filled.contains(&key);
        let near = self.near_detail(key, DETAIL_REACH);
        let hollow_ok = interior && !near;
        let mut tall = Vec::new();
        let mut cols = 0;
        let mut changed = false;
        for i in 0..TILE_COLS {
            let m = meta[i];
            if m == 0 || stage == 0 {
                continue;
            }
            let cover = (m >> 3) & 7;
            let x = key.0 * TILE + i as i32 % TILE;
            let z = key.1 * TILE + i as i32 / TILE;
            let rows_x = m & ROWS_ALONG_X != 0;
            if cover == Cover::Sown as u8 {
                // Emergence: the seedbed becomes a standing crop.
                meta[i] = (m & (FERTILIZED | ROWS_ALONG_X)) | pack(s.crop, Cover::Growing);
                changed = true;
                if is_tall_crop(s.crop.map_crop()) {
                    if !tall.contains(&s.crop) {
                        tall.push(s.crop);
                    }
                    continue;
                }
                if let Some(top) = stamp_drilled_plant(
                    world,
                    &self.palette,
                    x,
                    z,
                    s.crop,
                    stage,
                    rows_x,
                    hollow_ok,
                ) {
                    ground[i] = top.clamp(i16::MIN as i32 + 1, i16::MAX as i32) as i16;
                }
                cols += 1;
            } else if cover == Cover::Growing as u8 {
                let crop = CropKind::from_u8(m & 7).unwrap_or(s.crop);
                if is_tall_crop(crop.map_crop()) {
                    if !tall.contains(&crop) {
                        tall.push(crop);
                    }
                    continue;
                }
                let done = if s.stock {
                    restamp_plant(world, &self.palette, x, z, crop, stage, hollow_ok)
                } else {
                    stamp_drilled_plant(world, &self.palette, x, z, crop, stage, rows_x, hollow_ok)
                        .is_some()
                };
                cols += usize::from(done);
            }
        }
        if let Some(t) = self.tiles.get_mut(&key) {
            t.meta = meta;
            t.ground = ground;
            t.shown = stage;
            t.queued = false;
            t.touched |= changed;
        }
        // Covers are up to date now, so emerged columns count as standing.
        let stalks = if hollow_ok {
            Stalks::TopsOnly
        } else {
            Stalks::Full
        };
        for crop in tall {
            cols += self.stamp_tall(world, key, crop, stage, stalks);
        }
        self.growth.hollowed.remove(&key);
        self.growth.detailed.remove(&key);
        if interior && stage != 0 {
            if near {
                self.growth.detailed.insert(key);
            } else {
                self.growth.hollowed.insert(key);
            }
        }
        cols
    }

    /// Crop status of column `(x, z)` for the HUD (`None` without a clock,
    /// a sowing, or a sown / growing cover).
    pub fn crop_status(&self, x: i32, z: i32) -> Option<CropStatus> {
        let now = self.growth.now?;
        let cell = self.cell(x, z)?;
        if !matches!(cell.cover, Cover::Growing | Cover::Sown) {
            return None;
        }
        let (key, _) = tile_key(x, z);
        let tile = self.tiles.get(&key)?;
        if tile.sowing == 0 {
            return None;
        }
        let s = self.growth.sowings[tile.sowing as usize - 1];
        let state = s.state(now);
        Some(CropStatus {
            crop: s.crop,
            state,
            stages: calendar(s.crop).stages,
            sow_factor: s.factor,
            // Emergence follows the clock even before its stamp runs.
            sown_only: state.visual_stage() == 0,
        })
    }

    /// Multiplier on what harvesting `(x, z)` gives now (1 without a sowing).
    pub fn harvest_factor_at(&self, x: i32, z: i32) -> f32 {
        let Some(now) = self.growth.now else {
            return 1.0;
        };
        let (key, _) = tile_key(x, z);
        match self.tiles.get(&key) {
            Some(t) if t.sowing != 0 => self.growth.sowings[t.sowing as usize - 1]
                .state(now)
                .harvest_factor(),
            _ => 1.0,
        }
    }

    /// Encodes every tile changed since the scan (covers, crops, sowings)
    /// for the save (`fields.bin`, format in CROPS_AND_SEASONS.md).
    pub fn save_growth_bytes(&self) -> Vec<u8> {
        self.save_growth_bytes_where(&|_| true)
    }

    /// [`save_growth_bytes`](Self::save_growth_bytes) limited to the tiles
    /// `keep(tile_key)` accepts (multiplayer: the exact sown pattern of
    /// fields that are only partly sown). Same format; loads with
    /// [`load_growth_bytes`](Self::load_growth_bytes).
    pub fn save_growth_bytes_where(&self, keep: &dyn Fn((i32, i32)) -> bool) -> Vec<u8> {
        let mut keys: Vec<(i32, i32)> = self
            .tiles
            .iter()
            .filter(|(k, t)| t.touched && keep(**k))
            .map(|(k, _)| *k)
            .collect();
        keys.sort_unstable();
        let mut remap: HashMap<u32, u32> = HashMap::new();
        let mut sowings: Vec<Sowing> = Vec::new();
        for k in &keys {
            let s = self.tiles[k].sowing;
            if s != 0 && !remap.contains_key(&s) {
                sowings.push(self.growth.sowings[s as usize - 1]);
                remap.insert(s, sowings.len() as u32);
            }
        }
        // Saved tiles whose ground is not built right now go back out too.
        let mut pending_keys: Vec<(i32, i32)> = self
            .pending
            .keys()
            .filter(|k| !self.tiles.contains_key(k) && keep(**k))
            .copied()
            .collect();
        pending_keys.sort_unstable();
        let mut pending_sow: Vec<u32> = Vec::with_capacity(pending_keys.len());
        for k in &pending_keys {
            let idx = match self.pending[k].sowing {
                None => 0,
                Some(sw) => {
                    let same = |o: &Sowing| {
                        o.crop == sw.crop
                            && o.stock == sw.stock
                            && o.factor.to_bits() == sw.factor.to_bits()
                            && o.sown_elapsed.to_bits() == sw.sown_elapsed.to_bits()
                            && o.sown_day.to_bits() == sw.sown_day.to_bits()
                    };
                    match sowings.iter().position(same) {
                        Some(i) => i as u32 + 1,
                        None => {
                            sowings.push(sw);
                            sowings.len() as u32
                        }
                    }
                }
            };
            pending_sow.push(idx);
        }
        let mut out = Vec::with_capacity(16 + keys.len() * 24);
        out.extend_from_slice(SAVE_MAGIC);
        out.extend_from_slice(&SAVE_VERSION.to_le_bytes());
        out.extend_from_slice(&(sowings.len() as u32).to_le_bytes());
        for s in &sowings {
            out.push(s.crop as u8);
            out.push(u8::from(s.stock));
            out.extend_from_slice(&s.factor.to_le_bytes());
            out.extend_from_slice(&s.sown_elapsed.to_le_bytes());
            out.extend_from_slice(&s.sown_day.to_le_bytes());
        }
        out.extend_from_slice(&((keys.len() + pending_keys.len()) as u32).to_le_bytes());
        for (k, &s) in pending_keys.iter().zip(&pending_sow) {
            let t = &self.pending[k];
            out.extend_from_slice(&k.0.to_le_bytes());
            out.extend_from_slice(&k.1.to_le_bytes());
            out.extend_from_slice(&s.to_le_bytes());
            let rle = rle_encode(&t.meta);
            out.extend_from_slice(&(rle.len() as u16).to_le_bytes());
            out.extend_from_slice(&rle);
            let residue = rle_encode(&t.residue);
            out.extend_from_slice(&(residue.len() as u16).to_le_bytes());
            out.extend_from_slice(&residue);
            out.extend_from_slice(&t.mown_at.unwrap_or(f64::NAN).to_le_bytes());
        }
        for k in &keys {
            let t = &self.tiles[k];
            out.extend_from_slice(&k.0.to_le_bytes());
            out.extend_from_slice(&k.1.to_le_bytes());
            let s = if t.sowing == 0 { 0 } else { remap[&t.sowing] };
            out.extend_from_slice(&s.to_le_bytes());
            let rle = rle_encode(&t.meta);
            out.extend_from_slice(&(rle.len() as u16).to_le_bytes());
            out.extend_from_slice(&rle);
            let residue = rle_encode(&t.residue);
            out.extend_from_slice(&(residue.len() as u16).to_le_bytes());
            out.extend_from_slice(&residue);
            out.extend_from_slice(&t.mown_at.unwrap_or(f64::NAN).to_le_bytes());
        }
        out
    }

    /// Applies a save from [`save_growth_bytes`](Self::save_growth_bytes) on
    /// top of a freshly scanned map: covers come back (and are queued for
    /// stamping), sowings are restored. Columns the scan did not find (a
    /// different map) are skipped.
    pub fn load_growth_bytes(&mut self, bytes: &[u8]) -> Result<FieldLoadStats, String> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(4)? != SAVE_MAGIC {
            return Err("not a field save".into());
        }
        let version = u16::from_le_bytes(r.array()?);
        if !(1..=SAVE_VERSION).contains(&version) {
            return Err(format!(
                "field save version {version} (expected 1 to {SAVE_VERSION})"
            ));
        }
        let n_sow = r.u32()? as usize;
        let base = self.growth.sowings.len();
        let mut loaded = Vec::with_capacity(n_sow.min(1 << 20));
        for _ in 0..n_sow {
            let crop = CropKind::from_u8(r.u8()?).ok_or("bad crop id")?;
            let stock = r.u8()? != 0;
            let factor = f32::from_le_bytes(r.array()?);
            let sown_elapsed = f64::from_le_bytes(r.array()?);
            let sown_day = f64::from_le_bytes(r.array()?);
            if !(factor.is_finite() && sown_elapsed.is_finite() && sown_day.is_finite()) {
                return Err("bad sowing numbers".into());
            }
            loaded.push(Sowing {
                crop,
                sown_elapsed,
                sown_day,
                factor: factor.clamp(0.0, 1.0),
                stock,
                stage: SHOWN_UNKNOWN,
            });
        }
        let n_tiles = r.u32()? as usize;
        let mut decoded = Vec::with_capacity(n_tiles.min(1 << 20));
        for _ in 0..n_tiles {
            let tx = r.i32()?;
            let tz = r.i32()?;
            let s = r.u32()?;
            if s as usize > n_sow {
                return Err("tile points past the sowings".into());
            }
            let len = u16::from_le_bytes(r.array()?) as usize;
            let meta = rle_decode(r.take(len)?)?;
            let residue = if version >= 2 {
                let rlen = u16::from_le_bytes(r.array()?) as usize;
                Some(rle_decode(r.take(rlen)?)?)
            } else {
                None
            };
            let mown_at = if version >= 3 {
                Some(f64::from_le_bytes(r.array()?)).filter(|t| t.is_finite())
            } else {
                None
            };
            decoded.push(((tx, tz), s, meta, residue, mown_at));
        }
        // Fully parsed: apply.
        self.growth.sowings.extend(loaded);
        self.growth
            .tiles_of
            .extend(std::iter::repeat_with(Vec::new).take(n_sow));
        let mut stats = FieldLoadStats {
            sowings: n_sow,
            ..FieldLoadStats::default()
        };
        for (key, s, saved, residue, mown_at) in decoded {
            let Some(tile) = self.tiles.get_mut(&key) else {
                // Not built yet (open world out of range): keep for later.
                let sowing = (s != 0).then(|| self.growth.sowings[base + s as usize - 1]);
                self.pending.insert(
                    key,
                    crate::stream::PendingTile {
                        meta: *saved,
                        residue: residue.map(|r| *r).unwrap_or([0; TILE_COLS]),
                        mown_at,
                        sowing,
                    },
                );
                continue;
            };
            let mut worked = false;
            for i in 0..TILE_COLS {
                let m = saved[i];
                if m == 0 || tile.meta[i] == 0 || Cover::from_u8((m >> 3) & 7).is_none() {
                    continue;
                }
                if CropKind::from_u8(m & 7).is_none() {
                    continue;
                }
                tile.meta[i] = m;
                tile.ground[i] = NO_GROUND;
                // Version 1 files have no residue plane: every column loads as 0.
                tile.residue[i] = residue.as_ref().map(|r| r[i]).unwrap_or(0);
                stats.columns += 1;
                let cover = (m >> 3) & 7;
                let x = key.0 * TILE + i as i32 % TILE;
                let z = key.1 * TILE + i as i32 / TILE;
                if cover != Cover::Growing as u8 {
                    self.dirty.push_back((x, z));
                    worked = true;
                }
            }
            tile.touched = true;
            tile.shown = SHOWN_UNKNOWN;
            tile.mown_at = mown_at;
            if tile.meta.iter().any(|&m| is_mown(m)) {
                self.growth.mown.insert(key);
            }
            if s != 0 {
                let idx = base + s as usize - 1;
                tile.sowing = idx as u32 + 1;
                self.growth.tiles_of[idx].push(key);
            }
            stats.tiles += 1;
            if worked {
                self.queue_fill_around(key);
            }
        }
        self.growth.force = true;
        self.invalidate_residue_tiles();
        Ok(stats)
    }
}

const SAVE_MAGIC: &[u8; 4] = b"VXFS";
const SAVE_VERSION: u16 = 3;

/// A cut (or cut and collected) grass column.
pub(crate) fn is_mown(meta: u8) -> bool {
    meta & 7 == CropKind::Hay as u8
        && matches!(
            Cover::from_u8((meta >> 3) & 7),
            Some(Cover::Harvested | Cover::Collected)
        )
}

pub(crate) fn stock_sowing(crop: CropKind, stage: u32, start: GrowthNow) -> Sowing {
    let cal = calendar(crop);
    let mut growth = f64::from(stock_progress(stage)) * f64::from(cal.growth_months);
    if stage >= 3 {
        // Just ripe, not a hair short of it.
        growth += 1e-3;
    }
    let span = cal.span_for_growth(start.calendar_day, growth);
    let mut sowing = Sowing {
        crop,
        sown_elapsed: start.elapsed_days - span,
        sown_day: start.calendar_day - span,
        factor: 1.0,
        stock: true,
        stage: 0,
    };
    sowing.stage = sowing.state(start).visual_step();
    sowing
}

/// Which cubes of a tall plant a stamp writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stalks {
    Full,
    TopsOnly,
    /// Add (`true`) or remove only what [`Stalks::TopsOnly`] leaves out.
    Lower(bool),
}

/// The voxel column of a crop that is not planted in clumps.
fn column_look(palette: &CropPalette, x: i32, z: i32, crop: CropKind, stage: u8) -> CropLook {
    let (kind, blocks, wobble) = (crop.map_crop(), palette.stage_blocks, hash01(x, z, 20));
    if stage >= RIPE_STEP {
        CropLook::for_stage(kind, GrowthStage::Ripe, blocks, wobble)
    } else {
        CropLook::growing(kind, step_progress(stage), blocks, wobble)
    }
}

/// Writes the stage look of `crop` on top of soil `top`.
#[allow(clippy::too_many_arguments)]
fn plant(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    top: i32,
    crop: CropKind,
    stage: u8,
    hollow_ok: bool,
) {
    let look = column_look(palette, x, z, crop, stage);
    if look.stem == AIR || look.head == AIR {
        return;
    }
    let stem_h = look.stem_h.max(1);
    let head_h = look.head_h.max(1);
    let hollow_below = if look.hollow && hollow_ok {
        (stem_h - STEM_COLLAR).max(0)
    } else {
        0
    };
    for y in (hollow_below + 1)..=stem_h {
        world.set(VoxelPos::new(x, top + y, z), look.stem_at(y));
    }
    for y in 1..=head_h {
        world.set(VoxelPos::new(x, top + stem_h + y, z), look.head_at(y));
    }
}

/// A drilled crop column: back to level soil, a plant on the seed rows
/// (the row slot and its two neighbours, ~70 % of them). Returns the soil top.
#[allow(clippy::too_many_arguments)]
fn stamp_drilled_plant(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    crop: CropKind,
    stage: u8,
    rows_along_x: bool,
    hollow_ok: bool,
) -> Option<i32> {
    let top = world.max_solid_y(x, z)?;
    let top = strip_worked_raise(world, palette, x, z, top);
    clear_flora(world, palette, x, z, top);
    let across = if rows_along_x { z } else { x };
    let slot = across.rem_euclid(SEED_ROW_SPACING);
    if matches!(slot, 0 | 1 | 4) && hash01(x, z, 41) < 0.72 {
        plant(world, palette, x, z, top, crop, stage, hollow_ok);
    }
    Some(top)
}

/// Replaces the stock plant of a column (if it has one) with `stage`'s
/// look, keeping the stock map's planting pattern. Returns true if stamped.
fn restamp_plant(
    world: &mut BrickMap,
    palette: &CropPalette,
    x: i32,
    z: i32,
    crop: CropKind,
    stage: u8,
    hollow_ok: bool,
) -> bool {
    let Some(top) = world.max_solid_y(x, z) else {
        return false;
    };
    let mut lowest = None;
    for y in (top + 1)..=(top + MAX_FLORA_HEIGHT) {
        let id = world.get(VoxelPos::new(x, y, z));
        if id != AIR {
            lowest = palette.is_crop(id).then_some(y);
            break;
        }
    }
    let Some(lowest) = lowest else {
        return false;
    };
    // A leaf or flower head hanging over from the next plant is not a plant
    // of its own: clear it, or every heavy head becomes a second stalk.
    let rooted = lowest == top + 1
        || (lowest..lowest + ROOTLESS_RUN)
            .all(|y| palette.is_crop(world.get(VoxelPos::new(x, y, z))));
    if !rooted {
        clear_flora(world, palette, x, z, top);
        return true;
    }
    clear_flora(world, palette, x, z, top);
    plant(world, palette, x, z, top, crop, stage, hollow_ok);
    true
}

/// Run-length pairs (count 1–255, value).
fn rle_encode(meta: &[u8; TILE_COLS]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < meta.len() {
        let v = meta[i];
        let mut n = 1;
        while i + n < meta.len() && meta[i + n] == v && n < 255 {
            n += 1;
        }
        out.push(n as u8);
        out.push(v);
        i += n;
    }
    out
}

fn rle_decode(bytes: &[u8]) -> Result<Box<[u8; TILE_COLS]>, String> {
    let mut meta = Box::new([0u8; TILE_COLS]);
    let mut at = 0;
    for pair in bytes.chunks(2) {
        let [n, v] = pair else {
            return Err("odd run-length data".into());
        };
        let n = *n as usize;
        if n == 0 || at + n > TILE_COLS {
            return Err("bad run length".into());
        }
        meta[at..at + n].fill(*v);
        at += n;
    }
    if at != TILE_COLS {
        return Err("short tile".into());
    }
    Ok(meta)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).ok_or("overflow")?;
        let out = self
            .bytes
            .get(self.at..end)
            .ok_or("field save is truncated")?;
        self.at = end;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.array()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::AttachmentKind;

    fn day_of(month: u8) -> f64 {
        (month as f64 - 1.0) * 3.0
    }

    fn clock_at(month: u8) -> GameClock {
        let mut c = GameClock::default();
        c.set_date(2026, month, 1).unwrap();
        c
    }

    /// 64 × 64 ploughed field of wheat.
    fn ploughed(n: i32) -> FieldMap {
        let mut f = FieldMap::from_builtin();
        for z in 0..n {
            for x in 0..n {
                f.register_column(x, z, CropKind::Wheat, Cover::Ploughed);
            }
        }
        f
    }

    fn sow(f: &mut FieldMap, n: i32, crop: CropKind) -> usize {
        f.set_seed_crop(Some(crop));
        let mut sown = 0;
        for z in 0..n {
            for x in 0..n {
                sown += usize::from(f.apply_tool(x, z, AttachmentKind::Seeder, 0.0));
            }
        }
        f.set_seed_crop(None);
        sown
    }

    #[test]
    fn out_of_window_sowing_is_refused() {
        let mut f = ploughed(16);
        f.set_clock(&clock_at(6)); // June
        assert_eq!(sow(&mut f, 16, CropKind::Wheat), 0);
        assert_eq!(f.take_sow_refusal(), Some((CropKind::Wheat, 6)));
        assert_eq!(f.take_sow_refusal(), None);
        assert_eq!(f.cover(0, 0), Some(Cover::Ploughed));
        // Sunflowers may still go in late (June), at a penalty.
        assert_eq!(sow(&mut f, 16, CropKind::Sunflower), 256);
        let st = f.crop_status(3, 3).unwrap();
        assert!((st.sow_factor - 0.8).abs() < 1e-6);
        assert!(st.sown_only);
        // Without a clock nothing is checked (old behaviour).
        let mut legacy = ploughed(4);
        assert_eq!(sow(&mut legacy, 4, CropKind::Wheat), 16);
        assert!(legacy.crop_status(0, 0).is_none());
    }

    #[test]
    fn growth_follows_elapsed_time_and_skips() {
        let mut f = ploughed(32);
        let mut clock = clock_at(4); // April: potatoes, best month
        f.set_clock(&clock);
        assert_eq!(sow(&mut f, 32, CropKind::Potato), 32 * 32);
        assert_eq!(f.sowings().len(), 1, "one pass, one sowing");
        assert_eq!(f.crop_status(5, 5).unwrap().state.visual_stage(), 0);
        // Two months later (time skip): growing.
        clock.add_months(2);
        f.set_clock(&clock);
        assert!(f.update_growth() > 0);
        let st = f.crop_status(5, 5).unwrap().state;
        assert_eq!(st.visual_stage(), 2);
        assert!((st.days_to_ripe - 6.0).abs() < 1e-3, "{}", st.days_to_ripe);
        // A backwards calendar jump does not un-grow it.
        clock.set_date(2026, 1, 1).unwrap();
        f.set_clock(&clock);
        assert_eq!(f.crop_status(5, 5).unwrap().state.visual_stage(), 2);
        // Paused / no elapsed time: nothing changes.
        let before = f.crop_status(5, 5).unwrap().state;
        clock.set_paused(true);
        clock.advance(600.0);
        f.set_clock(&clock);
        assert_eq!(f.crop_status(5, 5).unwrap().state, before);
        // Two more months: ripe (sown 1 Apr, ripe 1 Aug).
        clock.add_months(2);
        f.set_clock(&clock);
        let st = f.crop_status(5, 5).unwrap().state;
        assert!(st.ripe && st.yield_factor == 1.0);
        // Way too late: withered.
        clock.add_months(4);
        f.set_clock(&clock);
        let st = f.crop_status(5, 5).unwrap().state;
        assert!(st.withered);
        assert_eq!(f.harvest_factor_at(5, 5), 0.0);
    }

    #[test]
    fn emergence_stamps_plants_into_the_world() {
        let map = voxel_walkable_map::build_walkable_map_region(
            0,
            voxel_walkable_map::MapRegion::around(0, 0, 40),
        );
        let mut world = map.world;
        let mut f = FieldMap::from_builtin();
        // Register a patch on whatever solid ground is there.
        for z in -16..16 {
            for x in -16..16 {
                if world.max_solid_y(x, z).is_some() {
                    f.register_column(x, z, CropKind::Wheat, Cover::Ploughed);
                }
            }
        }
        if f.is_empty() {
            return;
        }
        let mut clock = clock_at(3);
        f.set_clock(&clock);
        f.set_seed_crop(Some(CropKind::Wheat));
        for z in -16..16 {
            for x in -16..16 {
                f.apply_tool(x, z, AttachmentKind::Seeder, 0.0);
            }
        }
        f.stamp_all(&mut world);
        let wheat_young = f.palette().stage_blocks.wheat_young;
        let count = |world: &BrickMap| {
            let mut n = 0;
            for z in -16..16 {
                for x in -16..16 {
                    let Some(top) = world.max_solid_y(x, z) else {
                        continue;
                    };
                    n += usize::from(world.get(VoxelPos::new(x, top + 1, z)) == wheat_young);
                }
            }
            n
        };
        assert_eq!(count(&world), 0, "seed rows only");
        clock.add_days(2);
        f.set_clock(&clock);
        f.update_growth();
        f.stamp_all(&mut world);
        assert!(
            count(&world) > 50,
            "seedlings on the rows: {}",
            count(&world)
        );
        assert_eq!(f.cover(0, 0), Some(Cover::Growing));
        assert_eq!(f.growth_pending(), 0);
    }

    #[test]
    fn stock_fields_keep_their_stage_on_the_start_date() {
        let start = GrowthNow::from_clock(&GameClock::default());
        for crop in CropKind::SEEDS {
            for stage in 0..4 {
                let s = stock_sowing(crop, stage, start);
                assert_eq!(
                    s.state(start).visual_stage(),
                    stage as u8 + 1,
                    "{crop:?} {stage}"
                );
            }
        }
        let mut f = FieldMap::from_builtin();
        for z in 0..32 {
            for x in 0..32 {
                f.register_column(x, z, CropKind::Wheat, Cover::Growing);
            }
        }
        f.set_now(start);
        assert_eq!(f.seed_stock_growth(start, |_, _, _| Some(2)), 4);
        assert_eq!(f.sowings().len(), 1);
        // Same stage as stamped: nothing to re-stamp at the start.
        assert_eq!(f.update_growth(), 0);
        assert_eq!(f.growth_pending(), 0);
        // Mature winter wheat on 1 Jun is ripe in mid July.
        let st = f.crop_status(1, 1).unwrap().state;
        assert!(
            st.days_to_ripe > 3.0 && st.days_to_ripe < 6.0,
            "{}",
            st.days_to_ripe
        );
        let mut later = start;
        later.elapsed_days += 6.0;
        later.calendar_day += 6.0;
        f.set_now(later);
        assert_eq!(f.update_growth(), 4);
        assert!(f.crop_status(1, 1).unwrap().state.ripe);
    }

    #[test]
    fn streamed_tiles_are_checked_alone_not_by_a_full_pass() {
        let start = GrowthNow::from_clock(&GameClock::default());
        let mut f = FieldMap::from_builtin();
        for z in 0..32 {
            for x in 0..64 {
                f.register_column(x, z, CropKind::Wheat, Cover::Growing);
            }
        }
        f.set_now(start);
        // Left half streams in: same stage as stamped, nothing to do.
        assert_eq!(
            f.seed_stock_growth_in(&[[0, 0, 32, 32]], start, |_, _, _| Some(2)),
            4
        );
        assert_eq!(f.update_growth(), 0);
        let mut later = start;
        later.elapsed_days += 6.0;
        later.calendar_day += 6.0;
        f.set_now(later);
        // The sowing's stage moved on: its tiles are queued once.
        assert_eq!(f.update_growth(), 4);
        assert_eq!(f.growth_pending(), 4);
        // A chunk streaming in on the same sowing is stamped at its current
        // stage already, and must not re-queue (or rescan) the others.
        assert_eq!(
            f.seed_stock_growth_in(&[[32, 0, 48, 32]], start, |_, _, _| Some(2)),
            2
        );
        assert_eq!(f.update_growth(), 0);
        assert_eq!(f.growth_pending(), 4);
        // A fresh tile on a new sowing whose own stage is out of date gets
        // that sowing's pass, and only that.
        assert_eq!(
            f.seed_stock_growth_in(&[[48, 0, 64, 32]], start, |_, _, _| Some(1)),
            2
        );
        assert_eq!(f.update_growth(), 2);
        assert_eq!(f.growth_pending(), 6);
    }

    #[test]
    fn save_round_trip_restores_covers_and_sowings() {
        let mut f = ploughed(40);
        let clock = clock_at(4);
        f.set_clock(&clock);
        sow(&mut f, 20, CropKind::Carrot);
        f.apply_tool(30, 30, AttachmentKind::Fertilizer, 0.0);
        let bytes = f.save_growth_bytes();

        // A fresh map scanned from the stock world: everything ploughed
        // there is just registered (untouched) here.
        let mut g = ploughed(40);
        g.set_clock(&clock);
        let stats = g.load_growth_bytes(&bytes).unwrap();
        assert!(stats.tiles >= 4 && stats.sowings == 1);
        assert_eq!(g.cover(5, 5), Some(Cover::Sown));
        assert_eq!(g.cell(5, 5).unwrap().crop, CropKind::Carrot);
        assert!(g.cell(30, 30).unwrap().fertilized);
        let (a, b) = (f.crop_status(5, 5).unwrap(), g.crop_status(5, 5).unwrap());
        assert_eq!(a.state, b.state);
        assert_eq!(a.sow_factor, b.sow_factor);
        // Saving the loaded map gives the same bytes.
        assert_eq!(g.save_growth_bytes(), bytes);
        // Corrupt input is rejected without touching the map.
        assert!(g.load_growth_bytes(&bytes[..bytes.len() - 3]).is_err());
        assert!(g.load_growth_bytes(b"nope").is_err());
    }

    #[test]
    fn version_1_save_loads_with_zero_residue() {
        let mut f = FieldMap::from_builtin();
        f.register_column(1, 1, CropKind::Hay, Cover::Growing);
        f.apply_tool(1, 1, AttachmentKind::Mower, 0.0);
        assert_ne!(f.residue(1, 1), 0);
        let v2 = f.save_growth_bytes();
        // Rebuild the version-1 layout: same header with version 1, and no
        // residue run after each tile's meta run.
        let mut v1 = Vec::new();
        v1.extend_from_slice(&v2[..4]);
        v1.extend_from_slice(&1u16.to_le_bytes());
        let mut at = 6usize;
        let n_sow = u32::from_le_bytes(v2[at..at + 4].try_into().unwrap()) as usize;
        v1.extend_from_slice(&v2[at..at + 4]);
        at += 4;
        let sow_bytes = n_sow * (1 + 1 + 4 + 8 + 8);
        v1.extend_from_slice(&v2[at..at + sow_bytes]);
        at += sow_bytes;
        let n_tiles = u32::from_le_bytes(v2[at..at + 4].try_into().unwrap()) as usize;
        v1.extend_from_slice(&v2[at..at + 4]);
        at += 4;
        for _ in 0..n_tiles {
            v1.extend_from_slice(&v2[at..at + 12]);
            at += 12;
            let len = u16::from_le_bytes(v2[at..at + 2].try_into().unwrap()) as usize;
            v1.extend_from_slice(&v2[at..at + 2 + len]);
            at += 2 + len;
            let rlen = u16::from_le_bytes(v2[at..at + 2].try_into().unwrap()) as usize;
            // Skip the residue run and the version 3 mow time.
            at += 2 + rlen + 8;
        }
        let mut g = FieldMap::from_builtin();
        g.register_column(1, 1, CropKind::Hay, Cover::Growing);
        g.load_growth_bytes(&v1).unwrap();
        assert_eq!(g.cover(1, 1), Some(Cover::Harvested));
        assert_eq!(g.residue(1, 1), 0);
    }

    #[test]
    fn round_trip_keeps_residue_bytes() {
        let mut f = FieldMap::from_builtin();
        f.register_column(2, 2, CropKind::Hay, Cover::Growing);
        f.apply_tool(2, 2, AttachmentKind::Mower, 0.0);
        let byte = f.residue(2, 2);
        assert_ne!(byte, 0);
        let bytes = f.save_growth_bytes();
        assert_eq!(u16::from_le_bytes(bytes[4..6].try_into().unwrap()), 3);
        let mut g = FieldMap::from_builtin();
        g.register_column(2, 2, CropKind::Hay, Cover::Growing);
        g.load_growth_bytes(&bytes).unwrap();
        assert_eq!(g.residue(2, 2), byte);
        assert_eq!(g.save_growth_bytes(), bytes);
    }

    fn grass(n: i32) -> FieldMap {
        let mut f = FieldMap::from_builtin();
        for x in 0..n {
            f.register_column(x, 0, CropKind::Hay, Cover::Growing);
        }
        f
    }

    fn after(f: &FieldMap, days: f64) -> GrowthNow {
        let mut now = f.now().unwrap();
        now.elapsed_days += days;
        now.calendar_day += days;
        now
    }

    #[test]
    fn mown_grass_regrows_after_two_days_unless_worked() {
        let mut f = grass(4);
        f.set_clock(&clock_at(4));
        for x in 0..4 {
            assert!(f.apply_tool(x, 0, AttachmentKind::Mower, 0.0));
        }
        assert!(f.apply_tool(1, 0, AttachmentKind::Collector, 0.0));
        assert!(f.apply_tool(2, 0, AttachmentKind::Plough, 0.0));
        assert!(f.apply_tool(3, 0, AttachmentKind::Cultivator, 0.0));
        f.set_now(after(&f, 1.5));
        f.update_growth();
        assert_eq!(f.cover(0, 0), Some(Cover::Harvested));
        f.set_now(after(&f, 0.6));
        f.update_growth();
        assert_eq!(f.cover(0, 0), Some(Cover::Growing));
        assert_eq!(f.cover(1, 0), Some(Cover::Growing));
        assert_eq!(f.cover(2, 0), Some(Cover::Ploughed));
        assert_eq!(f.cover(3, 0), Some(Cover::Harrowed));
        assert_eq!(f.residue(0, 0), 0);
        assert!(f.crop_status(0, 0).unwrap().state.ripe);
        assert!(f.apply_tool(0, 0, AttachmentKind::Mower, 0.0), "again");
    }

    #[test]
    fn grass_stays_cut_over_winter_and_across_a_save() {
        let mut f = grass(1);
        f.set_clock(&clock_at(11));
        f.apply_tool(0, 0, AttachmentKind::Mower, 0.0);
        f.set_now(after(&f, 6.0)); // January
        f.update_growth();
        assert_eq!(f.cover(0, 0), Some(Cover::Harvested));
        let bytes = f.save_growth_bytes();

        let mut g = grass(1);
        g.set_now(after(&f, 9.0)); // April
        g.load_growth_bytes(&bytes).unwrap();
        g.update_growth();
        assert_eq!(g.cover(0, 0), Some(Cover::Growing));
    }

    #[test]
    fn regrowth_timer_survives_a_save() {
        let mut f = grass(1);
        f.set_clock(&clock_at(5));
        f.apply_tool(0, 0, AttachmentKind::Mower, 0.0);
        let bytes = f.save_growth_bytes();
        let mut g = grass(1);
        g.set_now(after(&f, 2.0));
        g.load_growth_bytes(&bytes).unwrap();
        g.update_growth();
        assert_eq!(g.cover(0, 0), Some(Cover::Growing));
    }

    #[test]
    fn day_helper_matches_calendar() {
        assert_eq!(month_of_day(day_of(6)), 6);
    }
}

#[cfg(test)]
mod growth_look_tests {
    use super::*;
    use crate::calendar::GROWTH_STEPS;

    /// Field soil at y = 0 under a `n` x `n` patch.
    fn soil(n: i32) -> BrickMap {
        let mut world = BrickMap::with_solid(voxel_walkable_map::walkable_solid_table());
        let dirt = FieldMap::from_builtin().palette().dirt;
        for z in 0..n {
            for x in 0..n {
                world.set(VoxelPos::new(x, 0, z), dirt);
            }
        }
        world
    }

    fn height(world: &BrickMap, x: i32, z: i32) -> i32 {
        (1..=MAX_FLORA_HEIGHT)
            .filter(|&y| world.get(VoxelPos::new(x, y, z)) != AIR)
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn nearest_tile_is_restamped_first_after_a_time_skip() {
        let mut f = FieldMap::from_builtin();
        // A large far potato field, queued first, and wheat at the player.
        for z in 0..64 {
            for x in 0..640 {
                f.register_column(x, z, CropKind::Potato, Cover::Growing);
            }
        }
        for z in 0..16 {
            for x in 4000..4016 {
                f.register_column(x, z, CropKind::Wheat, Cover::Growing);
            }
        }
        let start = GrowthNow::from_clock(&GameClock::default());
        f.set_now(start);
        f.seed_stock_growth(start, |_, _, _| Some(1));
        let mut later = start;
        later.elapsed_days += 30.0;
        later.calendar_day += 30.0;
        f.set_now(later);
        f.set_growth_focus(4008.0, 8.0);
        f.update_growth();
        let before = f.growth_pending();
        f.stamp_growth_tiles(&mut BrickMap::new(), 1);
        assert_eq!(f.growth_pending(), before - 1);
        assert!(!f.tiles[&(250, 0)].queued, "the player's tile still waits");
        // Walking to the far field re-orders what is left.
        f.set_growth_focus(8.0, 8.0);
        f.stamp_growth_tiles(&mut BrickMap::new(), 1);
        assert!(!f.tiles[&(0, 0)].queued);
    }

    #[test]
    fn mature_wheat_rises_and_changes_when_it_ripens() {
        let palette = FieldMap::from_builtin().palette().clone();
        let mut world = soil(1);
        let mut at = |step: u8| {
            plant(&mut world, &palette, 0, 0, 0, CropKind::Wheat, step, false);
            let h = height(&world, 0, 0);
            let top = world.get(VoxelPos::new(0, h, 0));
            (h, top, world.get(VoxelPos::new(0, 1, 0)))
        };
        let mut last = 0;
        for step in 1..=GROWTH_STEPS {
            let (h, top, foot) = at(step);
            assert!(h >= last, "step {step} shrank from {last} to {h}");
            assert_eq!(top, palette.stage_blocks.wheat_young, "green until ripe");
            assert_eq!(foot, palette.stage_blocks.wheat_young);
            last = h;
        }
        let (h, top, foot) = at(RIPE_STEP);
        assert!(h >= last + 3, "ripe {h} barely above {last}");
        assert_eq!(top, palette.stage_blocks.wheat_ripe);
        assert_eq!(foot, palette.stage_blocks.wheat_stem);
    }

    #[test]
    fn every_crop_grows_without_shrinking() {
        let palette = FieldMap::from_builtin().palette().clone();
        for kind in CropKind::SEEDS {
            for wobble in [0.0, 0.5, 0.999] {
                let mut last = 0;
                for step in 1..=RIPE_STEP {
                    let k = kind.map_crop();
                    let look = if step == RIPE_STEP {
                        let ripe = GrowthStage::Ripe;
                        CropLook::for_stage(k, ripe, palette.stage_blocks, wobble)
                    } else {
                        let p = step_progress(step);
                        CropLook::growing(k, p, palette.stage_blocks, wobble)
                    };
                    let h = look.stem_h + look.head_h;
                    assert!(h >= last, "{kind:?} step {step}: {last} -> {h}");
                    last = h;
                }
            }
        }
    }

    #[test]
    fn restamp_does_not_turn_an_overhanging_head_into_a_stalk() {
        let palette = FieldMap::from_builtin().palette().clone();
        let mut world = soil(4);
        let head = palette.stage_blocks.sunflower_head;
        world.set(VoxelPos::new(2, 60, 2), head);
        assert!(restamp_plant(
            &mut world,
            &palette,
            2,
            2,
            CropKind::Sunflower,
            10,
            false
        ));
        assert_eq!(height(&world, 2, 2), 0);
    }
}
