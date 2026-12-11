//! Diagnostic, not part of the game. Finds out whether bringing Vulkan up from
//! several threads at once fails on this machine, at which Vulkan call, and
//! whether it needs any of our code or wgpu to fail.
//!
//! Run:
//!
//! ```text
//! cargo run --release -p voxel_engine --example vulkan_concurrency_probe
//! ```
//!
//! Each mode runs in many fresh child processes, because a race in first-time
//! initialisation can only happen once per process.
//!
//! | Mode | What the threads do | Our lock |
//! |---|---|---|
//! | `raw-serial` | Vulkan API directly, one bring-up at a time | none needed |
//! | `raw-together` | Vulkan API directly, all threads start together, instances stay alive until all are done | no |
//! | `raw-churn` | Vulkan API directly, threads create and destroy repeatedly with no coordination | no |
//! | `raw-locked` | as `raw-churn`, with a mutex around create + enumerate (destroy outside it) | yes |
//! | `wgpu-together` | `wgpu::Instance::new` + `enumerate_adapters`, all threads start together | no |
//! | `engine` | `voxel_engine::gpu::GpuContext::new`, all threads start together | yes |
//!
//! The `raw-*` modes use no wgpu and no engine code.

use std::collections::BTreeMap;
use std::ffi::CStr;
use std::process::{Command, ExitCode};
use std::sync::{Arc, Barrier, Mutex, PoisonError};
use std::thread;

use ash::vk;
use voxel_engine::gpu::{self, AdapterSelectError, GpuConfig, GpuContext, GpuError};

const MODES: [&str; 6] = [
    "raw-serial",
    "raw-together",
    "raw-churn",
    "raw-locked",
    "wgpu-together",
    "engine",
];

struct Failure {
    step: &'static str,
    detail: String,
}

impl Failure {
    fn new(step: &'static str, detail: impl ToString) -> Self {
        Self {
            step,
            detail: detail.to_string(),
        }
    }
}

struct Attempt {
    round: usize,
    thread: usize,
    /// `Ok` carries the number of physical devices seen, where the mode can count them.
    result: Result<Option<usize>, Failure>,
}

/// A live handle (kept so the caller decides when it is destroyed) and the
/// number of physical devices seen, where the mode can count them.
type BringUp<H> = Result<(H, Option<usize>), Failure>;

struct RawInstance {
    instance: ash::Instance,
    // Keeps the Vulkan loader library loaded for as long as the instance lives.
    _entry: ash::Entry,
}

impl Drop for RawInstance {
    fn drop(&mut self) {
        // SAFETY: the instance is valid, has no child objects, and is not used again.
        unsafe { self.instance.destroy_instance(None) };
    }
}

/// The same sequence of Vulkan calls wgpu-hal makes to create an instance and
/// list devices, with the same instance extensions where the driver has them.
fn raw_bring_up() -> BringUp<RawInstance> {
    let wanted: &[&CStr] = &[
        ash::khr::surface::NAME,
        #[cfg(windows)]
        ash::khr::win32_surface::NAME,
        ash::ext::swapchain_colorspace::NAME,
        ash::khr::get_physical_device_properties2::NAME,
        #[cfg(debug_assertions)]
        ash::ext::debug_utils::NAME,
    ];

    // SAFETY: loads the system Vulkan loader, as wgpu-hal does.
    let entry = unsafe { ash::Entry::load() }.map_err(|error| Failure::new("load", error))?;

    // SAFETY (all calls below): plain Vulkan calls with valid arguments that outlive the call.
    let version = unsafe { entry.try_enumerate_instance_version() }
        .map_err(|error| Failure::new("enumerate_instance_version", error))?
        .unwrap_or(vk::API_VERSION_1_0);
    let available = unsafe { entry.enumerate_instance_extension_properties(None) }
        .map_err(|error| Failure::new("enumerate_instance_extension_properties", error))?;
    unsafe { entry.enumerate_instance_layer_properties() }
        .map_err(|error| Failure::new("enumerate_instance_layer_properties", error))?;

    let enabled: Vec<*const std::ffi::c_char> = wanted
        .iter()
        .filter(|&&name| {
            available
                .iter()
                .any(|ext| ext.extension_name_as_c_str() == Ok(name))
        })
        .map(|name| name.as_ptr())
        .collect();
    let api_version = if version < vk::API_VERSION_1_1 {
        vk::API_VERSION_1_0
    } else {
        vk::API_VERSION_1_3
    };
    let app_info = vk::ApplicationInfo::default()
        .application_name(c"vulkan_concurrency_probe")
        .engine_name(c"none")
        .api_version(api_version);
    let create_info = vk::InstanceCreateInfo::default()
        .application_info(&app_info)
        .enabled_extension_names(&enabled);

    let instance = unsafe { entry.create_instance(&create_info, None) }
        .map_err(|error| Failure::new("create_instance", error))?;
    let raw = RawInstance {
        instance,
        _entry: entry,
    };

    let devices = unsafe { raw.instance.enumerate_physical_devices() }
        .map_err(|error| Failure::new("enumerate_physical_devices", error))?;
    Ok((raw, Some(devices.len())))
}

/// wgpu without the engine's lock.
fn wgpu_bring_up() -> BringUp<wgpu::Instance> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = gpu::BACKENDS;
    let instance = wgpu::Instance::new(descriptor);
    // SAFETY: the handle is only tested for presence and is not used.
    if unsafe { instance.as_hal::<wgpu::hal::api::Vulkan>() }.is_none() {
        return Err(Failure::new(
            "wgpu_instance_not_created",
            "see the wgpu_core debug line in this trial's log",
        ));
    }
    let adapters = pollster::block_on(instance.enumerate_adapters(gpu::BACKENDS));
    Ok((instance, Some(adapters.len())))
}

/// The engine path, which takes the process-wide lock.
fn engine_bring_up() -> BringUp<GpuContext> {
    match GpuContext::new(&GpuConfig::default()) {
        Ok(context) => Ok((context, None)),
        Err(error) => {
            let step = match &error {
                GpuError::VulkanInitFailed => "engine_vulkan_init_failed",
                GpuError::AdapterSelect(AdapterSelectError::NoAdapters) => "engine_no_adapters",
                _ => "engine_other",
            };
            Err(Failure::new(step, error))
        }
    }
}

/// Every round: all threads start at the same instant, and every instance
/// stays alive until all threads are done. No create overlaps a destroy.
fn together<H: Send + 'static>(
    threads: usize,
    rounds: usize,
    bring_up: fn() -> BringUp<H>,
) -> Vec<Attempt> {
    let mut attempts = Vec::new();
    for round in 0..rounds {
        let start = Arc::new(Barrier::new(threads));
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                let start = Arc::clone(&start);
                thread::spawn(move || {
                    start.wait();
                    bring_up()
                })
            })
            .collect();
        let mut alive = Vec::new();
        for (thread, worker) in workers.into_iter().enumerate() {
            let result = match worker.join() {
                Ok(Ok((handle, devices))) => {
                    alive.push(handle);
                    Ok(devices)
                }
                Ok(Err(failure)) => Err(failure),
                Err(_) => Err(Failure::new("panic", "thread panicked")),
            };
            attempts.push(Attempt {
                round,
                thread,
                result,
            });
        }
        drop(alive);
    }
    attempts
}

/// Threads start together, then each creates and destroys `rounds` times on
/// its own schedule, so creates overlap creates and destroys. With `locked`,
/// create + enumerate are serialised and destroy is not.
fn churn(threads: usize, rounds: usize, locked: bool) -> Vec<Attempt> {
    static LOCK: Mutex<()> = Mutex::new(());
    let start = Arc::new(Barrier::new(threads));
    let workers: Vec<_> = (0..threads)
        .map(|thread| {
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                (0..rounds)
                    .map(|round| {
                        let guard =
                            locked.then(|| LOCK.lock().unwrap_or_else(PoisonError::into_inner));
                        let outcome = raw_bring_up();
                        drop(guard);
                        Attempt {
                            round,
                            thread,
                            result: outcome.map(|(_instance, devices)| devices),
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    workers
        .into_iter()
        .flat_map(|worker| worker.join().expect("probe thread panicked"))
        .collect()
}

fn run_child(mode: &str, threads: usize, rounds: usize) -> ExitCode {
    let _ = env_logger::Builder::new()
        .filter_level(log::LevelFilter::Warn)
        .filter_module("wgpu_core", log::LevelFilter::Debug)
        .filter_module("wgpu_hal", log::LevelFilter::Debug)
        .parse_default_env()
        .try_init();

    let mut attempts = match mode {
        "raw-serial" => churn(1, threads * rounds, false),
        "raw-together" => together(threads, rounds, raw_bring_up),
        "raw-churn" => churn(threads, rounds, false),
        "raw-locked" => churn(threads, rounds, true),
        "wgpu-together" => together(threads, rounds, wgpu_bring_up),
        "engine" => together(threads, rounds, engine_bring_up),
        other => {
            eprintln!("unknown mode {other}");
            return ExitCode::from(2);
        }
    };

    // A bring-up that works but lists fewer devices than another one in the
    // same process is also a failure.
    let max_devices = attempts
        .iter()
        .filter_map(|attempt| attempt.result.as_ref().ok().copied().flatten())
        .max();
    for attempt in &mut attempts {
        if let (Ok(Some(seen)), Some(max)) = (&attempt.result, max_devices) {
            if seen < &max {
                let step = if *seen == 0 {
                    "zero_devices"
                } else {
                    "fewer_devices"
                };
                attempt.result = Err(Failure::new(step, format!("saw {seen} of {max}")));
            }
        }
    }

    let mut failed = 0;
    for attempt in &attempts {
        if let Err(failure) = &attempt.result {
            failed += 1;
            println!(
                "FAIL round={} thread={} step={} detail={}",
                attempt.round, attempt.thread, failure.step, failure.detail
            );
        }
    }
    println!(
        "SUMMARY attempts={} failed={} max_devices={}",
        attempts.len(),
        failed,
        max_devices.map_or("-".to_owned(), |max| max.to_string())
    );
    ExitCode::from(u8::from(failed > 0))
}

#[derive(Default)]
struct ModeTotals {
    trials: usize,
    failed_trials: usize,
    crashed_trials: usize,
    attempts: usize,
    failed_attempts: usize,
    failed_in_first_round: usize,
    steps: BTreeMap<String, usize>,
}

fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_whitespace()
        .find_map(|token| token.strip_prefix(key)?.strip_prefix('='))
}

fn run_parent(modes: &[String], trials: usize, threads: usize, rounds: usize) -> ExitCode {
    let exe = std::env::current_exe().expect("path of this executable");
    println!("vulkan_concurrency_probe");
    println!(
        "os={} build={} trials={trials} threads={threads} rounds={rounds}",
        std::env::consts::OS,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    match gpu::list_adapters() {
        Ok(adapters) => {
            for (index, adapter) in adapters.iter().enumerate() {
                println!("adapter[{index}] {adapter}");
            }
        }
        Err(error) => println!("adapters: {error}"),
    }
    println!();

    let mut table = Vec::new();
    for mode in modes {
        let mut totals = ModeTotals::default();
        for trial in 0..trials {
            let output = Command::new(&exe)
                .args(["--child", mode])
                .args(["--threads", &threads.to_string()])
                .args(["--rounds", &rounds.to_string()])
                .output()
                .expect("start a child copy of this executable");
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            totals.trials += 1;

            let Some(summary) = stdout.lines().find(|line| line.starts_with("SUMMARY ")) else {
                totals.crashed_trials += 1;
                println!(
                    "{mode} trial {trial}: CRASHED, exit {:?}",
                    output.status.code()
                );
                for line in stdout.lines().chain(stderr.lines()) {
                    println!("    {line}");
                }
                continue;
            };
            let number = |key| field(summary, key).and_then(|value| value.parse::<usize>().ok());
            totals.attempts += number("attempts").unwrap_or(0);
            let failed = number("failed").unwrap_or(0);
            totals.failed_attempts += failed;
            if failed == 0 {
                continue;
            }

            totals.failed_trials += 1;
            println!("{mode} trial {trial}: {summary}");
            for line in stdout.lines().filter(|line| line.starts_with("FAIL ")) {
                println!("    {line}");
                if field(line, "round") == Some("0") {
                    totals.failed_in_first_round += 1;
                }
                let step = field(line, "step").unwrap_or("?").to_owned();
                *totals.steps.entry(step).or_default() += 1;
            }
            for line in stderr.lines() {
                println!("    log: {line}");
            }
        }
        table.push((mode.as_str(), totals));
    }

    println!();
    println!(
        "{:<14} {:>6} {:>13} {:>8} {:>8} {:>15} {:>14}  failing step (count)",
        "mode",
        "trials",
        "failed_trials",
        "crashed",
        "attempts",
        "failed_attempts",
        "in_first_round"
    );
    let mut any_failure = false;
    for (mode, totals) in &table {
        any_failure |= totals.failed_trials + totals.crashed_trials > 0;
        let steps = if totals.steps.is_empty() {
            "-".to_owned()
        } else {
            totals
                .steps
                .iter()
                .map(|(step, count)| format!("{step} ({count})"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        println!(
            "{:<14} {:>6} {:>13} {:>8} {:>8} {:>15} {:>14}  {}",
            mode,
            totals.trials,
            totals.failed_trials,
            totals.crashed_trials,
            totals.attempts,
            totals.failed_attempts,
            totals.failed_in_first_round,
            steps
        );
    }
    ExitCode::from(u8::from(any_failure))
}

fn main() -> ExitCode {
    let mut trials = 30;
    let mut threads = 4;
    let mut rounds = 3;
    let mut modes: Vec<String> = MODES.iter().map(|mode| (*mode).to_owned()).collect();
    let mut child = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| panic!("{arg} needs a value"));
        let count = |text: String| -> usize {
            match text.parse() {
                Ok(count) if count > 0 => count,
                _ => panic!("{text} is not a positive number"),
            }
        };
        match arg.as_str() {
            "--trials" => trials = count(value()),
            "--threads" => threads = count(value()),
            "--rounds" => rounds = count(value()),
            "--modes" => modes = value().split(',').map(str::to_owned).collect(),
            "--child" => child = Some(value()),
            _ => {
                eprintln!(
                    "usage: vulkan_concurrency_probe [--trials N] [--threads N] [--rounds N] \
                     [--modes {}]",
                    MODES.join(",")
                );
                return ExitCode::from(2);
            }
        }
    }
    if let Some(unknown) = modes.iter().find(|mode| !MODES.contains(&mode.as_str())) {
        eprintln!("unknown mode {unknown}; modes are {}", MODES.join(","));
        return ExitCode::from(2);
    }

    match child {
        Some(mode) => run_child(&mode, threads, rounds),
        None => run_parent(&modes, trials, threads, rounds),
    }
}
