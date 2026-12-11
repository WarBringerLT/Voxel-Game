//! How to open the window and how long to run it.

use super::script::InputScript;
use crate::gpu::AdapterPolicy;

/// Simulation rate in Hertz. Fixed for every run: one tick is always
/// `1.0 / SIM_HZ` seconds of simulation time.
pub const SIM_HZ: u32 = 60;

/// Default window size in physical pixels (matches SETTINGS video default).
pub const DEFAULT_WIDTH: u32 = 1920;
pub const DEFAULT_HEIGHT: u32 = 1080;

/// Title shown until the first frame-time update.
pub const DEFAULT_TITLE: &str = "Voxel-Game";

/// Options for [`super::run`].
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// Start borderless fullscreen on the primary monitor.
    pub fullscreen: bool,
    /// VSync on (Fifo) or off (Mailbox / Immediate when available).
    pub vsync: bool,
    /// Capture the cursor as soon as the window has focus.
    pub capture_cursor: bool,
    /// Adapter selection (NVIDIA-first by default; `--require-nvidia` /
    /// `--adapter` map here).
    pub adapter: AdapterPolicy,
    /// Exit after this many frames have been presented. `None` runs until
    /// the window is closed or [`AppHandle::request_exit`](super::AppHandle::request_exit).
    pub frame_limit: Option<u64>,
    /// Exit after this much wall time. Combined with [`frame_limit`] with
    /// whichever happens first. Useful when present returns immediately
    /// (software Vulkan) so the simulation still gets real seconds.
    pub time_limit: Option<std::time::Duration>,
    /// Write a PPM of the frame whose index equals `frame` (0-based).
    pub capture_frame: Option<(u64, String)>,
    /// Number of stream worker threads. `None` picks from the machine's
    /// logical core count ([`crate::threads::default_stream_workers`]).
    pub stream_workers: Option<usize>,
    /// Optional scripted input for unattended runs. Actions share the same
    /// [`crate::input::InputCollector`] as the window.
    pub script: Option<InputScript>,
    /// Path for a frame-time summary written on clean exit. `None` skips.
    pub stats_path: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            title: DEFAULT_TITLE.to_owned(),
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            fullscreen: false,
            vsync: true,
            capture_cursor: false,
            adapter: AdapterPolicy::default(),
            frame_limit: None,
            time_limit: None,
            capture_frame: None,
            stream_workers: None,
            script: None,
            stats_path: None,
        }
    }
}

impl AppConfig {
    /// Exit after `frames` presents. Used by CI, Xvfb smoke runs and the
    /// owner's unattended PC tests.
    pub fn with_frame_limit(mut self, frames: u64) -> Self {
        self.frame_limit = Some(frames);
        self
    }

    pub fn with_time_limit(mut self, duration: std::time::Duration) -> Self {
        self.time_limit = Some(duration);
        self
    }

    pub fn with_script(mut self, script: InputScript) -> Self {
        self.script = Some(script);
        self
    }

    pub fn with_stats_path(mut self, path: impl Into<String>) -> Self {
        self.stats_path = Some(path.into());
        self
    }
}
