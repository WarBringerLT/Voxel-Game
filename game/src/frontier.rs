//! Live open-world generation round the player.
//!
//! The designed farm is built once and cached; everything outside it is
//! generated here in [`FRONTIER_CHUNK`] squares on worker threads from the
//! save's seed ([`FrontierLayout`]), inserted into the brick world under a
//! per-tick time budget (straight into the GPU streamer's window), and
//! dropped again once the player is far away. Field work done in a chunk
//! survives the drop (`FieldMap::evict_region` keeps changed tiles).
//!
//! The workers do every step that does not need the live world: sorting a
//! chunk's bricks by field tile and brick column, each column's Y range,
//! and the field scan's per-brick pass. The simulation thread then inserts
//! whole columns tile by tile (nearest chunk first) and stops when its
//! slice of the tick is used up, resuming next tick, so a chunk of
//! 20–40 k bricks no longer lands in one tick. Drops are sliced the same way,
//! column by column, with each column's Y range taken from the streamer.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use voxel_bricks::{BRICK_SIZE, Brick, BrickMap, BrickPos};
use voxel_field::{CropKind, FIELD_TILE, FieldMap, FieldSettled, GrowthNow, ScanClassifier};
use voxel_march::BrickStreamer;
use voxel_time::GameClock;
use voxel_walkable_map::{
    FRONTIER_CHUNK, FrontierLayout, build_frontier_chunk, frontier_chunk_rects, start_stage,
};

/// Chunks whose centre is this close to the focus are built (cubes, ≈ 110 m:
/// about as far as the GPU window reaches at farm brick density).
pub const LOAD_RADIUS: f32 = 4300.0;
/// Chunks farther than this are dropped (cubes, ≈ 140 m).
pub const DROP_RADIUS: f32 = 5600.0;
/// Half size (brick columns) of the GPU streamer's moving column grid.
pub const STREAM_GRID_HALF: i32 = 1300;
/// Seconds of travel the build focus leads the player by.
const LEAD_SECONDS: f32 = 2.5;
/// Below this speed (m/s) chunks are built in a plain circle round the player.
const DIRECTED_SPEED_MS: f32 = 3.0;
/// While moving, a chunk to the side counts `1 + bias` times as far for
/// building, and one behind `1 + 2 × bias` (so land ahead comes first and
/// little is built behind).
const LOAD_BIAS: f32 = 0.5;
/// Same for dropping, milder than [`LOAD_BIAS`] so circling a field does not
/// drop and rebuild the same chunks: behind the player chunks go at ~95 m.
const DROP_BIAS: f32 = 0.25;
/// Bricks inserted per sim tick at most (the GPU upload follows at its own
/// budget).
const INSERT_BRICKS_PER_TICK: usize = 12_000;
/// Sim-thread time per tick for inserting finished chunks. A chunk costs
/// ~13 ms to insert and ~9 ms to drop (release, `chunk_costs`), and driving
/// at 40–50 km/h cycles 9–12 chunks a second: ~4 ms of work per tick, so the
/// base slices cover it without catch-up (records are built off this thread
/// now, which freed the room).
const INSERT_TIME_PER_TICK: Duration = Duration::from_micros(3_000);
/// Sim-thread time per tick for dropping far chunks.
const DROP_TIME_PER_TICK: Duration = Duration::from_micros(1_500);
/// Most the insert / drop slices stretch (×) while work piles up (finished
/// chunks waiting, far chunks not yet dropped), so a fast drive degrades to
/// a few more milliseconds per tick instead of land arriving ever later.
const CATCH_UP_MAX: f32 = 1.5;
/// Brick headroom round a column's known Y range when it is dropped
/// (stamped residue or tool edits not yet seen by the streamer).
const DROP_HEADROOM: (i32, i32) = (1, 2);

type ChunkKey = (i32, i32);

/// One brick column of a built chunk: `bx`, `bz`, brick Y range and its
/// bricks (Y order).
type BuiltColumn = (i32, i32, i32, i32, Vec<(BrickPos, Brick)>);

/// A built chunk laid out for resumable insertion (done on the worker).
struct BuiltChunk {
    key: ChunkKey,
    /// Brick columns ordered by field tile.
    columns: Vec<BuiltColumn>,
    /// Field tiles (16 × 16 cubes, 2 × 2 brick columns) in column order:
    /// the tile's column count and its fields, settled against the chunk's
    /// own bricks.
    tiles: Vec<(u32, FieldSettled)>,
    next_tile: usize,
    next_column: usize,
}

impl BuiltChunk {
    fn done(&self) -> bool {
        self.next_tile >= self.tiles.len()
    }
}

/// Sorts and groups a chunk's bricks (worker thread). With a `classifier`
/// the field scan runs here too, per tile, against a map of the chunk's own
/// bricks (`None` when fields are scanned later).
fn prepare_chunk(
    key: ChunkKey,
    mut bricks: Vec<(BrickPos, Brick)>,
    classifier: Option<&ScanClassifier>,
) -> BuiltChunk {
    let tile_of = |p: &BrickPos| (p.z >> 1, p.x >> 1);
    bricks.sort_unstable_by_key(|(p, _)| (tile_of(p), p.z, p.x, p.y));
    // Tiles and their column counts, with each tile's prescan.
    let mut tiles: Vec<(u32, FieldSettled)> = Vec::new();
    let mut prescans = Vec::new();
    let mut runs: Vec<usize> = Vec::new();
    let mut local: Option<BrickMap> = None;
    let mut i = 0;
    while i < bricks.len() {
        let tile = tile_of(&bricks[i].0);
        let start = i;
        let mut tile_columns = 0u32;
        while i < bricks.len() && tile_of(&bricks[i].0) == tile {
            let (x, z) = (bricks[i].0.x, bricks[i].0.z);
            let from = i;
            while i < bricks.len() && bricks[i].0.x == x && bricks[i].0.z == z {
                i += 1;
            }
            runs.push(i - from);
            tile_columns += 1;
        }
        let scan = classifier
            .map(|c| c.prescan(bricks[start..i].iter().map(|(p, b)| (*p, b))))
            .unwrap_or_default();
        if !scan.is_empty() {
            // Field tile: its bricks go into the chunk-local map the
            // second pass reads heights from.
            let map = local.get_or_insert_with(|| {
                BrickMap::with_solid(voxel_walkable_map::walkable_solid_table())
            });
            let mut from = start;
            for &n in &runs[runs.len() - tile_columns as usize..] {
                map.insert_column_bricks(bricks[from..from + n].to_vec());
                from += n;
            }
        }
        prescans.push((tile_columns, scan));
    }
    for (n, scan) in prescans {
        let settled = match (classifier, &local) {
            (Some(c), Some(map)) if !scan.is_empty() => c.settle(map, scan),
            _ => FieldSettled::default(),
        };
        tiles.push((n, settled));
    }
    let mut columns: Vec<BuiltColumn> = Vec::with_capacity(runs.len());
    let mut rest = bricks.into_iter();
    for n in runs {
        let column: Vec<(BrickPos, Brick)> = rest.by_ref().take(n).collect();
        let (first, last) = (column[0].0, column[n - 1].0);
        columns.push((first.x, first.z, first.y, last.y, column));
    }
    BuiltChunk {
        key,
        columns,
        tiles,
        next_tile: 0,
        next_column: 0,
    }
}

/// A far chunk being dropped: its field tiles a strip at a time, then its
/// bricks column by column.
struct Dropping {
    key: ChunkKey,
    /// Strips (one field tile high) of the chunk's frontier part still to
    /// evict from the field overlay.
    strips: Vec<[i32; 4]>,
    columns: Vec<(i32, i32)>,
    next: usize,
}

/// Per-tick limits for the insert and drop slices.
#[derive(Clone, Copy)]
struct TickLimits {
    insert_time: Option<Duration>,
    insert_bricks: usize,
    drop_time: Option<Duration>,
    drop_columns: usize,
}

impl TickLimits {
    const GAME: Self = Self {
        insert_time: Some(INSERT_TIME_PER_TICK),
        insert_bricks: INSERT_BRICKS_PER_TICK,
        drop_time: Some(DROP_TIME_PER_TICK),
        drop_columns: usize::MAX,
    };
}

struct Inner {
    layout: Arc<FrontierLayout>,
    jobs: Sender<ChunkKey>,
    done: Receiver<BuiltChunk>,
    in_flight: HashSet<ChunkKey>,
    ready: Vec<BuiltChunk>,
    /// The chunk being inserted (partly in the world).
    inserting: Option<BuiltChunk>,
    /// The chunk being dropped (partly gone from the world).
    dropping: Option<Dropping>,
    loaded: HashSet<ChunkKey>,
    workers: usize,
    /// Growth "new game" moment for stock sowings of fresh chunks.
    stock_start: GrowthNow,
    /// Build / drop radii (cubes): [`LOAD_RADIUS`], [`DROP_RADIUS`] (tests
    /// shrink them to keep memory small).
    load_radius: f32,
    drop_radius: f32,
    /// Running totals (tests / tuning).
    stats: FrontierStats,
}

/// Running totals of the open-world streaming work.
#[derive(Debug, Default, Clone, Copy)]
struct FrontierStats {
    chunks_in: usize,
    chunks_out: usize,
    bricks_in: usize,
    insert_time: Duration,
    drop_time: Duration,
}

/// Shared handle (the play state is `Clone`).
#[derive(Clone)]
pub struct FrontierStream {
    inner: Arc<Mutex<Inner>>,
}

/// Generation stage (0 seedling … 3 ripe) the layout gave the frontier
/// field under `(x, z)`, for stock growth.
pub fn stock_stage(layout: &FrontierLayout, x: i32, z: i32, crop: CropKind) -> Option<u32> {
    let field = layout.field_at(x, z)?;
    Some(start_stage(crop.map_crop(), field.stage).index())
}

fn chunk_centre(key: ChunkKey) -> [f32; 2] {
    let h = FRONTIER_CHUNK as f32 * 0.5;
    [
        (key.0 * FRONTIER_CHUNK) as f32 + h,
        (key.1 * FRONTIER_CHUNK) as f32 + h,
    ]
}

/// Where chunks matter: round the player, stretched along the direction of
/// travel while moving (see [`LOAD_BIAS`]).
#[derive(Debug, Clone, Copy)]
struct Focus {
    here: [f32; 2],
    /// Unit direction of travel, `None` when (nearly) standing still.
    dir: Option<[f32; 2]>,
    /// How far ahead chunks count as nearer (cubes).
    lead: f32,
}

impl Focus {
    fn new(here: [f32; 2], velocity: [f32; 2]) -> Self {
        let speed = velocity[0].hypot(velocity[1]);
        if speed * voxel_bricks::VOXEL_SIZE_M < DIRECTED_SPEED_MS {
            return Self::still(here);
        }
        Self {
            here,
            dir: Some([velocity[0] / speed, velocity[1] / speed]),
            lead: speed * LEAD_SECONDS,
        }
    }

    fn still(here: [f32; 2]) -> Self {
        Self {
            here,
            dir: None,
            lead: 0.0,
        }
    }

    /// Distance used to pick chunks to build and insert.
    fn load_cost(&self, key: ChunkKey) -> f32 {
        self.cost(key, LOAD_BIAS)
    }

    /// Distance compared with the drop radius.
    fn drop_cost(&self, key: ChunkKey) -> f32 {
        self.cost(key, DROP_BIAS)
    }

    fn cost(&self, key: ChunkKey, bias: f32) -> f32 {
        let d = chunk_distance(key, self.here);
        let Some(dir) = self.dir else {
            return d;
        };
        if d < 1.0 {
            return 0.0;
        }
        let c = chunk_centre(key);
        let cos = ((c[0] - self.here[0]) * dir[0] + (c[1] - self.here[1]) * dir[1]) / d;
        (d * (1.0 + bias * (1.0 - cos)) - self.lead * cos.max(0.0)).max(0.0)
    }
}

/// Drops `garbage` on a background thread: freeing a dropped chunk's
/// bricks (one heap block each) took milliseconds of the sim tick.
fn free_later<T: Send + 'static>(garbage: Vec<T>) {
    type Garbage = Box<dyn Send>;
    static FREE: std::sync::OnceLock<Option<std::sync::Mutex<std::sync::mpsc::Sender<Garbage>>>> =
        std::sync::OnceLock::new();
    if garbage.is_empty() {
        return;
    }
    let tx = FREE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Garbage>();
        std::thread::Builder::new()
            .name("vx-frontier-free".into())
            .spawn(move || rx.into_iter().for_each(drop))
            .ok()
            .map(|_| std::sync::Mutex::new(tx))
    });
    let garbage: Garbage = Box::new(garbage);
    if let Some(tx) = tx
        && let Ok(tx) = tx.lock()
    {
        let _ = tx.send(garbage);
    }
}

fn chunk_distance(key: ChunkKey, here: [f32; 2]) -> f32 {
    let c = chunk_centre(key);
    (c[0] - here[0]).hypot(c[1] - here[1])
}

fn chunks_within(focus: [f32; 2], radius: f32) -> Vec<(f32, ChunkKey)> {
    let r = (radius / FRONTIER_CHUNK as f32).ceil() as i32 + 1;
    let cx = (focus[0] / FRONTIER_CHUNK as f32).floor() as i32;
    let cz = (focus[1] / FRONTIER_CHUNK as f32).floor() as i32;
    let mut out = Vec::new();
    for dz in -r..=r {
        for dx in -r..=r {
            let key = (cx + dx, cz + dz);
            let d = chunk_distance(key, focus);
            if d <= radius && !frontier_chunk_rects(key.0, key.1).is_empty() {
                out.push((d, key));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Brick columns of chunk `key`'s frontier part.
fn chunk_columns(key: ChunkKey) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for r in frontier_chunk_rects(key.0, key.1) {
        for bz in r[1].div_euclid(BRICK_SIZE)..r[3].div_euclid(BRICK_SIZE) {
            for bx in r[0].div_euclid(BRICK_SIZE)..r[2].div_euclid(BRICK_SIZE) {
                out.push((bx, bz));
            }
        }
    }
    out
}

/// Out of time (checked between work units).
fn spent(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

impl Inner {
    /// Inserts finished chunks, nearest first, until the slice is used up.
    /// Whole field tiles go in at a time (their field scan settles with
    /// them); a chunk's stock growth and saved work are applied once its
    /// last tile is in.
    fn insert_step(
        &mut self,
        world: &mut BrickMap,
        fields: &mut FieldMap,
        streamer: &mut BrickStreamer,
        focus: Focus,
        limits: TickLimits,
    ) {
        let started = Instant::now();
        let deadline = limits.insert_time.map(|t| started + t);
        let mut budget = limits.insert_bricks;
        let mut spans: Vec<(i32, i32, i32, i32, u32)> = Vec::new();
        'chunks: while budget > 0 && !spent(deadline) {
            if self.inserting.is_none() {
                // Nearest ready chunk, ahead first (stale ones are discarded).
                let dropping = self.dropping.as_ref().map(|d| d.key);
                let drop_radius = self.drop_radius;
                let loaded = &self.loaded;
                let (keep, stale): (Vec<_>, Vec<_>) =
                    std::mem::take(&mut self.ready).into_iter().partition(|c| {
                        !loaded.contains(&c.key) && focus.drop_cost(c.key) <= drop_radius
                    });
                self.ready = keep;
                // Freeing tens of thousands of bricks costs milliseconds.
                free_later(stale);
                let next = self
                    .ready
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| Some(c.key) != dropping)
                    .min_by(|a, b| {
                        focus
                            .load_cost(a.1.key)
                            .total_cmp(&focus.load_cost(b.1.key))
                    })
                    .map(|(i, _)| i);
                let Some(i) = next else {
                    break;
                };
                self.inserting = Some(self.ready.swap_remove(i));
            }
            let Some(chunk) = self.inserting.as_mut() else {
                break;
            };
            while !chunk.done() {
                if budget == 0 || spent(deadline) {
                    break 'chunks;
                }
                let tile = chunk.next_tile;
                let n_cols = chunk.tiles[tile].0 as usize;
                let cols = chunk.next_column..chunk.next_column + n_cols;
                let settled = std::mem::take(&mut chunk.tiles[tile].1);
                // The fields were settled against the chunk's own bricks:
                // exact unless the world already held something here.
                let mut exact = settled.is_empty()
                    || cols
                        .clone()
                        .all(|c| !world.column_has_solids(chunk.columns[c].0, chunk.columns[c].1));
                for c in cols {
                    let (bx, bz, lo, hi, ref mut bricks) = chunk.columns[c];
                    let n = bricks.len();
                    let added = world.insert_column_bricks(std::mem::take(bricks));
                    exact &= added as usize == n;
                    spans.push((bx, bz, lo, hi, added));
                    budget = budget.saturating_sub(n);
                    self.stats.bricks_in += n;
                }
                if !settled.is_empty() {
                    // The tile's columns are in: register its fields, their
                    // stock growth and any saved work (tiles never straddle
                    // chunks, so this matches doing the whole chunk).
                    fields.adopt_settled(world, settled, exact);
                    let (bx, bz) = (
                        chunk.columns[chunk.next_column].0,
                        chunk.columns[chunk.next_column].1,
                    );
                    let t = FIELD_TILE;
                    let rect = [[
                        (bx >> 1) * t,
                        (bz >> 1) * t,
                        (bx >> 1) * t + t,
                        (bz >> 1) * t + t,
                    ]];
                    let layout = &self.layout;
                    fields.seed_stock_growth_in(&rect, self.stock_start, |x, z, crop| {
                        stock_stage(layout, x, z, crop)
                    });
                    fields.apply_pending_in(&rect);
                }
                chunk.next_column += n_cols;
                chunk.next_tile += 1;
            }
            let key = chunk.key;
            self.inserting = None;
            self.loaded.insert(key);
            self.stats.chunks_in += 1;
        }
        // Straight to the GPU window (not through the small edit budget).
        if !spans.is_empty() {
            streamer.add_columns(spans);
        }
        self.stats.insert_time += started.elapsed();
    }

    /// Drops far chunks column by column until the slice is used up.
    fn drop_step(
        &mut self,
        world: &mut BrickMap,
        fields: &mut FieldMap,
        streamer: &mut BrickStreamer,
        focus: Focus,
        limits: TickLimits,
    ) {
        let started = Instant::now();
        let deadline = limits.drop_time.map(|t| started + t);
        let mut budget = limits.drop_columns;
        let mut removed = Vec::new();
        let mut freed = Vec::new();
        while budget > 0 && !spent(deadline) {
            if self.dropping.is_none() {
                let drop_radius = self.drop_radius;
                let far = self
                    .loaded
                    .iter()
                    .map(|&k| (focus.drop_cost(k), k))
                    .filter(|(d, _)| *d > drop_radius)
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, key)) = far else {
                    break;
                };
                self.loaded.remove(&key);
                let mut strips = Vec::new();
                for r in frontier_chunk_rects(key.0, key.1) {
                    let mut z = r[1];
                    while z < r[3] {
                        let z1 = ((z.div_euclid(FIELD_TILE) + 1) * FIELD_TILE).min(r[3]);
                        strips.push([r[0], z, r[2], z1]);
                        z = z1;
                    }
                }
                self.dropping = Some(Dropping {
                    key,
                    strips,
                    columns: chunk_columns(key),
                    next: 0,
                });
            }
            let Some(drop) = self.dropping.as_mut() else {
                break;
            };
            // Field tiles go first (their saved work is kept as pending).
            while let Some(strip) = drop.strips.pop() {
                fields.evict_region(&[strip]);
                if spent(deadline) {
                    break;
                }
            }
            while drop.strips.is_empty() && drop.next < drop.columns.len() && budget > 0 {
                // Spot-check the clock every few columns (each is ~µs).
                if drop.next % 16 == 0 && spent(deadline) {
                    break;
                }
                let (bx, bz) = drop.columns[drop.next];
                drop.next += 1;
                budget -= 1;
                if let Some((lo, hi)) = streamer.column_span(bx, bz) {
                    world.remove_column_bricks(
                        bx,
                        bz,
                        lo - DROP_HEADROOM.0,
                        hi + DROP_HEADROOM.1,
                        &mut removed,
                        &mut freed,
                    );
                    streamer.forget_column(bx, bz);
                }
            }
            if drop.strips.is_empty() && drop.next >= drop.columns.len() {
                self.dropping = None;
                self.stats.chunks_out += 1;
            }
        }
        if !removed.is_empty() {
            streamer.drop_bricks(&removed);
        }
        free_later(freed);
        self.stats.drop_time += started.elapsed();
    }
}

impl FrontierStream {
    /// Starts the worker threads for `layout`.
    pub fn new(layout: Arc<FrontierLayout>) -> Self {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .saturating_sub(2)
            .clamp(1, 6);
        let classifier = FieldMap::from_builtin().scan_classifier();
        let (job_tx, job_rx) = channel::<ChunkKey>();
        let (done_tx, done_rx) = channel::<BuiltChunk>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for i in 0..workers {
            let (rx, tx, layout) = (Arc::clone(&job_rx), done_tx.clone(), Arc::clone(&layout));
            let classifier = classifier.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("vx-frontier-{i}"))
                .spawn(move || {
                    loop {
                        let job = match rx.lock() {
                            Ok(rx) => rx.recv(),
                            Err(_) => break,
                        };
                        let Ok(key) = job else {
                            break;
                        };
                        let bricks = build_frontier_chunk(&layout, key.0, key.1);
                        let built = prepare_chunk(key, bricks, Some(&classifier));
                        if tx.send(built).is_err() {
                            break;
                        }
                    }
                });
            if let Err(error) = spawned {
                log::warn!("frontier worker {i}: {error}");
            }
        }
        Self {
            inner: Arc::new(Mutex::new(Inner {
                layout,
                jobs: job_tx,
                done: done_rx,
                in_flight: HashSet::new(),
                ready: Vec::new(),
                inserting: None,
                dropping: None,
                loaded: HashSet::new(),
                workers,
                stock_start: GrowthNow::from_clock(&GameClock::default()),
                load_radius: LOAD_RADIUS,
                drop_radius: DROP_RADIUS,
                stats: FrontierStats::default(),
            })),
        }
    }

    pub fn layout(&self) -> Arc<FrontierLayout> {
        Arc::clone(&self.lock().layout)
    }

    /// Overrides the build / drop radii (headless tests).
    #[cfg(test)]
    fn set_radii(&self, load: f32, drop: f32) {
        let mut inner = self.lock();
        inner.load_radius = load;
        inner.drop_radius = drop;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Loading screen: builds every chunk within `radius` of `centre` on
    /// all cores and inserts it (fields are scanned afterwards with the
    /// rest of the world). Returns the chunks built.
    pub fn pregenerate(
        &self,
        world: &mut BrickMap,
        centre: [f32; 2],
        radius: f32,
        progress: &dyn Fn(f32),
    ) -> usize {
        let layout = self.layout();
        let keys: Vec<ChunkKey> = chunks_within(centre, radius)
            .into_iter()
            .map(|(_, k)| k)
            .collect();
        let total = keys.len().max(1);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let (tx, rx) = channel::<BuiltChunk>();
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(1, 16);
        let mut done = 0usize;
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let (tx, next, keys, layout) = (tx.clone(), &next, &keys, &layout);
                scope.spawn(move || {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&key) = keys.get(i) else {
                            break;
                        };
                        let bricks = build_frontier_chunk(layout, key.0, key.1);
                        if tx.send(prepare_chunk(key, bricks, None)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            let mut inner = self.lock();
            for chunk in rx {
                for (_, _, _, _, bricks) in chunk.columns {
                    world.insert_column_bricks(bricks);
                }
                inner.loaded.insert(chunk.key);
                done += 1;
                progress(done as f32 / total as f32);
            }
        });
        // Room for the land streamed in while driving (the ring ahead, and
        // chunks behind not yet dropped), so the brick and column-height
        // tables do not grow, and rehash ~10⁶ entries in one tick, in play.
        world.reserve(world.brick_count());
        world.reserve_columns(world.brick_count() / 2);
        done
    }

    /// One sim tick: queue chunks near the focus (leading along `velocity`,
    /// cubes per second), insert finished ones and drop far ones under
    /// per-tick time slices (resuming next tick). New chunks' fields are
    /// registered, given stock growth and any saved work. Call right after
    /// `UploadQueue::enqueue_dirty`: the bricks go to the GPU through
    /// `streamer`, and the dirty marks left in `world` afterwards are
    /// dropped.
    pub fn tick(
        &self,
        world: &mut BrickMap,
        fields: &mut FieldMap,
        streamer: &mut BrickStreamer,
        pos: [f32; 3],
        velocity: [f32; 2],
    ) {
        self.tick_with(world, fields, streamer, pos, velocity, TickLimits::GAME);
    }

    fn tick_with(
        &self,
        world: &mut BrickMap,
        fields: &mut FieldMap,
        streamer: &mut BrickStreamer,
        pos: [f32; 3],
        velocity: [f32; 2],
        limits: TickLimits,
    ) {
        let mut inner = self.lock();
        let focus = Focus::new([pos[0], pos[2]], velocity);
        while let Ok(built) = inner.done.try_recv() {
            inner.in_flight.remove(&built.key);
            inner.ready.push(built);
        }

        // Stretch the slices while behind: +12.5% per waiting chunk.
        let stretch = |backlog: usize| (1.0 + backlog as f32 * 0.125).min(CATCH_UP_MAX);
        let waiting = inner.ready.len() + usize::from(inner.inserting.is_some());
        let drop_radius = inner.drop_radius;
        let far = inner
            .loaded
            .iter()
            .filter(|&&k| focus.drop_cost(k) > drop_radius)
            .count()
            + usize::from(inner.dropping.is_some());
        let limits = TickLimits {
            insert_time: limits.insert_time.map(|t| t.mul_f32(stretch(waiting))),
            drop_time: limits.drop_time.map(|t| t.mul_f32(stretch(far))),
            ..limits
        };
        // Drops first (they free memory and GPU room), then inserts.
        inner.drop_step(world, fields, streamer, focus, limits);
        inner.insert_step(world, fields, streamer, focus, limits);
        // Inserts and drops went to the streamer directly; the caller ran
        // `enqueue_dirty` just before, so every dirty mark now is ours.
        if world.dirty_count() > 0 {
            let _ = world.drain_dirty();
        }

        // Queue the nearest missing chunks, a few per worker.
        let room = (inner.workers * 2).saturating_sub(inner.in_flight.len());
        if room == 0 {
            return;
        }
        let mut busy: HashSet<ChunkKey> = inner.ready.iter().map(|c| c.key).collect();
        busy.extend(inner.inserting.as_ref().map(|c| c.key));
        busy.extend(inner.dropping.as_ref().map(|d| d.key));
        // Ahead of a moving player first; little to the sides and behind.
        let load_radius = inner.load_radius;
        let mut wanted: Vec<(f32, ChunkKey)> = chunks_within(focus.here, load_radius + focus.lead)
            .into_iter()
            .map(|(_, k)| (focus.load_cost(k), k))
            .filter(|&(cost, _)| cost <= load_radius)
            .collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sent = 0;
        for (_, key) in wanted {
            if sent >= room {
                break;
            }
            if inner.loaded.contains(&key) || inner.in_flight.contains(&key) || busy.contains(&key)
            {
                continue;
            }
            if inner.jobs.send(key).is_err() {
                break;
            }
            inner.in_flight.insert(key);
            sent += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use voxel_march::UploadQueue;

    fn stats(label: &str, mut v: Vec<f64>) {
        if v.is_empty() {
            return;
        }
        let n = v.len();
        let mean = v.iter().sum::<f64>() / n as f64;
        let over4 = v.iter().filter(|&&t| t > 4.0).count();
        let over8 = v.iter().filter(|&&t| t > 8.0).count();
        v.sort_by(f64::total_cmp);
        let p = |q: f64| v[((n as f64 * q) as usize).min(n - 1)];
        println!(
            "{label:>10}: n {n} max {:.2} p99 {:.2} p95 {:.2} mean {:.3} ms, >4ms {over4}, >8ms {over8}",
            v[n - 1],
            p(0.99),
            p(0.95),
            mean
        );
    }

    #[test]
    fn moving_focus_prefers_land_ahead_and_frees_land_behind() {
        let c = FRONTIER_CHUNK as f32;
        // Driving +X at ~11 m/s (40 km/h).
        let v = 11.0 / voxel_bricks::VOXEL_SIZE_M;
        let here = [0.5 * c, 0.5 * c];
        let moving = Focus::new(here, [v, 0.0]);
        let still = Focus::new(here, [0.0, 0.0]);
        let ahead = (6, 0);
        let side = (0, 6);
        let behind = (-6, 0);
        // Standing still: a plain circle.
        assert_eq!(still.load_cost(ahead), still.load_cost(behind));
        // Moving: ahead < side < behind, for building and for dropping.
        assert!(moving.load_cost(ahead) < moving.load_cost(side));
        assert!(moving.load_cost(side) < moving.load_cost(behind));
        assert!(moving.load_cost(ahead) < still.load_cost(ahead));
        assert!(moving.drop_cost(behind) > still.drop_cost(behind));
        // A chunk loaded while standing still is not dropped just because
        // the player drives off sideways (no churn when circling a field).
        for key in chunks_within(here, LOAD_RADIUS) {
            let key = key.1;
            let (dx, _) = (key.0 as f32 * c + 0.5 * c - here[0], 0.0);
            if dx >= 0.0 {
                assert!(moving.drop_cost(key) <= DROP_RADIUS, "{key:?}");
            }
        }
        // Slow creeping stays a circle.
        let creep = Focus::new(here, [1.0 / voxel_bricks::VOXEL_SIZE_M, 0.0]);
        assert!(creep.dir.is_none());
    }

    const SEED: u64 = 0x5eed_f00d_1234_5678;

    /// Chunks south-west of the farm, one touching its edge (pre-existing
    /// bricks there exercise the merge path).
    fn test_keys() -> Vec<ChunkKey> {
        let mut keys = vec![(11, -8), (11, -9), (12, -8)];
        for dz in 0..2 {
            for dx in 0..2 {
                keys.push((-88 + dx, -49 + dz));
            }
        }
        keys
    }

    /// A world with a few bricks where the test chunks will land.
    fn seeded_world() -> BrickMap {
        let mut world = BrickMap::with_solid(voxel_walkable_map::walkable_solid_table());
        let x = 11 * FRONTIER_CHUNK + 400;
        let z = -8 * FRONTIER_CHUNK + 30;
        for (x, z) in [
            (x, z),
            (-88 * FRONTIER_CHUNK + 100, -49 * FRONTIER_CHUNK + 200),
        ] {
            world
                .fill(
                    voxel_bricks::VoxelBox::new(
                        voxel_bricks::VoxelPos::new(x, -40, z),
                        voxel_bricks::VoxelPos::new(x + 40, 120, z + 40),
                    ),
                    7,
                )
                .unwrap();
        }
        let _ = world.drain_dirty();
        world
    }

    fn built(layout: &FrontierLayout, classifier: &ScanClassifier) -> Vec<BuiltChunk> {
        test_keys()
            .into_iter()
            .map(|k| prepare_chunk(k, build_frontier_chunk(layout, k.0, k.1), Some(classifier)))
            .collect()
    }

    fn snapshot(world: &BrickMap) -> Vec<(BrickPos, Vec<u16>)> {
        let mut v: Vec<_> = world
            .iter_bricks()
            .map(|(p, b)| {
                (
                    p,
                    (0..voxel_bricks::BRICK_VOXELS).map(|i| b.get(i)).collect(),
                )
            })
            .collect();
        v.sort_by_key(|(p, _)| (p.x, p.y, p.z));
        v
    }

    fn heights(world: &BrickMap) -> Vec<(i32, i32, i32)> {
        let mut v: Vec<_> = world
            .height_map()
            .iter()
            .map(|(c, y)| (c.x, c.z, y))
            .collect();
        v.sort_unstable();
        v
    }

    fn field_summary(fields: &FieldMap) -> Vec<String> {
        let mut v: Vec<String> = fields
            .tile_summaries()
            .iter()
            .map(|t| format!("{t:?}"))
            .collect();
        v.sort();
        v
    }

    /// Runs insert steps with `limits` until every chunk is in. Returns the
    /// ticks taken.
    fn insert_all(
        frontier: &FrontierStream,
        world: &mut BrickMap,
        fields: &mut FieldMap,
        streamer: &mut BrickStreamer,
        chunks: Vec<BuiltChunk>,
        limits: TickLimits,
    ) -> usize {
        let mut inner = frontier.lock();
        // Every test chunk counts as near.
        inner.drop_radius = f32::MAX;
        inner.ready = chunks;
        let mut ticks = 0;
        while !inner.ready.is_empty() || inner.inserting.is_some() {
            inner.insert_step(world, fields, streamer, Focus::still([0.0, 0.0]), limits);
            ticks += 1;
            assert!(ticks < 100_000);
        }
        ticks
    }

    fn limits(insert_bricks: usize, drop_columns: usize) -> TickLimits {
        TickLimits {
            insert_time: None,
            insert_bricks,
            drop_time: None,
            drop_columns,
        }
    }

    #[test]
    fn resumable_insert_and_drop_match_whole_chunks() {
        let layout = Arc::new(FrontierLayout::new(SEED, 100));
        let classifier = FieldMap::from_builtin().scan_classifier();
        let make = || {
            let world = seeded_world();
            let streamer = {
                let mut s = BrickStreamer::new(&world, [0.0, 0.0, 0.0], 50_000_000);
                s.follow_focus(STREAM_GRID_HALF);
                s
            };
            (world, FieldMap::from_builtin(), streamer)
        };

        // Reference: the old whole-chunk path.
        let (mut w_ref, mut f_ref, _) = make();
        for k in test_keys() {
            let bricks = build_frontier_chunk(&layout, k.0, k.1);
            let mut positions = Vec::new();
            for (pos, brick) in bricks {
                positions.push(pos);
                match w_ref.brick(pos) {
                    Some(old) => {
                        let mut cells = [voxel_bricks::AIR; voxel_bricks::BRICK_VOXELS];
                        for (i, c) in cells.iter_mut().enumerate() {
                            let new = brick.get(i);
                            *c = if new != voxel_bricks::AIR {
                                new
                            } else {
                                old.get(i)
                            };
                        }
                        w_ref.insert_brick_cells(pos, &cells);
                    }
                    None => w_ref.insert_brick(pos, brick),
                }
            }
            let rects = frontier_chunk_rects(k.0, k.1);
            f_ref.scan_positions(&w_ref, &positions);
            let start = GrowthNow::from_clock(&GameClock::default());
            f_ref
                .seed_stock_growth_in(&rects, start, |x, z, crop| stock_stage(&layout, x, z, crop));
            f_ref.apply_pending_in(&rects);
        }

        // Whole chunks per tick vs a few hundred bricks per tick.
        let whole = FrontierStream::new(Arc::clone(&layout));
        let (mut w_a, mut f_a, mut s_a) = make();
        let ticks_a = insert_all(
            &whole,
            &mut w_a,
            &mut f_a,
            &mut s_a,
            built(&layout, &classifier),
            limits(usize::MAX, usize::MAX),
        );
        let sliced = FrontierStream::new(Arc::clone(&layout));
        let (mut w_b, mut f_b, mut s_b) = make();
        let ticks_b = insert_all(
            &sliced,
            &mut w_b,
            &mut f_b,
            &mut s_b,
            built(&layout, &classifier),
            limits(300, 40),
        );
        assert_eq!(ticks_a, 1);
        assert!(ticks_b > 50, "sliced insert took {ticks_b} ticks");

        let snap = snapshot(&w_ref);
        assert!(snap.len() > 20_000, "only {} bricks", snap.len());
        assert!(
            snap == snapshot(&w_a) && snap == snapshot(&w_b),
            "bricks differ"
        );
        assert_eq!(heights(&w_ref), heights(&w_a));
        assert_eq!(heights(&w_ref), heights(&w_b));
        let fields = field_summary(&f_ref);
        assert!(!fields.is_empty(), "test chunks hold no fields");
        assert_eq!(fields, field_summary(&f_a));
        assert_eq!(fields, field_summary(&f_b));
        assert_eq!(f_ref.len(), f_b.len());
        // Streamer: same columns, ranges and window.
        for (bx, bz) in test_keys().into_iter().flat_map(chunk_columns) {
            assert_eq!(s_a.column_span(bx, bz), s_b.column_span(bx, bz));
        }
        assert_eq!(s_a.window_positions(&w_a), s_b.window_positions(&w_b));
        let fresh = BrickStreamer::new(&w_b, [0.0, 0.0, 0.0], 50_000_000);
        assert_eq!(fresh.window_bricks(), w_b.brick_count(), "exact counts");
        let mut follow = fresh.clone();
        follow.follow_focus(STREAM_GRID_HALF);
        follow.update([3_000.0, 0.0, 0.0]);
        s_b.update([3_000.0, 0.0, 0.0]);
        assert_eq!(s_b.window_bricks(), follow.window_bricks());

        // Drop everything: far away, sliced vs whole.
        let far = [1.0e6, 0.0];
        let reference_left = {
            // Old drop: probe each column over the chunk's Y range.
            let mut w = w_ref.clone();
            for k in test_keys() {
                let ys: Vec<i32> = w_a
                    .iter_bricks()
                    .filter(|(p, _)| {
                        let (cx, cz) = (
                            (p.x * BRICK_SIZE).div_euclid(FRONTIER_CHUNK),
                            (p.z * BRICK_SIZE).div_euclid(FRONTIER_CHUNK),
                        );
                        (cx, cz) == k
                    })
                    .map(|(p, _)| p.y)
                    .collect();
                let (lo, hi) = (
                    ys.iter().min().copied().unwrap_or(0),
                    ys.iter().max().copied().unwrap_or(0),
                );
                for (bx, bz) in chunk_columns(k) {
                    for by in lo - 1..=hi + 2 {
                        let pos = BrickPos::new(bx, by, bz);
                        if w.brick(pos).is_some() {
                            w.insert_brick_cells(
                                pos,
                                &[voxel_bricks::AIR; voxel_bricks::BRICK_VOXELS],
                            );
                        }
                    }
                }
            }
            w
        };
        for (frontier, w, f, s, lim) in [
            (&whole, &mut w_a, &mut f_a, &mut s_a, limits(0, usize::MAX)),
            (&sliced, &mut w_b, &mut f_b, &mut s_b, limits(0, 50)),
        ] {
            let mut inner = frontier.lock();
            inner.drop_radius = DROP_RADIUS;
            let mut ticks = 0;
            while !inner.loaded.is_empty() || inner.dropping.is_some() {
                inner.drop_step(w, f, s, Focus::still(far), lim);
                ticks += 1;
            }
            assert!(ticks >= 1);
            assert_eq!(
                snapshot(w),
                snapshot(&reference_left),
                "bricks left after the drop"
            );
            assert_eq!(heights(w), heights(&reference_left));
            assert_eq!(f.len(), 0, "fields evicted");
            let (_, removals) = s.pending();
            assert!(removals > 20_000, "drops queued for the GPU: {removals}");
            for (bx, bz) in test_keys().into_iter().flat_map(chunk_columns) {
                assert_eq!(s.column_span(bx, bz), None);
            }
        }
        // Only the seeded bricks outside the chunks' frontier part remain.
        assert!(w_a.brick_count() < 200, "{} bricks left", w_a.brick_count());
    }

    /// Per-chunk sim-side costs of the field chunks of [`test_keys`].
    /// `cargo test -p voxel_game chunk_costs -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn chunk_costs() {
        let layout = Arc::new(FrontierLayout::new(SEED, 100));
        let classifier = FieldMap::from_builtin().scan_classifier();
        let t = Instant::now();
        let raw: Vec<_> = test_keys()
            .into_iter()
            .map(|k| (k, build_frontier_chunk(&layout, k.0, k.1)))
            .collect();
        let gen_t = t.elapsed();
        let t = Instant::now();
        let chunks: Vec<BuiltChunk> = raw
            .into_iter()
            .map(|(k, c)| prepare_chunk(k, c, Some(&classifier)))
            .collect();
        let prep_t = t.elapsed();
        let mut world = BrickMap::with_solid(voxel_walkable_map::walkable_solid_table());
        world.reserve(200_000);
        let mut fields = FieldMap::from_builtin();
        let (mut ins, mut set, mut bricks) = (Duration::ZERO, Duration::ZERO, 0);
        for mut c in chunks {
            let t = Instant::now();
            for col in &mut c.columns {
                bricks += col.4.len();
                world.insert_column_bricks(std::mem::take(&mut col.4));
            }
            ins += t.elapsed();
            let t = Instant::now();
            for tile in &mut c.tiles {
                fields.adopt_settled(&world, std::mem::take(&mut tile.1), true);
            }
            set += t.elapsed();
        }
        let mut removed = Vec::new();
        let t = Instant::now();
        for k in test_keys() {
            for (bx, bz) in chunk_columns(k) {
                world.remove_column_bricks(bx, bz, -1, 8, &mut removed, &mut Vec::new());
            }
        }
        let n = test_keys().len() as u32;
        println!(
            "worker: generate {:?}/chunk, prepare {:?}/chunk",
            gen_t / n,
            prep_t / n
        );
        println!(
            "{bricks} bricks: insert {:?}/chunk, settle {:?}/chunk, remove {:?}/chunk ({} bricks)",
            ins / n,
            set / n,
            t.elapsed() / n,
            removed.len()
        );
    }

    /// Headless drive through the open world at 50 km/h, ticking the sim's
    /// streaming sequence like `session.rs` and timing each tick.
    /// `cargo test -p voxel_game drive_harness -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn drive_harness() {
        let km: f32 = std::env::var("DRIVE_KM")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1.0);
        let layout = Arc::new(FrontierLayout::new(0x5eed_f00d_1234_5678, 100));
        let frontier = FrontierStream::new(Arc::clone(&layout));
        // Half the radii (a quarter of the bricks) keeps RSS near 1 GB; the
        // per-chunk and per-re-lay costs are unchanged.
        let scale = 0.5;
        // Same drop margin as the game (the lead reaches past the load ring).
        frontier.set_radii(
            LOAD_RADIUS * scale,
            LOAD_RADIUS * scale + DROP_RADIUS - LOAD_RADIUS,
        );
        let mut world = BrickMap::with_solid(voxel_walkable_map::walkable_solid_table());
        let start = [-45_000.0f32, 40.0, -25_000.0];
        let t = Instant::now();
        let chunks = frontier.pregenerate(
            &mut world,
            [start[0], start[2]],
            LOAD_RADIUS * scale,
            &|_| {},
        );
        let _ = world.drain_dirty();
        println!(
            "pregenerated {chunks} chunks, {} bricks, {} MB payload in {:.1?}",
            world.brick_count(),
            world.payload_bytes() >> 20,
            t.elapsed()
        );
        let mut fields = FieldMap::from_builtin();
        fields.scan_world(&world);
        let t = Instant::now();
        let mut streamer = BrickStreamer::new(&world, start, crate::loading::GPU_BRICK_WINDOW / 4);
        streamer.follow_focus(STREAM_GRID_HALF);
        let _ = streamer.window_positions(&world);
        println!("streamer built in {:.1?}", t.elapsed());
        let mut queue = UploadQueue::with_default_budget();
        // Like the game: copies here, records on the builder thread; the
        // receiver stands in for the render thread (applies at once).
        let (out, gpu) = voxel_march::upload_channel();
        let builder = voxel_march::UploadBuilder::new(out);
        let mut delivered = 0usize;
        let sync = std::env::var("DRIVE_SYNC").is_ok_and(|v| v == "1");

        let speed_m = 50.0 / 3.6;
        let v = speed_m / voxel_bricks::VOXEL_SIZE_M;
        let dt = 1.0 / 60.0;
        let ticks = (km * 1000.0 / speed_m / dt) as usize;
        let (mut total, mut upd, mut take, mut fr, mut filt) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let ms = |d: Duration| d.as_secs_f64() * 1e3;
        let mut feet = start;
        let wall = Instant::now();
        // Shortest stretch of loaded land seen ahead of the driver (m).
        let mut ahead_min = f32::MAX;
        let mut ahead_sum = 0.0f32;
        let mut ahead_n = 0u32;
        let reach = frontier.lock().load_radius;
        for tick in 0..ticks {
            feet[0] += v * dt;
            let lead = speed_m * 1.5 / voxel_bricks::VOXEL_SIZE_M;
            let focus = [feet[0] + lead, feet[1], feet[2]];
            let t0 = Instant::now();
            streamer.update(focus);
            let t1 = Instant::now();
            if sync {
                // Old path (A/B): records built on this thread.
                if let Some(batch) =
                    streamer.take_batch(&world, crate::loading::STREAM_BRICKS_PER_TICK)
                {
                    delivered += batch.updates.len();
                }
            } else if voxel_march::bricks_in_flight() < 4 * crate::loading::STREAM_BRICKS_PER_TICK
                && let Some(batch) =
                    streamer.take_batch_owned(&world, crate::loading::STREAM_BRICKS_PER_TICK)
            {
                builder.send_owned(batch);
            }
            let t2 = Instant::now();
            while let Ok(batch) = gpu.try_recv() {
                delivered += batch.updates.len();
                voxel_march::note_bricks_applied(batch.updates.len());
            }
            queue.enqueue_dirty(&mut world);
            frontier.tick(&mut world, &mut fields, &mut streamer, feet, [v, 0.0]);
            let t3 = Instant::now();
            builder.send(streamer.filter(queue.take_budgeted()));
            let t4 = Instant::now();
            total.push(ms(t4 - t0));
            upd.push(ms(t1 - t0));
            take.push(ms(t2 - t1));
            fr.push(ms(t3 - t2));
            filt.push(ms(t4 - t3));
            if tick > 600 && tick % 30 == 0 {
                let inner = frontier.lock();
                let c = FRONTIER_CHUNK as f32;
                let mut d = 0.0;
                while d < reach {
                    let key = (
                        ((feet[0] + d) / c).floor() as i32,
                        (feet[2] / c).floor() as i32,
                    );
                    if !inner.loaded.contains(&key)
                        && !frontier_chunk_rects(key.0, key.1).is_empty()
                    {
                        break;
                    }
                    d += 64.0;
                }
                let m = d * voxel_bricks::VOXEL_SIZE_M;
                ahead_min = ahead_min.min(m);
                ahead_sum += m;
                ahead_n += 1;
            }
            // Tick like the game: never wait on the workers, but keep ~60 Hz.
            let elapsed = t4 - t0;
            if elapsed < Duration::from_secs_f32(dt) {
                std::thread::sleep(Duration::from_secs_f32(dt) - elapsed);
            }
        }
        let inner = frontier.lock();
        println!(
            "land loaded ahead: min {ahead_min:.0} m, mean {:.0} m (reach {:.0} m)",
            ahead_sum / ahead_n.max(1) as f32,
            reach * voxel_bricks::VOXEL_SIZE_M
        );
        println!(
            "window updates delivered: {delivered} ({:.0}/s)",
            delivered as f64 / wall.elapsed().as_secs_f64()
        );
        println!(
            "drove {km} km in {ticks} ticks ({:.1?} wall); loaded {} chunks, ready {}, in flight {}, world {} bricks, pending {:?}",
            wall.elapsed(),
            inner.loaded.len(),
            inner.ready.len(),
            inner.in_flight.len(),
            world.brick_count(),
            streamer.pending()
        );
        println!(
            "stream stats: {:?}, table pages {}",
            inner.stats,
            streamer.table_pages()
        );
        drop(inner);
        stats("tick", total);
        stats("update", upd);
        stats("take", take);
        stats("frontier", fr);
        stats("filter", filt);
    }
}
