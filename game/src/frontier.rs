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
//!
//! Workers keep a compact copy of every chunk they build in a shared RAM
//! cache ([`cache`]) and serve repeat requests from it; idle workers
//! pregenerate chunks just outside the load area (ahead first) into it.
//! The load / drop radii are runtime values (the "View distance" setting).

mod cache;

use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub use cache::CacheStats;
use cache::{ChunkCache, Claim, decode_chunk, encode_chunk};

use voxel_bricks::{BRICK_SIZE, Brick, BrickMap, BrickPos, DirtyBrick};
use voxel_field::{CropKind, FIELD_TILE, FieldMap, FieldSettled, GrowthNow, ScanClassifier};
use voxel_march::{BrickStreamer, MAX_MACRO_GRID_SIDE};
use voxel_stream::{
    MACRO_BLOCK_BRICKS, MACRO_BLOCK_CUBES, MacroGridUpdate, MacroStats, MacroWindow,
};
use voxel_time::GameClock;
use voxel_walkable_map::{
    FRONTIER_CHUNK, FrontierLayout, build_frontier_chunk, frontier_chunk_rects, start_stage,
};

/// Chunks whose centre is this close to the focus are built (cubes, ≈ 110 m:
/// about as far as the GPU window reaches at farm brick density). The
/// "Normal" view distance; the live value comes from the settings.
pub const LOAD_RADIUS: f32 = 4300.0;
/// Chunks farther than this are dropped (cubes, ≈ 140 m; "Normal").
pub const DROP_RADIUS: f32 = 5600.0;
/// Half size (brick columns) of the GPU streamer's moving column grid
/// ("Normal").
pub const STREAM_GRID_HALF: i32 = 1300;
/// Idle workers pregenerate chunks whose load cost is up to this fraction
/// of the load radius beyond it (ahead first: the same direction-weighted
/// cost as building).
const PREFETCH_DEPTH: f32 = 0.5;
/// Ticks between prefetch plans (the list is rebuilt from the focus).
const PREFETCH_EVERY_TICKS: u32 = 15;
/// Most chunks one prefetch plan lists.
const PREFETCH_MAX: usize = 4096;
/// Chunk size assumed for prefetch room before any chunk is cached.
const PREFETCH_CHUNK_BYTES: usize = 2 << 20;
/// Fine-brick columns per frontier-chunk side (`FRONTIER_CHUNK` cubes /
/// `BRICK_SIZE`), and the macro blocks per chunk side that follow (a
/// chunk's span in the macro window, T2.2).
const CHUNK_BRICKS: i32 = FRONTIER_CHUNK / BRICK_SIZE;
const CHUNK_MACROS: i32 = CHUNK_BRICKS / MACRO_BLOCK_BRICKS;
/// Margin (macro blocks) added to the coarse word grid side beyond the
/// resident disc's diameter: covers the forward-lead reach (`LEAD_SECONDS`
/// × speed, ~22 blocks at tractor top speed) and eviction lag, so two
/// resident blocks never alias onto one toroidal slot. Aliasing beyond
/// this is counted (`MacroStats::aliases`), never fatal.
const MACRO_GRID_MARGIN_BLOCKS: usize = 16;

/// Side of the coarse macro word grid (T2.3) for a `drop_radius` in
/// cubes: the resident disc's diameter in macro blocks, rounded up to a
/// whole chunk span (8 blocks), plus [`MACRO_GRID_MARGIN_BLOCKS`], and
/// clamped to [`MAX_MACRO_GRID_SIDE`]. The disc stretches forward by the
/// lead (`drop_radius + lead` cubes) and shrinks behind (`drop_radius /
/// 1.5`), so the worst-case span `1.667 · drop_radius + lead` stays
/// below the diameter bound at every preset's top speed. Pinned by
/// `macro_grid_side_covers_every_preset`.
pub fn macro_grid_side(drop_radius: f32) -> usize {
    let diameter_blocks = (2.0 * drop_radius / MACRO_BLOCK_CUBES as f32).ceil() as usize;
    let span = MACRO_BLOCK_BRICKS as usize;
    let side = diameter_blocks.div_ceil(span) * span + MACRO_GRID_MARGIN_BLOCKS;
    side.min(MAX_MACRO_GRID_SIDE as usize)
}
/// Default cache cap when none is given (bytes).
pub const DEFAULT_CACHE_BYTES: usize = 1 << 30;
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
    jobs: Arc<Jobs>,
    /// Compact copies of generated chunks (shared with the workers).
    cache: Arc<ChunkCache>,
    /// Ticks until the next prefetch plan.
    prefetch_in: u32,
    done: Receiver<BuiltChunk>,
    in_flight: HashSet<ChunkKey>,
    ready: Vec<BuiltChunk>,
    /// The chunk being inserted (partly in the world).
    inserting: Option<BuiltChunk>,
    /// The chunk being dropped (partly gone from the world).
    dropping: Option<Dropping>,
    loaded: HashSet<ChunkKey>,
    /// Coarse macro summaries (T2.2): chunks mount their 8 × 8 block span
    /// as they insert and the span is evicted again when the chunk drops.
    macros: MacroWindow,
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

impl Drop for Inner {
    /// The last handle is gone: the workers finish their chunk and exit.
    fn drop(&mut self) {
        self.jobs.close();
    }
}

/// Work for the worker threads: real requests (sim) first, then prefetches
/// into the cache while at least one worker stays free for requests.
struct Jobs {
    state: Mutex<JobState>,
    wake: Condvar,
}

#[derive(Default)]
struct JobState {
    requests: VecDeque<ChunkKey>,
    /// Nearest (cheapest) first; replaced by each prefetch plan.
    prefetch: VecDeque<ChunkKey>,
    /// Workers building a prefetch now, and the most allowed at once.
    prefetching: usize,
    max_prefetch: usize,
    /// Highest `prefetching` seen (tests).
    peak_prefetching: usize,
    closed: bool,
}

enum Task {
    Request(ChunkKey),
    Prefetch(ChunkKey),
}

impl Jobs {
    fn new(workers: usize) -> Self {
        Self {
            state: Mutex::new(JobState {
                // One worker always stays free for real requests, so a
                // prefetch never delays one (none on a single worker).
                max_prefetch: workers.saturating_sub(1),
                ..JobState::default()
            }),
            wake: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Blocks for the next task; `None` once closed.
    fn next(&self) -> Option<Task> {
        let mut s = self.lock();
        loop {
            if s.closed {
                return None;
            }
            if let Some(key) = s.requests.pop_front() {
                return Some(Task::Request(key));
            }
            if s.prefetching < s.max_prefetch
                && let Some(key) = s.prefetch.pop_front()
            {
                s.prefetching += 1;
                s.peak_prefetching = s.peak_prefetching.max(s.prefetching);
                return Some(Task::Prefetch(key));
            }
            s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn request(&self, key: ChunkKey) {
        self.lock().requests.push_back(key);
        self.wake.notify_one();
    }

    fn set_prefetch(&self, keys: Vec<ChunkKey>) {
        let mut s = self.lock();
        let any = !keys.is_empty();
        s.prefetch = keys.into();
        drop(s);
        if any {
            self.wake.notify_all();
        }
    }

    fn prefetch_done(&self) {
        let mut s = self.lock();
        s.prefetching = s.prefetching.saturating_sub(1);
        drop(s);
        self.wake.notify_one();
    }

    fn max_prefetch(&self) -> usize {
        self.lock().max_prefetch
    }

    fn close(&self) {
        self.lock().closed = true;
        self.wake.notify_all();
    }
}

/// Ends a cache build claim even if generation panics (waiters would
/// otherwise wait forever).
struct BuildClaim<'a> {
    cache: &'a ChunkCache,
    key: ChunkKey,
    prefetched: bool,
    blob: Option<Vec<u8>>,
}

impl Drop for BuildClaim<'_> {
    fn drop(&mut self) {
        self.cache
            .finish(self.key, self.blob.take(), self.prefetched);
    }
}

/// Generates `key` and stores its compact copy (the claim must be `Build`).
fn build_into_cache(
    layout: &FrontierLayout,
    cache: &ChunkCache,
    key: ChunkKey,
    prefetched: bool,
) -> Vec<(BrickPos, Brick)> {
    let mut claim = BuildClaim {
        cache,
        key,
        prefetched,
        blob: None,
    };
    let bricks = build_frontier_chunk(layout, key.0, key.1);
    let t = Instant::now();
    claim.blob = Some(encode_chunk(&bricks));
    cache.note_encode(t.elapsed());
    bricks
}

/// A real request on a worker: from the cache when it holds the chunk,
/// else generated (and cached), then prepared for insertion.
fn serve_request(
    layout: &FrontierLayout,
    cache: &ChunkCache,
    classifier: &ScanClassifier,
    key: ChunkKey,
) -> BuiltChunk {
    let bricks = match cache.claim_request(key) {
        Claim::Hit(blob) => {
            let t = Instant::now();
            let decoded = decode_chunk(&blob);
            cache.note_decode(t.elapsed());
            decoded.unwrap_or_else(|| {
                log::warn!("frontier cache: chunk {key:?} did not decode; regenerating");
                build_frontier_chunk(layout, key.0, key.1)
            })
        }
        Claim::Build | Claim::Skip => build_into_cache(layout, cache, key, false),
    };
    prepare_chunk(key, bricks, Some(classifier))
}

/// A prefetch on an idle worker: generated into the cache only.
fn serve_prefetch(layout: &FrontierLayout, cache: &ChunkCache, key: ChunkKey) {
    if let Claim::Build = cache.claim_prefetch(key) {
        drop(build_into_cache(layout, cache, key, true));
        cache.note_prefetched();
    }
}

fn worker_loop(
    jobs: &Jobs,
    cache: &ChunkCache,
    done: &Sender<BuiltChunk>,
    layout: &FrontierLayout,
    classifier: &ScanClassifier,
) {
    while let Some(task) = jobs.next() {
        match task {
            Task::Request(key) => {
                let built = serve_request(layout, cache, classifier, key);
                if done.send(built).is_err() {
                    break;
                }
            }
            Task::Prefetch(key) => {
                serve_prefetch(layout, cache, key);
                jobs.prefetch_done();
            }
        }
    }
}

/// Frontier worker threads for this machine: every hardware thread but
/// the sim, render and upload-builder ones, at most 12.
pub fn default_workers() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .saturating_sub(3)
        .clamp(1, 12)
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
                    // Macro summaries follow the insert (the height table
                    // is already up to date; sync overwrites, never merges).
                    self.macros.sync_brick_column(world, bx, bz);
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
            // The macro window mirrors chunk residency (T2.2): every
            // loaded chunk owns its 8 × 8 block span — empty chunks
            // included, so drops evict exactly what inserts mounted.
            self.macros
                .mount_span(key.0 * CHUNK_BRICKS, key.1 * CHUNK_BRICKS, CHUNK_MACROS);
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
                // The chunk is out of the world: evict its macro span with
                // it (the window mirrors chunk residency, T2.2).
                let (cx, cz) = drop.key;
                self.macros
                    .evict_span(cx * CHUNK_BRICKS, cz * CHUNK_BRICKS, CHUNK_MACROS);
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
    /// Starts the worker threads for `layout` with a chunk cache of
    /// `cache_bytes`.
    pub fn new(layout: Arc<FrontierLayout>, cache_bytes: usize) -> Self {
        Self::with_workers(layout, cache_bytes, default_workers())
    }

    /// [`Self::new`] with `workers` threads.
    pub fn with_workers(layout: Arc<FrontierLayout>, cache_bytes: usize, workers: usize) -> Self {
        let workers = workers.max(1);
        let classifier = FieldMap::from_builtin().scan_classifier();
        let jobs = Arc::new(Jobs::new(workers));
        let cache = Arc::new(ChunkCache::new(cache_bytes));
        let (done_tx, done_rx) = channel::<BuiltChunk>();
        for i in 0..workers {
            let (jobs, cache, tx, layout) = (
                Arc::clone(&jobs),
                Arc::clone(&cache),
                done_tx.clone(),
                Arc::clone(&layout),
            );
            let classifier = classifier.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("vx-frontier-{i}"))
                .spawn(move || worker_loop(&jobs, &cache, &tx, &layout, &classifier));
            if let Err(error) = spawned {
                log::warn!("frontier worker {i}: {error}");
            }
        }
        log::info!(
            "open world: {workers} chunk workers, chunk cache {} MiB",
            cache_bytes >> 20
        );
        // The coarse word grid starts at the default radii's size (T2.3):
        // the first drain is a whole write, `set_radii` re-sizes later.
        let mut macros = MacroWindow::new();
        macros.set_grid_side(macro_grid_side(DROP_RADIUS));
        Self {
            inner: Arc::new(Mutex::new(Inner {
                layout,
                jobs,
                cache,
                prefetch_in: 0,
                done: done_rx,
                in_flight: HashSet::new(),
                ready: Vec::new(),
                inserting: None,
                dropping: None,
                loaded: HashSet::new(),
                macros,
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

    /// Sets the build / drop radii (cubes; the view distance). Applies
    /// from the next tick: farther chunks are queued nearest first and
    /// chunks past a smaller drop radius leave under the drop slice.
    /// Re-sizes the coarse macro word grid (T2.3) to the new disc.
    pub fn set_radii(&self, load: f32, drop: f32) {
        let mut inner = self.lock();
        inner.load_radius = load.max(FRONTIER_CHUNK as f32);
        inner.drop_radius = drop.max(inner.load_radius);
        let side = macro_grid_side(inner.drop_radius);
        inner.macros.set_grid_side(side);
    }

    /// Caps the chunk cache (bytes; old chunks are evicted when it shrinks).
    pub fn set_cache_capacity(&self, bytes: usize) {
        self.lock().cache.set_capacity(bytes);
    }

    /// Cache totals (hits, misses, bytes, …).
    pub fn cache_stats(&self) -> CacheStats {
        self.lock().cache.stats()
    }

    /// Macro-summary totals (T2.2: RAM-tier accounting, tests, reporting).
    pub fn macro_stats(&self) -> MacroStats {
        self.lock().macros.stats()
    }

    /// Side of the configured coarse word grid (0 before the first
    /// [`Self::set_radii`] / construction; T2.3).
    pub fn macro_grid_side(&self) -> usize {
        self.lock().macros.grid_side()
    }

    /// Drains changed coarse-grid words for the GPU (T2.3): `None` when
    /// nothing changed. The game converts the update into a
    /// `voxel_march::MacroWordBatch` and sends it over the macro channel.
    pub fn take_macro_dirty(&self) -> Option<MacroGridUpdate> {
        self.lock().macros.take_macro_dirty()
    }

    /// One-shot macro bootstrap: syncs every occupied brick column of
    /// `world` into the macro window. Covers land the frontier never
    /// inserts (the designed farm lies outside the frontier's chunk rects)
    /// and world state restored from a save. Call once at load, after the
    /// world is fully built — O(bricks), not per tick.
    pub fn seed_macros(&self, world: &BrickMap) {
        self.lock().macros.seed(world);
    }

    /// Propagates brick edits (player, machinery) to the macro summaries:
    /// feed the dirty list `UploadQueue::enqueue_dirty` (voxel-upload)
    /// returned. Idempotent; cheap when `dirty` is empty.
    pub fn sync_dirty(&self, world: &BrickMap, dirty: &[DirtyBrick]) {
        self.lock().macros.sync_dirty(world, dirty);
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
        let cache = Arc::clone(&self.lock().cache);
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
                let (tx, next, keys, layout, cache) = (tx.clone(), &next, &keys, &layout, &cache);
                scope.spawn(move || {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&key) = keys.get(i) else {
                            break;
                        };
                        let bricks = build_frontier_chunk(layout, key.0, key.1);
                        // Kept for later: driving back near the spawn
                        // decodes instead of regenerating.
                        cache.store(key, encode_chunk(&bricks));
                        if tx.send(prepare_chunk(key, bricks, None)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            let mut inner = self.lock();
            for chunk in rx {
                let cols: Vec<(i32, i32)> = chunk.columns.iter().map(|c| (c.0, c.1)).collect();
                for (_, _, _, _, bricks) in chunk.columns {
                    world.insert_column_bricks(bricks);
                }
                // Macro summaries: mount the chunk's 8 × 8 span and sync
                // its brick columns (the height table is up to date now).
                let (cx, cz) = chunk.key;
                inner
                    .macros
                    .mount_span(cx * CHUNK_BRICKS, cz * CHUNK_BRICKS, CHUNK_MACROS);
                for &(bx, bz) in &cols {
                    inner.macros.sync_brick_column(world, bx, bz);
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

        // Idle workers pregenerate round the load area (a few times a
        // second: the list follows the focus).
        if inner.prefetch_in == 0 {
            inner.prefetch_in = PREFETCH_EVERY_TICKS;
            inner.plan_prefetch(focus);
        }
        inner.prefetch_in -= 1;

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
            inner.jobs.request(key);
            inner.in_flight.insert(key);
            sent += 1;
        }
    }
}

impl Inner {
    /// Lists chunks for idle workers to pregenerate into the cache: those
    /// not loaded, queued or cached whose load cost is within
    /// [`PREFETCH_DEPTH`] × the load radius past it (and the ones inside
    /// it not yet queued), cheapest (ahead) first, at most half the cache.
    fn plan_prefetch(&mut self, focus: Focus) {
        if self.jobs.max_prefetch() == 0 {
            return;
        }
        let reach = self.load_radius * (1.0 + PREFETCH_DEPTH);
        let mut wanted: Vec<(f32, ChunkKey)> = chunks_within(focus.here, reach + focus.lead)
            .into_iter()
            .map(|(_, k)| (focus.load_cost(k), k))
            .filter(|&(cost, k)| {
                cost <= reach && !self.loaded.contains(&k) && !self.in_flight.contains(&k)
            })
            .collect();
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut keys: Vec<ChunkKey> = wanted.into_iter().map(|(_, k)| k).collect();
        self.cache.retain_missing(&mut keys);
        let stats = self.cache.stats();
        let per_chunk = if stats.entries == 0 {
            PREFETCH_CHUNK_BYTES
        } else {
            stats.bytes_per_chunk().max(1)
        };
        keys.truncate((stats.capacity / 2 / per_chunk).min(PREFETCH_MAX));
        self.jobs.set_prefetch(keys);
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
        let whole = FrontierStream::new(Arc::clone(&layout), DEFAULT_CACHE_BYTES);
        let (mut w_a, mut f_a, mut s_a) = make();
        let ticks_a = insert_all(
            &whole,
            &mut w_a,
            &mut f_a,
            &mut s_a,
            built(&layout, &classifier),
            limits(usize::MAX, usize::MAX),
        );
        let sliced = FrontierStream::new(Arc::clone(&layout), DEFAULT_CACHE_BYTES);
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

    /// A chunk served from the cache (decode + prepare on the worker path)
    /// inserts exactly the world, heights, fields and streamer columns a
    /// freshly generated one does.
    #[test]
    fn cached_chunks_insert_the_identical_world() {
        let layout = Arc::new(FrontierLayout::new(SEED, 100));
        let classifier = FieldMap::from_builtin().scan_classifier();
        let cache = ChunkCache::new(1 << 30);
        let serve = |k| serve_request(&layout, &cache, &classifier, k);
        let fresh: Vec<BuiltChunk> = test_keys().into_iter().map(serve).collect();
        let s = cache.stats();
        assert_eq!((s.misses, s.hits, s.entries), (7, 0, 7), "{s:?}");
        let cached: Vec<BuiltChunk> = test_keys().into_iter().map(serve).collect();
        let s = cache.stats();
        assert_eq!((s.misses, s.hits), (7, 7), "second pass is all hits");
        let mut worlds = Vec::new();
        for chunks in [fresh, cached] {
            let frontier = FrontierStream::with_workers(Arc::clone(&layout), 0, 1);
            let mut world = seeded_world();
            let mut fields = FieldMap::from_builtin();
            let mut streamer = BrickStreamer::new(&world, [0.0, 0.0, 0.0], 50_000_000);
            streamer.follow_focus(STREAM_GRID_HALF);
            insert_all(
                &frontier,
                &mut world,
                &mut fields,
                &mut streamer,
                chunks,
                limits(500, 40),
            );
            worlds.push((world, fields, streamer));
        }
        let (a, b) = (&worlds[0], &worlds[1]);
        let snap = snapshot(&a.0);
        assert!(snap.len() > 20_000);
        assert!(snap == snapshot(&b.0), "bricks differ");
        assert_eq!(heights(&a.0), heights(&b.0));
        let fields = field_summary(&a.1);
        assert!(!fields.is_empty());
        assert_eq!(fields, field_summary(&b.1));
        for (bx, bz) in test_keys().into_iter().flat_map(chunk_columns) {
            assert_eq!(a.2.column_span(bx, bz), b.2.column_span(bx, bz));
        }
    }

    /// Idle workers prefetch into the cache only, never with every worker,
    /// so a real request is served while a long prefetch list is still
    /// being worked through; a single worker never prefetches.
    #[test]
    fn prefetch_never_blocks_real_requests() {
        let layout = Arc::new(FrontierLayout::new(SEED, 100));
        let single = FrontierStream::with_workers(Arc::clone(&layout), 1 << 30, 1);
        assert_eq!(single.lock().jobs.max_prefetch(), 0);
        let frontier = FrontierStream::with_workers(Arc::clone(&layout), 1 << 30, 3);
        let far: Vec<ChunkKey> = (0..100).map(|i| (-90 - i, -60)).collect();
        let jobs = Arc::clone(&frontier.lock().jobs);
        jobs.set_prefetch(far.clone());
        // Both prefetch slots busy.
        let t = Instant::now();
        while jobs.lock().prefetching < 2 {
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "prefetch never started"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let key = test_keys()[0];
        jobs.request(key);
        let built = frontier
            .lock()
            .done
            .recv_timeout(Duration::from_secs(60))
            .expect("the request was served");
        assert_eq!(built.key, key);
        let s = frontier.cache_stats();
        assert!(
            s.prefetched < far.len() as u64,
            "served after the prefetch: {s:?}"
        );
        assert_eq!(jobs.lock().peak_prefetching, 2, "one worker stays free");
        // Prefetched chunks went to the cache, not to the sim.
        assert!(frontier.lock().done.try_recv().is_err());
        let cached = far
            .iter()
            .filter(|&&k| frontier.lock().cache.contains(k))
            .count();
        assert!(cached as u64 >= s.prefetched);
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
        let remove_t = t.elapsed();
        let n = test_keys().len() as u32;
        println!(
            "worker: generate {:?}/chunk, prepare {:?}/chunk",
            gen_t / n,
            prep_t / n
        );
        // Cache: compact size and the hit path (decode + prepare).
        let raw: Vec<_> = test_keys()
            .into_iter()
            .map(|k| (k, build_frontier_chunk(&layout, k.0, k.1)))
            .collect();
        let payload: usize = raw
            .iter()
            .flat_map(|(_, b)| b.iter())
            .map(|(_, b)| b.payload_bytes() + std::mem::size_of::<(BrickPos, Brick)>())
            .sum();
        let t = Instant::now();
        let blobs: Vec<_> = raw.iter().map(|(k, b)| (*k, encode_chunk(b))).collect();
        let enc_t = t.elapsed();
        let bytes: usize = blobs.iter().map(|(_, b)| b.len()).sum();
        let t = Instant::now();
        let decoded: Vec<_> = blobs
            .iter()
            .map(|(k, b)| (*k, decode_chunk(b).expect("decodes")))
            .collect();
        let dec_t = t.elapsed();
        let t = Instant::now();
        for (k, bricks) in decoded {
            drop(prepare_chunk(k, bricks, Some(&classifier)));
        }
        let hit_t = dec_t + t.elapsed();
        println!(
            "cache: {} KiB/chunk ({:.0} B/brick, {:.1}× smaller than in RAM), encode {:?}/chunk, hit (decode {:?} + prepare) {:?}/chunk vs miss {:?}/chunk",
            (bytes / n as usize) >> 10,
            bytes as f64 / bricks.max(1) as f64,
            payload as f64 / bytes.max(1) as f64,
            enc_t / n,
            dec_t / n,
            hit_t / n,
            (gen_t + prep_t) / n,
        );
        println!(
            "{bricks} bricks: insert {:?}/chunk, settle {:?}/chunk, remove {:?}/chunk ({} bricks)",
            ins / n,
            set / n,
            remove_t / n,
            removed.len()
        );
    }

    /// Headless drive through the open world at 50 km/h, out and back
    /// (`DRIVE_BACK=0`: out only), ticking the sim's streaming sequence like
    /// `session.rs` and timing each tick. `DRIVE_WORKERS` overrides the
    /// worker count (prefetch needs 2+), `DRIVE_CACHE_MB` the cache cap,
    /// `DRIVE_VIEW` the view distance (near … extreme; default normal).
    /// `cargo test -p voxel_game drive_harness -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn drive_harness() {
        let env = |k: &str| std::env::var(k).ok().and_then(|s| s.parse::<f32>().ok());
        let km = env("DRIVE_KM").unwrap_or(1.0);
        let legs = if std::env::var("DRIVE_BACK").is_ok_and(|v| v == "0") {
            1
        } else {
            2
        };
        let workers = env("DRIVE_WORKERS").map_or_else(default_workers, |n| n as usize);
        let cache_bytes =
            env("DRIVE_CACHE_MB").map_or(DEFAULT_CACHE_BYTES, |mb| (mb as usize) << 20);
        let view = std::env::var("DRIVE_VIEW")
            .ok()
            .and_then(|v| crate::settings::ViewDistance::parse(&v))
            .unwrap_or(crate::settings::ViewDistance::Normal)
            .params();
        let layout = Arc::new(FrontierLayout::new(0x5eed_f00d_1234_5678, 100));
        let frontier = FrontierStream::with_workers(Arc::clone(&layout), cache_bytes, workers);
        // Half the radii (a quarter of the bricks) keeps RSS near 1 GB; the
        // per-chunk and per-re-lay costs are unchanged.
        let scale = 0.5;
        // Same drop margin as the game (the lead reaches past the load ring).
        frontier.set_radii(
            view.load_radius * scale,
            view.load_radius * scale + view.drop_radius - view.load_radius,
        );
        let mut world = BrickMap::with_solid(voxel_walkable_map::walkable_solid_table());
        let start = [-45_000.0f32, 40.0, -25_000.0];
        let t = Instant::now();
        let chunks = frontier.pregenerate(
            &mut world,
            [start[0], start[2]],
            view.load_radius * scale,
            &|_| {},
        );
        let _ = world.drain_dirty();
        println!(
            "{workers} workers; pregenerated {chunks} chunks, {} bricks, {} MB payload in {:.1?}",
            world.brick_count(),
            world.payload_bytes() >> 20,
            t.elapsed()
        );
        let mut fields = FieldMap::from_builtin();
        fields.scan_world(&world);
        let t = Instant::now();
        let mut streamer = BrickStreamer::new(&world, start, view.gpu_bricks / 4);
        streamer.follow_focus(view.grid_half);
        let _ = streamer.window_positions(&world);
        println!(
            "streamer built in {:.1?}: window {} bricks within {:.0} m",
            t.elapsed(),
            streamer.window_bricks(),
            streamer.radius_cubes() * voxel_bricks::VOXEL_SIZE_M
        );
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
        let reach = frontier.lock().load_radius;
        for leg in 0..legs {
            let dir = if leg == 0 { 1.0 } else { -1.0 };
            let before = frontier.cache_stats();
            // Shortest stretch of loaded land seen ahead of the driver (m).
            let mut ahead_min = f32::MAX;
            let mut ahead_sum = 0.0f32;
            let mut ahead_n = 0u32;
            for tick in 0..ticks {
                feet[0] += dir * v * dt;
                let lead = speed_m * 1.5 / voxel_bricks::VOXEL_SIZE_M;
                let focus = [feet[0] + dir * lead, feet[1], feet[2]];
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
                } else if voxel_march::bricks_in_flight()
                    < 4 * crate::loading::STREAM_BRICKS_PER_TICK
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
                frontier.tick(&mut world, &mut fields, &mut streamer, feet, [dir * v, 0.0]);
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
                            ((feet[0] + dir * d) / c).floor() as i32,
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
            let c = frontier.cache_stats();
            println!(
                "leg {} ({}): land loaded ahead min {ahead_min:.0} m, mean {:.0} m (reach {:.0} m); cache hits {} misses {} prefetched {} (used {}), {} chunks {} MiB ({} KiB/chunk), evictions {}",
                leg + 1,
                if dir > 0.0 { "out" } else { "back" },
                ahead_sum / ahead_n.max(1) as f32,
                reach * voxel_bricks::VOXEL_SIZE_M,
                c.hits - before.hits,
                c.misses - before.misses,
                c.prefetched - before.prefetched,
                c.prefetch_hits - before.prefetch_hits,
                c.entries,
                c.bytes >> 20,
                c.bytes_per_chunk() >> 10,
                c.evictions,
            );
        }
        let inner = frontier.lock();
        let c = inner.cache.stats();
        println!(
            "cache: encode {:?}, decode {:?} in total",
            c.encode_time, c.decode_time
        );
        println!(
            "window updates delivered: {delivered} ({:.0}/s)",
            delivered as f64 / wall.elapsed().as_secs_f64()
        );
        println!(
            "drove {km} km × {legs} in {} ticks ({:.1?} wall); loaded {} chunks, ready {}, in flight {}, world {} bricks, pending {:?}",
            ticks * legs,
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

    /// The coarse word grid side pinned for every view-distance preset
    /// (T2.3): disc diameter in macro blocks (8-aligned) + margin. Worst
    /// preset Extreme @ scale 2.0 (drop 22 000) → 704² slots ≈ 1.9 MiB
    /// VRAM, far under the 128 MiB storage floor `required_device_limits`
    /// already guarantees. The side must also cover the asymmetric
    /// eviction extent: forward `drop + lead`, behind `drop / 1.5`,
    /// lateral `0.8 · drop` (worst span ≈ 1.667 · drop + lead).
    #[test]
    fn macro_grid_side_covers_every_preset() {
        let presets = [
            (4300.0, 152),   // Near
            (5600.0, 192),   // Normal / Auto
            (6500.0, 224),   // Mid
            (7350.0, 248),   // Far
            (9150.0, 304),   // VeryFar
            (11_000.0, 360), // Extreme
            (22_000.0, 704), // Extreme @ scale 2.0
        ];
        for &(drop, want) in &presets {
            assert_eq!(macro_grid_side(drop), want, "drop {drop}");
        }
        // The resident span never exceeds the side (lead ≈ 24 blocks at
        // tractor top speed; the margin absorbs it with room to spare).
        for &(drop, side) in &presets {
            let span = 1.667 * drop / MACRO_BLOCK_CUBES as f32 + 24.0;
            assert!(
                (span as usize) <= side,
                "drop {drop}: span {span} > side {side}"
            );
        }
        // The clamp keeps the buffer ≤ 4 MiB even for a pathological radius.
        assert!(macro_grid_side(1e9) <= MAX_MACRO_GRID_SIDE as usize);
    }

    /// T2.4 soundness pin: the shader reads macro-word slots unconditionally
    /// (gated only by the enable flag `frame.macro_grid.w`). Aliasing a
    /// traceable query onto a resident block would need
    /// `|k_q − k_r|∞ ≥ side`; traceable queries lie within `clip / 64` macro
    /// blocks of the camera and residents within the forward reach
    /// `(drop + lead) / 64`, so the sum must stay below the side at every
    /// preset × scale. `clip = min(8192·scale, load·1.05·scale)` — the 8192
    /// cap only tightens the bound, so scale 2.0 is the worst case.
    #[test]
    fn macro_grid_aliasing_invariant_holds() {
        let lead_cubes = crate::session::STREAM_LEAD_MAX_M / voxel_bricks::VOXEL_SIZE_M;
        for preset in crate::settings::ViewDistance::ALL {
            for scale in [0.5f32, 1.0, 1.5, 2.0] {
                let r = crate::settings::resolve_view_distance(preset, scale);
                let drop = r.params.drop_radius;
                let side = macro_grid_side(drop) as f32;
                let reach = r.clip_cubes / 64.0 + (drop + lead_cubes) / 64.0;
                assert!(
                    reach < side,
                    "{preset:?} @ {scale}: clip/64 + (drop+lead)/64 = {reach} >= side {side}"
                );
            }
        }
    }

    /// The macro window mirrors chunk residency (T2.2): every loaded
    /// chunk owns its 8 × 8 block span, heights round-trip against the
    /// world, and the spans evict exactly when the chunks drop — the
    /// resident payload stays a small bounded working set.
    #[test]
    fn macro_window_mirrors_chunk_residency() {
        use voxel_stream::MACRO_BLOCK_BYTES;

        let layout = Arc::new(FrontierLayout::new(SEED, 100));
        let classifier = FieldMap::from_builtin().scan_classifier();
        let frontier = FrontierStream::with_workers(Arc::clone(&layout), 0, 0);
        let mut world = seeded_world();
        let mut fields = FieldMap::from_builtin();
        let mut streamer = {
            let mut s = BrickStreamer::new(&world, [0.0, 0.0, 0.0], 50_000_000);
            s.follow_focus(STREAM_GRID_HALF);
            s
        };
        insert_all(
            &frontier,
            &mut world,
            &mut fields,
            &mut streamer,
            built(&layout, &classifier),
            limits(usize::MAX, usize::MAX),
        );

        // Every loaded chunk owns its span; the summaries match the
        // world's height table at the chunk corners.
        let keys = test_keys();
        {
            let inner = frontier.lock();
            let stats = inner.macros.stats();
            assert_eq!(stats.blocks, keys.len() * 64);
            // Working-set bound: payload = blocks × MACRO_BLOCK_BYTES —
            // 7 chunks ≈ 3.5 MiB, a rounding error next to the chunk cache.
            assert_eq!(stats.bytes, stats.blocks * MACRO_BLOCK_BYTES);
            assert!(stats.bytes < 8 << 20, "{} bytes resident", stats.bytes);
            for &(cx, cz) in &keys {
                let (bx, bz) = (cx * CHUNK_BRICKS, cz * CHUNK_BRICKS);
                let mkey = MacroWindow::key_of_brick(bx, bz);
                for (lx, lz) in [(0, 0), (7, 7)] {
                    assert_eq!(
                        inner.macros.height_at(mkey, lx, lz),
                        world.max_solid_y(bx * BRICK_SIZE + lx, bz * BRICK_SIZE + lz),
                        "chunk ({cx}, {cz}) corner"
                    );
                }
            }
        }

        // Drop everything (focus far away): each chunk's span evicts with it.
        let mut inner = frontier.lock();
        inner.drop_radius = DROP_RADIUS;
        let mut ticks = 0;
        while !inner.loaded.is_empty() || inner.dropping.is_some() {
            inner.drop_step(
                &mut world,
                &mut fields,
                &mut streamer,
                Focus::still([1.0e6, 0.0]),
                limits(0, usize::MAX),
            );
            ticks += 1;
            assert!(ticks < 100_000);
        }
        assert_eq!(inner.macros.block_count(), 0);
        assert_eq!(
            inner.macros.stats().evicts,
            keys.len() as u64 * 64,
            "every mounted span evicted"
        );
    }

    /// Land the frontier never inserts — the designed farm lies inside
    /// the map rect, where `frontier_chunk_rects` is empty — reaches the
    /// macro window through `seed_macros` only, and seeded blocks survive
    /// chunk churn (they are not frontier-owned, so drops never evict
    /// them).
    #[test]
    fn seeded_macros_cover_farm_land_across_chunk_churn() {
        let layout = Arc::new(FrontierLayout::new(SEED, 100));
        let classifier = FieldMap::from_builtin().scan_classifier();
        let frontier = FrontierStream::with_workers(Arc::clone(&layout), 0, 0);
        let mut world = seeded_world();
        // Farm-like land inside the map rect (never frontier-generated).
        assert!(frontier_chunk_rects(0, 0).is_empty());
        world
            .fill(
                voxel_bricks::VoxelBox::new(
                    voxel_bricks::VoxelPos::new(100, -40, 100),
                    voxel_bricks::VoxelPos::new(140, 20, 140),
                ),
                7,
            )
            .unwrap();
        let _ = world.drain_dirty();

        frontier.seed_macros(&world);
        // Cube (100, 100) → brick (12, 12) → block (1, 1); the block
        // covers cubes 64..127, so the local cube is 100 − 64 = 36.
        let mkey = MacroWindow::key_of_brick(12, 12);
        assert_eq!(mkey, (1, 1));
        let farm_blocks = {
            let inner = frontier.lock();
            assert!(inner.macros.is_mounted(mkey));
            assert_eq!(
                inner.macros.height_at(mkey, 36, 36),
                world.max_solid_y(100, 100)
            );
            assert!(inner.macros.brick_occupied(12, 12));
            inner.macros.block_count()
        };

        // Insert then drop the frontier chunks around it: the farm blocks
        // are untouched, every test-chunk span is gone.
        let mut fields = FieldMap::from_builtin();
        let mut streamer = {
            let mut s = BrickStreamer::new(&world, [0.0, 0.0, 0.0], 50_000_000);
            s.follow_focus(STREAM_GRID_HALF);
            s
        };
        insert_all(
            &frontier,
            &mut world,
            &mut fields,
            &mut streamer,
            built(&layout, &classifier),
            limits(usize::MAX, usize::MAX),
        );
        let mut inner = frontier.lock();
        inner.drop_radius = DROP_RADIUS;
        let mut ticks = 0;
        while !inner.loaded.is_empty() || inner.dropping.is_some() {
            inner.drop_step(
                &mut world,
                &mut fields,
                &mut streamer,
                Focus::still([1.0e6, 0.0]),
                limits(0, usize::MAX),
            );
            ticks += 1;
            assert!(ticks < 100_000);
        }
        assert!(inner.macros.is_mounted(mkey), "farm block survived");
        assert_eq!(
            inner.macros.height_at(mkey, 36, 36),
            world.max_solid_y(100, 100)
        );
        for &(cx, cz) in &test_keys() {
            let (bx, bz) = (cx * CHUNK_BRICKS, cz * CHUNK_BRICKS);
            for kx in 0..CHUNK_MACROS {
                for kz in 0..CHUNK_MACROS {
                    assert!(!inner.macros.is_mounted((bx / 8 + kx, bz / 8 + kz)));
                }
            }
        }
        assert!(inner.macros.block_count() < farm_blocks + test_keys().len() * 64);
    }
}
