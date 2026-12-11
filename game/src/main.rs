//! Voxel-Game executable.
//!
//! **WP-U01 (default):** in-process splash → Main Menu (New/Continue/Load/Settings
//! stubs; Quit exits). New Game / Continue open the walkable test build.
//!
//! **`--walkable`:** skip the menu and enter WP-I01 walkable directly.
//! **`--march-smoke`:** tiny fly-cam slab for WP-E06 regression only.
//! **`--debris-smoke`:** cut ~1k leave-world cubes (WP-E09) over a small slab.

mod menu;

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use voxel_blocks::BlockTable;
use voxel_bricks::BrickMap;
use voxel_debris::{
    CutQuery, DebrisConfig, DebrisDrawer, DebrisInstance, DebrisStore, E09_AIRBORNE_ACCEPTANCE,
};
use voxel_engine::app::{
    self, AppConfig, Frame, InputScript, Renderer, Simulation, StepContext, SurfaceInfo,
};
use voxel_engine::gpu::AdapterPolicy;
use voxel_engine::input::KeyCode;
use voxel_march::{
    CameraSnapshot, FlyCamera, MarchRenderer, MarchView, ShadowTechnique, UploadQueue,
    batch_all_bricks, upload_channel,
};
use voxel_perf_hud::{DisplayInfo, PerfOverlay};
use voxel_player::{PlayerController, PlayerInput};
use voxel_walkable_map::{WalkableMap, build_walkable_map};

use menu::MenuAction;

const USAGE: &str = "\
Usage: voxel_game [OPTIONS]

Default (WP-U01): in-process splash → Main Menu. New Game / Continue open the
walkable test map (WP-I01). Load Save / Multiplayer / Settings are stubs. Quit
exits. English UI.

Options:
  --frames <N>         Present N frames, then exit 0
  --seconds <N>        Run for N wall-clock seconds, then exit 0
  --width <PX>         Window width in physical pixels (default 1920)
  --height <PX>        Window height in physical pixels (default 1080)
  --adapter <TEXT>     Only consider adapters whose name contains TEXT
  --require-nvidia     Exit with an error unless a discrete NVIDIA GPU is selected
  --no-vsync           Prefer Mailbox/Immediate present when available
  --stats <PATH>       Write frame-time summary to PATH on exit
  --capture <PATH>     Write one presented frame (PPM); needs --frames or --seconds
  --demo-input         Script WASD / look / jump (for unattended walkable tests)
  --walkable           Skip menu; enter walkable test build directly (WP-I01)
  --march-smoke        Fly over a tiny test slab (WP-E06 smoke; not the walkable map)
  --shadow <MODE>      Shadow technique: cascades (default) | ray-taps | off (WP-E10)
  --debris-smoke       Cut ~1k leave-world debris over a slab (WP-E09)
  -h, --help           Print this help

Exit codes: 0 = OK, 1 = GPU/runtime failure, 2 = bad arguments

Main Menu: Up/Down (or W/S) + Enter, or click an entry. Escape / Quit exits.

Walkable controls: click to capture the mouse, WASD move, Shift sprint,
Space jump, mouse look, F3 toggles the perf overlay (on by default), F4 toggles
the ray-step heatmap (WP-E07), F5 cycles shadow technique Cascades/Ray taps/Off
(WP-E10; full Settings UI is WP-U02), Escape releases capture then exits, close
the window to quit.

Unattended menu smoke (CI):
  voxel_game --frames 60 --width 800 --height 600 --capture out.ppm

Unattended walkable smoke (owner PC):
  voxel_game --walkable --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt

WP-E06 march regression:
  voxel_game --march-smoke --require-nvidia --seconds 3 --capture out.ppm

WP-E09 leave-world debris:
  voxel_game --debris-smoke --frames 120 --width 800 --height 600 --capture out.ppm";

#[derive(Debug)]
struct Cli {
    policy: AdapterPolicy,
    frames: Option<u64>,
    seconds: Option<f64>,
    width: u32,
    height: u32,
    vsync: bool,
    stats: Option<String>,
    capture: Option<String>,
    demo_input: bool,
    walkable: bool,
    march_smoke: bool,
    shadow: ShadowTechnique,
    debris_smoke: bool,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            policy: AdapterPolicy::default(),
            frames: None,
            seconds: None,
            width: app::DEFAULT_WIDTH,
            height: app::DEFAULT_HEIGHT,
            vsync: true,
            stats: None,
            capture: None,
            demo_input: false,
            walkable: false,
            march_smoke: false,
            shadow: ShadowTechnique::Cascades,
            debris_smoke: false,
        }
    }
}

#[derive(Debug)]
enum Command {
    Run(Box<Cli>),
    Help,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut cli = Cli::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--require-nvidia" => cli.policy.require_nvidia_discrete = true,
            "--no-vsync" => cli.vsync = false,
            "--demo-input" => cli.demo_input = true,
            "--walkable" => cli.walkable = true,
            "--march-smoke" => cli.march_smoke = true,
            "--shadow" => {
                let value = args.next().ok_or("--shadow needs cascades|ray-taps|off")?;
                cli.shadow = ShadowTechnique::parse(&value).ok_or_else(|| {
                    format!("--shadow expected cascades|ray-taps|off, got {value:?}")
                })?;
            }
            "--debris-smoke" => cli.debris_smoke = true,
            "--adapter" => {
                cli.policy.name_filter = Some(args.next().ok_or("--adapter needs a value")?);
            }
            "--frames" => {
                let value = args.next().ok_or("--frames needs a value")?;
                cli.frames = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--frames needs an integer, got {value:?}"))?,
                );
            }
            "--seconds" => {
                let value = args.next().ok_or("--seconds needs a value")?;
                let seconds: f64 = value
                    .parse()
                    .map_err(|_| format!("--seconds needs a number, got {value:?}"))?;
                if seconds <= 0.0 {
                    return Err("--seconds must be > 0".to_owned());
                }
                cli.seconds = Some(seconds);
            }
            "--width" => {
                let value = args.next().ok_or("--width needs a value")?;
                cli.width = value
                    .parse()
                    .map_err(|_| format!("--width needs an integer, got {value:?}"))?;
            }
            "--height" => {
                let value = args.next().ok_or("--height needs a value")?;
                cli.height = value
                    .parse()
                    .map_err(|_| format!("--height needs an integer, got {value:?}"))?;
            }
            "--stats" => {
                cli.stats = Some(args.next().ok_or("--stats needs a path")?);
            }
            "--capture" => {
                cli.capture = Some(args.next().ok_or("--capture needs a path")?);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if cli.capture.is_some() && cli.frames.is_none() && cli.seconds.is_none() {
        return Err(
            "--capture requires --frames or --seconds so the run ends on its own".to_owned(),
        );
    }
    Ok(Command::Run(Box::new(cli)))
}

fn init_logging() {
    env_logger::Builder::new()
        .filter_level(log::LevelFilter::Info)
        .filter_module("wgpu_core", log::LevelFilter::Warn)
        .filter_module("wgpu_hal", log::LevelFilter::Warn)
        .filter_module("naga", log::LevelFilter::Warn)
        .parse_default_env()
        .init();
}

/// Shared on/off for the F3 overlay (sim toggles, render reads).
fn new_overlay_flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

/// Applies one F3 edge to the shared flag. Returns the new enabled state.
fn apply_f3_toggle(flag: &AtomicBool, f3_pressed: bool) -> bool {
    if f3_pressed {
        let was = flag.fetch_xor(true, Ordering::SeqCst);
        !was
    } else {
        flag.load(Ordering::SeqCst)
    }
}

fn player_input_from_step(step: &StepContext<'_>) -> PlayerInput {
    PlayerInput {
        move_x: step.input.axis(KeyCode::KeyA, KeyCode::KeyD),
        move_z: step.input.axis(KeyCode::KeyS, KeyCode::KeyW),
        jump: step.input.key_pressed(KeyCode::Space),
        sprint: step.input.key_down(KeyCode::ShiftLeft),
        look_delta: step.input.mouse_delta(),
    }
}

fn handle_debug_toggles(
    step: &StepContext<'_>,
    overlay_enabled: &AtomicBool,
    heatmap_enabled: &AtomicBool,
    shadow_technique: &AtomicU32,
) {
    if step.input.key_pressed(KeyCode::F3) {
        let on = apply_f3_toggle(overlay_enabled, true);
        log::info!("F3: performance overlay {}", if on { "on" } else { "off" });
    }
    if step.input.key_pressed(KeyCode::F4) {
        let on = apply_f3_toggle(heatmap_enabled, true);
        log::info!("F4: ray-step heatmap {}", if on { "on" } else { "off" });
    }
    if step.input.key_pressed(KeyCode::F5) {
        let cur = ShadowTechnique::from_packed(shadow_technique.load(Ordering::Relaxed))
            .unwrap_or(ShadowTechnique::Cascades);
        let next = cur.next();
        shadow_technique.store(next.pack(), Ordering::Relaxed);
        log::info!("F5: shadow technique → {}", next.label());
    }
    if step
        .input
        .mouse_button_pressed(voxel_engine::input::MouseButton::Left)
        && !step.input.cursor_captured()
    {
        step.app.set_cursor_captured(true);
    }
}

/// March pass + WP-E12 perf overlay composited on top.
struct MarchOverlayRenderer {
    march: MarchRenderer,
    overlay: PerfOverlay,
    overlay_enabled: Arc<AtomicBool>,
    heatmap_enabled: Arc<AtomicBool>,
    shadow_technique: Arc<AtomicU32>,
    adapter_name: String,
    log_overlay_once: bool,
}

impl MarchOverlayRenderer {
    fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: std::sync::mpsc::Receiver<voxel_march::BrickUploadBatch>,
        initial: voxel_march::BrickUploadBatch,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        initial_shadow: ShadowTechnique,
    ) -> Self {
        let mut march = MarchRenderer::new(surface, upload_rx, BlockTable::builtin());
        march.upload_initial(surface.device, surface.queue, initial);
        march.set_shadow_technique(initial_shadow);
        shadow_technique.store(initial_shadow.pack(), Ordering::Relaxed);
        log::info!(
            "march: {} bricks resident on GPU (skips on; F4 = heatmap; F5 = shadow; technique={})",
            march.hud.resident_bricks,
            initial_shadow.label()
        );
        Self {
            march,
            overlay: PerfOverlay::new(surface.device, surface.queue, surface.format),
            overlay_enabled,
            heatmap_enabled,
            shadow_technique,
            adapter_name: surface.gpu.adapter_summary().name.clone(),
            log_overlay_once: true,
        }
    }
}

impl<S> Renderer<S> for MarchOverlayRenderer
where
    S: MarchView,
{
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.march
            .set_heatmap_enabled(self.heatmap_enabled.load(Ordering::Relaxed));
        if let Some(tech) =
            ShadowTechnique::from_packed(self.shadow_technique.load(Ordering::Relaxed))
        {
            self.march.set_shadow_technique(tech);
        }
        self.march.render(frame);

        let enabled = self.overlay_enabled.load(Ordering::Relaxed);
        self.overlay.set_enabled(enabled);
        if !enabled {
            return;
        }
        self.overlay.set_display_info(DisplayInfo {
            adapter_name: self.adapter_name.clone(),
            width: frame.target.width,
            height: frame.target.height,
        });
        if !frame.dt.is_zero() {
            self.overlay.push_frame_time(frame.dt);
        }
        let cost = self.overlay.draw(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (frame.target.width, frame.target.height),
        );
        if self.log_overlay_once && frame.index == 1 {
            self.log_overlay_once = false;
            log::info!(
                "perf overlay draw ok (CPU encode {} µs, adapter {:?})",
                cost.cpu_micros,
                self.adapter_name
            );
        }
    }
}

fn build_script(cli: &Cli) -> Option<InputScript> {
    if !cli.demo_input {
        return None;
    }
    // Walkable pad is only ~9.75 m across (~384 voxels). Real walk speed is
    // ~4.5 m/s, so a long W hold walks off the +Z edge into empty sky.
    //
    // Horizon-level FP: keep pitch at 0 (no scripted look-down). Standing eye
    // is ~1.6 m above feet; with VFOV 70° the upper ~half of the frame must be
    // sky and the lower half nearby grass. Any look-down reintroduces the
    // bird's-eye grid. Short strafe + late jump; F3 off before capture.
    //
    // Pair with --seconds ≥ 3 (or --frames past the capture index).
    Some(
        InputScript::new()
            .hold_key(
                Duration::from_millis(200),
                Duration::from_millis(200),
                KeyCode::KeyW,
            )
            .hold_key(
                Duration::from_millis(500),
                Duration::from_millis(120),
                KeyCode::KeyD,
            )
            .hold_key(
                Duration::from_millis(900),
                Duration::from_millis(50),
                KeyCode::F3,
            )
            .hold_key(
                Duration::from_millis(2200),
                Duration::from_millis(80),
                KeyCode::Space,
            ),
    )
}

fn capture_frame_index(cli: &Cli) -> Option<(u64, String)> {
    let path = cli.capture.as_ref()?.clone();
    let index = cli.frames.map(|n| n.saturating_sub(5).max(1)).unwrap_or(60);
    Some((index, path))
}

fn app_config_from_cli(cli: &Cli, title: &str) -> AppConfig {
    let mut config = AppConfig {
        title: title.to_owned(),
        width: cli.width.max(64),
        height: cli.height.max(64),
        vsync: cli.vsync,
        adapter: cli.policy.clone(),
        frame_limit: cli.frames,
        time_limit: cli.seconds.map(Duration::from_secs_f64),
        capture_frame: capture_frame_index(cli),
        stats_path: cli.stats.clone(),
        script: build_script(cli),
        ..AppConfig::default()
    };
    if cli.frames.is_some() || cli.seconds.is_some() {
        config.capture_cursor = false;
        config.fullscreen = false;
    }
    config
}

fn run(cli: Cli) -> ExitCode {
    if cli.debris_smoke {
        return run_debris_smoke(cli);
    }
    if cli.march_smoke {
        return run_march_smoke(cli);
    }
    if cli.walkable {
        return run_walkable(cli);
    }

    // Default: splash → Main Menu. New Game / Continue open walkable in-process.
    let config = app_config_from_cli(&cli, "Voxel-Game");
    // Menu runs without demo WASD script (that is for the walkable path).
    let mut menu_cli = cli;
    let menu_config = {
        let mut c = config;
        c.script = None;
        c.capture_cursor = false;
        c
    };
    match menu::run_menu(menu_config) {
        Ok(MenuAction::Quit) => ExitCode::SUCCESS,
        Ok(MenuAction::NewGame) | Ok(MenuAction::Continue) => {
            // Fresh walkable run after the menu window closed cleanly.
            menu_cli.demo_input = false;
            run_walkable(menu_cli)
        }
        Err(code) => code,
    }
}

fn run_walkable(cli: Cli) -> ExitCode {
    log::info!(
        "Voxel-Game {} walkable test build (WP-I01)",
        env!("CARGO_PKG_VERSION")
    );

    let WalkableMap { world, meta } = build_walkable_map(0);
    log::info!(
        "map id={} bricks={} spawn feet={:?} yaw={:.2}",
        meta.stock_map_id,
        world.brick_count(),
        meta.spawn.position_voxels,
        meta.spawn.yaw_radians
    );

    let initial = batch_all_bricks(&world);
    let (upload_tx, upload_rx) = upload_channel();

    let spawn = meta.spawn;
    let mut player =
        PlayerController::with_default_config(spawn.position_voxels, spawn.yaw_radians);
    player.snap_to_world(&world);
    log::info!(
        "walkable spawn grounded={} feet_y={:.3} solid_under={}",
        player.is_grounded(),
        player.feet_position()[1],
        world.is_solid_at(meta.landmarks.spawn_solid_under)
    );

    struct WalkableSim {
        world: BrickMap,
        player: PlayerController,
        upload_tx: Sender<voxel_march::BrickUploadBatch>,
        upload_queue: UploadQueue,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        logged_motion: bool,
    }

    impl Simulation for WalkableSim {
        type Snapshot = CameraSnapshot;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            handle_debug_toggles(
                step,
                &self.overlay_enabled,
                &self.heatmap_enabled,
                &self.shadow_technique,
            );
            let input = player_input_from_step(step);
            self.player.fixed_update(step.dt, &input, &self.world);
            self.upload_queue.enqueue_dirty(&mut self.world);
            let batch = self.upload_queue.take_budgeted();
            if !batch.is_empty() {
                let _ = self.upload_tx.send(batch);
            }
            let (mx, mz) = (input.move_x, input.move_z);
            let (dx, dy) = input.look_delta;
            if (mx != 0.0 || mz != 0.0 || dx != 0.0 || dy != 0.0) && !self.logged_motion {
                log::info!(
                    "walkable input ok: move=({mx:.0},{mz:.0}) look=({dx:.1},{dy:.1}) tick {}",
                    step.tick
                );
                self.logged_motion = true;
            }
            // Periodic grounded/feet log for fall-through triage (and after demo settles).
            // Positions are inch-voxels (D29); also log metres so eye≈64 is not read as 64 m.
            if step.tick == 1
                || step.tick == 60
                || step.tick == 120
                || (step.tick > 0 && step.tick.is_multiple_of(300))
            {
                let pose = self.player.camera_pose();
                let feet = self.player.feet_position();
                let eye_m = voxel_bricks::voxels_to_meters(pose.eye[1] - feet[1]);
                let forward =
                    voxel_march::CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch)
                        .forward();
                log::info!(
                    "walkable physics @ tick {}: grounded={} feet=[{:.3},{:.3},{:.3}] vy={:.3} eye_y={:.3} eye_above_feet_m={:.3} yaw={:.3} pitch={:.3} fwd_y={:.3}",
                    step.tick,
                    self.player.is_grounded(),
                    feet[0],
                    feet[1],
                    feet[2],
                    self.player.velocity()[1],
                    pose.eye[1],
                    eye_m,
                    pose.yaw,
                    pose.pitch,
                    forward.y
                );
            }
        }

        fn snapshot(&self) -> Self::Snapshot {
            let pose = self.player.camera_pose();
            CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch)
        }
    }

    let config = app_config_from_cli(&cli, "Voxel-Game (walkable)");
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(cli.shadow.pack()));
    let initial_shadow = cli.shadow;
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    let result = app::run(
        config,
        WalkableSim {
            world,
            player,
            upload_tx,
            upload_queue: UploadQueue::with_default_budget(),
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            logged_motion: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Renderer factory: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
            MarchOverlayRenderer::new(
                surface,
                upload_rx,
                initial,
                Arc::clone(&overlay_enabled),
                Arc::clone(&heatmap_enabled),
                Arc::clone(&shadow_technique),
                initial_shadow,
            )
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Exited: {reason:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

/// Snapshot for WP-E09 debris smoke: camera + leave-world instances.
#[derive(Clone)]
struct DebrisSmokeView {
    camera: CameraSnapshot,
    instances: Arc<[DebrisInstance]>,
    dirty_count: u32,
    airborne: u32,
}

impl MarchView for DebrisSmokeView {
    fn march_camera(&self) -> CameraSnapshot {
        self.camera
    }
}

struct DebrisSmokeRenderer {
    base: MarchOverlayRenderer,
    debris: DebrisDrawer,
    logged: bool,
}

impl DebrisSmokeRenderer {
    fn new(
        surface: &SurfaceInfo<'_>,
        upload_rx: Receiver<voxel_march::BrickUploadBatch>,
        initial: voxel_march::BrickUploadBatch,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        initial_shadow: ShadowTechnique,
    ) -> Self {
        let mut debris = DebrisDrawer::new(surface.device, surface.format, BlockTable::builtin());
        debris.resize(surface.device, surface.width, surface.height);
        Self {
            base: MarchOverlayRenderer::new(
                surface,
                upload_rx,
                initial,
                overlay_enabled,
                heatmap_enabled,
                shadow_technique,
                initial_shadow,
            ),
            debris,
            logged: false,
        }
    }
}

impl Renderer<DebrisSmokeView> for DebrisSmokeRenderer {
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        self.debris
            .resize(surface.device, surface.width, surface.height);
    }

    fn render(&mut self, frame: &mut Frame<'_, DebrisSmokeView>) {
        self.base.render(frame);

        let view = &frame.sim.current;
        let aspect = frame.target.width as f32 / frame.target.height.max(1) as f32;
        let view_proj = view.camera.view_projection(aspect, 70.0_f32.to_radians());
        self.debris
            .draw(&mut frame.target, view_proj, &view.instances);

        if !self.logged && frame.index == 1 {
            self.logged = true;
            log::info!(
                "debris smoke: airborne={} dirty={} instances={}",
                view.airborne,
                view.dirty_count,
                view.instances.len()
            );
        }
    }
}

fn run_debris_smoke(cli: Cli) -> ExitCode {
    use voxel_bricks::{VoxelBox, VoxelPos};

    log::info!(
        "Voxel-Game {} debris smoke (WP-E09 leave-world)",
        env!("CARGO_PKG_VERSION")
    );

    let blocks = BlockTable::builtin();
    let mut world = BrickMap::new();
    if let Err(error) = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(-48, 0, -48), [96, 1, 96]),
        1,
    ) {
        log::error!("ground fill failed: {error}");
        return ExitCode::from(1);
    }
    // Cuttable carpet above the slab.
    if let Err(error) = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(-40, 1, -40), [80, 1, 80]),
        13,
    ) {
        log::error!("crop fill failed: {error}");
        return ExitCode::from(1);
    }

    let mut debris = DebrisStore::new();
    let stats = debris.cut_and_leave(
        &mut world,
        blocks,
        &CutQuery::box_cuttable(
            VoxelBox::from_min_size(VoxelPos::new(-40, 1, -40), [80, 1, 80]),
            E09_AIRBORNE_ACCEPTANCE as u32,
        ),
        [0.0, 14.0, 0.0],
    );
    log::info!(
        "cut: removed={} spawned={} surplus={} dirty_bricks={}",
        stats.removed,
        stats.spawned,
        stats.surplus,
        world.dirty_count()
    );
    let _ = world.drain_dirty();

    let initial = batch_all_bricks(&world);
    let (upload_tx, upload_rx) = upload_channel();

    struct DebrisSim {
        world: BrickMap,
        debris: DebrisStore,
        config: DebrisConfig,
        cam: FlyCamera,
        upload_tx: Sender<voxel_march::BrickUploadBatch>,
        upload_queue: UploadQueue,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        logged_clean: bool,
    }

    impl Simulation for DebrisSim {
        type Snapshot = DebrisSmokeView;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            handle_debug_toggles(
                step,
                &self.overlay_enabled,
                &self.heatmap_enabled,
                &self.shadow_technique,
            );
            self.cam.integrate(step.input, step.dt);
            self.debris.fixed_update(step.dt, &self.world, &self.config);
            self.upload_queue.enqueue_dirty(&mut self.world);
            let batch = self.upload_queue.take_budgeted();
            if !batch.is_empty() {
                let _ = self.upload_tx.send(batch);
            }
            if !self.logged_clean && step.tick == 60 {
                self.logged_clean = true;
                log::info!(
                    "debris tick 60: airborne={} dirty={} (must stay 0 after cut)",
                    self.debris.airborne_count(),
                    self.world.dirty_count()
                );
            }
        }

        fn snapshot(&self) -> Self::Snapshot {
            DebrisSmokeView {
                camera: self.cam.snapshot(),
                instances: self.debris.instances().into(),
                dirty_count: self.world.dirty_count() as u32,
                airborne: self.debris.airborne_count() as u32,
            }
        }
    }

    let cam = FlyCamera {
        eye: [0.0, 28.0, -55.0],
        yaw: 0.0,
        pitch: -0.4,
        ..FlyCamera::default()
    };

    let config = app_config_from_cli(&cli, "Voxel-Game (debris smoke)");
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(cli.shadow.pack()));
    let initial_shadow = cli.shadow;
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    let result = app::run(
        config,
        DebrisSim {
            world,
            debris,
            config: DebrisConfig::default(),
            cam,
            upload_tx,
            upload_queue: UploadQueue::with_default_budget(),
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            logged_clean: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            DebrisSmokeRenderer::new(
                surface,
                upload_rx,
                initial,
                Arc::clone(&overlay_enabled),
                Arc::clone(&heatmap_enabled),
                Arc::clone(&shadow_technique),
                initial_shadow,
            )
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Exited: {reason:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

fn run_march_smoke(cli: Cli) -> ExitCode {
    use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

    log::info!(
        "Voxel-Game {} march smoke (WP-E06)",
        env!("CARGO_PKG_VERSION")
    );

    let mut world = BrickMap::new();
    if let Err(error) = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(0, 0, 0), [96, 8, 96]),
        2,
    ) {
        log::error!("test map fill failed: {error}");
        return ExitCode::from(1);
    }
    let _ = world.fill(
        VoxelBox::from_min_size(VoxelPos::new(40, 8, 40), [8, 12, 8]),
        5,
    );

    let initial = batch_all_bricks(&world);
    let (upload_tx, upload_rx) = upload_channel();

    struct MarchSim {
        cam: FlyCamera,
        _upload_tx: Sender<voxel_march::BrickUploadBatch>,
        overlay_enabled: Arc<AtomicBool>,
        heatmap_enabled: Arc<AtomicBool>,
        shadow_technique: Arc<AtomicU32>,
        logged_motion: bool,
    }

    impl Simulation for MarchSim {
        type Snapshot = CameraSnapshot;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            handle_debug_toggles(
                step,
                &self.overlay_enabled,
                &self.heatmap_enabled,
                &self.shadow_technique,
            );
            self.cam.integrate(step.input, step.dt);
            let move_x = step.input.axis(KeyCode::KeyA, KeyCode::KeyD);
            let move_z = step.input.axis(KeyCode::KeyS, KeyCode::KeyW);
            let (mx, my) = step.input.mouse_delta();
            if (move_x != 0.0 || move_z != 0.0 || mx != 0.0 || my != 0.0) && !self.logged_motion {
                log::info!("march smoke input ok at tick {}", step.tick);
                self.logged_motion = true;
            }
        }

        fn snapshot(&self) -> Self::Snapshot {
            self.cam.snapshot()
        }
    }

    let config = app_config_from_cli(&cli, "Voxel-Game (march smoke)");
    let overlay_enabled = new_overlay_flag();
    let heatmap_enabled = Arc::new(AtomicBool::new(false));
    let shadow_technique = Arc::new(AtomicU32::new(cli.shadow.pack()));
    let initial_shadow = cli.shadow;
    let overlay_for_sim = Arc::clone(&overlay_enabled);
    let heatmap_for_sim = Arc::clone(&heatmap_enabled);
    let shadow_for_sim = Arc::clone(&shadow_technique);

    let result = app::run(
        config,
        MarchSim {
            cam: FlyCamera::default(),
            _upload_tx: upload_tx,
            overlay_enabled: overlay_for_sim,
            heatmap_enabled: heatmap_for_sim,
            shadow_technique: shadow_for_sim,
            logged_motion: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            MarchOverlayRenderer::new(
                surface,
                upload_rx,
                initial,
                Arc::clone(&overlay_enabled),
                Arc::clone(&heatmap_enabled),
                Arc::clone(&shadow_technique),
                initial_shadow,
            )
        },
    );

    match result {
        Ok(reason) => {
            log::info!("Exited: {reason:?}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            log::error!("{error}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    init_logging();
    match parse_args(std::env::args().skip(1)) {
        Ok(Command::Run(cli)) => run(*cli),
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_walkable_map::STOCK_MAP_ID;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn frames_seconds_and_capture_parse() {
        let Command::Run(cli) = parse(&[
            "--frames",
            "90",
            "--seconds",
            "2.5",
            "--capture",
            "out.ppm",
            "--stats",
            "stats.txt",
            "--demo-input",
            "--width",
            "800",
            "--height",
            "600",
            "--no-vsync",
        ])
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.frames, Some(90));
        assert_eq!(cli.seconds, Some(2.5));
        assert_eq!(cli.capture.as_deref(), Some("out.ppm"));
        assert_eq!(cli.stats.as_deref(), Some("stats.txt"));
        assert!(cli.demo_input);
        assert!(!cli.walkable);
        assert!(!cli.march_smoke);
        assert!(!cli.debris_smoke);
        assert_eq!((cli.width, cli.height), (800, 600));
        assert!(!cli.vsync);
        assert_eq!(capture_frame_index(&cli), Some((85, "out.ppm".to_owned())));
    }

    #[test]
    fn capture_without_a_limit_is_rejected() {
        assert!(parse(&["--capture", "x.ppm"]).is_err());
        assert!(parse(&["--capture", "x.ppm", "--seconds", "1"]).is_ok());
    }

    #[test]
    fn help_and_legacy_flags() {
        assert!(matches!(parse(&["--help"]).unwrap(), Command::Help));
        let Command::Run(cli) = parse(&["--require-nvidia", "--adapter", "RTX"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.policy.require_nvidia_discrete);
        assert_eq!(cli.policy.name_filter.as_deref(), Some("RTX"));
        let Command::Run(cli) = parse(&["--march-smoke"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.march_smoke);
        let Command::Run(cli) = parse(&["--walkable"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.walkable);
        assert_eq!(cli.shadow, ShadowTechnique::Cascades);
        let Command::Run(cli) = parse(&["--shadow", "off"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.shadow, ShadowTechnique::Off);
        let Command::Run(cli) = parse(&["--shadow", "ray-taps"]).unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli.shadow, ShadowTechnique::RayTaps);
        assert!(parse(&["--shadow", "nope"]).is_err());
        let Command::Run(cli) = parse(&["--debris-smoke"]).unwrap() else {
            panic!("expected Run");
        };
        assert!(cli.debris_smoke);
    }

    #[test]
    fn f3_toggles_overlay_flag_on_by_default() {
        let flag = new_overlay_flag();
        assert!(flag.load(Ordering::SeqCst));
        assert!(!apply_f3_toggle(&flag, true));
        assert!(!flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, true));
        assert!(flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, false));
    }

    #[test]
    fn demo_script_includes_f3_tap() {
        let cli = Cli {
            demo_input: true,
            ..Cli::default()
        };
        let script = build_script(&cli).expect("demo script");
        let debug = format!("{script:?}");
        assert!(
            debug.contains("F3") || debug.contains("f3"),
            "expected F3 in script debug: {debug}"
        );
    }

    #[test]
    fn demo_script_level_pitch_and_stays_on_pad() {
        use voxel_player::{PlayerConfig, PlayerController, PlayerInput};

        let cli = Cli {
            demo_input: true,
            ..Cli::default()
        };
        let script = build_script(&cli).expect("demo script");
        let debug = format!("{script:?}");
        assert!(
            !debug.contains("MouseMotion") && !debug.contains("dy:"),
            "horizon FP demo must not script look-down: {debug}"
        );

        // Integrate the same W hold duration against realistic walk speed.
        let config = PlayerConfig::default();
        let walk_vps = config.walk_speed;
        let hold_s = 0.200_f32;
        let north = walk_vps * hold_s;
        let end_z = -20.0 + north;
        assert!(
            end_z < 40.0,
            "demo W hold must stay on the flat spawn pad (end_z={end_z}, walk={walk_vps} vox/s)"
        );

        let eye_m = voxel_bricks::voxels_to_meters(config.eye_height);
        assert!(
            (1.55..1.65).contains(&eye_m),
            "expected ~1.6 m eye height, got {eye_m} m ({} voxels)",
            config.eye_height
        );

        // Level pitch: upper FOV looks at sky, lower FOV hits the pad.
        let player = PlayerController::with_default_config([0.0, 1.0, -20.0], 0.0);
        assert_eq!(player.pitch(), 0.0);
        let pose = player.camera_pose();
        let cam = voxel_march::CameraSnapshot::from_pose(pose.eye, pose.yaw, pose.pitch);
        let aspect = 16.0 / 9.0;
        let fov = 70.0_f32.to_radians();
        let top = cam.primary_ray_dir(0.0, 1.0, aspect, fov);
        let bottom = cam.primary_ray_dir(0.0, -1.0, aspect, fov);
        assert!(
            top.y > 0.3,
            "top FOV must look up at pitch=0, elev={}",
            top.y.asin().to_degrees()
        );
        assert!(
            bottom.y < -0.3,
            "bottom FOV must look down, elev={}",
            bottom.y.asin().to_degrees()
        );

        let map = build_walkable_map(0);
        let mut grounded = PlayerController::with_default_config([0.0, 1.0, -20.0], 0.0);
        grounded.fixed_update(1.0 / 60.0, &PlayerInput::default(), &map.world);
        let down = voxel_march::CameraSnapshot::from_pose(
            grounded.camera_pose().eye,
            grounded.yaw(),
            -0.55,
        );
        assert!(
            voxel_march::trace_camera_center(&map.world, down, aspect).is_some(),
            "standing eye looking down must hit walkable ground"
        );
    }

    #[test]
    fn walkable_map_stock_id() {
        let map = build_walkable_map(0);
        assert_eq!(map.meta.stock_map_id, STOCK_MAP_ID);
        assert!(map.world.brick_count() > 100);
        assert_eq!(map.meta.spawn.position_voxels, [0.0, 1.0, -20.0]);
    }
}
