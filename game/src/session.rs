//! Boot session: splash → Main Menu → walkable inside **one** `app::run`.
//!
//! # One EventLoop per process
//!
//! winit allows only one [`EventLoop`](winit::event_loop::EventLoop) per
//! process. Creating a second after the menu exits fails with
//! `EventLoop can't be recreated` (Windows RTX 3060 owner report).
//!
//! Long-term Stage 1 UX is splash → menu → play → ESC pause → (later) return
//! to menu — all inside this single loop. `--walkable` / smoke flags skip the
//! session and call `app::run` once on their own path.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use voxel_bricks::BrickMap;
use voxel_engine::app::{
    self, AppConfig, ExitReason, Frame, Renderer, Simulation, StepContext, SurfaceInfo,
};
use voxel_march::{CameraSnapshot, MarchView, ShadowTechnique, UploadQueue, upload_channel};
use voxel_player::PlayerController;

use crate::loading::{Loading, LoadingSnapshot};

use crate::menu::{MenuAction, MenuRenderer, MenuSim, MenuSnapshot};
use crate::overlay::{
    MarchOverlayRenderer, handle_debug_toggles, new_overlay_flag, player_input_from_step,
};

/// Shared view for the boot session renderer.
#[derive(Clone)]
enum SessionSnapshot {
    Menu(MenuSnapshot),
    Loading(LoadingSnapshot),
    Walkable(CameraSnapshot),
}

impl MarchView for SessionSnapshot {
    fn march_camera(&self) -> CameraSnapshot {
        match self {
            SessionSnapshot::Walkable(cam) => *cam,
            // Unused while drawing the menu / loading screen.
            SessionSnapshot::Menu(_) | SessionSnapshot::Loading(_) => {
                CameraSnapshot::TEST_OVER_SLAB
            }
        }
    }
}

enum SessionMode {
    Menu(MenuSim),
    /// New Game / Continue: worker builds the farm, screen shows progress.
    Loading(Box<Loading>),
    /// Boxed so Menu/Walkable sizes stay close (clippy `large_enum_variant`).
    Walkable(Box<WalkablePlay>),
}

struct WalkablePlay {
    world: BrickMap,
    player: PlayerController,
    upload_queue: UploadQueue,
    logged_motion: bool,
    spawn: ([f32; 3], f32),
    bounds: voxel_bricks::VoxelBox,
}

struct BootSim {
    mode: SessionMode,
    play_intent: Arc<Mutex<Option<MenuAction>>>,
    upload_tx: Sender<voxel_march::BrickUploadBatch>,
    overlay_enabled: Arc<AtomicBool>,
    heatmap_enabled: Arc<AtomicBool>,
    shadow_technique: Arc<AtomicU32>,
    /// Bricks resident on the GPU (written by the renderer while loading).
    gpu_resident: Arc<AtomicU32>,
}

impl BootSim {
    fn enter_walkable(&mut self, action: MenuAction) {
        log::info!("Boot session: {action:?} → loading screen (same EventLoop)");
        self.mode = SessionMode::Loading(Box::new(Loading::start(
            action,
            self.upload_tx.clone(),
            Arc::clone(&self.gpu_resident),
        )));
    }
}

impl Simulation for BootSim {
    type Snapshot = SessionSnapshot;

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        let mut enter_play = None;
        match &mut self.mode {
            SessionMode::Menu(menu) => {
                menu.fixed_update(step);
                // Enter/click sets play_intent without exiting the EventLoop.
                enter_play = self
                    .play_intent
                    .lock()
                    .ok()
                    .and_then(|mut g| g.take())
                    .filter(|action| action.enters_play());
            }
            SessionMode::Loading(loading) => {
                if let Some(loaded) = loading.poll() {
                    log::info!("Loading done → play");
                    self.mode = SessionMode::Walkable(Box::new(WalkablePlay {
                        world: loaded.world,
                        player: loaded.player,
                        upload_queue: UploadQueue::with_default_budget(),
                        logged_motion: false,
                        spawn: loaded.spawn,
                        bounds: loaded.bounds,
                    }));
                }
            }
            SessionMode::Walkable(play) => {
                handle_debug_toggles(
                    step,
                    &self.overlay_enabled,
                    &self.heatmap_enabled,
                    &self.shadow_technique,
                );
                let input = player_input_from_step(step);
                play.player.fixed_update(step.dt, &input, &play.world);
                // Walked off the map edge / fell below it: back to spawn (the
                // void under the map is also very expensive to ray-march).
                let feet = play.player.feet_position();
                let b = play.bounds;
                let out = feet[0] < b.min.x as f32
                    || feet[0] >= b.max.x as f32
                    || feet[2] < b.min.z as f32
                    || feet[2] >= b.max.z as f32
                    || feet[1] < b.min.y as f32;
                if out {
                    log::info!("left the map at {feet:?}: respawning");
                    play.player = PlayerController::with_default_config(play.spawn.0, play.spawn.1);
                    play.player.snap_to_world(&play.world);
                }
                play.upload_queue.enqueue_dirty(&mut play.world);
                let batch = play.upload_queue.take_budgeted();
                if !batch.is_empty() {
                    let _ = self.upload_tx.send(batch);
                }
                let (mx, mz) = (input.move_x, input.move_z);
                let (dx, dy) = input.look_delta;
                if (mx != 0.0 || mz != 0.0 || dx != 0.0 || dy != 0.0) && !play.logged_motion {
                    log::info!(
                        "walkable input ok: move=({mx:.0},{mz:.0}) look=({dx:.1},{dy:.1}) tick {}",
                        step.tick
                    );
                    play.logged_motion = true;
                }
                if step.tick == 1
                    || step.tick == 60
                    || step.tick == 120
                    || (step.tick > 0 && step.tick.is_multiple_of(300))
                {
                    let pose = play.player.camera_pose();
                    let feet = play.player.feet_position();
                    let eye_m = voxel_bricks::voxels_to_meters(pose.eye[1] - feet[1]);
                    let forward =
                        CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch).forward();
                    log::info!(
                        "walkable physics @ tick {}: grounded={} feet=[{:.3},{:.3},{:.3}] vy={:.3} eye_y={:.3} eye_above_feet_m={:.3} yaw={:.3} pitch={:.3} fwd_y={:.3}",
                        step.tick,
                        play.player.is_grounded(),
                        feet[0],
                        feet[1],
                        feet[2],
                        play.player.velocity()[1],
                        pose.eye[1],
                        eye_m,
                        pose.yaw,
                        pose.pitch,
                        forward.y
                    );
                }
            }
        }
        if let Some(action) = enter_play {
            self.enter_walkable(action);
        }
    }

    fn snapshot(&self) -> Self::Snapshot {
        match &self.mode {
            SessionMode::Menu(menu) => SessionSnapshot::Menu(menu.snapshot()),
            SessionMode::Loading(loading) => SessionSnapshot::Loading(loading.snapshot()),
            SessionMode::Walkable(play) => {
                let pose = play.player.camera_pose();
                SessionSnapshot::Walkable(CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch))
            }
        }
    }
}

struct BootRenderer {
    menu: MenuRenderer,
    walkable: MarchOverlayRenderer,
    gpu_resident: Arc<AtomicU32>,
}

impl Renderer<SessionSnapshot> for BootRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        self.menu.resize(surface);
        // MarchOverlayRenderer has no size-dependent resources beyond the surface
        // the marcher already samples each frame.
        let _ = surface;
    }

    fn render(&mut self, frame: &mut Frame<'_, SessionSnapshot>) {
        // Clone menu snapshot first so we can release the Arc borrow before
        // taking `&mut frame` for clear + text (or the walkable marcher).
        let menu_snap = match frame.sim.current.as_ref() {
            SessionSnapshot::Menu(snap) => Some(snap.clone()),
            SessionSnapshot::Loading(snap) => {
                let block = snap.text_block(frame.target.width, frame.target.height);
                self.menu.draw_block_on_frame(frame, &block);
                // Ingest the world batch here (the screen stays on "Sending the
                // world to the graphics card" while it uploads).
                let resident = self.walkable.poll_uploads(&frame.target);
                self.gpu_resident.store(resident, Ordering::Relaxed);
                return;
            }
            SessionSnapshot::Walkable(_) => None,
        };
        if let Some(snap) = menu_snap {
            self.menu.draw_on_frame(frame, &snap);
        } else {
            self.walkable.render(frame);
        }
    }
}

/// Splash → Main Menu → (New Game / Continue) walkable in one `app::run`.
///
/// CI frame/time limits stay on the menu and exit cleanly. Interactive play
/// never creates a second EventLoop.
pub fn run_boot(config: AppConfig, shadow: ShadowTechnique) -> ExitCode {
    let skip_splash = config.frame_limit.is_some() || config.time_limit.is_some();
    let play_intent = Arc::new(Mutex::new(None));
    let surface_size = Arc::new(Mutex::new((config.width.max(1), config.height.max(1))));

    let (upload_tx, upload_rx) = upload_channel();
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(shadow.pack()));
    let gpu_resident = Arc::new(AtomicU32::new(0));
    let gpu_resident_render = Arc::clone(&gpu_resident);

    let size_for_sim = Arc::clone(&surface_size);
    let size_for_render = Arc::clone(&surface_size);
    let play_for_sim = Arc::clone(&play_intent);
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    log::info!(
        "Voxel-Game {} splash → Main Menu (WP-U01, single EventLoop session)",
        env!("CARGO_PKG_VERSION")
    );

    let result = app::run(
        config,
        BootSim {
            mode: SessionMode::Menu(MenuSim::new(skip_splash, play_for_sim, size_for_sim)),
            play_intent,
            upload_tx,
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            gpu_resident,
        },
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Boot renderer: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
            // Walkable marcher is built now (empty atlas); bricks arrive on
            // the upload channel when the session enters play — still one loop.
            BootRenderer {
                menu: MenuRenderer::new(surface, size_for_render),
                walkable: MarchOverlayRenderer::new(
                    surface,
                    upload_rx,
                    voxel_march::BrickUploadBatch::default(),
                    Arc::clone(&overlay_enabled),
                    Arc::clone(&heatmap_enabled),
                    Arc::clone(&shadow_technique),
                    shadow,
                ),
                gpu_resident: Arc::clone(&gpu_resident_render),
            }
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Boot session exited: {reason:?}");
            // Frame/time limits are CI menu smokes.
            if matches!(reason, ExitReason::FrameLimit) {
                return ExitCode::SUCCESS;
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_intent_enters_walkable_without_second_run_contract() {
        // Documents the routing contract: enters_play actions are consumed by
        // the session mode switch, not by a second app::run / EventLoop::new.
        assert!(MenuAction::Continue.enters_play());
        assert!(MenuAction::NewGame.enters_play());
        assert!(
            !MenuAction::Quit.enters_play(),
            "Quit must exit the one EventLoop, not transition modes"
        );
    }

    #[test]
    fn walkable_snapshot_implements_march_view() {
        let snap = SessionSnapshot::Walkable(CameraSnapshot::TEST_OVER_SLAB);
        assert_eq!(snap.march_camera(), CameraSnapshot::TEST_OVER_SLAB);
    }
}
