//! New Game / Continue loading screen: the farm is built on a worker thread
//! while the session shows what is happening, then hands over to play.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use voxel_bricks::BrickMap;
use voxel_field::FieldMap;
use voxel_march::{BrickStreamer, BrickUploadBatch, UPLOAD_CHUNK_BRICKS, batch_brick_positions};
use voxel_perf_hud::{TextBlock, TextLine};
use voxel_player::PlayerController;
use voxel_walkable_map::{BuildStage, WalkableMap, build_walkable_map_with_progress};

use crate::menu::MenuAction;

/// GPU window kept around the camera. 2 M bricks keeps the atlas near 1.25 GB
/// after capacity rounding, inside the RTX 3060 6 GB / 2.5 GB atlas budget.
/// The 64 GB machine can hold the full CPU farm; VRAM cannot.
pub const GPU_BRICK_WINDOW: usize = 2_000_000;

/// Bricks streamed in per simulation tick after the window moves (~12 MB).
/// A 10 m step changes roughly a quarter million bricks, so a restream
/// finishes in about ten ticks without a long frame.
pub const STREAM_BRICKS_PER_TICK: usize = 24_000;

/// Broad steps shown on the loading screen, in order.
const STEPS: [&str; 9] = [
    "Loading save",
    "Surveying roads and plots",
    "Laying terrain and fields",
    "Building the farmyard",
    "Loading vehicles",
    "Growing trees",
    "Preparing the world",
    "Sending the world to the graphics card",
    "Spawning player",
];
const STEP_UPLOAD: usize = 7;
const STEP_SPAWN: usize = 8;

fn stage_step(stage: BuildStage) -> usize {
    match stage {
        BuildStage::Surveying => 1,
        BuildStage::Terrain => 2,
        BuildStage::Farmyard => 3,
        BuildStage::Vehicles => 4,
        BuildStage::Trees => 5,
    }
}

/// Built world + player, handed from the worker to the sim.
pub struct Loaded {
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
}

#[derive(Debug, Clone, Copy, Default)]
struct Progress {
    step: usize,
    fraction: f32,
}

/// Sim-side handle for one load.
pub struct Loading {
    action: MenuAction,
    progress: Arc<Mutex<Progress>>,
    rx: Receiver<Loaded>,
    ready: Option<Loaded>,
    /// Resident bricks reported by the renderer (GPU side done when > 0).
    gpu_resident: Arc<AtomicU32>,
    ticks: u64,
}

impl Loading {
    /// Starts the worker. The initial brick batch goes straight to the
    /// renderer's upload channel.
    pub fn start(
        action: MenuAction,
        upload_tx: Sender<BrickUploadBatch>,
        gpu_resident: Arc<AtomicU32>,
    ) -> Self {
        let progress = Arc::new(Mutex::new(Progress::default()));
        let (tx, rx) = channel();
        let shared = Arc::clone(&progress);
        gpu_resident.store(0, Ordering::Relaxed);
        let set = move |step: usize, fraction: f32| {
            if let Ok(mut p) = shared.lock() {
                *p = Progress { step, fraction };
            }
        };
        std::thread::Builder::new()
            .name("vx-load".into())
            .spawn(move || {
                set(0, 0.0);
                if action == MenuAction::Continue {
                    log::info!("Continue: no save system yet — starting the stock farm");
                }
                let seed = if action == MenuAction::NewGame {
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(1)
                } else {
                    0
                };
                let WalkableMap { world, meta } =
                    build_walkable_map_with_progress(seed, |stage, t| set(stage_step(stage), t));
                log::info!(
                    "map id={} bricks={} spawn feet={:?}",
                    meta.stock_map_id,
                    world.brick_count(),
                    meta.spawn.position_voxels
                );
                set(6, 0.0);
                let scan_start = std::time::Instant::now();
                let mut fields = FieldMap::from_builtin();
                let scan = fields.scan_world(&world);
                log::info!(
                    "field overlay: {} columns in {:.1?} (stock look unchanged until harvest/tillage)",
                    scan.columns,
                    scan_start.elapsed()
                );
                let streamer =
                    BrickStreamer::new(&world, meta.spawn.position_voxels, GPU_BRICK_WINDOW);
                let gpu_bricks = streamer.window_positions(&world);
                log::info!(
                    "GPU window: {} of {} bricks within {:.0} m",
                    gpu_bricks.len(),
                    world.brick_count(),
                    streamer.radius_cubes() * voxel_bricks::VOXEL_SIZE_M
                );
                set(STEP_UPLOAD, 0.0);
                for chunk in gpu_bricks.chunks(UPLOAD_CHUNK_BRICKS) {
                    let batch = batch_brick_positions(&world, chunk);
                    if let Err(error) = upload_tx.send(batch) {
                        log::error!("upload channel closed: {error}");
                        break;
                    }
                }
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
                let _ = tx.send(Loaded {
                    world,
                    player,
                    fields,
                    spawn: (spawn.position_voxels, spawn.yaw_radians),
                    bounds: meta.bounds,
                    streamer,
                    garage_door: meta.garage_door,
                });
            })
            .expect("spawn loader thread");
        Self {
            action,
            progress,
            rx,
            ready: None,
            gpu_resident,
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
        if self.ready.is_some() && self.gpu_resident.load(Ordering::Relaxed) > 0 {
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
            new_game: self.action == MenuAction::NewGame,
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
    step: usize,
    fraction: f32,
    ticks: u64,
}

impl LoadingSnapshot {
    /// Overall progress 0..=1 (terrain is the long step, so it is weighted).
    fn overall(&self) -> f32 {
        const WEIGHT: [f32; 9] = [0.02, 0.08, 0.45, 0.04, 0.02, 0.17, 0.06, 0.12, 0.04];
        let before: f32 = WEIGHT[..self.step.min(9)].iter().sum();
        let here = WEIGHT.get(self.step).copied().unwrap_or(0.0) * self.fraction;
        (before + here).clamp(0.0, 1.0)
    }

    /// Panel for a `width × height` target (font scale fits the window).
    pub fn text_block(&self, width: u32, height: u32) -> TextBlock {
        const SPIN: [&str; 4] = ["|", "/", "-", "\\"];
        let gold = [0.98, 0.86, 0.35, 1.0];
        let done = [0.62, 0.78, 0.48, 1.0];
        let todo = [0.50, 0.52, 0.46, 1.0];
        let title = if self.new_game {
            "NEW FARM"
        } else {
            "CONTINUE"
        };
        let overall = self.overall();
        let filled = ((overall * 28.0).round() as usize).min(28);
        let spin = SPIN[(self.ticks / 6) as usize % 4];
        let mut lines = vec![
            TextLine::new(format!("VOXEL-GAME  {title}"), [0.98, 0.90, 0.55, 1.0]),
            TextLine::new("", todo),
            TextLine::new(
                format!(
                    "[{}{}] {:>3}%",
                    "#".repeat(filled),
                    ".".repeat(28 - filled),
                    (overall * 100.0) as u32
                ),
                gold,
            ),
            TextLine::new("", todo),
        ];
        for (i, label) in STEPS.iter().enumerate() {
            let label = if i == 0 && self.new_game {
                "Creating a new farm"
            } else {
                label
            };
            let line = if i < self.step {
                TextLine::new(format!("  [x] {label}"), done)
            } else if i == self.step {
                TextLine::new(format!("  [{spin}] {label}..."), gold)
            } else {
                TextLine::new(format!("  [ ] {label}"), todo)
            };
            lines.push(line);
        }
        lines.push(TextLine::new("", todo));
        lines.push(TextLine::new(
            "Tip: wheat and long grass are walk-through",
            todo,
        ));
        TextBlock {
            lines,
            // ~50 columns × 6 px glyphs, ~16 rows × 10 px.
            scale: (width.saturating_sub(80) / 300)
                .min(height.saturating_sub(60) / 170)
                .clamp(1, 4),
            pad: 28,
            origin: (0, 0),
            centered: true,
            panel_bg: Some([0.05, 0.07, 0.04, 0.86]),
            glyph_mul: 1.0,
            panel_border: None,
        }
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
                    step,
                    fraction: f,
                    ticks: 0,
                };
                let o = snap.overall();
                assert!(o >= last, "step {step} f {f}: {o} < {last}");
                last = o;
                assert!(!snap.text_block(1920, 1080).lines.is_empty());
                assert_eq!(snap.text_block(960, 540).scale, 2);
            }
        }
        assert!(last > 0.95);
    }
}
