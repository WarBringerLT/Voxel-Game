//! GPU tests that need a real Vulkan adapter (a software one such as Mesa
//! lavapipe is enough).
//!
//! On a machine with no Vulkan adapter these tests print a SKIPPED line and
//! pass. Set `VOXEL_REQUIRE_GPU=1` to make a missing adapter a failure.

use voxel_engine::gpu::{self, AdapterPolicy, AdapterSelectError, GpuConfig, GpuContext, GpuError};

fn gpu_required() -> bool {
    std::env::var("VOXEL_REQUIRE_GPU").is_ok_and(|value| value == "1")
}

/// Opens the default context, or returns `None` when the test should skip.
fn context_or_skip(test: &str) -> Option<GpuContext> {
    match GpuContext::new(&GpuConfig::default()) {
        Ok(context) => Some(context),
        Err(GpuError::AdapterSelect(AdapterSelectError::NoAdapters)) if !gpu_required() => {
            eprintln!(
                "SKIPPED {test}: no Vulkan adapter (set VOXEL_REQUIRE_GPU=1 to fail instead)"
            );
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
