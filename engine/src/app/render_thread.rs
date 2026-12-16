//! The render thread: present frames and record frame-time stats.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::capture::FrameGrab;
use super::handle::{AppHandle, Shared, SnapshotSlot, SurfaceSummary, lock};
use super::hooks::{Frame, RenderTarget, Renderer, SurfaceInfo};
use super::thread_guard::ThreadGuard;
use super::{AppError, ExitReason};
use crate::gpu::{GpuContext, choose_present_mode, choose_surface_format};
use crate::threads::Workers;
use voxel_prof::{Gauge, Probe, record};

pub(crate) const THREAD_NAME: &str = "vx-render";

/// How long to sleep when the surface has zero size (minimised) or is
/// occluded, so we do not busy-spin.
const IDLE_SLEEP: Duration = Duration::from_millis(16);

pub(crate) struct RenderThread<S: Send + Sync + 'static, R: Renderer<S>> {
    pub shared: Arc<Shared>,
    pub gpu: Arc<GpuContext>,
    pub surface: wgpu::Surface<'static>,
    pub slot: Arc<SnapshotSlot<S>>,
    pub workers: Arc<Workers>,
    pub renderer: R,
    pub frame_limit: Option<u64>,
    pub time_limit: Option<Duration>,
    pub started_at: Instant,
}

impl<S: Send + Sync + 'static, R: Renderer<S>> RenderThread<S, R> {
    pub fn run(self) {
        let Self {
            shared,
            gpu,
            surface,
            slot,
            workers,
            mut renderer,
            frame_limit,
            time_limit,
            started_at,
        } = self;
        let _guard = ThreadGuard::new(&shared, "render", |shared| &shared.render_done);
        let handle = AppHandle {
            shared: Arc::clone(&shared),
        };

        let device = gpu.device();
        let queue = gpu.queue();

        let mut config = match configure_surface(&gpu, &surface, &shared, true) {
            Ok(config) => config,
            Err(error) => {
                shared.fail(error);
                return;
            }
        };
        {
            let info = SurfaceInfo {
                gpu: &gpu,
                device,
                queue,
                format: config.format,
                width: config.width,
                height: config.height,
            };
            renderer.resize(&info);
        }

        let mut frame_index: u64 = 0;
        let mut last_frame = Instant::now();
        let mut last_vsync = shared.want_vsync.load(Ordering::Acquire);
        let mut pacer = FramePacer::default();

        while !shared.stop.load(Ordering::Acquire) {
            // Size or VSync changed → reconfigure before the next acquire.
            let (want_w, want_h) = shared.surface_size();
            let want_vsync = shared.want_vsync.load(Ordering::Acquire);
            let size_changed = want_w != config.width || want_h != config.height;
            let vsync_changed = want_vsync != last_vsync;

            if (size_changed || vsync_changed) && want_w > 0 && want_h > 0 {
                match reconfigure(&gpu, &surface, &shared, want_w, want_h, want_vsync) {
                    Ok(new_config) => {
                        config = new_config;
                        last_vsync = want_vsync;
                        renderer.resize(&SurfaceInfo {
                            gpu: &gpu,
                            device,
                            queue,
                            format: config.format,
                            width: config.width,
                            height: config.height,
                        });
                    }
                    Err(error) => {
                        shared.fail(error);
                        return;
                    }
                }
            }

            if config.width == 0 || config.height == 0 {
                thread::sleep(IDLE_SLEEP);
                continue;
            }

            let acquire_started = Instant::now();
            let acquired = surface.get_current_texture();
            record(Probe::Acquire, acquire_started.elapsed());
            let surface_texture = match acquired {
                wgpu::CurrentSurfaceTexture::Success(tex)
                | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
                wgpu::CurrentSurfaceTexture::Timeout => {
                    thread::sleep(IDLE_SLEEP);
                    continue;
                }
                wgpu::CurrentSurfaceTexture::Occluded => {
                    thread::sleep(IDLE_SLEEP);
                    continue;
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    // Force a reconfigure next iteration.
                    config.width = 0;
                    continue;
                }
                wgpu::CurrentSurfaceTexture::Lost => {
                    shared.fail(AppError::SurfaceLost);
                    return;
                }
                wgpu::CurrentSurfaceTexture::Validation => {
                    shared.fail(AppError::SurfaceValidation);
                    return;
                }
            };

            let view = surface_texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });

            let now = Instant::now();
            let dt = if frame_index == 0 {
                Duration::ZERO
            } else {
                now.duration_since(last_frame)
            };
            last_frame = now;
            let stats = lock(&shared.stats).live();
            let sim = slot.view(now);

            let capture_path = {
                let mut path = lock(&shared.capture_path).take();
                if path.is_none() {
                    let mut scheduled = lock(&shared.capture_at_frame);
                    if scheduled
                        .as_ref()
                        .is_some_and(|(index, _)| *index == frame_index)
                    {
                        path = scheduled.take().map(|(_, p)| p);
                    }
                }
                path
            };
            let render_started = Instant::now();
            {
                let mut frame = Frame {
                    target: RenderTarget {
                        device,
                        queue,
                        encoder: &mut encoder,
                        view: &view,
                        format: config.format,
                        width: config.width,
                        height: config.height,
                    },
                    sim,
                    index: frame_index,
                    dt,
                    stats,
                    workers: &workers,
                    app: &handle,
                };
                renderer.render(&mut frame);
            }

            let grab = match capture_path {
                Some(path) => match FrameGrab::begin(
                    device,
                    &mut encoder,
                    &surface_texture.texture,
                    config.format,
                    path,
                ) {
                    Ok(grab) => Some(grab),
                    Err(error) => {
                        log::error!("frame capture begin failed: {error}");
                        None
                    }
                },
                None => None,
            };
            let render_ms = render_started.elapsed();

            {
                let timer = voxel_prof::scope(Probe::Submit);
                queue.submit([encoder.finish()]);
                drop(timer);
                let _t = voxel_prof::scope(Probe::Present);
                queue.present(surface_texture);
            }
            if let Some(grab) = grab {
                if let Err(error) = grab.finish(device) {
                    log::error!("frame capture failed: {error}");
                }
            }

            let max_fps = shared.max_fps.load(Ordering::Acquire);
            voxel_prof::gauge(Gauge::FpsCap, u64::from(max_fps));
            if max_fps > 0 {
                let budget = Duration::from_secs_f64(1.0 / f64::from(max_fps));
                let deadline = last_frame + budget;
                if Instant::now() < deadline {
                    let _t = voxel_prof::scope(Probe::FrameCap);
                    pacer.wait_until(deadline);
                }
            }

            frame_index += 1;
            {
                let mut collector = lock(&shared.stats);
                collector.frames = frame_index;
                if frame_index > 1 {
                    collector.frame_times.record(dt);
                }
                collector.render_times.record(render_ms);
            }

            if let Some(limit) = frame_limit {
                if frame_index >= limit {
                    shared.request_exit(ExitReason::FrameLimit);
                    break;
                }
            }
            if let Some(limit) = time_limit {
                if started_at.elapsed() >= limit {
                    shared.request_exit(ExitReason::FrameLimit);
                    break;
                }
            }
        }
    }
}

fn configure_surface(
    gpu: &GpuContext,
    surface: &wgpu::Surface<'_>,
    shared: &Shared,
    vsync: bool,
) -> Result<wgpu::SurfaceConfiguration, AppError> {
    let (width, height) = shared.surface_size();
    reconfigure(gpu, surface, shared, width.max(1), height.max(1), vsync)
}

fn reconfigure(
    gpu: &GpuContext,
    surface: &wgpu::Surface<'_>,
    shared: &Shared,
    width: u32,
    height: u32,
    vsync: bool,
) -> Result<wgpu::SurfaceConfiguration, AppError> {
    let caps = surface.get_capabilities(gpu.adapter());
    let format = choose_surface_format(&caps.formats).ok_or(AppError::NoSurfaceFormat)?;
    let present_mode = choose_present_mode(&caps.present_modes, vsync);

    let config = wgpu::SurfaceConfiguration {
        // COPY_SRC lets unattended runs save a presented frame (PPM).
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width,
        height,
        desired_maximum_frame_latency: 2,
        present_mode,
        alpha_mode: caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto),
        view_formats: vec![],
    };
    surface.configure(gpu.device(), &config);
    *lock(&shared.surface) = Some(SurfaceSummary {
        format,
        present_mode,
        width,
        height,
    });
    log::info!(
        "Surface configured: {width}×{height} {format:?} present={present_mode:?} vsync={vsync}"
    );
    Ok(config)
}

/// FPS cap wait that lands on its deadline even where the OS sleep is
/// coarse (a 15.6 ms Windows timer tick turned a 60 FPS cap into ~30 FPS):
/// sleep until `slack` before the deadline, then yield-spin the rest.
/// `slack` follows the worst recent sleep overshoot, so a precise timer
/// costs ~1 ms of spinning and a coarse one spins instead of oversleeping.
struct FramePacer {
    slack: Duration,
}

impl Default for FramePacer {
    fn default() -> Self {
        Self {
            slack: Self::MIN_SLACK,
        }
    }
}

impl FramePacer {
    const MIN_SLACK: Duration = Duration::from_micros(1000);
    const MAX_SLACK: Duration = Duration::from_millis(20);

    fn wait_until(&mut self, deadline: Instant) {
        loop {
            let now = Instant::now();
            let Some(left) = deadline.checked_duration_since(now) else {
                break;
            };
            if left.is_zero() {
                break;
            }
            if left > self.slack {
                let ask = left - self.slack;
                thread::sleep(ask);
                self.observe(now.elapsed().saturating_sub(ask));
            } else {
                thread::yield_now();
            }
        }
    }

    /// Track the sleep overshoot: jump up at once, ease back down slowly
    /// (so a timer that becomes precise again stops the spinning).
    fn observe(&mut self, overshoot: Duration) {
        let want = (overshoot + overshoot / 4 + Duration::from_micros(250))
            .clamp(Self::MIN_SLACK, Self::MAX_SLACK);
        self.slack = if want > self.slack {
            want
        } else {
            (self.slack.mul_f32(0.98) + want.mul_f32(0.02)).max(Self::MIN_SLACK)
        };
    }
}

#[cfg(test)]
mod pacer_tests {
    use super::FramePacer;
    use std::time::{Duration, Instant};

    #[test]
    fn pacer_hits_its_deadline() {
        let mut pacer = FramePacer::default();
        for _ in 0..5 {
            let deadline = Instant::now() + Duration::from_millis(8);
            pacer.wait_until(deadline);
            let late = Instant::now().saturating_duration_since(deadline);
            assert!(Instant::now() >= deadline);
            assert!(late < Duration::from_millis(5), "late by {late:?}");
        }
    }

    #[test]
    fn slack_follows_a_coarse_timer_and_recovers() {
        let mut pacer = FramePacer::default();
        pacer.observe(Duration::from_micros(15_600));
        assert!(pacer.slack >= Duration::from_micros(15_600));
        for _ in 0..1000 {
            pacer.observe(Duration::from_micros(100));
        }
        assert!(pacer.slack < Duration::from_millis(2));
    }
}
