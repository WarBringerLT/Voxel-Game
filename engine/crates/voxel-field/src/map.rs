//! Sparse field-column state. Unworked columns are absent and keep stock voxels.

use std::collections::{HashMap, VecDeque};

use voxel_blocks::{BlockId, BlockTable};
use voxel_bricks::{BRICK_VOXELS, BrickMap, BrickPos, VoxelPos};
use voxel_walkable_map::is_tall_crop;

use crate::crop::{CropKind, CropPalette};
use crate::stamp::stamp_column;

/// Live residue bytes, one 16×16 tile of columns per entry.
pub type ResidueTiles = std::sync::Arc<Vec<((i32, i32), [u8; TILE_COLS])>>;

/// Cached residue tiles plus a key → index map so one edited tile can be
/// patched without rescanning the farm.
#[derive(Clone)]
struct ResidueTileCache {
    generation: u64,
    tiles: ResidueTiles,
    index: HashMap<(i32, i32), usize>,
}

/// Field cover for one XZ column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Cover {
    Growing = 1,
    Harvested = 2,
    Ploughed = 3,
    Harrowed = 4,
    Mud = 5,
    /// Drilled seedbed: fine soil with seed rows along the driving line.
    Sown = 6,
    /// Cut hay picked up by the grass collector: short stubble, no piles.
    Collected = 7,
}

impl Cover {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Growing),
            2 => Some(Self::Harvested),
            3 => Some(Self::Ploughed),
            4 => Some(Self::Harrowed),
            5 => Some(Self::Mud),
            6 => Some(Self::Sown),
            7 => Some(Self::Collected),
            _ => None,
        }
    }
}

/// One registered field column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldCell {
    pub crop: CropKind,
    pub cover: Cover,
    /// Last stamped ground top (solid Y). `i32::MIN` if never stamped.
    pub ground_y: i32,
    /// A fertilizer pass covered this column.
    pub fertilized: bool,
    /// Furrows / seed rows run along X (else along Z): the direction the
    /// tool was driven when it last worked the column.
    pub rows_along_x: bool,
}

/// Meta bit: fertilized.
pub(crate) const FERTILIZED: u8 = 0x40;
/// Meta bit: furrows / rows along X.
pub(crate) const ROWS_ALONG_X: u8 = 0x80;

/// Result of a load-time field scan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanStats {
    /// Bricks visited.
    pub bricks: usize,
    /// Columns registered by this scan.
    pub columns: usize,
}

/// Per-tick stamp caps so large harvests do not rewrite the whole field in one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StampBudget {
    pub max_columns: usize,
}

impl Default for StampBudget {
    fn default() -> Self {
        Self { max_columns: 1024 }
    }
}

/// Columns stamped this tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StampStats {
    pub stamped: usize,
    pub remaining: usize,
}

/// Columns per tile side. A tile is 2 × 2 brick columns.
pub(crate) const TILE: i32 = 16;
pub(crate) const TILE_COLS: usize = (TILE * TILE) as usize;
/// `ground` value for "never stamped".
pub(crate) const NO_GROUND: i16 = i16::MIN;
/// Scan-only flag in `meta`: a field-soil cube was seen in this column.
const SEEN_SOIL: u8 = crate::crop::SCAN_SOIL;

/// 16 × 16 columns of field state: 3 bytes per column, so a farm with
/// ~160 M field columns needs ~0.5 GB instead of several GB of hash entries.
#[derive(Clone)]
pub(crate) struct Tile {
    /// 0 = not a field. Else crop (bits 0–2) | cover (bits 3–5).
    pub(crate) meta: [u8; TILE_COLS],
    /// Last stamped ground Y ([`NO_GROUND`] if never). During a scan, the
    /// highest field-soil cube seen.
    pub(crate) ground: [i16; TILE_COLS],
    /// Sowing this tile's sown / growing columns belong to
    /// (index + 1 into the growth sowings; 0 = none, stock look stays).
    pub(crate) sowing: u32,
    /// Visual growth stage last stamped ([`crate::growth::SHOWN_UNKNOWN`]
    /// when the voxels may not match any stage).
    pub(crate) shown: u8,
    /// Waiting in the growth stamp queue.
    pub(crate) queued: bool,
    /// Changed by a tool or by growth since the map was scanned (saved).
    pub(crate) touched: bool,
    /// Residue byte per column (kind | amount << 4). 0 = none.
    pub(crate) residue: [u8; TILE_COLS],
    /// `GrowthNow::elapsed_days` of the last grass cut here (regrowth timer).
    pub(crate) mown_at: Option<f64>,
}

impl Tile {
    pub(crate) fn new() -> Box<Self> {
        Box::new(Self {
            meta: [0; TILE_COLS],
            ground: [NO_GROUND; TILE_COLS],
            sowing: 0,
            shown: crate::growth::SHOWN_UNKNOWN,
            queued: false,
            touched: false,
            residue: [0; TILE_COLS],
            mown_at: None,
        })
    }
}

pub(crate) fn tile_key(x: i32, z: i32) -> ((i32, i32), usize) {
    let key = (x.div_euclid(TILE), z.div_euclid(TILE));
    let local = (x.rem_euclid(TILE) + TILE * z.rem_euclid(TILE)) as usize;
    (key, local)
}

pub(crate) fn pack(crop: CropKind, cover: Cover) -> u8 {
    (crop as u8 & 7) | ((cover as u8 & 7) << 3)
}

fn unpack(meta: u8, ground: i16) -> Option<FieldCell> {
    let crop = CropKind::from_u8(meta & 7)?;
    let cover = Cover::from_u8((meta >> 3) & 7)?;
    Some(FieldCell {
        crop,
        cover,
        ground_y: if ground == NO_GROUND {
            i32::MIN
        } else {
            i32::from(ground)
        },
        fertilized: meta & FERTILIZED != 0,
        rows_along_x: meta & ROWS_ALONG_X != 0,
    })
}

/// Sparse overlay of field columns. Missing key = not a field / unworked stock look.
pub struct FieldMap {
    pub(crate) tiles: HashMap<(i32, i32), Box<Tile>>,
    pub(crate) len: usize,
    pub(crate) dirty: VecDeque<(i32, i32)>,
    /// Tiles whose standing crop gets its hollow interior filled before
    /// the next stamps (see [`FieldMap::stamp_budgeted`]).
    pub(crate) fill_queue: VecDeque<(i32, i32)>,
    /// Tiles already queued or filled (fill is permanent, so once is enough).
    pub(crate) filled: std::collections::HashSet<(i32, i32)>,
    /// Last tile that queued its neighbourhood (skips repeat lookups while a
    /// tool works one tile).
    last_fill_tile: Option<(i32, i32)>,
    /// What the seed drill sows (`None`: keep each column's crop).
    seed: Option<CropKind>,
    pub(crate) palette: CropPalette,
    /// Crop calendar state: sowings, the clock, the growth stamp queue.
    pub(crate) growth: crate::growth::Growth,
    /// Columns whose residue slab needs a cheap restamp (not a cover change).
    pub(crate) residue_dirty: VecDeque<(i32, i32)>,
    /// Residue bricks queued this frame (coalesced).
    residue_bricks: Vec<(i32, i32, i32)>,
    /// When false, residue stays in data and slabs are cleared from voxels.
    pub(crate) residue_visible: bool,
    /// CPU milliseconds of the last residue restamp.
    pub(crate) last_residue_ms: f32,
    /// Columns converted since the particle system last drained them.
    pub(crate) work_events: Vec<crate::residue::WorkEvent>,
    /// Bumped whenever a residue byte changes. The render snapshot reuses
    /// the cached tile list until this moves.
    residue_gen: u64,
    residue_tiles_cache: std::sync::Mutex<Option<ResidueTileCache>>,
    /// Saved tiles whose ground is not built yet (open-world chunks out of
    /// range): applied when their chunk is scanned, written back on save.
    pub(crate) pending: HashMap<(i32, i32), crate::stream::PendingTile>,
}

impl std::fmt::Debug for FieldMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FieldMap")
            .field("columns", &self.len)
            .field("tiles", &self.tiles.len())
            .field("dirty", &self.dirty.len())
            .finish()
    }
}

impl Clone for FieldMap {
    fn clone(&self) -> Self {
        let cache = self
            .residue_tiles_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        Self {
            tiles: self.tiles.clone(),
            len: self.len,
            dirty: self.dirty.clone(),
            fill_queue: self.fill_queue.clone(),
            filled: self.filled.clone(),
            last_fill_tile: self.last_fill_tile,
            seed: self.seed,
            palette: self.palette.clone(),
            growth: self.growth.clone(),
            residue_dirty: self.residue_dirty.clone(),
            residue_bricks: self.residue_bricks.clone(),
            residue_visible: self.residue_visible,
            last_residue_ms: self.last_residue_ms,
            work_events: self.work_events.clone(),
            residue_gen: self.residue_gen,
            residue_tiles_cache: std::sync::Mutex::new(cache),
            pending: self.pending.clone(),
        }
    }
}

impl FieldMap {
    pub fn new(palette: CropPalette) -> Self {
        Self {
            tiles: HashMap::new(),
            len: 0,
            dirty: VecDeque::new(),
            fill_queue: VecDeque::new(),
            filled: std::collections::HashSet::new(),
            last_fill_tile: None,
            seed: None,
            palette,
            growth: crate::growth::Growth::default(),
            residue_dirty: VecDeque::new(),
            residue_bricks: Vec::new(),
            residue_visible: true,
            last_residue_ms: 0.0,
            work_events: Vec::new(),
            residue_gen: 0,
            residue_tiles_cache: std::sync::Mutex::new(None),
            pending: HashMap::new(),
        }
    }

    pub fn from_builtin() -> Self {
        Self::new(CropPalette::from_table(BlockTable::builtin()))
    }

    pub fn palette(&self) -> &CropPalette {
        &self.palette
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn dirty_len(&self) -> usize {
        self.dirty.len()
    }

    pub fn cell(&self, x: i32, z: i32) -> Option<FieldCell> {
        let (key, i) = tile_key(x, z);
        let tile = self.tiles.get(&key)?;
        unpack(tile.meta[i], tile.ground[i])
    }

    pub fn cover(&self, x: i32, z: i32) -> Option<Cover> {
        self.cell(x, z).map(|c| c.cover)
    }

    /// Register a field column. Growing columns are recorded but not stamped,
    /// so the stock crop look stays until harvest. Existing columns are kept.
    pub fn register_column(&mut self, x: i32, z: i32, crop: CropKind, cover: Cover) {
        let (key, i) = tile_key(x, z);
        let tile = self.tiles.entry(key).or_insert_with(Tile::new);
        if tile.meta[i] == 0 {
            tile.meta[i] = pack(crop, cover);
            tile.ground[i] = NO_GROUND;
            self.len += 1;
        }
    }

    pub fn assign_crop(&mut self, x: i32, z: i32, crop: CropKind) {
        let (key, i) = tile_key(x, z);
        if let Some(tile) = self.tiles.get_mut(&key)
            && tile.meta[i] != 0
        {
            tile.meta[i] = (tile.meta[i] & !7) | (crop as u8 & 7);
            tile.touched = true;
            return;
        }
        self.register_column(x, z, crop, Cover::Growing);
    }

    /// Discover field columns from a built world. Does not stamp or rewrite
    /// stock voxels.
    ///
    /// A column is a field when it holds a crop cube, or when its solid top
    /// is field soil (bare soil between plants takes the crop most common in
    /// its 16 × 16 tile). Furrow columns (plain dirt at soil height inside a
    /// mostly-field tile) join too, so tools work the whole field. Bricks
    /// whose palette holds no crop or field-soil id are skipped without
    /// reading their cells, so the scan touches only field bricks.
    pub fn scan_world(&mut self, world: &BrickMap) -> ScanStats {
        self.scan_bricks(world, world.iter_bricks())
    }

    /// [`scan_world`](Self::scan_world) over the bricks at `positions` only
    /// (a freshly built open-world chunk). Bricks a 16 × 16 tile shares
    /// with a neighbouring chunk are fine: existing columns win.
    pub fn scan_positions(&mut self, world: &BrickMap, positions: &[BrickPos]) -> ScanStats {
        self.scan_bricks(
            world,
            positions
                .iter()
                .filter_map(|&p| world.brick(p).map(|b| (p, b))),
        )
    }

    fn scan_bricks<'a>(
        &mut self,
        world: &BrickMap,
        bricks: impl Iterator<Item = (BrickPos, &'a voxel_bricks::Brick)>,
    ) -> ScanStats {
        let scan = prescan_bricks(&self.palette, bricks);
        self.settle_prescan(world, scan)
    }

    /// Classifier for [`ScanClassifier::prescan`] on worker threads.
    pub fn scan_classifier(&self) -> ScanClassifier {
        ScanClassifier {
            palette: self.palette.clone(),
        }
    }

    /// Pass 2 of a scan: registers the tiles of `scan` (whose bricks are
    /// now in `world`) like [`scan_positions`](Self::scan_positions) would
    /// for the same bricks. Existing columns win.
    pub fn settle_prescan(&mut self, world: &BrickMap, scan: FieldPrescan) -> ScanStats {
        let FieldPrescan {
            tiles: scratch,
            bricks,
        } = scan;
        let mut stats = ScanStats { bricks, columns: 0 };
        // Pass 2: settle each tile into the overlay (existing columns win).
        let dirt = self.palette.dirt;
        for (key, tile) in scratch {
            let dst = self.tiles.entry(key).or_insert_with(Tile::new);
            let added = settle_tile(dirt, world, key, &tile, dst);
            if tile_is_empty(dst) {
                self.tiles.remove(&key);
            }
            self.len += added;
            stats.columns += added;
        }
        stats
    }

    /// Registers tiles settled off the simulation thread
    /// ([`ScanClassifier::settle`]). `exact` says the world's columns held
    /// nothing besides the bricks the tiles were settled against; when it is
    /// false, or a tile is already registered, the scan is settled against
    /// `world` here instead ([`settle_prescan`](Self::settle_prescan)).
    pub fn adopt_settled(
        &mut self,
        world: &BrickMap,
        settled: FieldSettled,
        exact: bool,
    ) -> ScanStats {
        let FieldSettled { scan, tiles } = settled;
        if !exact || tiles.iter().any(|(key, _, _)| self.tiles.contains_key(key)) {
            return self.settle_prescan(world, scan);
        }
        let mut stats = ScanStats {
            bricks: scan.bricks,
            columns: 0,
        };
        for (key, tile, added) in tiles {
            self.tiles.insert(key, tile);
            self.len += added;
            stats.columns += added;
        }
        stats
    }

    /// Harvest every registered growing column. Cheap: marks dirty; stamp is budgeted.
    pub fn harvest_all_growing(&mut self) -> usize {
        let keys: Vec<(i32, i32)> = self
            .iter_cells()
            .filter(|(_, c)| c.cover == Cover::Growing)
            .map(|(k, _)| k)
            .collect();
        let n = keys.len();
        for key in keys {
            self.harvest_column(key.0, key.1);
        }
        n
    }

    pub fn harvest_column(&mut self, x: i32, z: i32) -> bool {
        match self.cover(x, z) {
            Some(Cover::Growing) => {
                // Stage is only valid while the column is still growing.
                let kind = self
                    .cell(x, z)
                    .map(|c| crate::residue::residue_kind_for(c.crop))
                    .unwrap_or(crate::residue::ResidueKind::Straw);
                let amount = self
                    .crop_status(x, z)
                    .map(|s| crate::residue::residue_amount_for(Some(&s.state)))
                    .unwrap_or(3);
                if !self.set_cover(x, z, Cover::Harvested) {
                    return false;
                }
                self.deposit_residue(x, z, kind, amount);
                self.note_mown(x, z);
                true
            }
            _ => false,
        }
    }

    pub fn set_cover(&mut self, x: i32, z: i32, cover: Cover) -> bool {
        let (key, i) = tile_key(x, z);
        let Some(tile) = self.tiles.get_mut(&key) else {
            return false;
        };
        let m = tile.meta[i];
        if m == 0 || (m >> 3) & 7 == cover as u8 {
            return false;
        }
        tile.meta[i] = (m & (7 | FERTILIZED | ROWS_ALONG_X)) | ((cover as u8) << 3);
        tile.touched = true;
        self.dirty.push_back((x, z));
        self.queue_fill_around(key);
        self.queue_trim(key);
        true
    }

    /// Sets the cover written by a driven tool, with the row direction of
    /// that pass. Returns true when the column changed.
    pub fn set_worked(&mut self, x: i32, z: i32, cover: Cover, rows_along_x: bool) -> bool {
        let (key, i) = tile_key(x, z);
        let Some(tile) = self.tiles.get_mut(&key) else {
            return false;
        };
        let m = tile.meta[i];
        if m == 0 || (m >> 3) & 7 == cover as u8 {
            return false;
        }
        let dir = if rows_along_x { ROWS_ALONG_X } else { 0 };
        tile.meta[i] = (m & (7 | FERTILIZED)) | dir | ((cover as u8) << 3);
        tile.touched = true;
        self.dirty.push_back((x, z));
        self.queue_fill_around(key);
        self.queue_trim(key);
        true
    }

    /// Marks a column fertilized. Returns true when it was not already.
    pub fn fertilize(&mut self, x: i32, z: i32) -> bool {
        let (key, i) = tile_key(x, z);
        let Some(tile) = self.tiles.get_mut(&key) else {
            return false;
        };
        let m = tile.meta[i];
        if m == 0 || m & FERTILIZED != 0 {
            return false;
        }
        tile.meta[i] = m | FERTILIZED;
        tile.touched = true;
        self.dirty.push_back((x, z));
        true
    }

    /// Registered columns that are fertilized.
    pub fn count_fertilized(&self) -> usize {
        self.tiles
            .values()
            .map(|t| t.meta.iter().filter(|&&m| m & FERTILIZED != 0).count())
            .sum()
    }

    pub(crate) fn set_ground(&mut self, x: i32, z: i32, y: i32) {
        let (key, i) = tile_key(x, z);
        if let Some(tile) = self.tiles.get_mut(&key) {
            tile.ground[i] = if y == i32::MIN {
                NO_GROUND
            } else {
                y.clamp(i16::MIN as i32 + 1, i16::MAX as i32) as i16
            };
        }
    }

    /// Queues the tile `key` and its 8 neighbours for a hollow fill.
    ///
    /// The stock map leaves tall crops hollow under their heads deep inside
    /// a field (rays skip the empty bricks). Once a column nearby is worked
    /// or harvested that interior faces the open, so every standing-crop
    /// column within one tile (16–32 cubes) gets its full stalk back first.
    pub(crate) fn queue_fill_around(&mut self, key: (i32, i32)) {
        if self.last_fill_tile == Some(key) {
            return;
        }
        self.last_fill_tile = Some(key);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let k = (key.0 + dx, key.1 + dz);
                if self.tiles.contains_key(&k) && self.filled.insert(k) {
                    self.fill_queue.push_back(k);
                }
            }
        }
    }

    /// Marks the tiles round worked ground for [`FieldMap::trim_tall`].
    fn queue_trim(&mut self, key: (i32, i32)) {
        for dz in -1..=1 {
            for dx in -1..=1 {
                self.growth.trim.insert((key.0 + dx, key.1 + dz));
            }
        }
    }

    /// Sets what seeding passes sow from now on (`None` keeps each
    /// column's own crop).
    pub fn set_seed_crop(&mut self, crop: Option<CropKind>) {
        self.seed = crop;
    }

    pub fn seed_crop(&self) -> Option<CropKind> {
        self.seed
    }

    /// Tiles waiting for a hollow fill.
    pub fn fill_pending(&self) -> usize {
        self.fill_queue.len()
    }

    /// Fills the hollow stalks of every standing-crop column in tile `key`.
    /// Returns the cubes written.
    fn fill_tile(&mut self, world: &mut BrickMap, key: (i32, i32)) -> usize {
        let Some(tile) = self.tiles.get(&key) else {
            return 0;
        };
        self.growth.hollowed.remove(&key);
        self.growth.detailed.remove(&key);
        let meta = tile.meta;
        let mut written = 0;
        let mut tall = false;
        for (i, &m) in meta.iter().enumerate().take(TILE_COLS) {
            if m == 0 || (m >> 3) & 7 != Cover::Growing as u8 {
                continue;
            }
            let x = key.0 * TILE + i as i32 % TILE;
            let z = key.1 * TILE + i as i32 / TILE;
            if CropKind::from_u8(m & 7).is_some_and(|c| is_tall_crop(c.map_crop())) {
                tall = true;
                continue;
            }
            written += crate::stamp::fill_hollow_stalk(world, &self.palette, x, z);
        }
        if tall {
            self.trim_tall(world, key);
        }
        written
    }

    /// Stamp up to `budget.max_columns` dirty field columns into `world`.
    ///
    /// Pending hollow fills run first (at least one tile per call, more for
    /// bigger budgets), so a freshly worked edge never shows the empty
    /// interior of the crop beside it.
    pub fn stamp_budgeted(&mut self, world: &mut BrickMap, budget: StampBudget) -> StampStats {
        use voxel_prof::{Probe, scope};
        let fill_tiles = (budget.max_columns / 64).max(1);
        let timer = (!self.fill_queue.is_empty()).then(|| scope(Probe::FieldLoad));
        for _ in 0..fill_tiles {
            let Some(key) = self.fill_queue.pop_front() else {
                break;
            };
            self.fill_tile(world, key);
        }
        drop(timer);
        let timer = (!self.dirty.is_empty()).then(|| scope(Probe::FieldStamp));
        let mut stamped = 0;
        while stamped < budget.max_columns {
            let Some((x, z)) = self.dirty.pop_front() else {
                break;
            };
            let Some(cell) = self.cell(x, z) else {
                continue;
            };
            if cell.cover == Cover::Growing {
                if self.growth.regrown.remove(&(x, z)) {
                    self.stamp_regrown(world, x, z, cell.rows_along_x);
                    stamped += 1;
                }
                continue;
            }
            let ground = stamp_column(world, &self.palette, x, z, cell);
            self.set_ground(x, z, ground);
            crate::stamp::stamp_residue_slab(
                world,
                x,
                z,
                ground,
                self.residue(x, z),
                self.residue_visible,
            );
            stamped += 1;
        }
        // Growth stages: whole tiles, at least one per call so a big stage
        // change (a time skip) keeps moving without hitching a frame.
        let growth_tiles = (budget.max_columns / 512).max(1);
        drop(timer);
        let timer = (self.growth_pending() > 0).then(|| scope(Probe::FieldGrowth));
        stamped += self.stamp_growth_tiles(world, growth_tiles);
        stamped += self.stamp_near_growth(world);
        // Two tiles a call keeps overhang clean-up off the frame time.
        for _ in 0..2 {
            let Some(key) = self.growth.trim.pop_first() else {
                break;
            };
            self.trim_tall(world, key);
        }
        self.update_stem_detail(world);
        drop(timer);
        // Play restamps a few residue bricks per tick. A full drain (load,
        // capture) passes a large column budget and clears the queue.
        let residue_bricks = if budget.max_columns >= 4096 {
            usize::MAX
        } else {
            4
        };
        let _timer = scope(Probe::FieldResidue);
        let _ = self.stamp_residue_budget(world, residue_bricks);
        StampStats {
            stamped,
            remaining: self.dirty.len() + self.growth_pending(),
        }
    }

    /// Stamp every dirty column. For load / capture, not the per-frame path.
    pub fn stamp_all(&mut self, world: &mut BrickMap) -> StampStats {
        let mut total = 0;
        loop {
            let stats = self.stamp_budgeted(world, StampBudget { max_columns: 4096 });
            total += stats.stamped;
            let fills = !self.fill_queue.is_empty();
            if (stats.remaining == 0 || stats.stamped == 0)
                && !fills
                && self.growth_pending() == 0
                && self.residue_dirty.is_empty()
            {
                return StampStats {
                    stamped: total,
                    remaining: stats.remaining,
                };
            }
        }
    }

    pub fn count_cover(&self, cover: Cover) -> usize {
        let want = cover as u8;
        self.tiles
            .values()
            .map(|t| {
                t.meta
                    .iter()
                    .filter(|&&m| m != 0 && (m >> 3) & 7 == want)
                    .count()
            })
            .sum()
    }

    /// True when every registered column has `cover`. Empty maps return false.
    pub fn all_worked(&self, cover: Cover) -> bool {
        self.len > 0 && self.count_cover(cover) == self.len
    }

    /// Restamp residue slabs for at most `max_bricks` bricks. Residue-only
    /// edits are coalesced per brick so a paint stroke does not rewrite the
    /// whole field in one frame. Returns columns stamped.
    pub fn stamp_residue_budget(&mut self, world: &mut BrickMap, max_bricks: usize) -> usize {
        let started = std::time::Instant::now();
        self.residue_bricks.clear();
        let mut stamped = 0;
        let mut kept = VecDeque::new();
        while let Some((x, z)) = self.residue_dirty.pop_front() {
            let brick = (x.div_euclid(8), 0, z.div_euclid(8));
            let known = self.residue_bricks.contains(&brick);
            if !known && self.residue_bricks.len() >= max_bricks {
                kept.push_back((x, z));
                continue;
            }
            if !known {
                self.residue_bricks.push(brick);
            }
            let Some(cell) = self.cell(x, z) else {
                continue;
            };
            if cell.cover == Cover::Growing {
                continue;
            }
            let ground = if cell.ground_y == i32::MIN {
                world.max_solid_y(x, z).unwrap_or(i32::MIN)
            } else {
                cell.ground_y
            };
            if ground == i32::MIN {
                continue;
            }
            crate::stamp::stamp_residue_slab(
                world,
                x,
                z,
                ground,
                self.residue(x, z),
                self.residue_visible,
            );
            stamped += 1;
        }
        self.residue_dirty = kept;
        self.last_residue_ms = started.elapsed().as_secs_f32() * 1000.0;
        stamped
    }

    /// Residue bricks queued for the next restamp (coalesced).
    pub fn residue_bricks_queued(&self) -> usize {
        let mut bricks = Vec::new();
        for &(x, z) in &self.residue_dirty {
            let b = (x.div_euclid(8), z.div_euclid(8));
            if !bricks.contains(&b) {
                bricks.push(b);
            }
        }
        bricks.len()
    }

    /// Generation of the residue plane. Changes when any residue byte changes.
    pub fn residue_generation(&self) -> u64 {
        self.residue_gen
    }

    /// Tiles that currently hold any residue byte. A full rebuild happens
    /// only when the cache is empty (load, or the first request). Later
    /// residue edits patch the cached tile.
    pub fn residue_tiles(&self) -> ResidueTiles {
        let mut cache = self
            .residue_tiles_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cache) = cache.as_ref()
            && cache.generation == self.residue_gen
        {
            return std::sync::Arc::clone(&cache.tiles);
        }
        let mut tiles = Vec::new();
        let mut index = HashMap::new();
        for (&key, tile) in &self.tiles {
            if tile.residue.iter().any(|&b| b != 0) {
                index.insert(key, tiles.len());
                tiles.push((key, tile.residue));
            }
        }
        let tiles = std::sync::Arc::new(tiles);
        *cache = Some(ResidueTileCache {
            generation: self.residue_gen,
            tiles: std::sync::Arc::clone(&tiles),
            index,
        });
        tiles
    }

    pub(crate) fn bump_residue_generation(&mut self) {
        self.residue_gen = self.residue_gen.wrapping_add(1);
    }

    /// Drop the tile snapshot after a bulk residue load. The next
    /// [`Self::residue_tiles`] rebuilds it once.
    pub(crate) fn invalidate_residue_tiles(&mut self) {
        self.bump_residue_generation();
        self.residue_tiles_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }

    /// Patch one tile in the live snapshot (a tile no longer loaded counts
    /// as no residue, so it leaves the snapshot). No-op when nothing has
    /// asked for the snapshot yet; the next request rebuilds from the tiles.
    pub(crate) fn sync_residue_tile(&mut self, key: (i32, i32)) {
        let residue = self
            .tiles
            .get(&key)
            .map_or([0u8; TILE_COLS], |tile| tile.residue);
        let any = residue.iter().any(|&b| b != 0);
        let mut cache = self
            .residue_tiles_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(cache) = cache.as_mut() else {
            return;
        };
        let tiles = std::sync::Arc::make_mut(&mut cache.tiles);
        match cache.index.get(&key).copied() {
            Some(i) if any => tiles[i].1 = residue,
            Some(i) => {
                tiles.swap_remove(i);
                cache.index.remove(&key);
                if i < tiles.len() {
                    cache.index.insert(tiles[i].0, i);
                }
            }
            None if any => {
                cache.index.insert(key, tiles.len());
                tiles.push((key, residue));
            }
            None => {}
        }
        cache.generation = self.residue_gen;
    }

    /// Snapshot of residue bytes for the resident skip grid.
    /// `origin` and `size` are brick coordinates (`ColumnSkipGrid`).
    /// Returns one byte per cube column, row-major in X then Z, packed
    /// later by the renderer. Hidden residue uploads as zeros.
    pub fn residue_plane(
        &self,
        origin_bx: i32,
        origin_bz: i32,
        size_x: u32,
        size_z: u32,
    ) -> Vec<u8> {
        let cols_x = size_x as usize * 8;
        let cols_z = size_z as usize * 8;
        let mut out = vec![0u8; cols_x * cols_z];
        if !self.residue_visible || cols_x == 0 {
            return out;
        }
        let x0 = origin_bx * 8;
        let z0 = origin_bz * 8;
        for (&(tx, tz), tile) in &self.tiles {
            let bx = tx * TILE;
            let bz = tz * TILE;
            if bx + TILE <= x0
                || bz + TILE <= z0
                || bx >= x0 + cols_x as i32
                || bz >= z0 + cols_z as i32
            {
                continue;
            }
            for i in 0..TILE_COLS {
                let byte = tile.residue[i];
                if byte == 0 || tile.meta[i] == 0 {
                    continue;
                }
                let x = bx + i as i32 % TILE;
                let z = bz + i as i32 / TILE;
                let cx = x - x0;
                let cz = z - z0;
                if cx < 0 || cz < 0 || cx >= cols_x as i32 || cz >= cols_z as i32 {
                    continue;
                }
                out[cx as usize + cz as usize * cols_x] = byte;
            }
        }
        out
    }

    pub fn iter_cells(&self) -> impl Iterator<Item = ((i32, i32), FieldCell)> + '_ {
        self.tiles.iter().flat_map(|(&(tx, tz), tile)| {
            (0..TILE_COLS).filter_map(move |i| {
                let cell = unpack(tile.meta[i], tile.ground[i])?;
                let x = tx * TILE + i as i32 % TILE;
                let z = tz * TILE + i as i32 / TILE;
                Some(((x, z), cell))
            })
        })
    }
}

/// Deterministic 0..1 hash for residue / uneven plough.
pub fn hash01(x: i32, z: i32, salt: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (z as u32).wrapping_mul(0x85EB_CA6B)
        ^ salt.wrapping_mul(0xC2B2_AE35);
    n ^= n >> 16;
    n = n.wrapping_mul(0x7FEB_352D);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846C_A68B);
    n ^= n >> 16;
    (n as f32) / (u32::MAX as f32)
}

pub fn surface_id(palette: &CropPalette, cover: Cover) -> BlockId {
    match cover {
        Cover::Growing | Cover::Harvested => palette.soil_tilled,
        Cover::Ploughed => palette.soil_ploughed,
        Cover::Harrowed => palette.soil_harrowed,
        Cover::Mud => palette.soil_mud,
        Cover::Sown => palette.soil_sown,
        Cover::Collected => palette.soil_tilled,
    }
}

/// Pass 1 of a field scan, split out so it can run on worker threads for
/// bricks not yet in the world ([`ScanClassifier::prescan`]).
#[derive(Clone)]
pub struct ScanClassifier {
    palette: CropPalette,
}

impl ScanClassifier {
    /// Per column of `bricks`, the crop seen (if any) and the highest soil
    /// cube. Every brick of a 16 × 16 tile must be in one prescan for the
    /// result to match a scan of the same bricks.
    pub fn prescan<'a>(
        &self,
        bricks: impl IntoIterator<Item = (BrickPos, &'a voxel_bricks::Brick)>,
    ) -> FieldPrescan {
        prescan_bricks(&self.palette, bricks.into_iter())
    }
}

/// Tiles seen by [`ScanClassifier::prescan`], waiting for
/// [`FieldMap::settle_prescan`].
#[derive(Default)]
pub struct FieldPrescan {
    tiles: Vec<((i32, i32), Box<Tile>)>,
    bricks: usize,
}

impl FieldPrescan {
    /// True when no brick held a crop or field soil (settling does nothing).
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
}

/// A prescan settled off the simulation thread against a chunk-local
/// world ([`ScanClassifier::settle`]), for [`FieldMap::adopt_settled`].
#[derive(Default)]
pub struct FieldSettled {
    scan: FieldPrescan,
    /// Non-empty settled tiles and the columns each registers.
    tiles: Vec<((i32, i32), Box<Tile>, usize)>,
}

impl FieldSettled {
    /// True when the prescan saw no field (adopting does nothing).
    pub fn is_empty(&self) -> bool {
        self.scan.is_empty()
    }
}

impl ScanClassifier {
    /// Pass 2 of a scan against `world` (a chunk-local map holding the
    /// prescanned bricks), off the simulation thread.
    pub fn settle(&self, world: &BrickMap, scan: FieldPrescan) -> FieldSettled {
        let dirt = self.palette.dirt;
        let mut tiles = Vec::new();
        for (key, tile) in &scan.tiles {
            let mut dst = Tile::new();
            let added = settle_tile(dirt, world, *key, tile, &mut dst);
            if !tile_is_empty(&dst) {
                tiles.push((*key, dst, added));
            }
        }
        FieldSettled { scan, tiles }
    }
}

fn tile_is_empty(tile: &Tile) -> bool {
    let mut i = 0;
    while i < TILE_COLS {
        if tile.meta[i] != 0 {
            return false;
        }
        i += 1;
    }
    true
}

/// Settles one prescanned tile into `dst` (existing columns win). Returns
/// the columns added. Plain index loops: this runs for every field tile
/// streamed in and the crate builds unoptimised in dev.
fn settle_tile(
    dirt: BlockId,
    world: &BrickMap,
    key: (i32, i32),
    tile: &Tile,
    dst: &mut Tile,
) -> usize {
    let mut votes = [0u32; 8];
    let mut i = 0;
    while i < TILE_COLS {
        votes[(tile.meta[i] & 7) as usize] += 1;
        i += 1;
    }
    // The most voted crop (the last of equals, as `max_by_key`).
    let mut best = 1;
    let mut k = 2;
    while k < 8 {
        if votes[k] >= votes[best] {
            best = k;
        }
        k += 1;
    }
    let majority = if votes[best] > 0 {
        CropKind::from_u8(best as u8).unwrap_or(CropKind::Wheat)
    } else {
        CropKind::Wheat
    };
    let (x0, z0) = (key.0 * TILE, key.1 * TILE);
    let mut added = 0;
    let mut field = [false; TILE_COLS];
    let mut fields = 0;
    let mut soil_top = [NO_GROUND; TILE_COLS];
    let mut i = 0;
    while i < TILE_COLS {
        let m = tile.meta[i];
        let crop = if m & 7 != 0 {
            CropKind::from_u8(m & 7)
        } else {
            None
        };
        let is_field = if crop.is_some() {
            true
        } else if m & SEEN_SOIL != 0 {
            // Bare soil counts only when it is the solid top (not
            // under a shed floor, trunk or other solid).
            let (x, z) = (x0 + i as i32 % TILE, z0 + i as i32 / TILE);
            world.max_solid_y(x, z) == Some(i32::from(tile.ground[i]))
        } else {
            false
        };
        if is_field {
            field[i] = true;
            fields += 1;
            if m & SEEN_SOIL != 0 {
                soil_top[i] = tile.ground[i];
            }
            if dst.meta[i] == 0 {
                dst.meta[i] = pack(crop.unwrap_or(majority), Cover::Growing);
                dst.ground[i] = NO_GROUND;
                added += 1;
            }
        }
        i += 1;
    }
    // Furrows: plain dirt at soil height between field columns.
    if fields * 2 >= TILE_COLS && dirt != 0 {
        let mut i = 0;
        while i < TILE_COLS {
            let ci = i;
            i += 1;
            if field[ci] || dst.meta[ci] != 0 {
                continue;
            }
            let (lx, lz) = (ci as i32 % TILE, ci as i32 / TILE);
            // First soil among the x-1, x+1, z-1, z+1 neighbours.
            let mut soil = NO_GROUND;
            if lx > 0 {
                soil = soil_top[ci - 1];
            }
            if soil == NO_GROUND && lx + 1 < TILE {
                soil = soil_top[ci + 1];
            }
            if soil == NO_GROUND && lz > 0 {
                soil = soil_top[ci - TILE as usize];
            }
            if soil == NO_GROUND && lz + 1 < TILE {
                soil = soil_top[ci + TILE as usize];
            }
            if soil == NO_GROUND {
                continue;
            }
            let (x, z) = (x0 + lx, z0 + lz);
            let Some(top) = world.max_solid_y(x, z) else {
                continue;
            };
            if (top - i32::from(soil)).abs() <= 1 && world.get(VoxelPos::new(x, top, z)) == dirt {
                dst.meta[ci] = pack(majority, Cover::Growing);
                dst.ground[ci] = NO_GROUND;
                added += 1;
            }
        }
    }
    added
}

fn prescan_bricks<'a>(
    palette: &CropPalette,
    bricks: impl Iterator<Item = (BrickPos, &'a voxel_bricks::Brick)>,
) -> FieldPrescan {
    let lut = palette.lookup();
    let mut bricks_seen = 0usize;
    let mut scratch: HashMap<(i32, i32), Box<Tile>> = HashMap::new();
    let mut cells = [0u8; BRICK_VOXELS];
    let mut kinds = [0u8; 16];
    for (bpos, brick) in bricks {
        bricks_seen += 1;
        // Classify the brick's ids once: 0 = neither, 1..=7 crop kind,
        // SEEN_SOIL = field soil.
        let any = if let Some(id) = brick.constant_id() {
            kinds[0] = lut.class(id);
            cells.fill(0);
            kinds[0] != 0
        } else if let Some(idx) = brick.cells_u8() {
            let palette = brick.palette();
            let mut any = false;
            for (k, &id) in kinds.iter_mut().zip(palette) {
                *k = lut.class(id);
                any |= *k != 0;
            }
            if any {
                cells.copy_from_slice(idx);
            }
            any
        } else {
            // Raw bricks (palette overflow) are rare: classify per cell.
            let raw = brick.cells_u16().expect("raw brick");
            let mut any = false;
            for (c, &id) in cells.iter_mut().zip(raw.iter()) {
                *c = lut.class(id);
                any |= *c != 0;
            }
            any
        };
        if !any {
            continue;
        }
        let raw = brick.cells_u16().is_some();
        let min = bpos.min_voxel();
        // A brick (8 × 8 columns) always sits inside one 16 × 16 tile.
        let (key, base) = tile_key(min.x, min.z);
        let tile = scratch.entry(key).or_insert_with(Tile::new);
        for lz in 0..8 {
            for lx in 0..8 {
                let mut crop = 0u8;
                let mut soil_y = None;
                for ly in 0..8 {
                    let index =
                        voxel_bricks::voxel_index_in_brick([lx as u32, ly as u32, lz as u32]);
                    let class = if raw {
                        cells[index]
                    } else {
                        kinds[cells[index] as usize & 15]
                    };
                    if class == SEEN_SOIL {
                        soil_y = Some(min.y + ly);
                    } else if class != 0 {
                        crop = class;
                    }
                }
                let i = base + (lx + TILE * lz) as usize;
                if crop != 0 {
                    tile.meta[i] = (tile.meta[i] & SEEN_SOIL) | crop;
                }
                if let Some(y) = soil_y {
                    tile.meta[i] |= SEEN_SOIL;
                    let y = y.clamp(i16::MIN as i32 + 1, i16::MAX as i32) as i16;
                    tile.ground[i] = tile.ground[i].max(y);
                }
            }
        }
    }

    FieldPrescan {
        tiles: scratch.into_iter().collect(),
        bricks: bricks_seen,
    }
}
