//! The two hooks a game plugs into the frame loop, and what each one is handed.

use std::sync::Arc;
use std::time::Duration;

use super::handle::AppHandle;
use super::stats::FrameStats;
use crate::gpu::GpuContext;
use crate::input::InputState;
use crate::threads::Workers;

/// Game state advanced at a fixed rate on the simulation thread.
///
/// The loop calls [`fixed_update`](Self::fixed_update) [`SIM_HZ`](super::SIM_HZ)
/// times per second of wall time (catching up after a stall, within a limit),
/// then [`snapshot`](Self::snapshot) once per tick. Rendering never waits for
/// a tick and a tick never waits for the GPU.
pub trait Simulation: Send + 'static {
    /// What the renderer needs to draw one tick: camera pose, time of day and
    /// similar small view state. It is built once per tick and shared with the
    /// render thread, so keep it cheap to build.
    ///
    /// Bulk data does not belong here. Brick uploads and other large or
    /// incremental data go from the simulation to the renderer through a
    /// channel the game creates and gives to both sides (WP-E05).
    type Snapshot: Send + Sync + 'static;

    /// Advances the state by `step.dt` seconds using `step.input`.
    fn fixed_update(&mut self, step: &StepContext<'_>);

    /// The view state after the latest tick. Also called once before the
    /// first tick.
    fn snapshot(&self) -> Self::Snapshot;
}

/// What [`Simulation::fixed_update`] is handed for one tick.
///
/// Gameplay systems (the player controller, vehicles) should take
/// `step.input` and `step.dt` as plain arguments rather than the whole
/// context, so they can be tested with an
/// [`InputCollector`](crate::input::InputCollector) and no window.
pub struct StepContext<'a> {
    /// Fixed step in seconds: `1.0 / SIM_HZ`.
    pub dt: f32,
    /// Index of this tick, starting at 0.
    pub tick: u64,
    /// Input for this tick: what is held, and what happened since the
    /// previous tick.
    pub input: &'a InputState,
    /// Requests to the window: mouse capture, exit, fullscreen, VSync.
    pub app: &'a AppHandle,
    /// Stream and asset worker pools.
    pub workers: &'a Workers,
}

/// Draws frames on the render thread.
///
/// The renderer is built on the render thread by the factory passed to
/// [`run`](super::run), so it does not need to be `Send`.
pub trait Renderer<S>: 'static {
    /// The surface size or format changed. Called on the render thread before
    /// the next [`render`](Self::render). Recreate size-dependent resources
    /// here (depth or G-buffer textures).
    fn resize(&mut self, surface: &SurfaceInfo<'_>) {
        let _ = surface;
    }

    /// Records this frame's draw commands into `frame.target.encoder`,
    /// drawing to `frame.target.view`. The loop submits the encoder and
    /// presents after this returns; do not present here.
    fn render(&mut self, frame: &mut Frame<'_, S>);
}

/// The device and the surface it presents to. Handed to the renderer factory
/// and to [`Renderer::resize`].
pub struct SurfaceInfo<'a> {
    /// The process's one GPU context (adapter info, limits, instance).
    pub gpu: &'a GpuContext,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    /// Format of the surface texture. An sRGB format whenever the surface
    /// offers one, so shaders output linear colour.
    pub format: wgpu::TextureFormat,
    /// Surface size in physical pixels. Never zero.
    pub width: u32,
    pub height: u32,
}

/// The GPU side of one frame: everything a render layer needs to draw.
///
/// A layer (the ray marcher, a debug overlay, UI) should take
/// `&mut RenderTarget` plus its own inputs, not the whole [`Frame`], so it
/// does not depend on the game's snapshot type. Layers draw in call order;
/// every layer after the first uses `wgpu::LoadOp::Load` to keep what is
/// already there.
pub struct RenderTarget<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    /// The frame's one command encoder. Record passes into it; the loop
    /// submits it once, after the render hook returns
    /// (`docs/research/WGPU_VULKAN_3060.md`: few submits per frame).
    pub encoder: &'a mut wgpu::CommandEncoder,
    /// View of this frame's surface texture.
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    /// Size of `view` in physical pixels.
    pub width: u32,
    pub height: u32,
}

/// What [`Renderer::render`] is handed for one frame.
pub struct Frame<'a, S> {
    pub target: RenderTarget<'a>,
    /// The simulation state to draw.
    pub sim: SimView<S>,
    /// Index of this frame, starting at 0. Counts presented frames.
    pub index: u64,
    /// Wall time since the previous frame started. Zero on the first frame.
    pub dt: Duration,
    /// Frame-time statistics up to the previous frame, for a HUD.
    pub stats: FrameStats,
    /// Stream and asset worker pools.
    pub workers: &'a Workers,
    /// Requests to the window: mouse capture, exit, fullscreen, VSync.
    pub app: &'a AppHandle,
}

/// The two most recent simulation snapshots and where this frame falls
/// between them.
///
/// Draw `previous` blended towards `current` by `alpha` to get motion that is
/// smooth at any refresh rate: `pos = previous.pos + (current.pos -
/// previous.pos) * alpha`. Drawing `current` alone is correct but steps at the
/// simulation rate.
pub struct SimView<S> {
    /// Snapshot of the tick before `current`. Equal to `current` until two
    /// ticks have run.
    pub previous: Arc<S>,
    /// Snapshot of the latest finished tick.
    pub current: Arc<S>,
    /// How far this frame is from `previous` (0.0) to `current` (1.0).
    pub alpha: f32,
    /// Number of ticks finished when `current` was taken.
    pub tick: u64,
}
