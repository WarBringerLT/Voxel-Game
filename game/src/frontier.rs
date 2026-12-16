//! Live open-world generation round the player.
//!
//! The designed farm is built once and cached; everything outside it is
//! generated here in [`FRONTIER_CHUNK`] squares on worker threads from the
//! save's seed ([`FrontierLayout`]), inserted into the brick world under a
//! per-tick budget (the normal edit path uploads them to the GPU), and
//! dropped again once the player is far away. Field work done in a chunk
//! survives the drop (`FieldMap::evict_region` keeps changed tiles).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use voxel_bricks::{AIR, BRICK_SIZE, BRICK_VOXELS, Brick, BrickMap, BrickPos};
use voxel_field::{CropKind, FieldMap, GrowthNow};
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
const LEAD_SECONDS: f32 = 2.0;
/// Bricks inserted per sim tick (the GPU upload follows at its own budget).
const INSERT_BRICKS_PER_TICK: usize = 12_000;
/// Chunks dropped per tick at most.
const DROPS_PER_TICK: usize = 2;

type ChunkKey = (i32, i32);
type Built = (ChunkKey, Vec<(BrickPos, Brick)>);

/// A chunk that is in the world.
struct LoadedChunk {
    /// Brick Y range written (for the drop).
    by_lo: i32,
    by_hi: i32,
}

struct Inner {
    layout: Arc<FrontierLayout>,
    jobs: Sender<ChunkKey>,
    done: Receiver<Built>,
    in_flight: HashSet<ChunkKey>,
    ready: VecDeque<Built>,
    loaded: HashMap<ChunkKey, LoadedChunk>,
    workers: usize,
    /// Growth "new game" moment for stock sowings of fresh chunks.
    stock_start: GrowthNow,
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

fn chunks_within(focus: [f32; 2], radius: f32) -> Vec<(f32, ChunkKey)> {
    let r = (radius / FRONTIER_CHUNK as f32).ceil() as i32 + 1;
    let cx = (focus[0] / FRONTIER_CHUNK as f32).floor() as i32;
    let cz = (focus[1] / FRONTIER_CHUNK as f32).floor() as i32;
    let mut out = Vec::new();
    for dz in -r..=r {
        for dx in -r..=r {
            let key = (cx + dx, cz + dz);
            let c = chunk_centre(key);
            let d = (c[0] - focus[0]).hypot(c[1] - focus[1]);
            if d <= radius && !frontier_chunk_rects(key.0, key.1).is_empty() {
                out.push((d, key));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Inserts built bricks. A brick already there (a farm tree crown that
/// reaches past the farm edge) is merged: the new cell wins unless air.
fn insert_bricks(
    world: &mut BrickMap,
    bricks: Vec<(BrickPos, Brick)>,
) -> (Vec<BrickPos>, i32, i32) {
    let mut positions = Vec::with_capacity(bricks.len());
    let (mut lo, mut hi) = (i32::MAX, i32::MIN);
    for (pos, brick) in bricks {
        lo = lo.min(pos.y);
        hi = hi.max(pos.y);
        positions.push(pos);
        match world.brick(pos) {
            Some(old) => {
                let mut cells = [AIR; BRICK_VOXELS];
                for (i, c) in cells.iter_mut().enumerate() {
                    let new = brick.get(i);
                    *c = if new != AIR { new } else { old.get(i) };
                }
                world.insert_brick_cells(pos, &cells);
            }
            None => world.insert_brick(pos, brick),
        }
    }
    (positions, lo, hi)
}

impl FrontierStream {
    /// Starts the worker threads for `layout`.
    pub fn new(layout: Arc<FrontierLayout>) -> Self {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .saturating_sub(2)
            .clamp(1, 6);
        let (job_tx, job_rx) = channel::<ChunkKey>();
        let (done_tx, done_rx) = channel::<Built>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for i in 0..workers {
            let (rx, tx, layout) = (Arc::clone(&job_rx), done_tx.clone(), Arc::clone(&layout));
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
                        if tx.send((key, bricks)).is_err() {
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
                ready: VecDeque::new(),
                loaded: HashMap::new(),
                workers,
                stock_start: GrowthNow::from_clock(&GameClock::default()),
            })),
        }
    }

    pub fn layout(&self) -> Arc<FrontierLayout> {
        Arc::clone(&self.lock().layout)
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
        let (tx, rx) = channel::<Built>();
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
                        if tx
                            .send((key, build_frontier_chunk(layout, key.0, key.1)))
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            }
            drop(tx);
            let mut inner = self.lock();
            for (key, bricks) in rx {
                let (_, lo, hi) = insert_bricks(world, bricks);
                inner.loaded.insert(
                    key,
                    LoadedChunk {
                        by_lo: lo,
                        by_hi: hi,
                    },
                );
                done += 1;
                progress(done as f32 / total as f32);
            }
        });
        done
    }

    /// One sim tick: queue chunks near the focus (leading along `velocity`,
    /// cubes per second), insert finished ones under the brick budget and
    /// drop far ones. New chunks' fields are registered, given stock growth
    /// and any saved work. Call right after `UploadQueue::enqueue_dirty`:
    /// the bricks go to the GPU through `streamer`, and the dirty marks
    /// left in `world` afterwards are dropped.
    pub fn tick(
        &self,
        world: &mut BrickMap,
        fields: &mut FieldMap,
        streamer: &mut BrickStreamer,
        pos: [f32; 3],
        velocity: [f32; 2],
    ) {
        let mut inner = self.lock();
        let lead = [
            pos[0] + velocity[0] * LEAD_SECONDS,
            pos[2] + velocity[1] * LEAD_SECONDS,
        ];
        let here = [pos[0], pos[2]];
        while let Ok(built) = inner.done.try_recv() {
            inner.in_flight.remove(&built.0);
            inner.ready.push_back(built);
        }

        // Insert finished chunks (nearest first is how they were queued).
        let mut budget = INSERT_BRICKS_PER_TICK;
        while budget > 0 {
            let Some((key, bricks)) = inner.ready.pop_front() else {
                break;
            };
            let c = chunk_centre(key);
            if (c[0] - here[0]).hypot(c[1] - here[1]) > DROP_RADIUS
                || inner.loaded.contains_key(&key)
            {
                continue;
            }
            budget = budget.saturating_sub(bricks.len().max(1));
            let (positions, lo, hi) = insert_bricks(world, bricks);
            // Straight to the GPU window (not through the small edit budget).
            streamer.add_bricks(&positions);
            let rects = frontier_chunk_rects(key.0, key.1);
            fields.scan_positions(world, &positions);
            let layout = Arc::clone(&inner.layout);
            fields.seed_stock_growth_in(&rects, inner.stock_start, |x, z, crop| {
                stock_stage(&layout, x, z, crop)
            });
            fields.apply_pending_in(&rects);
            inner.loaded.insert(
                key,
                LoadedChunk {
                    by_lo: lo,
                    by_hi: hi,
                },
            );
        }

        // Drop far chunks.
        let mut far: Vec<(f32, ChunkKey)> = inner
            .loaded
            .keys()
            .map(|&k| {
                let c = chunk_centre(k);
                ((c[0] - here[0]).hypot(c[1] - here[1]), k)
            })
            .filter(|(d, _)| *d > DROP_RADIUS)
            .collect();
        far.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, key) in far.into_iter().take(DROPS_PER_TICK) {
            let Some(chunk) = inner.loaded.remove(&key) else {
                continue;
            };
            let rects = frontier_chunk_rects(key.0, key.1);
            fields.evict_region(&rects);
            let empty = [AIR; BRICK_VOXELS];
            let mut removed = Vec::new();
            for r in &rects {
                for bz in r[1].div_euclid(BRICK_SIZE)..r[3].div_euclid(BRICK_SIZE) {
                    for bx in r[0].div_euclid(BRICK_SIZE)..r[2].div_euclid(BRICK_SIZE) {
                        // A few bricks of headroom for stamped residue / tools.
                        for by in chunk.by_lo - 1..=chunk.by_hi + 2 {
                            let pos = BrickPos::new(bx, by, bz);
                            if world.brick(pos).is_some() {
                                world.insert_brick_cells(pos, &empty);
                                removed.push(pos);
                            }
                        }
                        streamer.forget_column(bx, bz);
                    }
                }
            }
            streamer.drop_bricks(&removed);
        }
        // Inserts and drops went to the streamer directly; the caller ran
        // `enqueue_dirty` just before, so every dirty mark now is ours.
        let _ = world.drain_dirty();

        // Queue the nearest missing chunks, a few per worker.
        let room = (inner.workers * 2).saturating_sub(inner.in_flight.len());
        if room == 0 {
            return;
        }
        let queued: HashSet<ChunkKey> = inner.ready.iter().map(|(k, _)| *k).collect();
        let mut wanted = chunks_within(lead, LOAD_RADIUS);
        // Also cover the player's own spot when the lead runs ahead.
        wanted.extend(chunks_within(here, LOAD_RADIUS * 0.6));
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sent = 0;
        for (_, key) in wanted {
            if sent >= room {
                break;
            }
            if inner.loaded.contains_key(&key)
                || inner.in_flight.contains(&key)
                || queued.contains(&key)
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
