//! State shared by the main, render and sim threads, and the public handle to it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::hooks::SimView;
use super::script::ScriptQueue;
use super::stats::{FrameStats, StatsCollector, TimeSummary};
use super::{AppError, ExitReason};
use crate::input::InputCollector;

/// Locks a mutex whose data stays valid even if a holder panicked.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the render thread settled on for the surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SurfaceSummary {
    pub format: wgpu::TextureFormat,
    pub present_mode: wgpu::PresentMode,
    pub width: u32,
    pub height: u32,
}

type Waker = Box<dyn Fn() + Send>;

#[derive(Default)]
pub(crate) struct Shared {
    /// Set by the main thread: render and sim threads finish their current
    /// iteration and return.
    pub stop: AtomicBool,
    pub render_done: AtomicBool,
    pub sim_done: AtomicBool,
    exit: Mutex<Option<ExitReason>>,
    failure: Mutex<Option<AppError>>,
    waker: Mutex<Option<Waker>>,

    /// Window inner size in physical pixels, packed as `width << 32 | height`.
    /// Written by the main thread, read by the render thread.
    surface_size: AtomicU64,
    pub surface: Mutex<Option<SurfaceSummary>>,

    // Requests. The main thread (capture, fullscreen) and the render thread
    // (vsync) compare these with what is applied and close the gap.
    pub want_capture: AtomicBool,
    pub want_fullscreen: AtomicBool,
    pub want_vsync: AtomicBool,
    /// Main thread focuses the window, then clears this.
    pub want_focus: AtomicBool,
    /// 0 = unlimited. Applied by the render thread after present.
    pub max_fps: std::sync::atomic::AtomicU32,

    pub input: Mutex<InputCollector>,
    /// Raw DirectInput telemetry, published without waiting on UI reads.
    pub wheels: Mutex<Vec<voxel_input::wheel::WheelState>>,
    pub wheel_profile: Mutex<voxel_input::wheel::WheelProfile>,
    /// Physical pad button → logical action remap, published by the game each
    /// tick. Empty falls back to the stock mapping in the sim thread.
    pub pad_bindings: Mutex<Vec<voxel_input::bindings::PadButtonBinding>>,
    /// Raw physical gamepad buttons (pre-remap), published for the Controller
    /// tab capture UI.
    pub pad_raw: Mutex<Vec<voxel_input::PadButton>>,
    /// Force-feedback intent the sim publishes each tick; the DirectInput
    /// worker consumes it. `None` keeps effects stopped.
    pub ffb: voxel_input::ffb::FfbSlot,
    pub stats: Mutex<StatsCollector>,
    /// Scripted input drained by the sim thread. `None` when the run has no
    /// script (interactive play).
    pub script: Mutex<Option<ScriptQueue>>,
    /// Path of a frame the render thread should capture on its next present
    /// (one-shot; cleared when taken).
    pub capture_path: Mutex<Option<String>>,
    /// Capture when `frames` presented equals this index, then clear.
    pub capture_at_frame: Mutex<Option<(u64, String)>>,
}

impl Shared {
    /// Wakes the main thread's event loop so it looks at the shared state.
    pub fn wake(&self) {
        if let Some(waker) = lock(&self.waker).as_ref() {
            waker();
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        *lock(&self.waker) = Some(waker);
    }

    /// Asks the loop to exit. The first reason wins.
    pub fn request_exit(&self, reason: ExitReason) {
        lock(&self.exit).get_or_insert(reason);
        self.wake();
    }

    pub fn exit_reason(&self) -> Option<ExitReason> {
        *lock(&self.exit)
    }

    /// Records a fatal error and asks the loop to exit. The first error wins.
    pub fn fail(&self, error: AppError) {
        log::error!("{error}");
        lock(&self.failure).get_or_insert(error);
        self.request_exit(ExitReason::Failed);
    }

    pub fn take_failure(&self) -> Option<AppError> {
        lock(&self.failure).take()
    }

    pub fn set_surface_size(&self, width: u32, height: u32) {
        self.surface_size.store(
            u64::from(width) << 32 | u64::from(height),
            Ordering::Release,
        );
    }

    pub fn surface_size(&self) -> (u32, u32) {
        let packed = self.surface_size.load(Ordering::Acquire);
        ((packed >> 32) as u32, packed as u32)
    }
}

/// Requests from the simulation or the renderer to the window.
///
/// Cheap to clone and usable from any thread. Requests are applied by the
/// thread that owns the resource (the main thread for the window, the render
/// thread for the surface), usually within a frame.
#[derive(Clone)]
pub struct AppHandle {
    pub(crate) shared: Arc<Shared>,
}

impl AppHandle {
    /// Raw connected wheel telemetry for device selection and calibration UI.
    pub fn wheel_devices(&self) -> Vec<voxel_input::wheel::WheelState> {
        self.shared
            .wheels
            .try_lock()
            .map(|v| v.clone())
            .unwrap_or_default()
    }

    pub fn set_wheel_profile(&self, profile: voxel_input::wheel::WheelProfile) {
        if let Ok(mut current) = self.shared.wheel_profile.try_lock() {
            *current = profile;
        }
    }

    /// Publishes the physical pad button → action remap for the sim thread.
    /// Called from the simulation thread; never blocks. An empty list keeps
    /// the stock mapping.
    pub fn set_pad_bindings(&self, bindings: Vec<voxel_input::bindings::PadButtonBinding>) {
        if let Ok(mut current) = self.shared.pad_bindings.try_lock() {
            *current = bindings;
        }
    }

    /// Raw physical gamepad buttons pressed this poll (pre-remap), for the
    /// Controller tab capture UI. Empty when no pad is connected.
    pub fn pad_buttons(&self) -> Vec<voxel_input::PadButton> {
        self.shared
            .pad_raw
            .try_lock()
            .map(|v| v.clone())
            .unwrap_or_default()
    }

    /// Publishes one tick's force-feedback intent for the DirectInput worker.
    /// Called from the simulation thread; never blocks.
    pub fn set_ffb(&self, command: voxel_input::ffb::FfbCommand) {
        if let Ok(mut slot) = self.shared.ffb.try_lock() {
            *slot = Some(command);
        }
    }
    /// A handle that is not connected to a window, for tests of code that
    /// takes an `AppHandle`. Requests are recorded and can be read back with
    /// [`exit_requested`](Self::exit_requested),
    /// [`cursor_capture_requested`](Self::cursor_capture_requested),
    /// [`fullscreen`](Self::fullscreen) and [`vsync`](Self::vsync).
    pub fn detached() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
        }
    }

    /// Ends the loop: threads are joined and [`run`](super::run) returns.
    pub fn request_exit(&self) {
        self.shared.request_exit(ExitReason::Requested);
    }

    pub fn exit_requested(&self) -> bool {
        self.shared.exit_reason().is_some()
    }

    /// Hides the cursor and holds it in the window so the mouse can turn a
    /// first-person camera, or releases it again.
    ///
    /// Whether capture is in effect is reported by
    /// [`InputState::cursor_captured`](crate::input::InputState::cursor_captured),
    /// and [`InputState::mouse_delta`](crate::input::InputState::mouse_delta)
    /// is non-zero only while it is. Capture is refused while the window does
    /// not have focus, and the window releases it when it loses focus
    /// (Alt+Tab); ask again when the player clicks back in.
    pub fn set_cursor_captured(&self, captured: bool) {
        self.shared.want_capture.store(captured, Ordering::Release);
        self.shared.wake();
    }

    /// The most recent capture request that has not been refused or released.
    pub fn cursor_capture_requested(&self) -> bool {
        self.shared.want_capture.load(Ordering::Acquire)
    }

    /// Switches between a window and borderless fullscreen on the monitor the
    /// window is on.
    pub fn set_fullscreen(&self, fullscreen: bool) {
        self.shared
            .want_fullscreen
            .store(fullscreen, Ordering::Release);
        self.shared.wake();
    }

    pub fn fullscreen(&self) -> bool {
        self.shared.want_fullscreen.load(Ordering::Acquire)
    }

    /// Turns VSync on or off. The surface is reconfigured before the next
    /// frame.
    pub fn set_vsync(&self, vsync: bool) {
        self.shared.want_vsync.store(vsync, Ordering::Release);
    }

    pub fn vsync(&self) -> bool {
        self.shared.want_vsync.load(Ordering::Acquire)
    }

    /// Asks the main thread to focus the window on the next event-loop turn.
    pub fn request_focus(&self) {
        self.shared.want_focus.store(true, Ordering::Release);
        self.shared.wake();
    }

    /// Caps present rate. `0` means unlimited (the default).
    pub fn set_max_fps(&self, fps: u32) {
        self.shared.max_fps.store(fps, Ordering::Release);
    }

    pub fn max_fps(&self) -> u32 {
        self.shared.max_fps.load(Ordering::Acquire)
    }

    /// Live frame-time statistics.
    pub fn frame_stats(&self) -> FrameStats {
        lock(&self.shared.stats).live()
    }

    /// End-of-run frame-time summary (mean / min / max / p50 / p99).
    pub fn frame_time_summary(&self) -> TimeSummary {
        lock(&self.shared.stats).frame_times.summary()
    }

    /// End-of-run render-hook summary (excludes swapchain wait).
    pub fn render_time_summary(&self) -> TimeSummary {
        lock(&self.shared.stats).render_times.summary()
    }

    /// End-of-run simulation-tick summary.
    pub fn sim_time_summary(&self) -> TimeSummary {
        lock(&self.shared.stats).sim_times.summary()
    }

    /// Ask the render thread to write the next presented frame to `path`
    /// (binary PPM). Parent directories must exist.
    pub fn capture_next_frame(&self, path: impl Into<String>) {
        *lock(&self.shared.capture_path) = Some(path.into());
    }

    /// True until the render thread has picked up the requested capture.
    pub fn capture_pending(&self) -> bool {
        lock(&self.shared.capture_path).is_some()
    }
}

/// The latest two simulation snapshots, written by the sim thread and read by
/// the render thread.
pub(crate) struct SnapshotSlot<S> {
    pair: Mutex<Pair<S>>,
    step: Duration,
}

struct Pair<S> {
    previous: Arc<S>,
    current: Arc<S>,
    tick: u64,
    published: Instant,
}

impl<S> SnapshotSlot<S> {
    pub fn new(initial: S, step: Duration) -> Self {
        let initial = Arc::new(initial);
        Self {
            pair: Mutex::new(Pair {
                previous: Arc::clone(&initial),
                current: initial,
                tick: 0,
                published: Instant::now(),
            }),
            step,
        }
    }

    /// Stores the snapshot taken after `tick` ticks have finished.
    pub fn publish(&self, snapshot: S, tick: u64, now: Instant) {
        let snapshot = Arc::new(snapshot);
        let mut pair = lock(&self.pair);
        pair.previous = std::mem::replace(&mut pair.current, snapshot);
        pair.tick = tick;
        pair.published = now;
    }

    /// The pair to draw at `now`. `alpha` is the fraction of one step that
    /// has passed since `current` was published, capped at 1.
    pub fn view(&self, now: Instant) -> SimView<S> {
        let pair = lock(&self.pair);
        let since = now.saturating_duration_since(pair.published);
        let alpha = (since.as_secs_f32() / self.step.as_secs_f32()).clamp(0.0, 1.0);
        SimView {
            previous: Arc::clone(&pair.previous),
            current: Arc::clone(&pair.current),
            alpha,
            tick: pair.tick,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = Duration::from_millis(20);

    #[test]
    fn slot_starts_with_the_initial_snapshot_on_both_sides() {
        let slot = SnapshotSlot::new(7_u32, STEP);
        let view = slot.view(Instant::now());
        assert_eq!((*view.previous, *view.current, view.tick), (7, 7, 0));
    }

    #[test]
    fn publishing_shifts_current_to_previous() {
        let slot = SnapshotSlot::new(0_u32, STEP);
        let start = Instant::now();
        slot.publish(1, 1, start);
        slot.publish(2, 2, start + STEP);
        let view = slot.view(start + STEP);
        assert_eq!((*view.previous, *view.current, view.tick), (1, 2, 2));
    }

    #[test]
    fn alpha_is_the_fraction_of_a_step_since_publish_capped_at_one() {
        let slot = SnapshotSlot::new(0_u32, STEP);
        let start = Instant::now();
        slot.publish(1, 1, start);
        assert_eq!(slot.view(start).alpha, 0.0);
        assert!((slot.view(start + STEP / 2).alpha - 0.5).abs() < 1e-4);
        assert_eq!(slot.view(start + STEP * 3).alpha, 1.0);
    }

    #[test]
    fn detached_handle_records_requests() {
        let handle = AppHandle::detached();
        assert!(!handle.exit_requested());
        assert!(!handle.cursor_capture_requested());

        handle.set_cursor_captured(true);
        handle.set_fullscreen(true);
        handle.set_vsync(true);
        handle.request_exit();

        assert!(handle.cursor_capture_requested());
        assert!(handle.fullscreen());
        assert!(handle.vsync());
        assert!(handle.exit_requested());
    }

    #[test]
    fn first_exit_reason_and_first_failure_win() {
        let shared = Shared::default();
        shared.request_exit(ExitReason::FrameLimit);
        shared.request_exit(ExitReason::WindowClosed);
        assert_eq!(shared.exit_reason(), Some(ExitReason::FrameLimit));

        let shared = Shared::default();
        shared.fail(AppError::ThreadPanicked("render"));
        shared.fail(AppError::ThreadPanicked("sim"));
        assert_eq!(shared.exit_reason(), Some(ExitReason::Failed));
        assert!(matches!(
            shared.take_failure(),
            Some(AppError::ThreadPanicked("render"))
        ));
    }

    #[test]
    fn surface_size_round_trips() {
        let shared = Shared::default();
        assert_eq!(shared.surface_size(), (0, 0));
        shared.set_surface_size(1920, 1080);
        assert_eq!(shared.surface_size(), (1920, 1080));
    }

    #[test]
    fn handle_is_shareable_across_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<AppHandle>();
    }
}
