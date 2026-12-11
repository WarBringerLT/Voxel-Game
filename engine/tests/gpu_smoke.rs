//! GPU tests that need a real Vulkan adapter (a software one such as Mesa
//! lavapipe is enough).
//!
//! On a machine with no usable Vulkan these tests print a SKIPPED line and
//! pass. Set `VOXEL_REQUIRE_GPU=1` to make that a failure.
//!
//! The tests run in parallel on purpose. Each one brings Vulkan up, so the
//! default `cargo test` run checks that the engine serialises bring-up (see
//! `voxel_engine::gpu`). Do not add `--test-threads=1` to hide a failure here.

use std::sync::{Arc, Barrier, Once};
use std::thread;

use voxel_engine::gpu::{self, AdapterPolicy, AdapterSelectError, GpuConfig, GpuContext, GpuError};

fn gpu_required() -> bool {
    std::env::var("VOXEL_REQUIRE_GPU").is_ok_and(|value| value == "1")
}

/// Routes engine and wgpu logs into the test output, so a failing test shows
/// wgpu's own reason (it reports a failed Vulkan instance only at debug level).
fn init_logging() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = env_logger::Builder::new()
            .filter_level(log::LevelFilter::Info)
            .filter_module("wgpu_core", log::LevelFilter::Debug)
            .filter_module("wgpu_hal", log::LevelFilter::Debug)
            .parse_default_env()
            .is_test(true)
            .try_init();
    });
}

fn skip(test: &str, error: &GpuError) {
    eprintln!("SKIPPED {test}: {error} (set VOXEL_REQUIRE_GPU=1 to fail instead)");
}

/// Opens the default context, or returns `None` when the test should skip.
fn context_or_skip(test: &str) -> Option<GpuContext> {
    init_logging();
    match GpuContext::new(&GpuConfig::default()) {
        Ok(context) => Some(context),
        Err(error) if error.is_vulkan_missing() && !gpu_required() => {
            skip(test, &error);
            None
        }
        Err(error) => panic!("GPU context creation failed: {error}"),
    }
}

#[test]
fn opens_device_on_best_adapter_and_passes_self_test() {
    let Some(context) = context_or_skip("opens_device_on_best_adapter_and_passes_self_test") else {
        return;
    };

    let available = gpu::list_adapters().expect("adapters were enumerable a moment ago");
    let expected = gpu::select_adapter(&available, &AdapterPolicy::default())
        .expect("a default selection exists when a context opened");
    assert_eq!(context.adapter_summary(), &available[expected]);

    gpu::self_test::run(&context).expect("offscreen clear should read back unchanged");
}

#[test]
fn require_nvidia_matches_the_hardware_present() {
    let Some(_context) = context_or_skip("require_nvidia_matches_the_hardware_present") else {
        return;
    };

    let has_nvidia_discrete = gpu::list_adapters()
        .expect("adapters were enumerable a moment ago")
        .iter()
        .any(|adapter| adapter.is_nvidia_discrete());
    let config = GpuConfig {
        adapter: AdapterPolicy {
            require_nvidia_discrete: true,
            ..AdapterPolicy::default()
        },
    };

    match GpuContext::new(&config) {
        Ok(context) => {
            assert!(has_nvidia_discrete);
            assert!(context.adapter_summary().is_nvidia_discrete());
        }
        Err(GpuError::AdapterSelect(AdapterSelectError::NvidiaRequired { .. })) => {
            assert!(!has_nvidia_discrete);
        }
        Err(error) => panic!("unexpected error: {error}"),
    }
}

/// Regression test for the reference laptop: threads that bring Vulkan up at
/// the same moment must all get a context on the same adapter.
#[test]
fn contexts_open_from_several_threads_at_once() {
    const THREADS: usize = 4;
    init_logging();

    let start = Arc::new(Barrier::new(THREADS));
    let workers: Vec<_> = (0..THREADS)
        .map(|_| {
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                let context = GpuContext::new(&GpuConfig::default())?;
                let adapter = context.adapter_summary().clone();
                gpu::self_test::run(&context).expect("offscreen clear should read back unchanged");
                Ok::<_, GpuError>(adapter)
            })
        })
        .collect();
    let results: Vec<Result<_, GpuError>> = workers
        .into_iter()
        .map(|worker| worker.join().expect("worker thread panicked"))
        .collect();

    let vulkan_missing_everywhere = results
        .iter()
        .all(|result| result.as_ref().is_err_and(GpuError::is_vulkan_missing));
    if vulkan_missing_everywhere && !gpu_required() {
        let error = results[0].as_ref().expect_err("all results are errors");
        skip("contexts_open_from_several_threads_at_once", error);
        return;
    }

    let adapters: Vec<_> = results
        .into_iter()
        .enumerate()
        .map(|(thread, result)| {
            result.unwrap_or_else(|error| panic!("thread {thread} got no context: {error}"))
        })
        .collect();
    for adapter in &adapters {
        assert_eq!(adapter, &adapters[0]);
    }
}
