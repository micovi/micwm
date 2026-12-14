//! State shared between the main thread and the app threads.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};

use micwm_core::Input;

use crate::ax_error::AxError;
use crate::classify::AppException;
use crate::main_loop::Waker;
use crate::registry::Registry;
use crate::worker::AppHandle;

/// Locks a mutex. A poisoned lock is used as is: the data it guards stays valid after
/// any partial update.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where inputs for the daemon go: its channel, plus a wake of the main thread.
pub struct Sink {
    tx: Sender<Input>,
    waker: Waker,
}

impl Sink {
    pub const fn new(tx: Sender<Input>, waker: Waker) -> Self {
        Self { tx, waker }
    }

    /// Sends an input and wakes the main thread. An input for a daemon that is gone is
    /// dropped.
    pub fn send(&self, input: Input) {
        if self.tx.send(input).is_ok() {
            self.waker.wake();
        }
    }
}

/// Counts of Accessibility calls that did not succeed, for `server status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Calls that timed out.
    pub timeouts: u64,
    /// Calls that were answered with an error.
    pub failures: u64,
}

#[derive(Default)]
pub struct Counters {
    timeouts: AtomicU64,
    failures: AtomicU64,
}

impl Counters {
    pub fn note(&self, error: AxError) {
        let counter = match error {
            AxError::TimedOut => &self.timeouts,
            AxError::Failed(_) => &self.failures,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> Stats {
        Stats {
            timeouts: self.timeouts.load(Ordering::Relaxed),
            failures: self.failures.load(Ordering::Relaxed),
        }
    }
}

/// Everything the main thread and the app threads share.
pub struct Shared {
    /// Where inputs go.
    pub sink: Sink,
    /// Last known window descriptions.
    pub registry: Mutex<Registry>,
    /// The app threads by pid.
    pub apps: Mutex<HashMap<i32, AppHandle>>,
    /// The pid of the frontmost app, 0 when unknown.
    pub frontmost: AtomicI32,
    /// Whether app threads may be started (the Accessibility permission is granted).
    pub active: AtomicBool,
    /// Whether the screen is locked. Nothing is dropped or hidden while it is.
    pub locked: AtomicBool,
    /// Classification exceptions, user entries first.
    pub exceptions: Vec<AppException>,
    /// Failure counts.
    pub counters: Counters,
    /// The pid of this process, which never gets Accessibility requests.
    pub own_pid: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ax_error::AxFailure;

    #[test]
    fn counters_keep_timeouts_and_failures_apart() {
        let counters = Counters::default();
        counters.note(AxError::TimedOut);
        counters.note(AxError::TimedOut);
        counters.note(AxError::Failed(AxFailure::InvalidElement));
        assert_eq!(
            counters.snapshot(),
            Stats {
                timeouts: 2,
                failures: 1
            }
        );
    }

    #[test]
    fn a_poisoned_lock_still_opens() {
        let mutex = std::sync::Arc::new(Mutex::new(5));
        let clone = std::sync::Arc::clone(&mutex);
        let _ = std::thread::spawn(move || {
            let _guard = clone.lock().unwrap();
            panic!("poison");
        })
        .join();
        assert_eq!(*lock(&mutex), 5);
    }
}
