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

impl Shared {
    /// Changes the registry and sends the input that tells the daemon about the
    /// change, as one step. A sweep takes its snapshot and is sent under the same
    /// lock ([`Shared::send_sweep`]), so the daemon never gets a sweep that is older
    /// than an input it was sent before: such a sweep would drop a window that just
    /// appeared or bring back one that just went away.
    pub fn publish(&self, change: impl FnOnce(&mut Registry), input: Input) {
        let mut registry = lock(&self.registry);
        change(&mut registry);
        // Sending never blocks: the channel is unbounded and the wake only signals.
        self.sink.send(input);
    }

    /// Sends everything known as one [`Input::Sweep`].
    pub fn send_sweep(&self) {
        let registry = lock(&self.registry);
        self.sink.send(Input::Sweep(registry.all()));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicBool, AtomicI32};
    use std::sync::{Arc, mpsc};
    use std::thread;

    use micwm_core::{Pid, Rect, WindowId, WindowInfo, WindowKind};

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

    fn shared(tx: Sender<Input>) -> Shared {
        Shared {
            sink: Sink::new(tx, Waker::detached().unwrap()),
            registry: Mutex::new(Registry::new()),
            apps: Mutex::new(HashMap::new()),
            frontmost: AtomicI32::new(0),
            active: AtomicBool::new(false),
            locked: AtomicBool::new(false),
            exceptions: Vec::new(),
            counters: Counters::default(),
            own_pid: 0,
        }
    }

    fn window(id: u32) -> WindowInfo {
        WindowInfo {
            id: WindowId(id),
            pid: Pid(1),
            app_id: "a".to_owned(),
            title: String::new(),
            frame: Rect::new(0, 0, 10, 10),
            kind: WindowKind::Tiled,
        }
    }

    /// Applies the inputs in order, as the daemon does, and counts the sweeps that
    /// disagree with what the inputs before them said.
    fn stale_sweeps(inputs: impl Iterator<Item = Input>) -> usize {
        let mut known = BTreeSet::new();
        let mut stale = 0;
        for input in inputs {
            match input {
                Input::WindowAppeared(info) => {
                    known.insert(info.id);
                }
                Input::WindowGone(id) => {
                    known.remove(&id);
                }
                Input::Sweep(windows) => {
                    let swept: BTreeSet<WindowId> = windows.iter().map(|info| info.id).collect();
                    if swept != known {
                        stale += 1;
                    }
                    known = swept;
                }
                _ => {}
            }
        }
        stale
    }

    #[test]
    fn a_sweep_is_never_older_than_the_inputs_sent_before_it() {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(shared(tx));
        let mut threads = Vec::new();
        for app in 0..4u32 {
            let shared = Arc::clone(&shared);
            threads.push(thread::spawn(move || {
                for round in 0..2_000u32 {
                    let id = app * 1000 + round % 7;
                    let info = window(id);
                    shared.publish(
                        |registry| registry.upsert(info.clone()),
                        Input::WindowAppeared(info.clone()),
                    );
                    if round % 3 == 0 {
                        shared.publish(
                            |registry| {
                                registry.remove(WindowId(id));
                            },
                            Input::WindowGone(WindowId(id)),
                        );
                    }
                }
            }));
        }
        let sweeper = Arc::clone(&shared);
        threads.push(thread::spawn(move || {
            for _ in 0..2_000 {
                sweeper.send_sweep();
            }
        }));
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(stale_sweeps(rx.try_iter()), 0);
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
