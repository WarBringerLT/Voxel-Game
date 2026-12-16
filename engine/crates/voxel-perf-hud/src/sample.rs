//! Process / system resource sampling.
//!
//! Sampling runs on a **background thread** (never on the render thread). The
//! overlay reads a snapshot through a mutex; a missing or failed GPU source
//! yields [`MetricValue::Na`] and never panics the frame.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::gpu_nvml;

/// How often the background sampler refreshes CPU / RAM / GPU.
pub const SAMPLE_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MetricValue {
    /// Source present and a number was read.
    Value(f32),
    /// No portable source, library missing, or sample failed.
    Na,
}

impl MetricValue {
    pub fn as_option(self) -> Option<f32> {
        match self {
            Self::Value(v) => Some(v),
            Self::Na => None,
        }
    }
}

/// One sample of host metrics. Units and denominators are fixed here so the
/// panel labels stay honest.
#[derive(Debug, Clone, PartialEq)]
pub struct HostSample {
    /// This process's CPU use as **percent of all logical CPUs**
    /// (`100 × Δproc_cpu_time / Δwall / logical_cpus`). A fully busy process
    /// on an 8-thread CPU reads ~12.5% if it saturates one thread, ~100% if it
    /// saturates every thread.
    pub cpu_process_pct: MetricValue,
    /// Whole-machine CPU use (all cores), percent busy (`100 − idle%`).
    pub cpu_system_pct: MetricValue,
    /// This process's resident set size (RSS / working set) in **MiB**
    /// (1024² bytes).
    pub ram_process_mib: MetricValue,
    /// `ram_process_mib / system_total_mib × 100`. Denominator = **physical
    /// system RAM**, not the 10–24 GB game working-set budget.
    pub ram_process_pct_of_system: MetricValue,
    /// Total physical system RAM in MiB (the denominator above).
    pub ram_system_total_mib: MetricValue,
    /// NVIDIA GPU utilization percent from NVML (`gpu` field), or Na.
    pub gpu_util_pct: MetricValue,
    /// NVML used framebuffer memory in MiB, or Na.
    pub vram_used_mib: MetricValue,
    /// NVML total framebuffer memory in MiB, or Na.
    pub vram_total_mib: MetricValue,
    /// When this sample was taken (for staleness debugging).
    pub taken_at: Instant,
}

impl HostSample {
    pub fn unavailable() -> Self {
        Self {
            cpu_process_pct: MetricValue::Na,
            cpu_system_pct: MetricValue::Na,
            ram_process_mib: MetricValue::Na,
            ram_process_pct_of_system: MetricValue::Na,
            ram_system_total_mib: MetricValue::Na,
            gpu_util_pct: MetricValue::Na,
            vram_used_mib: MetricValue::Na,
            vram_total_mib: MetricValue::Na,
            taken_at: Instant::now(),
        }
    }
}

/// Background sampler. Drop stops the thread.
pub struct HostSampler {
    shared: Arc<Mutex<HostSample>>,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl HostSampler {
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(HostSample::unavailable()));
        let stop = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        let shared_thread = Arc::clone(&shared);
        let stop_thread = Arc::clone(&stop);
        let pause_thread = Arc::clone(&pause);
        let handle = thread::Builder::new()
            .name("voxel-perf-sampler".into())
            .spawn(move || sampler_loop(shared_thread, stop_thread, pause_thread))
            .expect("spawn perf sampler");
        Self {
            shared,
            stop,
            pause,
            handle: Some(handle),
        }
    }

    /// Stops sampling until [`HostSampler::resume`]: the loop skips all
    /// CPU/RAM/NVML work while paused. Idempotent.
    pub fn pause(&self) {
        self.pause.store(true, Ordering::Relaxed);
    }

    /// Resumes sampling. The loop re-baselines its CPU delta bookkeeping, so
    /// the first post-resume sample covers only the time since resume, not
    /// the whole paused period. Idempotent.
    pub fn resume(&self) {
        self.pause.store(false, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> HostSample {
        self.shared
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl Drop for HostSampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn sampler_loop(shared: Arc<Mutex<HostSample>>, stop: Arc<AtomicBool>, pause: Arc<AtomicBool>) {
    let mut cpu = CpuTracker::new();
    // First NVML probe: cheap no-op when the library is absent.
    let mut nvml = gpu_nvml::NvmlHandle::open();
    let mut paused = false;
    while !stop.load(Ordering::Relaxed) {
        if pause.load(Ordering::Relaxed) {
            paused = true;
            // No sampling while paused; wake often enough to notice resume
            // or stop quickly.
            thread::sleep(Duration::from_millis(25));
            continue;
        }
        if paused {
            // Re-baseline so the first post-resume sample is not averaged
            // over the whole paused period.
            cpu.rebaseline();
            paused = false;
        }
        let sample = take_sample(&mut cpu, &mut nvml);
        if let Ok(mut slot) = shared.lock() {
            *slot = sample;
        }
        // Sleep in small slices so Drop can stop quickly.
        let deadline = Instant::now() + SAMPLE_INTERVAL;
        while Instant::now() < deadline {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
    if let Some(handle) = nvml.take() {
        handle.shutdown();
    }
}

fn take_sample(cpu: &mut CpuTracker, nvml: &mut Option<gpu_nvml::NvmlHandle>) -> HostSample {
    let (cpu_process_pct, cpu_system_pct) = cpu.sample();
    let (ram_process_mib, ram_system_total_mib, ram_pct) = ram_sample();
    let (gpu_util_pct, vram_used_mib, vram_total_mib) = match nvml {
        Some(handle) => match handle.sample() {
            Some(g) => (
                g.util_pct.map_or(MetricValue::Na, MetricValue::Value),
                g.vram_used_mib.map_or(MetricValue::Na, MetricValue::Value),
                g.vram_total_mib.map_or(MetricValue::Na, MetricValue::Value),
            ),
            None => (MetricValue::Na, MetricValue::Na, MetricValue::Na),
        },
        None => (MetricValue::Na, MetricValue::Na, MetricValue::Na),
    };

    HostSample {
        cpu_process_pct,
        cpu_system_pct,
        ram_process_mib,
        ram_process_pct_of_system: ram_pct,
        ram_system_total_mib,
        gpu_util_pct,
        vram_used_mib,
        vram_total_mib,
        taken_at: Instant::now(),
    }
}

// --- RAM -------------------------------------------------------------------

/// Physical RAM of this machine in bytes (`None` where it cannot be read).
/// For sizing caches; reads the same source as the F3 panel.
pub fn system_ram_bytes() -> Option<u64> {
    platform::process_rss_and_total()
        .map(|(_, total)| total)
        .filter(|&total| total > 0)
}

/// Total memory of NVIDIA GPU 0 in MiB through NVML (`None` without the
/// library or an NVIDIA device). Opens and closes NVML: call once.
pub fn nvml_vram_total_mib() -> Option<f32> {
    let nvml = gpu_nvml::NvmlHandle::open()?;
    let total = nvml.sample().and_then(|s| s.vram_total_mib);
    nvml.shutdown();
    total
}

fn ram_sample() -> (MetricValue, MetricValue, MetricValue) {
    match platform::process_rss_and_total() {
        Some((rss, total)) if total > 0 => {
            let rss_mib = rss as f32 / (1024.0 * 1024.0);
            let total_mib = total as f32 / (1024.0 * 1024.0);
            let pct = 100.0 * rss as f32 / total as f32;
            (
                MetricValue::Value(rss_mib),
                MetricValue::Value(total_mib),
                MetricValue::Value(pct),
            )
        }
        _ => (MetricValue::Na, MetricValue::Na, MetricValue::Na),
    }
}

// --- CPU -------------------------------------------------------------------

struct CpuTracker {
    prev: Option<platform::CpuSnapshot>,
    prev_at: Option<Instant>,
}

impl CpuTracker {
    fn new() -> Self {
        Self {
            prev: platform::cpu_snapshot(),
            prev_at: Some(Instant::now()),
        }
    }

    /// Resets the delta baseline to now. Used after a pause so the first
    /// sample covers only the time since resume, not the paused period.
    fn rebaseline(&mut self) {
        self.prev = platform::cpu_snapshot();
        self.prev_at = Some(Instant::now());
    }

    fn sample(&mut self) -> (MetricValue, MetricValue) {
        let now = Instant::now();
        let Some(cur) = platform::cpu_snapshot() else {
            return (MetricValue::Na, MetricValue::Na);
        };
        let (proc_pct, sys_pct) = match (self.prev.as_ref(), self.prev_at) {
            (Some(prev), Some(prev_at)) => {
                let wall = now.saturating_duration_since(prev_at).as_secs_f64();
                if wall < 1e-3 {
                    (MetricValue::Na, MetricValue::Na)
                } else {
                    let logical = cur.logical_cpus.max(1) as f64;
                    let proc_delta = (cur.process_cpu_secs - prev.process_cpu_secs).max(0.0);
                    let proc = MetricValue::Value((100.0 * proc_delta / wall / logical) as f32);
                    let sys = system_pct(prev, &cur);
                    (proc, sys)
                }
            }
            _ => (MetricValue::Na, MetricValue::Na),
        };
        self.prev = Some(cur);
        self.prev_at = Some(now);
        (proc_pct, sys_pct)
    }
}

fn system_pct(prev: &platform::CpuSnapshot, cur: &platform::CpuSnapshot) -> MetricValue {
    let idle_delta = (cur.system_idle_secs - prev.system_idle_secs).max(0.0);
    let total_delta = (cur.system_total_secs - prev.system_total_secs).max(0.0);
    if total_delta <= 0.0 {
        return MetricValue::Na;
    }
    let busy = (1.0_f64 - idle_delta / total_delta).clamp(0.0, 1.0);
    MetricValue::Value((busy * 100.0) as f32)
}

mod platform {
    #[derive(Debug, Clone)]
    pub struct CpuSnapshot {
        /// Process user+system CPU time in seconds.
        pub process_cpu_secs: f64,
        /// Aggregate idle time across all CPUs, seconds.
        pub system_idle_secs: f64,
        /// Aggregate total time across all CPUs, seconds.
        pub system_total_secs: f64,
        pub logical_cpus: u32,
    }

    #[cfg(target_os = "linux")]
    pub use linux::*;
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    pub use stub::*;
    #[cfg(target_os = "windows")]
    pub use windows::*;

    #[cfg(target_os = "linux")]
    mod linux {
        use super::CpuSnapshot;
        use std::fs;

        pub fn logical_cpus() -> u32 {
            std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(1)
        }

        pub fn process_rss_and_total() -> Option<(u64, u64)> {
            let status = fs::read_to_string("/proc/self/status").ok()?;
            let mut rss_kb = None;
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    rss_kb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok());
                    break;
                }
            }
            let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
            let mut total_kb = None;
            for line in meminfo.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    total_kb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok());
                    break;
                }
            }
            Some((rss_kb? * 1024, total_kb? * 1024))
        }

        pub fn cpu_snapshot() -> Option<CpuSnapshot> {
            let ticks = ticks_per_second()?;
            let stat = fs::read_to_string("/proc/self/stat").ok()?;
            // comm can contain spaces/parens; find the trailing ") ".
            let after_comm = stat.rsplit_once(") ").map(|(_, rest)| rest)?;
            let fields: Vec<&str> = after_comm.split_whitespace().collect();
            // fields[11]=utime, [12]=stime (0-based after comm).
            let utime: f64 = fields.get(11)?.parse().ok()?;
            let stime: f64 = fields.get(12)?.parse().ok()?;
            let process_cpu_secs = (utime + stime) / ticks;

            let proc_stat = fs::read_to_string("/proc/stat").ok()?;
            let cpu_line = proc_stat.lines().next()?;
            let parts: Vec<&str> = cpu_line.split_whitespace().collect();
            // cpu user nice system idle iowait irq softirq steal ...
            if parts.first() != Some(&"cpu") || parts.len() < 5 {
                return None;
            }
            let nums: Vec<f64> = parts[1..]
                .iter()
                .map(|p| p.parse().unwrap_or(0.0))
                .collect();
            let idle = nums[3] + nums.get(4).copied().unwrap_or(0.0); // idle + iowait
            let total: f64 = nums.iter().sum();
            Some(CpuSnapshot {
                process_cpu_secs,
                system_idle_secs: idle / ticks,
                system_total_secs: total / ticks,
                logical_cpus: logical_cpus(),
            })
        }

        fn ticks_per_second() -> Option<f64> {
            // SAFETY: sysconf is thread-safe for _SC_CLK_TCK.
            let t = unsafe { libc_clk_tck() };
            if t <= 0 { None } else { Some(t as f64) }
        }

        unsafe fn libc_clk_tck() -> i64 {
            // Avoid a libc crate dep: use the well-known POSIX value via sysconf
            // through a raw extern. _SC_CLK_TCK is 2 on Linux.
            unsafe extern "C" {
                fn sysconf(name: i32) -> i64;
            }
            unsafe { sysconf(2) }
        }
    }

    #[cfg(target_os = "windows")]
    mod windows {
        use super::CpuSnapshot;
        use std::mem::{size_of, zeroed};

        #[repr(C)]
        struct Filetime {
            lo: u32,
            hi: u32,
        }

        #[repr(C)]
        struct MemoryStatusEx {
            length: u32,
            memory_load: u32,
            total_phys: u64,
            avail_phys: u64,
            total_page_file: u64,
            avail_page_file: u64,
            total_virtual: u64,
            avail_virtual: u64,
            avail_extended_virtual: u64,
        }

        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn GetProcessTimes(
                process: *mut core::ffi::c_void,
                creation: *mut Filetime,
                exit: *mut Filetime,
                kernel: *mut Filetime,
                user: *mut Filetime,
            ) -> i32;
            fn GetSystemTimes(
                idle: *mut Filetime,
                kernel: *mut Filetime,
                user: *mut Filetime,
            ) -> i32;
            fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
        }

        #[link(name = "psapi")]
        unsafe extern "system" {
            fn GetProcessMemoryInfo(
                process: *mut core::ffi::c_void,
                counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }

        fn filetime_secs(ft: Filetime) -> f64 {
            let ticks = ((ft.hi as u64) << 32) | ft.lo as u64;
            // FILETIME is 100 ns intervals.
            ticks as f64 * 1e-7
        }

        pub fn process_rss_and_total() -> Option<(u64, u64)> {
            unsafe {
                let mut status: MemoryStatusEx = zeroed();
                status.length = size_of::<MemoryStatusEx>() as u32;
                if GlobalMemoryStatusEx(&mut status) == 0 {
                    return None;
                }
                let mut counters: ProcessMemoryCounters = zeroed();
                counters.cb = size_of::<ProcessMemoryCounters>() as u32;
                if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) == 0 {
                    return None;
                }
                Some((counters.working_set_size as u64, status.total_phys))
            }
        }

        pub fn cpu_snapshot() -> Option<CpuSnapshot> {
            unsafe {
                let mut creation = zeroed();
                let mut exit = zeroed();
                let mut kernel = zeroed();
                let mut user = zeroed();
                if GetProcessTimes(
                    GetCurrentProcess(),
                    &mut creation,
                    &mut exit,
                    &mut kernel,
                    &mut user,
                ) == 0
                {
                    return None;
                }
                let process_cpu_secs = filetime_secs(kernel) + filetime_secs(user);

                let mut idle = zeroed();
                let mut sys_kernel = zeroed();
                let mut sys_user = zeroed();
                if GetSystemTimes(&mut idle, &mut sys_kernel, &mut sys_user) == 0 {
                    return None;
                }
                // On Windows, kernel time includes idle.
                let idle_secs = filetime_secs(idle);
                let kernel_secs = filetime_secs(sys_kernel);
                let user_secs = filetime_secs(sys_user);
                let system_total_secs = kernel_secs + user_secs;
                let system_idle_secs = idle_secs;
                let logical = std::thread::available_parallelism()
                    .map(|n| n.get() as u32)
                    .unwrap_or(1);

                Some(CpuSnapshot {
                    process_cpu_secs,
                    system_idle_secs,
                    system_total_secs,
                    logical_cpus: logical,
                })
            }
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    mod stub {
        use super::CpuSnapshot;

        pub fn process_rss_and_total() -> Option<(u64, u64)> {
            None
        }

        pub fn cpu_snapshot() -> Option<CpuSnapshot> {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The sampler is a real background thread; these are the only timing
    // waits and they stay around one SAMPLE_INTERVAL each.
    #[test]
    fn pause_freezes_snapshots_and_resume_refreshes_them() {
        let sampler = HostSampler::start();
        // Let the first sample land (>= 1x SAMPLE_INTERVAL).
        thread::sleep(SAMPLE_INTERVAL + Duration::from_millis(150));
        sampler.pause();
        // Give any in-flight sample time to land, then freeze the clock.
        thread::sleep(Duration::from_millis(50));
        let paused_at = sampler.snapshot().taken_at;
        thread::sleep(SAMPLE_INTERVAL * 3);
        assert_eq!(
            sampler.snapshot().taken_at,
            paused_at,
            "no new samples while paused"
        );
        sampler.resume();
        thread::sleep(SAMPLE_INTERVAL + Duration::from_millis(150));
        assert!(
            sampler.snapshot().taken_at > paused_at,
            "sampling resumes after resume()"
        );
    }

    #[test]
    fn rebaseline_resets_the_cpu_delta_window() {
        let mut cpu = CpuTracker::new();
        let stale = cpu.prev_at.expect("tracker starts with a baseline");
        thread::sleep(Duration::from_millis(5));
        cpu.rebaseline();
        let fresh = cpu.prev_at.expect("rebaseline sets a fresh baseline");
        assert!(fresh > stale, "baseline moved forward");
        // The first sample after re-baseline sees a ~0 ms window, so it
        // reports Na instead of averaging over the whole paused period.
        let (proc, _) = cpu.sample();
        assert_eq!(proc, MetricValue::Na);
    }
}
