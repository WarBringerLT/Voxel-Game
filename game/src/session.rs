//! Boot session: splash → Main Menu → walkable inside **one** `app::run`.

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use voxel_bricks::BrickMap;
use voxel_engine::app::{
    self, AppConfig, ExitReason, Frame, Renderer, Simulation, StepContext, SurfaceInfo,
};
use voxel_field::{FieldMap, StampBudget};
use voxel_march::{
    BrickUploadBatch, CameraSnapshot, MarchView, ShadowTechnique, UPLOAD_CHUNK_BRICKS, UploadQueue,
    batch_brick_positions, batch_residency_delta, nearest_brick_positions, upload_channel,
};
use voxel_player::PlayerController;
use voxel_walkable_map::{apply_garage_door, spring_step};

use crate::loading::{Loading, LoadingSnapshot};
use crate::menu::{MenuAction, MenuRenderer, MenuShot, MenuSim, MenuSnapshot, draw_pause_overlay};
use crate::overlay::{
    MarchOverlayRenderer, handle_debug_toggles, new_overlay_flag, player_input_from_step,
};
use crate::pause::{PauseOutcome, PauseState};
use crate::settings::GameSettings;
use crate::ui_draw::UiDraw;

#[derive(Clone)]
enum SessionSnapshot {
    Menu(Box<MenuSnapshot>),
    Loading(LoadingSnapshot),
    Walkable(Box<PlaySnapshot>),
}

#[derive(Clone)]
struct PlaySnapshot {
    camera: CameraSnapshot,
    pause: PauseState,
    settings: GameSettings,
}

impl MarchView for SessionSnapshot {
    fn march_camera(&self) -> CameraSnapshot {
        match self {
            SessionSnapshot::Walkable(play) => play.camera,
            SessionSnapshot::Menu(_) | SessionSnapshot::Loading(_) => {
                CameraSnapshot::TEST_OVER_SLAB
            }
        }
    }
}

enum SessionMode {
    Menu(Box<MenuSim>),
    Loading(Box<Loading>),
    Walkable(Box<WalkablePlay>),
}

struct WalkablePlay {
    world: BrickMap,
    fields: FieldMap,
    player: PlayerController,
    upload_queue: UploadQueue,
    logged_motion: bool,
    spawn: ([f32; 3], f32),
    bounds: voxel_bricks::VoxelBox,
    pause: PauseState,
    entered: bool,
    gpu_bricks: Vec<voxel_bricks::BrickPos>,
    stream_focus: [f32; 3],
    garage_door: voxel_walkable_map::GarageDoorSpec,
    garage_open: f32,
}

struct BootSim {
    mode: SessionMode,
    play_intent: Arc<Mutex<Option<MenuAction>>>,
    upload_tx: Sender<voxel_march::BrickUploadBatch>,
    overlay_enabled: Arc<AtomicBool>,
    heatmap_enabled: Arc<AtomicBool>,
    shadow_technique: Arc<AtomicU32>,
    gpu_resident: Arc<AtomicU32>,
    settings: Arc<Mutex<GameSettings>>,
    allow_mouse_lock: bool,
    pause_shot: bool,
    surface_size: Arc<Mutex<(u32, u32)>>,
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

    fn apply_live_settings(&self, step: &StepContext<'_>) {
        let Ok(settings) = self.settings.lock() else {
            return;
        };
        step.app.set_vsync(settings.vsync);
        step.app.set_fullscreen(settings.fullscreen);
        step.app.set_max_fps(settings.max_fps);
        self.shadow_technique
            .store(settings.shadow_technique().pack(), Ordering::Relaxed);
        self.overlay_enabled
            .store(settings.show_overlay, Ordering::Relaxed);
    }
}

impl Simulation for BootSim {
    type Snapshot = SessionSnapshot;

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        self.apply_live_settings(step);
        let mut enter_play = None;
        let mut leave_to_menu = false;
        match &mut self.mode {
            SessionMode::Menu(menu) => {
                menu.fixed_update(step);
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
                    let mut pause = PauseState::default();
                    if self.pause_shot {
                        pause.open_pause();
                    }
                    if let Ok(size) = self.surface_size.lock() {
                        pause.surface = *size;
                    }
                    self.mode = SessionMode::Walkable(Box::new(WalkablePlay {
                        world: loaded.world,
                        fields: loaded.fields,
                        player: loaded.player,
                        upload_queue: UploadQueue::with_default_budget(),
                        logged_motion: false,
                        spawn: loaded.spawn,
                        bounds: loaded.bounds,
                        pause,
                        entered: false,
                        gpu_bricks: loaded.gpu_bricks,
                        stream_focus: loaded.spawn.0,
                        garage_door: loaded.garage_door,
                        garage_open: 0.0,
                    }));
                }
            }
            SessionMode::Walkable(play) => {
                if let Ok(size) = self.surface_size.lock() {
                    play.pause.surface = *size;
                }
                if !play.entered {
                    play.entered = true;
                    if self.allow_mouse_lock && !play.pause.open {
                        step.app.request_focus();
                        step.app.set_cursor_captured(true);
                        log::info!("Map loaded: focused window and locked mouse");
                    }
                }
                let (binds, sensitivity) = self
                    .settings
                    .lock()
                    .map(|s| (s.binds.clone(), s.mouse_sensitivity))
                    .unwrap_or_else(|_| (crate::settings::ControlBinds::default(), 1.0));
                handle_debug_toggles(
                    step,
                    &self.overlay_enabled,
                    &self.heatmap_enabled,
                    &self.shadow_technique,
                    play.pause.open,
                    &binds,
                );
                play.player.set_mouse_sensitivity_scale(sensitivity);
                if let Ok(mut settings) = self.settings.lock() {
                    let before = settings.show_overlay;
                    settings.show_overlay = self.overlay_enabled.load(Ordering::Relaxed);
                    if settings.show_overlay != before {
                        settings.save();
                    }
                    match play.pause.tick(step, &mut settings, self.allow_mouse_lock) {
                        PauseOutcome::MainMenu => leave_to_menu = true,
                        PauseOutcome::Quit => step.app.request_exit(),
                        PauseOutcome::None => {}
                    }
                }
                if !play.pause.open {
                    let input = player_input_from_step(step, &binds);
                    play.player.fixed_update(step.dt, &input, &play.world);
                    let feet = play.player.feet_position();
                    let b = play.bounds;
                    let out = feet[0] < b.min.x as f32
                        || feet[0] >= b.max.x as f32
                        || feet[2] < b.min.z as f32
                        || feet[2] >= b.max.z as f32
                        || feet[1] < b.min.y as f32;
                    if out {
                        log::info!("left the map at {feet:?}: respawning");
                        play.player =
                            PlayerController::with_default_config(play.spawn.0, play.spawn.1);
                        play.player.snap_to_world(&play.world);
                    }
                    let target = if play.garage_door.contains_xz(feet[0], feet[2], 280.0) {
                        1.0
                    } else {
                        0.0
                    };
                    let next_open = spring_step(play.garage_open, target, step.dt);
                    if (next_open - play.garage_open).abs() > 0.002 {
                        play.garage_open = next_open;
                        apply_garage_door(&mut play.world, play.garage_door, play.garage_open);
                    }
                    let dx = feet[0] - play.stream_focus[0];
                    let dz = feet[2] - play.stream_focus[2];
                    if dx * dx + dz * dz > 800.0 * 800.0 {
                        let next = nearest_brick_positions(
                            &play.world,
                            feet,
                            crate::loading::GPU_BRICK_WINDOW,
                        );
                        let delta = batch_residency_delta(&play.world, &play.gpu_bricks, &next);
                        if !delta.is_empty() {
                            let removals: Vec<_> = delta
                                .updates
                                .iter()
                                .filter(|u| u.removed)
                                .cloned()
                                .collect();
                            if !removals.is_empty() {
                                let _ = self.upload_tx.send(BrickUploadBatch {
                                    updates: removals,
                                    upload_bytes: 0,
                                });
                            }
                            let adds: Vec<_> = delta
                                .updates
                                .iter()
                                .filter(|u| !u.removed)
                                .map(|u| u.pos)
                                .collect();
                            for chunk in adds.chunks(UPLOAD_CHUNK_BRICKS) {
                                let _ = self
                                    .upload_tx
                                    .send(batch_brick_positions(&play.world, chunk));
                            }
                        }
                        play.gpu_bricks = next;
                        play.stream_focus = feet;
                    }
                    // Idle fields stamp nothing. Harvest / driven tools only
                    // dirty columns; this budget keeps large fields cheap.
                    let _ = play
                        .fields
                        .stamp_budgeted(&mut play.world, StampBudget::default());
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
                }
            }
        }
        if leave_to_menu {
            log::info!("Pause → Main Menu (same EventLoop)");
            let settings = Arc::clone(&self.settings);
            self.mode = SessionMode::Menu(Box::new(MenuSim::new(
                true,
                Arc::clone(&self.play_intent),
                Arc::clone(&self.surface_size),
                settings,
                MenuShot::Main,
            )));
            step.app.set_cursor_captured(false);
        }
        if let Some(action) = enter_play {
            self.enter_walkable(action);
        }
    }

    fn snapshot(&self) -> Self::Snapshot {
        match &self.mode {
            SessionMode::Menu(menu) => SessionSnapshot::Menu(Box::new(menu.snapshot())),
            SessionMode::Loading(loading) => SessionSnapshot::Loading(loading.snapshot()),
            SessionMode::Walkable(play) => {
                let pose = play.player.camera_pose();
                let settings = self.settings.lock().map(|s| s.clone()).unwrap_or_default();
                SessionSnapshot::Walkable(Box::new(PlaySnapshot {
                    camera: CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch),
                    pause: play.pause.clone(),
                    settings,
                }))
            }
        }
    }
}

struct BootRenderer {
    menu: MenuRenderer,
    walkable: MarchOverlayRenderer,
    ui: UiDraw,
    gpu_resident: Arc<AtomicU32>,
    settings: Arc<Mutex<GameSettings>>,
}

impl Renderer<SessionSnapshot> for BootRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        self.menu.resize(surface);
        let _ = surface;
    }

    fn render(&mut self, frame: &mut Frame<'_, SessionSnapshot>) {
        if let Ok(settings) = self.settings.lock() {
            self.walkable.apply_settings(&settings);
        }
        let menu_snap = match frame.sim.current.as_ref() {
            SessionSnapshot::Menu(snap) => Some((**snap).clone()),
            SessionSnapshot::Loading(snap) => {
                let block = snap.text_block(frame.target.width, frame.target.height);
                self.menu.draw_block_on_frame(frame, &block);
                let resident = self.walkable.poll_uploads(&frame.target);
                self.gpu_resident.store(resident, Ordering::Relaxed);
                return;
            }
            SessionSnapshot::Walkable(_) => None,
        };
        if let Some(snap) = menu_snap {
            self.menu.draw_on_frame(frame, &snap);
        } else {
            let play = match frame.sim.current.as_ref() {
                SessionSnapshot::Walkable(play) => play.clone(),
                _ => return,
            };
            self.walkable.render(frame);
            if play.pause.open {
                self.ui.begin();
                let settings_snap = play.pause.settings_open.then(|| {
                    let shown = play.pause.ui.shown(&play.settings).clone();
                    MenuSnapshot::settings_view(shown, &play.pause.ui)
                });
                draw_pause_overlay(
                    &mut self.ui,
                    frame.target.width,
                    frame.target.height,
                    play.pause.selected,
                    play.pause.hover,
                    play.pause.pressed,
                    settings_snap.as_ref(),
                );
                self.ui.encode(
                    frame.target.queue,
                    frame.target.encoder,
                    frame.target.view,
                    (frame.target.width, frame.target.height),
                );
            }
        }
    }
}

pub fn run_boot(
    config: AppConfig,
    shadow: ShadowTechnique,
    shot: MenuShot,
    pause_shot: bool,
    allow_mouse_lock: bool,
    direct_play: bool,
) -> ExitCode {
    let skip_splash = config.frame_limit.is_some() || config.time_limit.is_some() || pause_shot;
    let play_intent = Arc::new(Mutex::new(None));
    let surface_size = Arc::new(Mutex::new((config.width.max(1), config.height.max(1))));
    let mut loaded = GameSettings::load();
    loaded.shadow_technique = shadow.as_str().into();
    let settings = Arc::new(Mutex::new(loaded));

    let (upload_tx, upload_rx) = upload_channel();
    let overlay_enabled = new_overlay_flag();
    if let Ok(s) = settings.lock() {
        overlay_enabled.store(s.show_overlay, Ordering::Relaxed);
    }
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
    let settings_for_sim = Arc::clone(&settings);
    let settings_for_render = Arc::clone(&settings);

    log::info!(
        "Voxel-Game {} splash → Main Menu (single EventLoop session)",
        env!("CARGO_PKG_VERSION")
    );

    let start_mode = if pause_shot || direct_play {
        SessionMode::Loading(Box::new(Loading::start(
            MenuAction::NewGame,
            upload_tx.clone(),
            Arc::clone(&gpu_resident),
        )))
    } else {
        SessionMode::Menu(Box::new(MenuSim::new(
            skip_splash,
            play_for_sim,
            size_for_sim,
            Arc::clone(&settings),
            shot,
        )))
    };

    let result = app::run(
        config,
        BootSim {
            mode: start_mode,
            play_intent,
            upload_tx,
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            gpu_resident,
            settings: settings_for_sim,
            allow_mouse_lock,
            pause_shot,
            surface_size,
        },
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Boot renderer: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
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
                ui: UiDraw::new(surface.device, surface.queue, surface.format),
                gpu_resident: Arc::clone(&gpu_resident_render),
                settings: settings_for_render,
            }
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Boot session exited: {reason:?}");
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
        assert!(MenuAction::Continue.enters_play());
        assert!(MenuAction::NewGame.enters_play());
        assert!(!MenuAction::Quit.enters_play());
    }

    #[test]
    fn walkable_snapshot_implements_march_view() {
        let snap = SessionSnapshot::Walkable(Box::new(PlaySnapshot {
            camera: CameraSnapshot::TEST_OVER_SLAB,
            pause: PauseState::default(),
            settings: GameSettings::default(),
        }));
        assert_eq!(snap.march_camera(), CameraSnapshot::TEST_OVER_SLAB);
    }
}
