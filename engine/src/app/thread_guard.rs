//! Tells the main thread when a loop thread ends, however it ends.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::AppError;
use super::handle::Shared;

/// Dropped when a loop thread returns or unwinds. Marks the thread done,
/// reports a panic as a fatal error, and wakes the main thread.
pub(crate) struct ThreadGuard {
    shared: Arc<Shared>,
    name: &'static str,
    done: fn(&Shared) -> &AtomicBool,
}

impl ThreadGuard {
    pub fn new(shared: &Arc<Shared>, name: &'static str, done: fn(&Shared) -> &AtomicBool) -> Self {
        Self {
            shared: Arc::clone(shared),
            name,
            done,
        }
    }
}

impl Drop for ThreadGuard {
    fn drop(&mut self) {
        if thread::panicking() {
            self.shared.fail(AppError::ThreadPanicked(self.name));
        }
        (self.done)(&self.shared).store(true, Ordering::Release);
        self.shared.wake();
    }
}
