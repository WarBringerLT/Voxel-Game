//! Background worker threads of the locked thread model (WP-E04).
//!
//! `docs/ux/SETTINGS.md` locks six kinds of thread. The window loop
//! ([`crate::app`]) owns main, render and sim. This module owns the two
//! background kinds:
//!
//! | Pool | Threads | For (later packages) |
//! |---|---|---|
//! | [`Workers::stream`] | `vx-stream-N` | Chunk and delta preparation (WP-S01/S02) |
//! | [`Workers::asset`] | `vx-asset` | Asset decode |
//!
//! Nothing submits jobs yet; the pools exist so those packages have a place
//! to run and so start-up and shutdown are already exercised. The net thread
//! belongs to WP-N03 and is not created here.
//!
//! A job is any `FnOnce() + Send`. It hands its result back through a channel
//! the caller created, so a worker never touches simulation state or GPU
//! memory directly (the "must not" column of the thread table).

use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

type Job = Box<dyn FnOnce() + Send + 'static>;

/// The background pools handed to the simulation and the renderer.
#[derive(Debug)]
pub struct Workers {
    /// Chunk and delta preparation. Must not touch live GPU memory.
    pub stream: WorkerPool,
    /// Asset decode. Must not mutate the simulation.
    pub asset: WorkerPool,
}

impl Workers {
    /// Starts `stream_threads` stream workers (at least one) and one asset
    /// thread.
    pub fn start(stream_threads: usize) -> std::io::Result<Self> {
        Ok(Self {
            stream: WorkerPool::start("vx-stream", stream_threads.max(1))?,
            asset: WorkerPool::start("vx-asset", 1)?,
        })
    }

    /// Stops both pools and joins every thread. Queued jobs that have not
    /// started are dropped.
    pub fn shutdown(self) -> Vec<PoolReport> {
        vec![self.stream.shutdown(), self.asset.shutdown()]
    }
}

/// Default number of stream workers for a machine with `logical_cores`.
///
/// Main, render, sim and asset each take a core; streaming gets up to four of
/// the rest and always at least one. The reference CPU (Ryzen 5 5600H, 12
/// logical cores) gets four.
pub fn default_stream_workers(logical_cores: usize) -> usize {
    logical_cores.saturating_sub(4).clamp(1, 4)
}

/// What a pool did, reported by [`WorkerPool::shutdown`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolReport {
    pub name: String,
    pub threads: usize,
    /// Threads that joined without having panicked. Equal to `threads` on a
    /// clean shutdown.
    pub joined: usize,
    pub jobs_completed: u64,
    pub jobs_panicked: u64,
}

impl PoolReport {
    pub fn is_clean(&self) -> bool {
        self.joined == self.threads
    }
}

#[derive(Debug, Default)]
struct Counters {
    stop: AtomicBool,
    completed: AtomicU64,
    panicked: AtomicU64,
}

/// A fixed set of named threads that run submitted jobs in order of arrival.
#[derive(Debug)]
pub struct WorkerPool {
    name: String,
    sender: mpsc::Sender<Job>,
    counters: Arc<Counters>,
    threads: Vec<JoinHandle<()>>,
}

impl WorkerPool {
    /// Starts `threads` workers named `name` (one thread) or `name-0`,
    /// `name-1`, … (several).
    pub fn start(name: &str, threads: usize) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel::<Job>();
        let receiver = Arc::new(Mutex::new(receiver));
        let counters = Arc::new(Counters::default());

        let mut handles = Vec::with_capacity(threads);
        for index in 0..threads {
            let thread_name = if threads == 1 {
                name.to_owned()
            } else {
                format!("{name}-{index}")
            };
            let receiver = Arc::clone(&receiver);
            let counters = Arc::clone(&counters);
            let handle = thread::Builder::new()
                .name(thread_name)
                .spawn(move || worker_loop(&receiver, &counters))?;
            handles.push(handle);
        }

        Ok(Self {
            name: name.to_owned(),
            sender,
            counters,
            threads: handles,
        })
    }

    /// Queues `job`. Returns `false` only when no worker thread is left to
    /// run it, in which case the job is dropped.
    ///
    /// A job that panics is logged and counted; the worker thread survives.
    pub fn spawn(&self, job: impl FnOnce() + Send + 'static) -> bool {
        self.sender.send(Box::new(job)).is_ok()
    }

    pub fn thread_count(&self) -> usize {
        self.threads.len()
    }

    pub fn jobs_completed(&self) -> u64 {
        self.counters.completed.load(Ordering::Relaxed)
    }

    /// Stops the pool and joins its threads. A job that is running finishes;
    /// queued jobs that have not started are dropped.
    pub fn shutdown(self) -> PoolReport {
        let Self {
            name,
            sender,
            counters,
            threads,
        } = self;
        counters.stop.store(true, Ordering::Release);
        // Closing the channel wakes every worker blocked in `recv`.
        drop(sender);

        let total = threads.len();
        let mut joined = 0;
        for handle in threads {
            let thread_name = handle.thread().name().unwrap_or("worker").to_owned();
            match handle.join() {
                Ok(()) => joined += 1,
                Err(_) => log::error!("worker thread {thread_name} panicked outside a job"),
            }
        }

        PoolReport {
            name,
            threads: total,
            joined,
            jobs_completed: counters.completed.load(Ordering::Relaxed),
            jobs_panicked: counters.panicked.load(Ordering::Relaxed),
        }
    }
}

fn worker_loop(receiver: &Mutex<mpsc::Receiver<Job>>, counters: &Counters) {
    loop {
        // The lock is held only while waiting for a job, never while running one.
        let job = {
            let Ok(receiver) = receiver.lock() else {
                return;
            };
            receiver.recv()
        };
        let Ok(job) = job else {
            return;
        };
        if counters.stop.load(Ordering::Acquire) {
            return;
        }
        match panic::catch_unwind(AssertUnwindSafe(job)) {
            Ok(()) => {
                counters.completed.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {
                counters.panicked.fetch_add(1, Ordering::Relaxed);
                log::error!(
                    "a job panicked on worker thread {}",
                    thread::current().name().unwrap_or("worker")
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(10);

    #[test]
    fn jobs_run_on_named_threads_and_the_pool_joins_clean() {
        let pool = WorkerPool::start("vx-test", 3).expect("threads start");
        assert_eq!(pool.thread_count(), 3);

        let (sender, receiver) = mpsc::channel();
        for job in 0..32 {
            let sender = sender.clone();
            assert!(pool.spawn(move || {
                let name = thread::current().name().unwrap_or_default().to_owned();
                sender.send((job, name)).expect("receiver is alive");
            }));
        }

        let mut seen = Vec::new();
        for _ in 0..32 {
            let (job, name) = receiver.recv_timeout(WAIT).expect("every job reports");
            assert!(name.starts_with("vx-test-"), "unexpected thread {name}");
            seen.push(job);
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..32).collect::<Vec<_>>());

        let report = pool.shutdown();
        assert!(report.is_clean());
        assert_eq!(report.threads, 3);
        assert_eq!(report.jobs_completed, 32);
        assert_eq!(report.jobs_panicked, 0);
    }

    #[test]
    fn a_single_thread_pool_uses_the_bare_name() {
        let pool = WorkerPool::start("vx-asset", 1).expect("thread starts");
        let (sender, receiver) = mpsc::channel();
        pool.spawn(move || {
            sender
                .send(thread::current().name().map(str::to_owned))
                .expect("receiver is alive");
        });
        assert_eq!(
            receiver.recv_timeout(WAIT).expect("job reports"),
            Some("vx-asset".to_owned())
        );
        assert!(pool.shutdown().is_clean());
    }

    #[test]
    fn a_panicking_job_does_not_kill_its_worker() {
        let pool = WorkerPool::start("vx-test", 1).expect("thread starts");
        pool.spawn(|| panic!("job failure under test"));

        let (sender, receiver) = mpsc::channel();
        pool.spawn(move || sender.send(()).expect("receiver is alive"));
        receiver
            .recv_timeout(WAIT)
            .expect("the worker still runs jobs after a panic");

        let report = pool.shutdown();
        assert!(report.is_clean());
        assert_eq!(report.jobs_completed, 1);
        assert_eq!(report.jobs_panicked, 1);
    }

    #[test]
    fn shutdown_drops_queued_jobs_and_idle_pools_join() {
        let pool = WorkerPool::start("vx-test", 1).expect("thread starts");
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        pool.spawn(move || {
            started_tx.send(()).expect("receiver is alive");
            let _ = release_rx.recv_timeout(WAIT);
        });
        started_rx.recv_timeout(WAIT).expect("first job starts");

        let ran = Arc::new(AtomicBool::new(false));
        let ran_in_job = Arc::clone(&ran);
        pool.spawn(move || ran_in_job.store(true, Ordering::SeqCst));

        // Shut down while the first job is still running, then let it finish.
        let stopper = thread::spawn(move || pool.shutdown());
        thread::sleep(Duration::from_millis(50));
        release_tx.send(()).expect("first job is waiting");
        let report = stopper.join().expect("shutdown does not panic");

        assert!(report.is_clean());
        assert_eq!(report.jobs_completed, 1);
        assert!(
            !ran.load(Ordering::SeqCst),
            "a queued job ran after shutdown"
        );

        let idle = Workers::start(2).expect("threads start");
        let reports = idle.shutdown();
        assert_eq!(reports.len(), 2);
        assert!(reports.iter().all(PoolReport::is_clean));
        assert_eq!(reports[0].threads, 2);
        assert_eq!(reports[1].threads, 1);
    }

    #[test]
    fn stream_worker_default_fits_the_reference_cpu() {
        assert_eq!(default_stream_workers(12), 4);
        assert_eq!(default_stream_workers(16), 4);
        assert_eq!(default_stream_workers(6), 2);
        assert_eq!(default_stream_workers(4), 1);
        assert_eq!(default_stream_workers(1), 1);
    }
}
