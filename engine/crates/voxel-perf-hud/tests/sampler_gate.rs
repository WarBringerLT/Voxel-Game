//! `PerfOverlay` visibility gate: `set_enabled(false)` pauses the background
//! host sampler (no CPU/RAM/NVML work while hidden), `set_enabled(true)`
//! resumes it.
//!
//! Opens the device **only** through `voxel_engine::gpu` (one bring-up per
//! process). Skips cleanly when Vulkan is missing.

use std::sync::OnceLock;
use std::time::Duration;

use voxel_engine::gpu::{GpuConfig, GpuContext};
use voxel_perf_hud::PerfOverlay;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn context() -> Option<&'static GpuContext> {
    static CTX: OnceLock<Result<GpuContext, String>> = OnceLock::new();
    let result = CTX.get_or_init(|| match GpuContext::new(&GpuConfig::default()) {
        Ok(ctx) => Ok(ctx),
        Err(error) => Err(error.to_string()),
    });
    match result {
        Ok(ctx) => Some(ctx),
        Err(error) => {
            eprintln!("SKIPPED sampler_gate: {error}");
            None
        }
    }
}

#[test]
fn set_enabled_false_pauses_sampler_and_true_resumes_it() {
    let Some(ctx) = context() else {
        return;
    };
    let mut overlay = PerfOverlay::new(ctx.device(), ctx.queue(), FORMAT);
    // new() starts enabled with the sampler running.
    assert!(overlay.enabled());
    // Wait for the first sample so there is something to freeze.
    std::thread::sleep(Duration::from_millis(400));

    overlay.set_enabled(false);
    assert!(!overlay.enabled());
    // Let any in-flight sample land, then the clock must freeze.
    std::thread::sleep(Duration::from_millis(50));
    let paused_at = overlay.host_sample().taken_at;
    std::thread::sleep(Duration::from_millis(750));
    assert_eq!(
        overlay.host_sample().taken_at,
        paused_at,
        "sampler must not update while hidden"
    );

    // Idempotent: the game calls this every frame; repeats must be harmless.
    overlay.set_enabled(false);
    overlay.set_enabled(true);
    overlay.set_enabled(true);
    assert!(overlay.enabled());
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        overlay.host_sample().taken_at > paused_at,
        "sampler must resume when shown again"
    );
}
