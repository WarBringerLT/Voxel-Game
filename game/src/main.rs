//! Voxel-Game executable.
//!
//! WP-E04 window shell + WP-E12 F3 performance overlay. Clear-colour present
//! until the ray marcher lands; the overlay composites on top (on by default).

use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use voxel_engine::app::{
    self, AppConfig, ClearRenderer, Frame, InputScript, Renderer, Simulation, StepContext,
    SurfaceInfo,
};
use voxel_engine::gpu::AdapterPolicy;
use voxel_engine::input::KeyCode;
use voxel_perf_hud::{DisplayInfo, PerfOverlay};

const USAGE: &str = "\
Usage: voxel_game [OPTIONS]

Opens a window, presents frames (clear colour until the ray marcher lands),
shows the F3 performance overlay (on by default), and runs until the window
is closed, Escape is pressed, or a limit is reached.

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
  --demo-input         Script WASD hold + mouse look (for unattended PC tests)
  --march-smoke        Ray-march a tiny test map (WP-E06 smoke; fly-cam + F3 overlay)
  -h, --help           Print this help

Exit codes: 0 = OK, 1 = GPU/runtime failure, 2 = bad arguments

Controls (interactive): click to capture the mouse, move to look, WASD is
read by the input layer (no player controller yet), F3 toggles the perf
overlay (on by default), Escape releases capture then exits, close the
window to quit.

Unattended example (owner PC / CI):
  voxel_game --require-nvidia --seconds 3 --demo-input --capture out.ppm --stats stats.txt";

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
    march_smoke: bool,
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
            march_smoke: false,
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
            "--march-smoke" => cli.march_smoke = true,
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
/// On by default per owner request / WP-E12.
fn new_overlay_flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

/// Applies one F3 edge to the shared flag. Returns the new enabled state.
fn apply_f3_toggle(flag: &AtomicBool, f3_pressed: bool) -> bool {
    if f3_pressed {
        // fetch_xor flips and returns the *previous* value.
        let was = flag.fetch_xor(true, Ordering::SeqCst);
        !was
    } else {
        flag.load(Ordering::SeqCst)
    }
}

/// Placeholder simulation until the player controller package lands. Reads
/// WASD / mouse so scripted and interactive input are visibly exercised, and
/// toggles the F3 overlay flag.
struct ShellSim {
    logged_motion: bool,
    overlay_enabled: Arc<AtomicBool>,
}

impl Simulation for ShellSim {
    type Snapshot = ();

    fn fixed_update(&mut self, step: &StepContext<'_>) {
        if step.input.key_pressed(KeyCode::F3) {
            let on = apply_f3_toggle(&self.overlay_enabled, true);
            log::info!("F3: performance overlay {}", if on { "on" } else { "off" });
        }

        let move_x = step.input.axis(KeyCode::KeyA, KeyCode::KeyD);
        let move_z = step.input.axis(KeyCode::KeyS, KeyCode::KeyW);
        let (mx, my) = step.input.mouse_delta();
        if (move_x != 0.0 || move_z != 0.0 || mx != 0.0 || my != 0.0) && !self.logged_motion {
            log::info!(
                "input ok: move=({move_x:.0},{move_z:.0}) look=({mx:.1},{my:.1}) at tick {}",
                step.tick
            );
            self.logged_motion = true;
        }
        if step
            .input
            .mouse_button_pressed(voxel_engine::input::MouseButton::Left)
            && !step.input.cursor_captured()
        {
            step.app.set_cursor_captured(true);
        }
    }

    fn snapshot(&self) -> Self::Snapshot {}
}

/// Clear colour + WP-E12 perf overlay composited on top.
struct ShellRenderer {
    clear: ClearRenderer,
    overlay: PerfOverlay,
    overlay_enabled: Arc<AtomicBool>,
    adapter_name: String,
}

impl ShellRenderer {
    fn new(surface: &SurfaceInfo<'_>, overlay_enabled: Arc<AtomicBool>) -> Self {
        let overlay = PerfOverlay::new(surface.device, surface.queue, surface.format);
        Self {
            clear: ClearRenderer::new(surface),
            overlay,
            overlay_enabled,
            adapter_name: surface.gpu.adapter_summary().name.clone(),
        }
    }
}

impl<S> Renderer<S> for ShellRenderer {
    fn render(&mut self, frame: &mut Frame<'_, S>) {
        self.clear.render(frame);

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
        // Prefer the loop's measured frame dt so the panel tracks real presents.
        if !frame.dt.is_zero() {
            self.overlay.push_frame_time(frame.dt);
        }
        let cost = self.overlay.draw(
            frame.target.queue,
            frame.target.encoder,
            frame.target.view,
            (frame.target.width, frame.target.height),
        );
        if frame.index == 1 {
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
    // Hold W ~1.5 s, look, hold D — wall/sim time, so pair with --seconds ≥ 3.
    // Tap F3 near the end so a --capture run can prove the toggle path.
    Some(
        InputScript::new()
            .hold_key(
                Duration::from_millis(200),
                Duration::from_millis(1500),
                KeyCode::KeyW,
            )
            .look(Duration::from_millis(400), 40.0, -5.0)
            .hold_key(
                Duration::from_millis(900),
                Duration::from_millis(600),
                KeyCode::KeyD,
            )
            // Short F3 press so unattended runs exercise the toggle path
            // (capture index is earlier, so the saved frame still shows overlay on).
            .hold_key(
                Duration::from_millis(2200),
                Duration::from_millis(50),
                KeyCode::F3,
            ),
    )
}

fn capture_frame_index(cli: &Cli) -> Option<(u64, String)> {
    let path = cli.capture.as_ref()?.clone();
    // Prefer a mid/late frame *before* the demo F3 tap (~2.2 s) so a capture
    // with --demo-input still shows the overlay (on by default).
    let index = cli.frames.map(|n| n.saturating_sub(5).max(1)).unwrap_or(60);
    Some((index, path))
}

fn run(cli: Cli) -> ExitCode {
    if cli.march_smoke {
        return run_march_smoke(cli);
    }

    log::info!(
        "Voxel-Game {} window shell (WP-E04 + WP-E12 overlay)",
        env!("CARGO_PKG_VERSION")
    );

    let mut config = AppConfig {
        title: "Voxel-Game".to_owned(),
        width: cli.width.max(64),
        height: cli.height.max(64),
        vsync: cli.vsync,
        adapter: cli.policy.clone(),
        frame_limit: cli.frames,
        time_limit: cli.seconds.map(Duration::from_secs_f64),
        capture_frame: capture_frame_index(&cli),
        stats_path: cli.stats.clone(),
        script: build_script(&cli),
        ..AppConfig::default()
    };
    if cli.frames.is_some() || cli.seconds.is_some() {
        config.capture_cursor = false;
        config.fullscreen = false;
    }

    let overlay_enabled = new_overlay_flag();
    let overlay_for_sim = Arc::clone(&overlay_enabled);

    let result = app::run(
        config,
        ShellSim {
            logged_motion: false,
            overlay_enabled: overlay_for_sim,
        },
        move |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Renderer factory: {}×{} {:?} adapter={}",
                surface.width,
                surface.height,
                surface.format,
                surface.gpu.adapter_summary().name
            );
            ShellRenderer::new(surface, Arc::clone(&overlay_enabled))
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

fn run_march_smoke(cli: Cli) -> ExitCode {
    use std::sync::mpsc::Sender;

    use voxel_blocks::BlockTable;
    use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};
    use voxel_march::{
        CameraSnapshot, FlyCamera, MarchRenderer, MarchView, batch_all_bricks, upload_channel,
    };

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

    let mut config = AppConfig {
        title: "Voxel-Game (march smoke)".to_owned(),
        width: cli.width.max(64),
        height: cli.height.max(64),
        vsync: cli.vsync,
        adapter: cli.policy.clone(),
        frame_limit: cli.frames,
        time_limit: cli.seconds.map(Duration::from_secs_f64),
        capture_frame: capture_frame_index(&cli),
        stats_path: cli.stats.clone(),
        script: build_script(&cli),
        ..AppConfig::default()
    };
    if cli.frames.is_some() || cli.seconds.is_some() {
        config.capture_cursor = false;
        config.fullscreen = false;
    }

    struct MarchSim {
        cam: FlyCamera,
        upload_tx: Sender<voxel_march::BrickUploadBatch>,
        overlay_enabled: Arc<AtomicBool>,
        logged_motion: bool,
    }

    impl Simulation for MarchSim {
        type Snapshot = CameraSnapshot;

        fn fixed_update(&mut self, step: &StepContext<'_>) {
            if step.input.key_pressed(KeyCode::F3) {
                let on = apply_f3_toggle(&self.overlay_enabled, true);
                log::info!("F3: performance overlay {}", if on { "on" } else { "off" });
            }
            self.cam.integrate(step.input, step.dt);
            let move_x = step.input.axis(KeyCode::KeyA, KeyCode::KeyD);
            let move_z = step.input.axis(KeyCode::KeyS, KeyCode::KeyW);
            let (mx, my) = step.input.mouse_delta();
            if (move_x != 0.0 || move_z != 0.0 || mx != 0.0 || my != 0.0) && !self.logged_motion {
                log::info!("march smoke input ok at tick {}", step.tick);
                self.logged_motion = true;
            }
            if step
                .input
                .mouse_button_pressed(voxel_engine::input::MouseButton::Left)
                && !step.input.cursor_captured()
            {
                step.app.set_cursor_captured(true);
            }
            let _ = self.upload_tx;
        }

        fn snapshot(&self) -> Self::Snapshot {
            self.cam.snapshot()
        }
    }

    struct MarchShellRenderer {
        march: MarchRenderer,
        overlay: PerfOverlay,
        overlay_enabled: Arc<AtomicBool>,
        adapter_name: String,
    }

    impl<S> Renderer<S> for MarchShellRenderer
    where
        S: MarchView,
    {
        fn render(&mut self, frame: &mut Frame<'_, S>) {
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
            let _ = self.overlay.draw(
                frame.target.queue,
                frame.target.encoder,
                frame.target.view,
                (frame.target.width, frame.target.height),
            );
        }
    }

    let overlay_enabled = new_overlay_flag();
    let overlay_for_sim = Arc::clone(&overlay_enabled);

    let result = app::run(
        config,
        MarchSim {
            cam: FlyCamera::default(),
            upload_tx,
            overlay_enabled: overlay_for_sim,
            logged_motion: false,
        },
        move |surface: &SurfaceInfo<'_>| {
            let mut march = MarchRenderer::new(surface, upload_rx, BlockTable::builtin());
            march.upload_initial(surface.queue, initial);
            log::info!("march smoke: {} bricks on GPU", march.hud.resident_bricks);
            MarchShellRenderer {
                march,
                overlay: PerfOverlay::new(surface.device, surface.queue, surface.format),
                overlay_enabled: Arc::clone(&overlay_enabled),
                adapter_name: surface.gpu.adapter_summary().name.clone(),
            }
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

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn f3_toggles_overlay_flag_on_by_default() {
        let flag = new_overlay_flag();
        assert!(flag.load(Ordering::SeqCst));
        assert!(!apply_f3_toggle(&flag, true));
        assert!(!flag.load(Ordering::SeqCst));
        assert!(apply_f3_toggle(&flag, true));
        assert!(flag.load(Ordering::SeqCst));
        // No edge: state unchanged.
        assert!(apply_f3_toggle(&flag, false));
    }

    #[test]
    fn demo_script_includes_f3_tap() {
        let cli = Cli {
            demo_input: true,
            ..Cli::default()
        };
        let script = build_script(&cli).expect("demo script");
        // Sanity: script is non-empty and mentions F3 via Debug.
        let debug = format!("{script:?}");
        assert!(
            debug.contains("F3") || debug.contains("f3"),
            "expected F3 in script debug: {debug}"
        );
    }
}
