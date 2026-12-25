//! New Game / Continue loading screen: the farm is built on a worker thread
//! while the session shows what is happening, then hands over to play.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use voxel_bricks::BrickMap;
use voxel_field::FieldMap;
use voxel_march::{BrickStreamer, BrickUploadBatch, UPLOAD_CHUNK_BRICKS, batch_brick_positions};
use voxel_player::PlayerController;
use voxel_walkable_map::{
    BuildStage, FrontierLayout, FrontierOverview, MapRegion, OverviewImage, SpawnPose, WalkableMap,
    build_walkable_map_region, build_walkable_map_with_progress, load_world_cache, render_overview,
    save_world_cache,
};

use crate::frontier::FrontierStream;

use crate::map_ui::MapData;

use crate::menu::MenuAction;
use crate::theme::{self, Icon};
use crate::ui_draw::UiDraw;

/// GPU window kept around the camera. The 30% larger farm is more bricks
/// than this window, so play streams the nearest ~2.6 M bricks (~1.6 GB
/// atlas with the 64 Ki-brick capacity steps, inside the RTX 3060 6 GB
/// budget). Walking restreams in small batches rather than uploading the
/// whole map. Clamped to the fine-budget ceiling (plan P1.1) so it can
/// never exceed what the atlas holds.
pub const GPU_BRICK_WINDOW: usize = if 2_600_000 > crate::settings::FINE_BUDGET_CAP {
    crate::settings::FINE_BUDGET_CAP
} else {
    2_600_000
};

/// Bricks streamed in per simulation tick after the window moves (~2.5 MB,
/// ~240 k bricks/s at 60 Hz, ahead of a 50 km/h tractor's ~170 k/s).
/// Kept small so the render thread applies each tick's batch well inside its
/// per-frame upload budget (10 k per tick dropped driving to 10–20 FPS, and
/// 6 k still showed 40–80 ms hitches in the F3 table).
pub const STREAM_BRICKS_PER_TICK: usize = 4_000;

/// Bricks per batch while loading (~20 MB of records).
const LOAD_CHUNK_BRICKS: usize = 32_768;

/// Broad steps shown on the loading screen, in order.
const STEPS: [&str; 13] = [
    "Loading save",
    "Loading the stored farm",
    "Surveying roads and plots",
    "Laying terrain and fields",
    "Building the farmyard",
    "Loading vehicles",
    "Growing trees",
    "Drawing the farm map",
    "Mapping the open world",
    "Generating the land around you",
    "Preparing the world",
    "Sending the world to the graphics card",
    "Spawning player",
];
const STEP_CACHE: usize = 1;
const STEP_MAP: usize = 7;
const STEP_WORLD_MAP: usize = 8;
const STEP_PREGEN: usize = 9;
const STEP_PREPARE: usize = 10;
const STEP_UPLOAD: usize = 11;
const STEP_SPAWN: usize = 12;

fn stage_step(stage: BuildStage) -> usize {
    match stage {
        BuildStage::Surveying => 2,
        BuildStage::Terrain => 3,
        BuildStage::Farmyard => 4,
        BuildStage::Vehicles => 5,
        BuildStage::Trees => 6,
    }
}

/// Set by `--regen-map`: ignore (and rewrite) the stored farm.
pub static REGEN_MAP: AtomicBool = AtomicBool::new(false);
/// Set by `--test-map`: build only the small landmarks region (seconds,
/// for testing; never cached).
pub static TEST_MAP: AtomicBool = AtomicBool::new(false);
/// `--mow-field`: after the window loads, mow every growing hay column.
pub static MOW_FIELD: AtomicBool = AtomicBool::new(false);

/// Where the generated farm is stored between runs: `<game_data>/
/// world_cache/` (portable, next to the exe; plan D2). `VOXEL_WORLD_CACHE`
/// overrides the whole path (dev experiments).
pub fn world_cache_path() -> std::path::PathBuf {
    let file = format!("{}.vxw", voxel_walkable_map::STOCK_MAP_ID);
    if let Ok(p) = std::env::var("VOXEL_WORLD_CACHE") {
        return p.into();
    }
    crate::game_data::world_cache_dir().join(file)
}

/// The stored farm for `seed` (one file per world seed, beside the
/// shared cache location).
fn world_cache_path_for(seed: u64) -> std::path::PathBuf {
    let base = world_cache_path();
    let name = format!("{}-{seed:016x}.vxw", voxel_walkable_map::STOCK_MAP_ID);
    base.with_file_name(name)
}

/// The stored world map image for `seed` (also served to multiplayer joiners).
pub fn world_map_path_for(seed: u64) -> std::path::PathBuf {
    world_cache_path_for(seed).with_extension("vxmap")
}

/// Keeps the newest few stored farms (each is hundreds of MB).
fn prune_world_caches(keep: &std::path::Path) {
    let Some(dir) = keep.parent() else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{}-", voxel_walkable_map::STOCK_MAP_ID);
    let mut found: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p != keep
                && p.extension().is_some_and(|e| e == "vxw" || e == "vxmap")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
        })
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    found.sort();
    // Two older worlds (farm + map files) stay for quick switching back.
    while found.len() > 4 {
        let (_, p) = found.remove(0);
        let _ = std::fs::remove_file(&p);
    }
}

/// Loads the world map for `seed` from disk, or renders and stores it.
fn load_or_render_world_map(
    layout: &FrontierLayout,
    core_overview: &OverviewImage,
    seed: u64,
) -> FrontierOverview {
    let path = world_map_path_for(seed);
    if !REGEN_MAP.load(Ordering::Relaxed)
        && let Ok(bytes) = std::fs::read(&path)
        && let Some(map) = FrontierOverview::from_bytes(&bytes, seed)
    {
        log::info!("world map: loaded {}", path.display());
        return map;
    }
    let started = std::time::Instant::now();
    let mut map = FrontierOverview::render(layout);
    map.paint_core(core_overview);
    log::info!(
        "world map: rendered {}×{} with {} fields and {} petrol stations in {:.1?}",
        map.image.width,
        map.image.height,
        map.plots.len(),
        map.pois.len(),
        started.elapsed()
    );
    if !crate::clock::saving_disabled() {
        let bytes = map.to_bytes();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(error) = std::fs::write(&path, &bytes) {
            log::warn!("could not store the world map: {error}");
        }
    }
    map
}

/// Joining another player's world: their seed and clock replace the
/// save's (nothing is read from a save slot).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JoinPlan {
    pub seed: u64,
    /// The host's game clock, seconds since the epoch.
    pub game_seconds: f64,
}

/// Built world + player, handed from the worker to the sim.
pub struct Loaded {
    /// Open-world layout (field numbers for multiplayer world status).
    pub layout: Arc<FrontierLayout>,
    /// The save's world seed (map generator; multiplayer joiners use it).
    pub seed: u64,
    /// Open-world chunk generation round the player.
    pub frontier: FrontierStream,
    /// Where vehicles refuel (petrol station pumps), cubes.
    pub refuel_spots: Vec<[f32; 3]>,
    pub world: BrickMap,
    pub player: PlayerController,
    /// Field overlay scanned from the stock map. Growing columns keep stock look.
    pub fields: FieldMap,
    /// Respawn pose (feet, yaw) and playable XZ / min-Y bounds.
    pub spawn: ([f32; 3], f32),
    pub bounds: voxel_bricks::VoxelBox,
    /// Which bricks are on the GPU; moves with the player.
    pub streamer: BrickStreamer,
    pub garage_door: voxel_walkable_map::GarageDoorSpec,
    /// Silo dump grate (x, z): where trailer loads are sold.
    pub silo_grate: [f32; 2],
    /// Top-down map + numbered plots (map screen, minimap).
    pub map_data: Arc<MapData>,
    /// Where the drivable tractor parks.
    pub tractor_spawn: SpawnPose,
    /// Machinery park: plough, seed drill, sprayer.
    pub implement_spawns: [SpawnPose; 3],
    /// Tutorial mower, collector, and trailer bays inside the open barn.
    pub tutorial_attachment_spawns: [SpawnPose; 3],
    /// The save's game clock (crop growth was prepared against it).
    pub clock: voxel_time::GameClock,
    /// The save's weather, brought up to the clock (WEATHER.md).
    pub weather: voxel_weather::Weather,
}

/// Loads the stored farm, or builds it (and stores it for next time).
fn load_or_build(seed: u64, set: &(impl Fn(usize, f32) + Sync)) -> (WalkableMap, OverviewImage) {
    if TEST_MAP.load(Ordering::Relaxed) {
        log::info!("--test-map: building the small landmarks region only");
        let map = build_walkable_map_region(seed, MapRegion::landmarks());
        set(STEP_MAP, 0.0);
        let (width, height, rgba) = render_overview(&map.world);
        return (
            map,
            OverviewImage {
                width,
                height,
                rgba,
            },
        );
    }
    let path = world_cache_path_for(seed);
    if !REGEN_MAP.load(Ordering::Relaxed) && path.is_file() {
        set(STEP_CACHE, 0.0);
        let started = std::time::Instant::now();
        match load_world_cache(&path, |t| set(STEP_CACHE, t)) {
            Ok(loaded) if loaded.0.meta.world_seed == seed => {
                log::info!(
                    "world cache: loaded {} bricks from {} in {:.1?}",
                    loaded.0.world.brick_count(),
                    path.display(),
                    started.elapsed()
                );
                return loaded;
            }
            Ok(_) => log::warn!("world cache holds another seed; regenerating the farm"),
            Err(error) => log::warn!("{error}; regenerating the farm"),
        }
    }
    let started = std::time::Instant::now();
    let map = build_walkable_map_with_progress(seed, |stage, t| set(stage_step(stage), t));
    log::info!(
        "generated the farm in {:.1?} ({} worker threads)",
        started.elapsed(),
        std::thread::available_parallelism().map_or(1, |n| n.get())
    );
    set(STEP_MAP, 0.0);
    let (width, height, rgba) = render_overview(&map.world);
    let overview = OverviewImage {
        width,
        height,
        rgba,
    };
    let started = std::time::Instant::now();
    match save_world_cache(&path, &map, &overview) {
        Ok(bytes) => log::info!(
            "world cache: stored {} MiB at {} in {:.1?} (next start loads it)",
            bytes >> 20,
            path.display(),
            started.elapsed()
        ),
        Err(error) => log::warn!("could not store the world cache: {error}"),
    }
    prune_world_caches(&path);
    (map, overview)
}

#[derive(Debug, Clone, Copy, Default)]
struct Progress {
    step: usize,
    fraction: f32,
}

/// Settings the world is built with (the session updates them live).
#[derive(Debug, Clone, Copy)]
pub struct WorldStart {
    /// Open-world chunk cache cap (bytes).
    pub cache_bytes: usize,
    /// View distance: GPU budget, streamer grid, frontier radii and the
    /// march clip, preset × slider scale ([`crate::settings::resolve_distance`]).
    pub view: crate::settings::Resolved,
}

impl Default for WorldStart {
    fn default() -> Self {
        Self {
            cache_bytes: crate::frontier::DEFAULT_CACHE_BYTES,
            view: crate::settings::resolve_view_distance(
                crate::settings::ViewDistance::Normal,
                1.0,
            ),
        }
    }
}

impl WorldStart {
    pub fn from_settings(settings: &crate::settings::GameSettings) -> Self {
        Self {
            cache_bytes: settings.world_cache_bytes(),
            view: crate::settings::resolve_distance(settings),
        }
    }
}

/// Sim-side handle for one load.
pub struct Loading {
    action: MenuAction,
    progress: Arc<Mutex<Progress>>,
    rx: Receiver<Loaded>,
    ready: Option<Loaded>,
    /// Resident bricks reported by the renderer (GPU side done when > 0).
    gpu_resident: Arc<AtomicU32>,
    /// Bricks the loader sent for the initial window (`u32::MAX` until known).
    expected: Arc<AtomicU32>,
    /// Start of the current step and the finished ones (name, seconds).
    step_times: StepTimes,
    ticks: u64,
}

type StepTimes = Arc<Mutex<(std::time::Instant, Vec<(String, f32)>)>>;

impl Loading {
    /// Starts the worker. The initial brick batch goes straight to the
    /// renderer's upload channel.
    pub fn start(
        action: MenuAction,
        upload_tx: Sender<BrickUploadBatch>,
        gpu_resident: Arc<AtomicU32>,
        start: WorldStart,
        join: Option<JoinPlan>,
    ) -> Self {
        let progress = Arc::new(Mutex::new(Progress::default()));
        let (tx, rx) = channel();
        let shared = Arc::clone(&progress);
        gpu_resident.store(0, Ordering::Relaxed);
        let resident_for_loader = Arc::clone(&gpu_resident);
        let expected = Arc::new(AtomicU32::new(u32::MAX));
        let expected_for_poll = Arc::clone(&expected);
        let step_times = Arc::new(Mutex::new((std::time::Instant::now(), Vec::new())));
        let times_for_poll = Arc::clone(&step_times);
        let set = move |step: usize, fraction: f32| {
            if let Ok(mut p) = shared.lock() {
                if p.step != step {
                    let mut times = step_times.lock().unwrap_or_else(|e| e.into_inner());
                    let took = times.0.elapsed().as_secs_f32();
                    times.1.push((STEPS[p.step].to_string(), took));
                    times.0 = std::time::Instant::now();
                }
                *p = Progress { step, fraction };
            }
        };
        std::thread::Builder::new()
            .name("vx-load".into())
            .spawn(move || {
                set(0, 0.0);
                let seed = match join {
                    Some(plan) => {
                        log::info!("joining: world seed 0x{:016x} (host)", plan.seed);
                        plan.seed
                    }
                    None => crate::world_seed::for_action(action),
                };
                let (WalkableMap { mut world, meta }, overview) = load_or_build(seed, &set);
                // Open world round the farm: layout, map image, nearby land.
                set(STEP_WORLD_MAP, 0.0);
                let first_field = meta
                    .plots
                    .plots
                    .iter()
                    .map(|p| p.number)
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1);
                let layout = Arc::new(FrontierLayout::new(seed, first_field));
                let world_map = Arc::new(load_or_render_world_map(&layout, &overview, seed));
                let refuel_spots = layout.refuel_spots();
                let frontier = FrontierStream::new(Arc::clone(&layout), start.cache_bytes);
                let view = start.view.params;
                frontier.set_radii(view.load_radius, view.drop_radius);
                set(STEP_PREGEN, 0.0);
                let pregen_start = std::time::Instant::now();
                let spawn_xz = [meta.spawn.position_voxels[0], meta.spawn.position_voxels[2]];
                let chunks = frontier.pregenerate(
                    &mut world,
                    spawn_xz,
                    // Farther land streams in live (nearest first): a
                    // bigger loading-screen ring would only lengthen it.
                    view.load_radius.min(crate::frontier::LOAD_RADIUS),
                    &|t| set(STEP_PREGEN, t),
                );
                // Pre-built land ships with the initial window, not as edits.
                let _ = world.drain_dirty();
                // Macro summaries (T2.2): bootstrap the RAM tier once —
                // covers the designed farm (outside the frontier's chunk
                // rects, never insert-synced) plus the pregen ring and any
                // save-restored bricks. O(bricks), once at load.
                frontier.seed_macros(&world);
                log::info!(
                    "open world: seed 0x{seed:016x}, {} fields, {} petrol stations, {chunks} chunks round the spawn in {:.1?}",
                    layout.fields().len(),
                    layout.stations().len(),
                    pregen_start.elapsed()
                );
                log::info!(
                    "map id={} bricks={} spawn feet={:?} plots={}",
                    meta.stock_map_id,
                    world.brick_count(),
                    meta.spawn.position_voxels,
                    meta.plots.plots.len()
                );
                set(STEP_PREPARE, 0.0);
                let scan_start = std::time::Instant::now();
                let mut fields = FieldMap::from_builtin();
                let scan = fields.scan_world(&world);
                log::info!(
                    "field overlay: {} columns in {:.1?} (stock look unchanged until harvest/tillage)",
                    scan.columns,
                    scan_start.elapsed()
                );
                // Crop calendar: stock fields, the save's fields, stages
                // for the save's date (CROPS_AND_SEASONS.md).
                let clock = match join {
                    Some(plan) => crate::clock::for_join(plan.game_seconds),
                    None => crate::clock::load_for(action),
                };
                crate::crop_growth::prepare(
                    &mut fields,
                    &mut world,
                    &meta.plots,
                    Some(&layout),
                    &clock,
                    action,
                    meta.spawn.position_voxels,
                );
                let weather = crate::weather::load_for(action, &clock);
                let mut streamer =
                    BrickStreamer::new(&world, meta.spawn.position_voxels, view.gpu_bricks);
                // The column grid follows the player across the open world.
                streamer.follow_focus(view.grid_half);
                let gpu_bricks = streamer.window_positions(&world);
                log::info!(
                    "GPU window: {} of {} bricks within {:.0} m",
                    gpu_bricks.len(),
                    world.brick_count(),
                    streamer.radius_cubes() * voxel_bricks::VOXEL_SIZE_M
                );
                set(STEP_UPLOAD, 0.0);
                // Small chunks with back-pressure: at most a few chunks wait
                // in the channel (each ~20 MB of records), so the upload
                // neither balloons RAM nor hands the render thread one huge
                // batch per frame.
                let chunk_len = UPLOAD_CHUNK_BRICKS.min(LOAD_CHUNK_BRICKS);
                let mut sent = 0usize;
                for (i, chunk) in gpu_bricks.chunks(chunk_len).enumerate() {
                    let batch = batch_brick_positions(&world, chunk);
                    if let Err(error) = upload_tx.send(batch) {
                        log::error!("upload channel closed: {error}");
                        break;
                    }
                    sent += chunk.len();
                    set(STEP_UPLOAD, sent as f32 / gpu_bricks.len().max(1) as f32);
                    let mut waited = 0;
                    while sent.saturating_sub(resident_for_loader.load(Ordering::Relaxed) as usize)
                        > 4 * chunk_len
                        && waited < 30_000
                    {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        waited += 2;
                    }
                    let _ = i;
                }
                expected.store(sent as u32, Ordering::Relaxed);
                set(STEP_SPAWN, 0.0);
                let spawn = meta.spawn;
                let mut player =
                    PlayerController::with_default_config(spawn.position_voxels, spawn.yaw_radians);
                player.snap_to_world(&world);
                log::info!(
                    "spawn grounded={} feet_y={:.3}",
                    player.is_grounded(),
                    player.feet_position()[1]
                );
                let mut pois = voxel_walkable_map::core_pois();
                pois.extend(world_map.pois.iter().cloned());
                let _ = tx.send(Loaded {
                    layout: Arc::clone(&layout),
                    seed,
                    frontier,
                    refuel_spots,
                    world,
                    player,
                    fields,
                    spawn: (spawn.position_voxels, spawn.yaw_radians),
                    // Playable volume: the whole open world, not just the farm.
                    bounds: voxel_bricks::VoxelBox::new(
                        voxel_bricks::VoxelPos::from_array(voxel_walkable_map::WORLD_BOUNDS_MIN),
                        voxel_bricks::VoxelPos::from_array(voxel_walkable_map::WORLD_BOUNDS_MAX),
                    ),
                    streamer,
                    garage_door: meta.garage_door,
                    silo_grate: [
                        meta.landmarks.silo_grate.x as f32,
                        meta.landmarks.silo_grate.z as f32,
                    ],
                    map_data: Arc::new(MapData {
                        overview,
                        plots: meta.plots,
                        frontier: Some(world_map),
                        pois,
                    }),
                    tractor_spawn: meta.tractor_spawn,
                    implement_spawns: meta.implement_spawns,
                    tutorial_attachment_spawns: meta.tutorial_attachment_spawns,
                    clock,
                    weather,
                });
            })
            .expect("spawn loader thread");
        Self {
            action,
            progress,
            rx,
            ready: None,
            gpu_resident,
            expected: expected_for_poll,
            step_times: times_for_poll,
            ticks: 0,
        }
    }

    /// Advances one tick; returns the world once it is built **and** resident
    /// on the GPU.
    pub fn poll(&mut self) -> Option<Loaded> {
        self.ticks += 1;
        if self.ready.is_none() {
            self.ready = self.rx.try_recv().ok();
        }
        // Play starts once the whole initial window is on the GPU, so the
        // first seconds of play don't stream (and hitch).
        let expected = self.expected.load(Ordering::Relaxed);
        let resident = self.gpu_resident.load(Ordering::Relaxed);
        if self.ready.is_some() && resident > 0 && resident >= expected.min(u32::MAX - 1) {
            if let Ok(times) = self.step_times.lock() {
                let mut steps = times.1.clone();
                steps.push(("GPU upload + spawn".into(), times.0.elapsed().as_secs_f32()));
                log::info!("level load steps: {steps:?}");
                voxel_prof::set_load_times(steps);
            }
            return self.ready.take();
        }
        None
    }

    pub fn snapshot(&self) -> LoadingSnapshot {
        let p = self.progress.lock().map(|p| *p).unwrap_or_default();
        // Built and waiting on the GPU: show the upload step.
        let step = if self.ready.is_some() {
            STEP_UPLOAD
        } else {
            p.step
        };
        LoadingSnapshot {
            new_game: self.action.is_new_world(),
            joining: self.action.is_join(),
            step,
            fraction: if step == p.step { p.fraction } else { 0.0 },
            ticks: self.ticks,
        }
    }
}

/// What the loading screen draws.
#[derive(Debug, Clone)]
pub struct LoadingSnapshot {
    new_game: bool,
    joining: bool,
    step: usize,
    fraction: f32,
    ticks: u64,
}

impl LoadingSnapshot {
    /// Overall progress 0..=1 (terrain is the long step, so it is weighted).
    fn overall(&self) -> f32 {
        const WEIGHT: [f32; 11] = [
            0.02, 0.10, 0.05, 0.36, 0.04, 0.01, 0.12, 0.06, 0.08, 0.12, 0.04,
        ];
        let before: f32 = WEIGHT[..self.step.min(11)].iter().sum();
        let here = WEIGHT.get(self.step).copied().unwrap_or(0.0) * self.fraction;
        (before + here).clamp(0.0, 1.0)
    }

    /// Loading panel over the current background.
    pub fn draw(&self, ui: &mut UiDraw, width: u32, height: u32) {
        const W: f32 = 560.0;
        const H: f32 = 500.0;
        const LINE: f32 = 28.0;
        let (sw, sh) = (width as f32, height as f32);
        let k = (sh / 900.0)
            .clamp(0.8, 2.0)
            .min((sw - 32.0) / W)
            .min((sh - 24.0) / H);
        let (w, h) = (W * k, H * k);
        let (x, y) = ((sw - w) * 0.5, (sh - h) * 0.5);
        let pad = 28.0 * k;
        theme::scrim(ui, (width, height), 0.35);
        theme::panel(ui, (x, y, w, h), k);
        let title = if self.joining {
            "Joining game…"
        } else if self.new_game {
            "Voxel-Game · New farm"
        } else {
            "Voxel-Game · Continue"
        };
        theme::header(ui, (x, y, w, h), k, 62.0 * k, Icon::Wheat, title);
        let time = self.ticks as f32 / 60.0;
        let overall = self.overall();
        let bar = (x + pad, y + 80.0 * k, w - pad * 2.0 - 58.0 * k, 16.0 * k);
        theme::progress(ui, bar, overall, theme::GOOD, Some(time));
        let pct = format!("{}%", (overall * 100.0) as u32);
        theme::text_right(
            ui,
            true,
            18.0 * k,
            x + w - pad,
            y + 88.0 * k,
            &pct,
            theme::GOLD,
        );
        let mut cy = y + 122.0 * k;
        for (i, label) in STEPS.iter().enumerate() {
            let label = if i == 0 && self.joining {
                "Joining game…"
            } else if i == 0 && self.new_game {
                "Creating a new farm"
            } else {
                label
            };
            let mark = [x + pad + 10.0 * k, cy];
            let color = if i < self.step {
                theme::icon(ui, Icon::Check, mark, 20.0 * k);
                theme::MUTED
            } else if i == self.step {
                let row = (x + pad - 8.0 * k, cy - 13.0 * k, w - pad * 2.0 + 16.0 * k);
                let state = theme::State {
                    selected: true,
                    ..Default::default()
                };
                theme::row(ui, (row.0, row.1, row.2, 26.0 * k), k, state);
                let a = time * 6.0;
                ui.arc(mark, 5.0 * k, 8.0 * k, a, a + 4.4, 16, theme::GOLD);
                theme::GOLD
            } else {
                let tau = std::f32::consts::TAU;
                ui.arc(mark, 0.0, 3.5 * k, 0.0, tau, 12, theme::WELL);
                theme::fade(theme::MUTED, 0.6)
            };
            let tx = x + pad + 28.0 * k;
            theme::text_left(ui, i == self.step, 16.0 * k, tx, cy, label, color);
            cy += LINE * k;
        }
        theme::text_center(
            ui,
            false,
            14.0 * k,
            [x + w * 0.5, y + h - 24.0 * k],
            "Tip: wheat and long grass are walk-through",
            theme::MUTED,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overall_progress_is_monotonic_over_steps() {
        let mut last = -1.0;
        for step in 0..STEPS.len() {
            for f in [0.0, 0.5, 1.0] {
                let snap = LoadingSnapshot {
                    new_game: true,
                    joining: false,
                    step,
                    fraction: f,
                    ticks: 0,
                };
                let o = snap.overall();
                assert!(o >= last, "step {step} f {f}: {o} < {last}");
                last = o;
            }
        }
        assert!(last > 0.95);
    }

    #[test]
    fn world_cache_defaults_under_game_data() {
        // Respect an outer `VOXEL_WORLD_CACHE` override (dev machines); the
        // rewiring is only about the default location.
        if std::env::var("VOXEL_WORLD_CACHE").is_ok() {
            return;
        }
        let _guard = crate::game_data::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "voxel-loading-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        crate::game_data::set_test_root(Some(dir.clone()));
        let cache = dir.join("world_cache");
        assert_eq!(
            world_cache_path(),
            cache.join(format!("{}.vxw", voxel_walkable_map::STOCK_MAP_ID))
        );
        // `root()` guarantees the layout, so `world_cache/` already exists.
        assert!(cache.is_dir());
        // Per-seed farm and map-image paths derive from the same folder.
        assert!(world_cache_path_for(0xabcd).starts_with(&cache));
        assert!(world_map_path_for(0xabcd).starts_with(&cache));
        crate::game_data::set_test_root(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
