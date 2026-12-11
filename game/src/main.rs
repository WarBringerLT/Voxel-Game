//! Voxel-Game executable.
//!
//! At WP-E01 this is a GPU bring-up check: it opens the engine's wgpu device,
//! logs which adapter was picked, runs a headless self-test and exits. The
//! splash, menus and window arrive with WP-E04 / WP-U01.

use std::process::ExitCode;

use voxel_engine::gpu::{self, AdapterPolicy, GpuConfig, GpuContext};

const USAGE: &str = "\
Usage: voxel_game [OPTIONS]

Opens the GPU device, logs the selected adapter, runs a headless self-test and exits.

Options:
  --adapter <TEXT>    Only consider adapters whose name contains TEXT (case-insensitive)
  --require-nvidia    Exit with an error unless a discrete NVIDIA GPU is selected
  -h, --help          Print this help

Exit codes: 0 = OK, 1 = GPU failure, 2 = bad arguments";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Run(AdapterPolicy),
    Help,
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut policy = AdapterPolicy::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--require-nvidia" => policy.require_nvidia_discrete = true,
            "--adapter" => {
                let text = args.next().ok_or("--adapter needs a value")?;
                policy.name_filter = Some(text);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Command::Run(policy))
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

fn run(policy: AdapterPolicy) -> ExitCode {
    log::info!(
        "Voxel-Game {} GPU bring-up (WP-E01)",
        env!("CARGO_PKG_VERSION")
    );

    let context = match GpuContext::new(&GpuConfig { adapter: policy }) {
        Ok(context) => context,
        Err(error) => {
            log::error!("GPU initialisation failed: {error}");
            return ExitCode::from(1);
        }
    };

    if let Err(error) = gpu::self_test::run(&context) {
        log::error!("GPU self-test failed: {error}");
        return ExitCode::from(1);
    }
    log::info!("GPU self-test passed (offscreen clear and readback)");
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    init_logging();
    match parse_args(std::env::args().skip(1)) {
        Ok(Command::Run(policy)) => run(policy),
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
    fn no_arguments_runs_with_the_default_policy() {
        assert_eq!(parse(&[]), Ok(Command::Run(AdapterPolicy::default())));
    }

    #[test]
    fn flags_set_the_policy() {
        assert_eq!(
            parse(&["--require-nvidia", "--adapter", "RTX 3060"]),
            Ok(Command::Run(AdapterPolicy {
                name_filter: Some("RTX 3060".to_owned()),
                require_nvidia_discrete: true,
            }))
        );
    }

    #[test]
    fn help_wins_over_other_flags() {
        assert_eq!(parse(&["--require-nvidia", "--help"]), Ok(Command::Help));
        assert_eq!(parse(&["-h"]), Ok(Command::Help));
    }

    #[test]
    fn bad_arguments_are_rejected() {
        assert_eq!(
            parse(&["--adapter"]),
            Err("--adapter needs a value".to_owned())
        );
        assert_eq!(
            parse(&["--fast"]),
            Err("unknown argument: --fast".to_owned())
        );
    }
}
