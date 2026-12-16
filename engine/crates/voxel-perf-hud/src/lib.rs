//! In-game performance overlay for Voxel-Game.
//!
//! # What this crate is
//!
//! Stage 1 debug / acceptance HUD brought forward so every build can be judged
//! on the reference laptop (RTX 3060 6 GB + Ryzen 5600H). It is the **one**
//! perf HUD planned in [`docs/architecture/PERFORMANCE.md`](../../../../docs/architecture/PERFORMANCE.md)
//! — later packages (ray-step counts, dirty bricks, upload MB) extend this
//! panel; they must not invent a second overlay.
//!
//! # Text / UI choice
//!
//! Docs are silent on a UI toolkit. This crate draws with an **embedded 5×7
//! monospace bitmap font** and one WGSL pass ([`font`], [`render`]). That is
//! the smallest correct panel and stays under the UI ≤ 0.5 ms budget. Menus
//! (WP-U01) should reuse this text drawer (or extract it to a shared crate)
//! rather than throw it away for a second stack; reach for egui only when
//! real widgets need layout.
//!
//! # Metric definitions
//!
//! See [`stats`] (FPS / 1% low / 99% high / frame ms) and [`sample`] (CPU, RAM,
//! GPU). Panel labels restate units in English.
//!
//! # GPU usage
//!
//! GPU util % and VRAM come from NVML when `nvml.dll` / `libnvidia-ml.so` is
//! present (owner's NVIDIA driver). Otherwise the panel shows **n/a**. Sampling
//! runs on a background thread; a missing source never stalls the frame.
//!
//! # Wiring (after WP-E04)
//!
//! ```ignore
//! // On F3: overlay.toggle();
//! // Each frame, after the scene pass:
//! overlay.push_frame_time(frame_dt);
//! overlay.set_display_info(DisplayInfo { adapter_name, width, height });
//! overlay.draw(&device, &queue, &mut encoder, &frame_view, (w, h));
//! ```
//!
//! Vulkan devices must be created only through `voxel_engine::gpu` (one
//! process-wide bring-up). This crate never creates a `wgpu::Instance`.

pub mod font;
pub mod gpu_nvml;
pub mod panel;
pub mod render;
pub mod sample;
pub mod stats;

pub use panel::{DisplayInfo, OverlayCost, PanelModel};
pub use render::{PanelRenderer, TextBlock, TextLine};
pub use sample::{HostSample, HostSampler, MetricValue, nvml_vram_total_mib, system_ram_bytes};
pub use stats::{FrameStats, FrameTimeWindow};

use std::time::{Duration, Instant};

use panel::OverlayCost as Cost;
use render::PanelRenderer as Renderer;

/// High-level overlay: stats window + host sampler + panel renderer.
///
/// Enabled **on by default** (owner request). Toggle with F3 once the window
/// input path exists (WP-E04).
pub struct PerfOverlay {
    enabled: bool,
    frames: FrameTimeWindow,
    sampler: HostSampler,
    display: DisplayInfo,
    renderer: Renderer,
    last_cost: Cost,
}

impl PerfOverlay {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target_format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            enabled: true,
            frames: FrameTimeWindow::default(),
            sampler: HostSampler::start(),
            display: DisplayInfo::default(),
            renderer: Renderer::new(device, queue, target_format),
            last_cost: Cost::default(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Shows or hides the overlay. Hiding also pauses the background host
    /// sampler (no CPU/RAM/NVML work while hidden); showing resumes it.
    /// Idempotent — the game may call this every frame.
    pub fn set_enabled(&mut self, on: bool) {
        if on {
            self.sampler.resume();
        } else {
            self.sampler.pause();
        }
        self.enabled = on;
    }

    /// Returns the new enabled state.
    pub fn toggle(&mut self) -> bool {
        self.set_enabled(!self.enabled);
        self.enabled
    }

    /// Lowest pixel row the panel covers (0 while hidden).
    pub fn panel_bottom(&self) -> u32 {
        PanelRenderer::panel_bottom(&self.model())
    }

    pub fn set_display_info(&mut self, info: DisplayInfo) {
        self.display = info;
    }

    pub fn push_frame_time(&mut self, duration: Duration) {
        self.frames.push_now(duration);
    }

    pub fn push_frame_time_at(&mut self, end: Instant, duration: Duration) {
        self.frames.push(end, duration);
    }

    pub fn frame_stats(&self) -> FrameStats {
        self.frames.stats()
    }

    pub fn host_sample(&self) -> HostSample {
        self.sampler.snapshot()
    }

    pub fn last_overlay_cost(&self) -> OverlayCost {
        self.last_cost
    }

    pub fn model(&self) -> PanelModel {
        PanelModel {
            frames: self.frames.stats(),
            host: self.sampler.snapshot(),
            display: self.display.clone(),
            cost: self.last_cost,
            enabled: self.enabled,
        }
    }

    /// Composites the panel onto `view` (`LoadOp::Load`). Measures and stores
    /// its own CPU encode cost for the Overlay line.
    pub fn draw(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
    ) -> OverlayCost {
        let started = Instant::now();
        let model = PanelModel {
            frames: self.frames.stats(),
            host: self.sampler.snapshot(),
            display: self.display.clone(),
            // Show the *previous* frame's cost on this frame to avoid a
            // feedback loop inside the timed region.
            cost: self.last_cost,
            enabled: self.enabled,
        };
        let _verts = self
            .renderer
            .encode(queue, encoder, view, target_size, &model);
        let cost = Cost {
            cpu_micros: started.elapsed().as_micros() as u64,
        };
        self.last_cost = cost;
        cost
    }
}
