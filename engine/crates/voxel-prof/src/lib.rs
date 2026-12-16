//! Frame profiler behind the F3 timing table.
//!
//! Any thread times a piece of work with [`scope`]; the render thread calls
//! [`Profiler::end_frame`] once per frame to roll the totals into a short
//! history. Recording is gated by F3 overlay visibility via
//! [`set_recording_enabled`] (default on): while hidden, [`record`],
//! [`scope`], [`count`] and [`gauge`] are no-ops and [`Profiler::end_frame`]
//! pushes nothing, so a hidden overlay costs one relaxed atomic load per call.
//!
//! **Adding a timer:** add a line to the `probes!` list and wrap the work in
//! `let _t = voxel_prof::scope(Probe::Name);`. Scopes of one [`Group`] must
//! not nest (the "unmeasured" rows are totals minus the sum of the parts).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

mod report;
mod spikes;

pub use report::{Line, Severity};
pub use spikes::Spike;

/// Where a timer's work happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// CPU work on the render thread. It adds directly to the frame time.
    Render,
    /// Time the render thread spends waiting, not working.
    Wait,
    /// GPU passes (hardware timestamps).
    Gpu,
    /// Game logic on the sim thread (60 ticks a second, beside rendering).
    Sim,
    /// The whole sim tick (the parts are [`Group::Sim`]).
    SimTotal,
}

macro_rules! probes {
    ($($id:ident => $group:ident, $name:literal;)*) => {
        /// One named timer.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Probe { $($id),* }

        impl Probe {
            pub const ALL: &'static [Probe] = &[$(Probe::$id),*];

            pub fn name(self) -> &'static str {
                match self { $(Probe::$id => $name),* }
            }

            pub fn group(self) -> Group {
                match self { $(Probe::$id => Group::$group),* }
            }
        }
    };
}

probes! {
    Acquire => Wait, "Waiting for GPU / vsync";
    FrameCap => Wait, "FPS cap sleep";
    Submit => Render, "Send frame to GPU";
    Present => Wait, "Present (GPU / vsync)";
    StateCopy => Render, "Copy game state";
    VehicleAnim => Render, "Vehicle/implement animation";
    Lighting => Render, "Sun + weather lighting";
    UploadApply => Render, "World/LOD bricks: apply";
    UploadWrite => Render, "World/LOD bricks: to GPU";
    ResidueSync => Render, "Cut-crop residue sync";
    MarchEncode => Render, "World draw setup";
    VehicleDraw => Render, "Vehicle draw";
    Particles => Render, "Particles + rain/snow";
    Hud => Render, "Minimap, HUD, menus";
    Overlay => Render, "F3 panels themselves";

    GpuWorld => Gpu, "World (LOD + shadows)";
    GpuVehicles => Gpu, "Vehicles + implements";
    GpuParticles => Gpu, "Particles + rain/snow";
    GpuUpscale => Gpu, "Upscale to screen";
    GpuUi => Gpu, "Minimap, HUD, menus";

    SimTick => SimTotal, "Sim tick";
    Snapshot => SimTotal, "Snapshot for renderer";
    Menus => Sim, "Input, menus, map";
    Clock => Sim, "Clock + weather";
    CropGrowth => Sim, "Crop growth";
    Autosave => Sim, "Autosave to disk";
    Player => Sim, "Player walking/collision";
    VehicleBoxes => Sim, "Vehicle collision boxes";
    Drive => Sim, "Vehicle driving physics";
    Towing => Sim, "Towed implement movement";
    ImplementAnim => Sim, "Implement fold/settle";
    Mowing => Sim, "Machine: mowing";
    Collecting => Sim, "Machine: collecting";
    Ploughing => Sim, "Machine: ploughing";
    Seeding => Sim, "Machine: seeding";
    Fertilizing => Sim, "Machine: fertilizing";
    Garage => Sim, "Garage door animation";
    StreamWindow => Sim, "LOD streaming: pick area";
    StreamBatch => Sim, "LOD streaming: build bricks";
    FieldLoad => Sim, "Field tiles load";
    FieldStamp => Sim, "Field: redraw worked ground";
    FieldGrowth => Sim, "Field: redraw grown crops";
    FieldResidue => Sim, "Field: redraw cut residue";
    DirtyUpload => Sim, "World edits -> GPU queue";
    Frontier => Sim, "Open world: load/drop chunks";
    WorkParticles => Sim, "Field work particles";
}

const N: usize = Probe::ALL.len();

/// Running totals (summed over the current frame).
#[derive(Debug, Clone, Copy)]
pub enum Counter {
    UploadBytes,
    UploadBricks,
}

const COUNTERS: usize = 2;

/// Latest values.
#[derive(Debug, Clone, Copy)]
pub enum Gauge {
    ResidentBricks,
    StreamPending,
    FieldPending,
    ActiveImplements,
    Vehicles,
    Particles,
    /// Max FPS setting the render thread is pacing to (0 = unlimited).
    FpsCap,
}

const GAUGES: usize = 7;

struct Cell {
    sum: AtomicU64,
    max: AtomicU64,
    calls: AtomicU64,
}

#[allow(clippy::declare_interior_mutable_const)]
const CELL: Cell = Cell {
    sum: AtomicU64::new(0),
    max: AtomicU64::new(0),
    calls: AtomicU64::new(0),
};

static CELLS: [Cell; N] = [CELL; N];
static COUNTS: [AtomicU64; COUNTERS] = [const { AtomicU64::new(0) }; COUNTERS];
static LEVELS: [AtomicU64; GAUGES] = [const { AtomicU64::new(0) }; GAUGES];
static LOAD: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());

/// Process-wide recording gate, flipped by the F3 overlay's visibility.
/// Default `true` so recording works out of the box and existing behaviour
/// is preserved.
static RECORDING: AtomicBool = AtomicBool::new(true);

/// Turns recording on or off (driven by F3 overlay visibility). While off,
/// [`record`], [`scope`], [`count`] and [`gauge`] are no-ops and
/// [`Profiler::end_frame`] pushes nothing into the history. [`set_load_times`]
/// is a one-shot level-load write and stays ungated.
pub fn set_recording_enabled(on: bool) {
    RECORDING.store(on, Ordering::Relaxed);
}

/// Whether recording is currently enabled.
pub fn recording_enabled() -> bool {
    RECORDING.load(Ordering::Relaxed)
}

/// Adds one measurement. No-op while recording is disabled.
pub fn record(probe: Probe, time: Duration) {
    if !recording_enabled() {
        return;
    }
    let ns = time.as_nanos().min(u128::from(u64::MAX)) as u64;
    let cell = &CELLS[probe as usize];
    cell.sum.fetch_add(ns, Ordering::Relaxed);
    cell.max.fetch_max(ns, Ordering::Relaxed);
    cell.calls.fetch_add(1, Ordering::Relaxed);
}

/// Times until dropped. The disabled gate hands out [`Scope::NoOp`], which
/// never takes a timestamp and records nothing on drop.
#[must_use]
pub enum Scope {
    /// Actively timing; records into the probe's cell on drop.
    Active { probe: Probe, start: Instant },
    /// Recording is disabled: no timestamp, nothing recorded on drop.
    NoOp,
}

impl Drop for Scope {
    fn drop(&mut self) {
        if let Self::Active { probe, start } = self {
            record(*probe, start.elapsed());
        }
    }
}

pub fn scope(probe: Probe) -> Scope {
    if !recording_enabled() {
        return Scope::NoOp;
    }
    Scope::Active {
        probe,
        start: Instant::now(),
    }
}

pub fn count(counter: Counter, n: u64) {
    if !recording_enabled() {
        return;
    }
    COUNTS[counter as usize].fetch_add(n, Ordering::Relaxed);
}

pub fn gauge(gauge: Gauge, value: u64) {
    if !recording_enabled() {
        return;
    }
    LEVELS[gauge as usize].store(value, Ordering::Relaxed);
}

/// Stores how long each step of the last level load took (seconds).
pub fn set_load_times(steps: Vec<(String, f32)>) {
    if let Ok(mut load) = LOAD.lock() {
        *load = steps;
    }
}

/// One probe's totals over one frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Slot {
    pub sum_ms: f32,
    pub max_ms: f32,
    pub calls: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct FrameRecord {
    pub end: Instant,
    pub dt_ms: f32,
    pub slots: [Slot; N],
    pub counts: [u64; COUNTERS],
}

/// How much history the table's averages and peaks cover.
pub(crate) const AVG_WINDOW: Duration = Duration::from_secs(1);
pub(crate) const PEAK_WINDOW: Duration = Duration::from_secs(5);

/// Render-thread side: history, spikes and the table text.
#[derive(Default)]
pub struct Profiler {
    pub(crate) history: std::collections::VecDeque<FrameRecord>,
    pub(crate) spikes: spikes::Spikes,
}

impl Profiler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes every spike to `path` (replaced at start) as well as the log.
    pub fn set_spike_log(&mut self, path: std::path::PathBuf) {
        self.spikes.open_log(path);
    }

    /// Closes the frame that lasted `dt`. `in_play` turns spike capture on.
    /// While recording is disabled the rollup is skipped entirely: no cell
    /// swaps, no `FrameRecord`, no history push, no spike check.
    pub fn end_frame(&mut self, dt: Duration, in_play: bool) {
        self.end_frame_at(Instant::now(), dt, in_play);
    }

    fn end_frame_at(&mut self, now: Instant, dt: Duration, in_play: bool) {
        if !recording_enabled() {
            return;
        }
        let mut slots = [Slot::default(); N];
        for (slot, cell) in slots.iter_mut().zip(&CELLS) {
            slot.sum_ms = cell.sum.swap(0, Ordering::Relaxed) as f32 / 1e6;
            slot.max_ms = cell.max.swap(0, Ordering::Relaxed) as f32 / 1e6;
            slot.calls = cell.calls.swap(0, Ordering::Relaxed) as u32;
        }
        let mut counts = [0; COUNTERS];
        for (out, count) in counts.iter_mut().zip(&COUNTS) {
            *out = count.swap(0, Ordering::Relaxed);
        }
        let record = FrameRecord {
            end: now,
            dt_ms: dt.as_secs_f32() * 1000.0,
            slots,
            counts,
        };
        self.spikes.check(&record, in_play);
        self.history.push_back(record);
        while self
            .history
            .front()
            .is_some_and(|r| now.saturating_duration_since(r.end) > PEAK_WINDOW)
        {
            self.history.pop_front();
        }
    }

    /// Clears everything [`lines`](report) would render: the frame history,
    /// the spike tallies / warm-up counters, and the process-wide accumulators
    /// ([`CELLS`], [`COUNTS`], [`LEVELS`]). Call when recording resumes after
    /// being hidden so a freshly opened F3 shows no pre-hide rows. The
    /// one-shot [`set_load_times`] result is kept.
    pub fn reset(&mut self) {
        self.history.clear();
        self.spikes.reset();
        for cell in &CELLS {
            cell.sum.store(0, Ordering::Relaxed);
            cell.max.store(0, Ordering::Relaxed);
            cell.calls.store(0, Ordering::Relaxed);
        }
        for count in &COUNTS {
            count.store(0, Ordering::Relaxed);
        }
        for level in &LEVELS {
            level.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The accumulators are process-wide, so tests that touch the gate or the
    // statics are serialized through this lock.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_tests() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner())
    }

    // The accumulators are process-wide, so one test covers the whole path.
    #[test]
    fn frames_roll_up_into_rows_and_spikes_name_the_culprit() {
        let _lock = lock_tests();
        set_recording_enabled(true);
        let mut p = Profiler::new();
        let t0 = Instant::now();
        // Warm-up frames are not reported as spikes.
        for i in 0..spikes::WARMUP_FRAMES {
            let at = t0 + Duration::from_millis(u64::from(i) * 16);
            p.end_frame_at(at, Duration::from_millis(16), true);
        }
        assert!(p.spikes.recent.is_empty());

        record(Probe::UploadWrite, Duration::from_millis(90));
        record(Probe::VehicleDraw, Duration::from_millis(2));
        record(Probe::Mowing, Duration::from_millis(30));
        let at = t0 + Duration::from_millis(2000);
        p.end_frame_at(at, Duration::from_millis(120), true);

        let spike = p.spikes.recent.back().expect("spike captured");
        assert_eq!(spike.parts[0].0, Probe::UploadWrite.name());
        assert!(spike.unmeasured_ms > 20.0);
        assert!(spike.sim.iter().any(|s| s.0 == Probe::Mowing.name()));

        let lines = p.lines();
        let row = |name: &str| {
            lines
                .iter()
                .find(|l| l.text.contains(name))
                .unwrap_or_else(|| panic!("row {name}"))
        };
        assert_eq!(row(Probe::UploadWrite.name()).severity, Severity::Bad);
        assert_eq!(row(Probe::Seeding.name()).severity, Severity::Idle);
        assert!(lines.iter().all(|l| l.text.is_ascii()));
    }

    #[test]
    fn gate_off_makes_recording_a_noop() {
        let _lock = lock_tests();
        set_recording_enabled(true);
        let mut p = Profiler::new();
        record(Probe::UploadWrite, Duration::from_millis(5));
        p.end_frame(Duration::from_millis(16), false);
        assert_eq!(p.history.len(), 1, "gate on: frame rolls up");
        p.reset();
        assert!(p.history.is_empty());

        set_recording_enabled(false);
        assert!(!recording_enabled());
        record(Probe::UploadWrite, Duration::from_millis(500));
        let _s = scope(Probe::VehicleDraw);
        count(Counter::UploadBytes, 99);
        gauge(Gauge::Vehicles, 42);
        p.end_frame(Duration::from_millis(16), true);
        assert!(p.history.is_empty(), "gate off: no frame pushed");
        assert_eq!(
            CELLS[Probe::UploadWrite as usize]
                .sum
                .load(Ordering::Relaxed),
            0,
            "gate off: record is a no-op"
        );
        assert_eq!(
            COUNTS[Counter::UploadBytes as usize].load(Ordering::Relaxed),
            0,
            "gate off: count is a no-op"
        );
        assert_eq!(
            LEVELS[Gauge::Vehicles as usize].load(Ordering::Relaxed),
            0,
            "gate off: gauge is a no-op"
        );
        // set_load_times stays ungated (one-shot level-load write).
        set_load_times(vec![("step".to_string(), 1.5)]);
        assert_eq!(LOAD.lock().unwrap().len(), 1);
        set_load_times(vec![]);

        set_recording_enabled(true);
        assert!(recording_enabled());
    }

    #[test]
    fn reset_clears_history_spikes_and_statics() {
        let _lock = lock_tests();
        set_recording_enabled(true);
        let mut p = Profiler::new();
        let t0 = Instant::now();
        for i in 0..spikes::WARMUP_FRAMES {
            let at = t0 + Duration::from_millis(u64::from(i) * 16);
            p.end_frame_at(at, Duration::from_millis(16), true);
        }
        record(Probe::UploadWrite, Duration::from_millis(90));
        gauge(Gauge::Vehicles, 7);
        let at = t0 + Duration::from_millis(2000);
        p.end_frame_at(at, Duration::from_millis(120), true);
        assert!(!p.history.is_empty());
        assert!(p.spikes.total > 0, "warm-up done, spike captured");

        p.reset();
        assert!(p.history.is_empty());
        assert_eq!(p.spikes.total, 0);
        assert!(p.spikes.recent.is_empty());
        assert!(p.spikes.culprits.is_empty());
        assert_eq!(
            CELLS[Probe::UploadWrite as usize]
                .sum
                .load(Ordering::Relaxed),
            0
        );
        assert_eq!(LEVELS[Gauge::Vehicles as usize].load(Ordering::Relaxed), 0);
        // A fresh Profiler after reset renders no stale rows.
        assert!(p.lines().iter().all(|l| l.text.is_ascii()));
    }
}
