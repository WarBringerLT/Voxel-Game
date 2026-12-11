//! Voxel-Game executable.
//!
//! WP-E04: opens a window, runs the engine frame loop (clear-colour present
//! until the ray marcher lands), and exits cleanly. Use `--frames` /
//! `--seconds` for unattended / CI runs.

use std::process::ExitCode;
use std::time::Duration;

use voxel_engine::app::{
    self, AppConfig, ClearRenderer, InputScript, Simulation, StepContext, SurfaceInfo,
};
use voxel_engine::gpu::AdapterPolicy;
use voxel_engine::input::KeyCode;

const USAGE: &str = "\
Usage: voxel_game [OPTIONS]

Opens a window, presents frames (clear colour until the ray marcher lands),
and runs until the window is closed, Escape is pressed, or a limit is reached.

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
  -h, --help           Print this help

Exit codes: 0 = OK, 1 = GPU/runtime failure, 2 = bad arguments

Controls (interactive): click to capture the mouse, move to look, WASD is
read by the input layer (no player controller yet), Escape releases capture
then exits, close the window to quit.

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

/// Placeholder simulation until the player controller package lands. Reads
/// WASD / mouse so scripted and interactive input are visibly exercised.
struct ShellSim {
    logged_motion: bool,
}

impl Simulation for ShellSim {
    type Snapshot = ();

    fn fixed_update(&mut self, step: &StepContext<'_>) {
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

fn build_script(cli: &Cli) -> Option<InputScript> {
    if !cli.demo_input {
        return None;
    }
    // Hold W ~1.5 s, look, hold D — wall/sim time, so pair with --seconds ≥ 3.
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
            ),
    )
}

fn capture_frame_index(cli: &Cli) -> Option<(u64, String)> {
    let path = cli.capture.as_ref()?.clone();
    // Prefer a late frame of a --frames run; otherwise capture after ~1 s of
    // presents at 60 Hz when only --seconds is set.
    let index = cli.frames.map(|n| n.saturating_sub(5).max(1)).unwrap_or(60);
    Some((index, path))
}

fn run(cli: Cli) -> ExitCode {
    log::info!(
        "Voxel-Game {} window shell (WP-E04)",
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

    let result = app::run(
        config,
        ShellSim {
            logged_motion: false,
        },
        |surface: &SurfaceInfo<'_>| {
            log::info!(
                "Renderer factory: {}×{} {:?}",
                surface.width,
                surface.height,
                surface.format
            );
            ClearRenderer::new(surface)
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
}
