//! Window, threads and frame loop (WP-E04).
//!
//! # How a game starts
//!
//! ```ignore
//! use voxel_engine::app::{self, AppConfig, ClearRenderer, Simulation, StepContext};
//!
//! struct Game;
//! impl Simulation for Game {
//!     type Snapshot = ();
//!     fn fixed_update(&mut self, _step: &StepContext<'_>) {}
//!     fn snapshot(&self) -> Self::Snapshot {}
//! }
//!
//! app::run(
//!     AppConfig::default().with_frame_limit(120),
//!     Game,
//!     |surface| ClearRenderer::new(surface),
//! )?;
//! ```
//!
//! # Threads
//!
//! | Thread | Name | Owns |
//! |---|---|---|
//! | Main | (OS main) | Window, event loop, input, mouse capture |
//! | Render | `vx-render` | Surface present, the [`Renderer`] |
//! | Sim | `vx-sim` | Fixed-step [`Simulation`] |
//! | Stream / asset | `vx-stream-N` / `vx-asset` | Worker pools ([`crate::threads`]) |
//!
//! One [`crate::gpu::GpuContext`] per process, shared. Vulkan bring-up goes
//! only through [`crate::gpu`] (see `engine/README.md`).
//!
//! # Hooks for later packages
//!
//! | Package | Needs | Gets |
//! |---|---|---|
//! | WP-E06 ray marcher | device, queue, surface view each frame | [`Renderer`] / [`Frame`] / [`RenderTarget`] |
//! | Player controller | fixed-step update + input | [`Simulation::fixed_update`] / [`StepContext`] / [`crate::input::InputState`] |
//! | Game exe | wiring | [`run`], [`AppConfig`], [`AppHandle`], [`ClearRenderer`] |
//! | F3 overlay (separate crate) | F3 key + per-frame draw | [`InputState::key_pressed`](crate::input::InputState::key_pressed)(`KeyCode::F3`) and a draw into [`RenderTarget`] after the marcher |

mod capture;
mod clear;
mod clock;
mod config;
mod handle;
mod hooks;
mod render_thread;
mod script;
mod sim_thread;
mod stats;
mod thread_guard;

pub use capture::{CaptureError, FrameGrab};
pub use clear::ClearRenderer;
pub use clock::FixedStep;
pub use config::{AppConfig, DEFAULT_HEIGHT, DEFAULT_TITLE, DEFAULT_WIDTH, SIM_HZ};
pub use handle::AppHandle;
pub use hooks::{Frame, RenderTarget, Renderer, SimView, Simulation, StepContext, SurfaceInfo};
pub use script::{InputScript, ScriptAction, ScriptEvent};
pub use stats::{FrameStats, RECENT_FRAMES, TimeSummary};

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use handle::{Shared, SnapshotSlot, lock};
use render_thread::RenderThread;
use sim_thread::SimThread;

use crate::gpu::{GpuConfig, GpuContext, GpuError};
use crate::input::MouseButton;
use crate::threads::{Workers, default_stream_workers};

/// Why the loop stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitReason {
    /// The user closed the window.
    WindowClosed,
    /// A hook called [`AppHandle::request_exit`].
    Requested,
    /// [`AppConfig::frame_limit`] was reached.
    FrameLimit,
    /// A worker reported a fatal error (see [`AppError`]).
    Failed,
}

/// Errors from [`run`].
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("could not create the event loop: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("could not create the window: {0}")]
    Window(#[from] winit::error::OsError),
    #[error(transparent)]
    Gpu(#[from] GpuError),
    #[error("could not start a worker thread: {0}")]
    Io(#[from] std::io::Error),
    #[error("the surface offers no usable texture format")]
    NoSurfaceFormat,
    #[error("the presentation surface was lost")]
    SurfaceLost,
    #[error("surface acquire raised a validation error")]
    SurfaceValidation,
    #[error("the {0} thread panicked")]
    ThreadPanicked(&'static str),
    #[error("{0}")]
    Message(String),
}

/// Opens the window, starts the locked thread model and runs until exit.
///
/// `make_renderer` is called once on the render thread with a configured
/// surface, so the renderer can create pipelines against the real format and
/// size. It must be `Send` so it can cross to that thread; the renderer it
/// returns does not need to be.
///
/// Returns [`ExitReason`] on a clean stop. A fatal error from any thread is
/// returned as [`Err`].
///
/// # One EventLoop per process
///
/// winit allows **only one** [`EventLoop`] per process. This function creates
/// that loop. After it returns, calling [`run`] again fails with
/// `EventLoop can't be recreated`. Menu → play (and later ESC pause → menu)
/// must mode-switch inside a single [`run`] — see `game/src/session.rs`.
/// Direct flags such as `--walkable` call [`run`] once and never recreate it.
pub fn run<S, R, F>(
    config: AppConfig,
    simulation: S,
    make_renderer: F,
) -> Result<ExitReason, AppError>
where
    S: Simulation,
    R: Renderer<S::Snapshot>,
    F: FnOnce(&SurfaceInfo<'_>) -> R + Send + 'static,
{
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let shared = Arc::new(Shared::default());
    shared.want_vsync.store(config.vsync, Ordering::Release);
    shared
        .want_fullscreen
        .store(config.fullscreen, Ordering::Release);
    shared
        .want_capture
        .store(config.capture_cursor, Ordering::Release);
    shared.set_surface_size(config.width.max(1), config.height.max(1));
    if let Some(script) = config.script.clone() {
        *lock(&shared.script) = Some(script.into_queue());
    }
    if let Some(capture) = config.capture_frame.clone() {
        *lock(&shared.capture_at_frame) = Some(capture);
    }

    let proxy = event_loop.create_proxy();
    shared.set_waker(Box::new(move || {
        let _ = proxy.send_event(());
    }));

    let mut app = Host {
        config,
        simulation: Some(simulation),
        make_renderer: Some(make_renderer),
        shared,
        window: None,
        title_base: String::new(),
        last_title_update: Instant::now() - Duration::from_secs(10),
        applied_capture: false,
        applied_fullscreen: false,
        workers: None,
        render_join: None,
        sim_join: None,
        started: false,
        _renderer: std::marker::PhantomData,
    };

    event_loop.run_app(&mut app)?;
    app.finish()
}

struct Host<S: Simulation, R, F> {
    config: AppConfig,
    simulation: Option<S>,
    make_renderer: Option<F>,
    shared: Arc<Shared>,
    window: Option<Arc<Window>>,
    title_base: String,
    last_title_update: Instant,
    applied_capture: bool,
    applied_fullscreen: bool,
    workers: Option<Arc<Workers>>,
    render_join: Option<JoinHandle<()>>,
    sim_join: Option<JoinHandle<()>>,
    started: bool,
    _renderer: std::marker::PhantomData<R>,
}

impl<S, R, F> Host<S, R, F>
where
    S: Simulation,
    R: Renderer<S::Snapshot>,
    F: FnOnce(&SurfaceInfo<'_>) -> R + Send + 'static,
{
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), AppError> {
        let attributes = Window::default_attributes()
            .with_title(&self.config.title)
            .with_inner_size(PhysicalSize::new(self.config.width, self.config.height))
            .with_min_inner_size(PhysicalSize::new(64, 64));
        let window = Arc::new(event_loop.create_window(attributes)?);
        self.title_base = self.config.title.clone();

        let size = window.inner_size();
        self.shared
            .set_surface_size(size.width.max(1), size.height.max(1));

        // One Vulkan bring-up for the process: instance + surface + device.
        let (gpu, surface) = GpuContext::new_for_window(
            &GpuConfig {
                adapter: self.config.adapter.clone(),
            },
            Arc::clone(&window),
        )?;
        let gpu = Arc::new(gpu);

        let stream_n = self.config.stream_workers.unwrap_or_else(|| {
            default_stream_workers(
                thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4),
            )
        });
        let workers = Arc::new(Workers::start(stream_n)?);

        let initial = self
            .simulation
            .as_ref()
            .expect("simulation present at start")
            .snapshot();
        let slot = Arc::new(SnapshotSlot::new(initial, Duration::from_secs(1) / SIM_HZ));

        let simulation = self.simulation.take().expect("simulation");
        let make_renderer = self.make_renderer.take().expect("renderer factory");
        let shared_r = Arc::clone(&self.shared);
        let shared_s = Arc::clone(&self.shared);
        let slot_r = Arc::clone(&slot);
        let slot_s = Arc::clone(&slot);
        let workers_r = Arc::clone(&workers);
        let workers_s = Arc::clone(&workers);
        let gpu_r = Arc::clone(&gpu);
        let frame_limit = self.config.frame_limit;
        let time_limit = self.config.time_limit;
        let render_started_at = Instant::now();
        #[cfg(windows)]
        let wheel_hwnd = {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            window
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(raw) => Some(raw.hwnd.get()),
                    _ => None,
                })
        };
        #[cfg(not(windows))]
        let wheel_hwnd = None;

        let render_join = thread::Builder::new()
            .name(render_thread::THREAD_NAME.to_owned())
            .spawn(move || {
                // Configure once so the factory sees a real format/size, then
                // hand the surface to the loop (which reconfigures as needed).
                let (width, height) = shared_r.surface_size();
                let caps = surface.get_capabilities(gpu_r.adapter());
                let format = match crate::gpu::choose_surface_format(&caps.formats) {
                    Some(format) => format,
                    None => {
                        shared_r.fail(AppError::NoSurfaceFormat);
                        return;
                    }
                };
                let vsync = shared_r.want_vsync.load(Ordering::Acquire);
                let present_mode = crate::gpu::choose_present_mode(&caps.present_modes, vsync);
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    format,
                    color_space: wgpu::SurfaceColorSpace::Auto,
                    width: width.max(1),
                    height: height.max(1),
                    desired_maximum_frame_latency: 2,
                    present_mode,
                    alpha_mode: caps
                        .alpha_modes
                        .first()
                        .copied()
                        .unwrap_or(wgpu::CompositeAlphaMode::Auto),
                    view_formats: vec![],
                };
                surface.configure(gpu_r.device(), &config);
                *lock(&shared_r.surface) = Some(handle::SurfaceSummary {
                    format,
                    present_mode,
                    width: config.width,
                    height: config.height,
                });

                let info = SurfaceInfo {
                    gpu: &gpu_r,
                    device: gpu_r.device(),
                    queue: gpu_r.queue(),
                    format: config.format,
                    width: config.width,
                    height: config.height,
                };
                let renderer = make_renderer(&info);

                RenderThread {
                    shared: shared_r,
                    gpu: gpu_r,
                    surface,
                    slot: slot_r,
                    workers: workers_r,
                    renderer,
                    frame_limit,
                    time_limit,
                    started_at: render_started_at,
                }
                .run();
            })?;

        let sim_join = thread::Builder::new()
            .name(sim_thread::THREAD_NAME.to_owned())
            .spawn(move || {
                SimThread {
                    shared: shared_s,
                    simulation,
                    slot: slot_s,
                    workers: workers_s,
                    hz: SIM_HZ,
                    wheel_hwnd,
                }
                .run();
            })?;

        self.window = Some(window);
        self.workers = Some(workers);
        self.render_join = Some(render_join);
        self.sim_join = Some(sim_join);
        self.started = true;

        // Apply initial fullscreen / capture once the window exists.
        self.apply_window_requests();
        Ok(())
    }

    fn apply_window_requests(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };

        if self.shared.want_focus.swap(false, Ordering::AcqRel) {
            window.focus_window();
        }

        let want_fs = self.shared.want_fullscreen.load(Ordering::Acquire);
        if want_fs != self.applied_fullscreen {
            if want_fs {
                let monitor = window
                    .current_monitor()
                    .or_else(|| window.primary_monitor());
                window.set_fullscreen(Some(Fullscreen::Borderless(monitor)));
            } else {
                window.set_fullscreen(None);
            }
            self.applied_fullscreen = want_fs;
        }

        let want_capture = self.shared.want_capture.load(Ordering::Acquire);
        let focused = window.has_focus();
        let should_capture = want_capture && focused;
        if should_capture != self.applied_capture {
            if should_capture {
                // Windows supports Locked; X11 supports Confined. Try Locked
                // first, fall back to Confined, then give up quietly.
                let grab = window
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
                if grab.is_ok() {
                    window.set_cursor_visible(false);
                    self.applied_capture = true;
                    lock(&self.shared.input).set_cursor_captured(true);
                } else {
                    log::warn!("cursor grab is not available on this platform/session");
                    self.shared.want_capture.store(false, Ordering::Release);
                }
            } else {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
                self.applied_capture = false;
                lock(&self.shared.input).set_cursor_captured(false);
            }
        }

        // Losing focus while captured: release and remember the request so a
        // later click can re-apply (Alt+Tab behaviour).
        if self.applied_capture && !focused {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.applied_capture = false;
            lock(&self.shared.input).set_cursor_captured(false);
        }
    }

    fn update_title(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if self.last_title_update.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_title_update = Instant::now();
        let stats = lock(&self.shared.stats).live();
        if stats.frames == 0 {
            return;
        }
        window.set_title(&format!(
            "{} — {:.0} FPS ({:.1} ms)  sim {:.2} ms",
            self.title_base, stats.fps, stats.avg_frame_ms, stats.sim_ms
        ));
    }

    fn request_close(&self, reason: ExitReason) {
        self.shared.request_exit(reason);
        self.shared.stop.store(true, Ordering::Release);
    }

    fn both_workers_done(&self) -> bool {
        self.shared.render_done.load(Ordering::Acquire)
            && self.shared.sim_done.load(Ordering::Acquire)
    }

    fn finish(mut self) -> Result<ExitReason, AppError> {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(handle) = self.render_join.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.sim_join.take() {
            let _ = handle.join();
        }
        if let Some(workers) = self.workers.take() {
            match Arc::try_unwrap(workers) {
                Ok(workers) => {
                    for report in workers.shutdown() {
                        if !report.is_clean() {
                            log::warn!(
                                "worker pool {} joined {}/{} threads",
                                report.name,
                                report.joined,
                                report.threads
                            );
                        }
                    }
                }
                Err(_) => log::warn!("worker pools still shared at shutdown; skipped join"),
            }
        }

        if let Some(path) = self.config.stats_path.as_deref() {
            if let Err(error) = write_stats_file(path, &self.shared) {
                log::error!("could not write frame stats to {path}: {error}");
            }
        }

        if let Some(error) = self.shared.take_failure() {
            return Err(error);
        }
        Ok(self
            .shared
            .exit_reason()
            .unwrap_or(ExitReason::WindowClosed))
    }
}

fn write_stats_file(path: &str, shared: &Shared) -> std::io::Result<()> {
    use std::fmt::Write as _;
    let stats = lock(&shared.stats);
    let live = stats.live();
    let frames = stats.frame_times.summary();
    let render = stats.render_times.summary();
    let sim = stats.sim_times.summary();
    let mut body = String::new();
    let _ = writeln!(
        &mut body,
        "frames={} sim_ticks={} fps={:.2}",
        live.frames, live.sim_ticks, live.fps
    );
    let _ = writeln!(
        &mut body,
        "frame_ms: count={} avg={:.3} min={:.3} max={:.3} p50={:.3} p99={:.3}",
        frames.count, frames.avg_ms, frames.min_ms, frames.max_ms, frames.p50_ms, frames.p99_ms
    );
    let _ = writeln!(
        &mut body,
        "render_ms: count={} avg={:.3} min={:.3} max={:.3} p50={:.3} p99={:.3}",
        render.count, render.avg_ms, render.min_ms, render.max_ms, render.p50_ms, render.p99_ms
    );
    let _ = writeln!(
        &mut body,
        "sim_ms: count={} avg={:.3} min={:.3} max={:.3} p50={:.3} p99={:.3}",
        sim.count, sim.avg_ms, sim.min_ms, sim.max_ms, sim.p50_ms, sim.p99_ms
    );
    if let Some(surface) = *lock(&shared.surface) {
        let _ = writeln!(
            &mut body,
            "surface: {}x{} format={:?} present={:?}",
            surface.width, surface.height, surface.format, surface.present_mode
        );
    }
    std::fs::write(path, body)
}

impl<S, R, F> ApplicationHandler for Host<S, R, F>
where
    S: Simulation,
    R: Renderer<S::Snapshot>,
    F: FnOnce(&SurfaceInfo<'_>) -> R + Send + 'static,
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        if let Err(error) = self.start(event_loop) {
            self.shared.fail(error);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.request_close(ExitReason::WindowClosed);
            }
            WindowEvent::Resized(size) => {
                self.shared.set_surface_size(size.width, size.height);
            }
            WindowEvent::Focused(focused) => {
                lock(&self.shared.input).set_focused(focused);
                self.apply_window_requests();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    let pressed = event.state == ElementState::Pressed && !event.repeat;
                    let released = event.state == ElementState::Released;
                    if pressed || released {
                        lock(&self.shared.input).key(code, pressed);
                    }
                    // Escape is delivered as a key. The game owns pause /
                    // menu behaviour; a second Escape must not quit.
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                lock(&self.shared.input).mouse_button(button, state == ElementState::Pressed);
                // Click-to-recapture when the game asked for capture.
                if state == ElementState::Pressed
                    && button == MouseButton::Left
                    && self.shared.want_capture.load(Ordering::Acquire)
                    && !self.applied_capture
                {
                    self.apply_window_requests();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                lock(&self.shared.input).cursor_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::CursorLeft { .. } => {
                lock(&self.shared.input).cursor_left();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => {
                        // Rough lines: 32 px ≈ 1 line.
                        (p.x as f32 / 32.0, p.y as f32 / 32.0)
                    }
                };
                lock(&self.shared.input).scroll(dx, dy);
            }
            _ => {}
        }

        if self.shared.exit_reason().is_some() {
            self.shared.stop.store(true, Ordering::Release);
            if self.both_workers_done() {
                event_loop.exit();
            }
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            lock(&self.shared.input).mouse_motion(dx as f32, dy as f32);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.apply_window_requests();
        self.update_title();

        if self.shared.exit_reason().is_some() {
            self.shared.stop.store(true, Ordering::Release);
            if self.both_workers_done() {
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: ()) {
        // Woken by a worker (exit / fail / done).
        self.about_to_wait(event_loop);
    }
}
