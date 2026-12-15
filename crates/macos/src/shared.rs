//! State shared between the main thread and the app threads.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};

use micwm_core::{Input, WindowInfo};

use crate::ax_error::AxError;
use crate::classify::AppException;
use crate::failures::{self, FailureLog, FailureRecord};
use crate::gate::Gate;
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
    /// Decides what goes out now and what waits for the first sweep. Inputs are sent
    /// under this lock, so they reach the channel in the order the gate saw them.
    gate: Mutex<Gate>,
}

impl Sink {
    pub fn new(tx: Sender<Input>, waker: Waker) -> Self {
        Self {
            tx,
            waker,
            gate: Mutex::new(Gate::Open),
        }
    }

    /// Sends an input and wakes the main thread, unless the gate drops the input or
    /// makes it wait for the first sweep. An input for a daemon that is gone is
    /// dropped.
    pub fn send(&self, input: Input) {
        let mut gate = lock(&self.gate);
        let out = gate.admit(input);
        self.forward(out);
    }

    /// From now until the next [`Input::Sweep`], window inputs are not sent one by
    /// one: the sweep delivers them. See [`Gate`].
    pub fn hold_until_sweep(&self) {
        lock(&self.gate).hold();
    }

    /// Stops holding because the daemon gets `windows` as the answer of a blocking
    /// sweep, and sends what waited for those windows.
    fn open_for(&self, windows: &[WindowInfo]) {
        let mut gate = lock(&self.gate);
        let out = gate.open_for(windows);
        self.forward(out);
    }

    /// Sends never block: the channel is unbounded and the wake only signals.
    fn forward(&self, inputs: Vec<Input>) {
        let mut sent = false;
        for input in inputs {
            sent |= self.tx.send(input).is_ok();
        }
        if sent {
            self.waker.wake();
        }
    }
}

/// Counts of Accessibility calls that did not succeed, for `server status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Calls that timed out.
    pub timeouts: u64,
    /// Calls that were answered with an error, except the answer that the element no
    /// longer exists, which is how a closed window answers.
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
    /// Which calls failed.
    pub failures: Mutex<FailureLog>,
    /// The pid of this process, which never gets Accessibility requests.
    pub own_pid: i32,
}

impl Shared {
    /// Counts an Accessibility error and records which call on which app it was. Call
    /// it on the thread where the call failed, before the next Accessibility call.
    ///
    /// An error that proves the element gone is no failure: it is how a window that
    /// closed answers, and the answer the check of an unlisted window looks for.
    pub fn note(&self, bundle_id: &str, error: AxError) {
        if error.proves_gone() {
            failures::trace(None);
            return;
        }
        self.counters.note(error);
        lock(&self.failures).note(bundle_id, failures::fault_of(error));
    }

    /// The most recent distinct failures, the most recent last.
    pub fn failures(&self) -> Vec<FailureRecord> {
        lock(&self.failures).snapshot()
    }

    /// Changes the registry and sends the input that tells the daemon about the
    /// change, as one step. A sweep takes its snapshot and is sent under the same
    /// lock ([`Shared::send_sweep`]), so the daemon never gets a sweep that is older
    /// than an input it was sent before: such a sweep would drop a window that just
    /// appeared or bring back one that just went away.
    pub fn publish(&self, change: impl FnOnce(&mut Registry), input: Input) {
        let mut registry = lock(&self.registry);
        change(&mut registry);
        // Sending never blocks, so the registry lock is held only briefly.
        self.sink.send(input);
    }

    /// Sends everything known as one [`Input::Sweep`].
    pub fn send_sweep(&self) {
        let registry = lock(&self.registry);
        self.sink.send(Input::Sweep(registry.all()));
    }

    /// Everything known, for a sweep whose list is returned rather than sent. Like
    /// [`Shared::send_sweep`] it ends a hold of the sink, under the registry lock, so
    /// the list and the inputs sent after it fit together.
    pub fn take_sweep(&self) -> Vec<WindowInfo> {
        let registry = lock(&self.registry);
        let windows = registry.all();
        self.sink.open_for(&windows);
        windows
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
            failures: Mutex::new(FailureLog::default()),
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
        hammer(&shared);
        assert_eq!(stale_sweeps(rx.try_iter()), 0);
    }

    fn hammer(shared: &Arc<Shared>) {
        let mut threads = Vec::new();
        for app in 0..4u32 {
            let shared = Arc::clone(shared);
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
        let sweeper = Arc::clone(shared);
        threads.push(thread::spawn(move || {
            for _ in 0..2_000 {
                sweeper.send_sweep();
            }
        }));
        for thread in threads {
            thread.join().unwrap();
        }
    }

    #[test]
    fn windows_found_before_the_first_sweep_arrive_only_in_it() {
        let (tx, rx) = mpsc::channel();
        let shared = shared(tx);
        shared.sink.hold_until_sweep();
        for id in [1, 2, 3] {
            let info = window(id);
            shared.publish(
                |registry| registry.upsert(info.clone()),
                Input::WindowAppeared(info.clone()),
            );
        }
        let fullscreen = Input::NativeStateChanged {
            id: WindowId(2),
            state: micwm_core::NativeState::Fullscreen,
        };
        shared.sink.send(fullscreen.clone());
        shared.publish(
            |registry| {
                registry.remove(WindowId(3));
            },
            Input::WindowGone(WindowId(3)),
        );
        assert_eq!(rx.try_iter().count(), 0);

        shared.send_sweep();
        shared.sink.send(Input::WindowFocused(WindowId(1)));
        let late = window(4);
        shared.publish(
            |registry| registry.upsert(late.clone()),
            Input::WindowAppeared(late.clone()),
        );
        let got: Vec<Input> = rx.try_iter().collect();
        assert_eq!(
            got,
            vec![
                Input::Sweep(vec![window(1), window(2)]),
                fullscreen,
                Input::WindowFocused(WindowId(1)),
                Input::WindowAppeared(late),
            ]
        );
    }

    #[test]
    fn a_returned_sweep_ends_the_hold_and_what_waited_follows_it() {
        let (tx, rx) = mpsc::channel();
        let shared = shared(tx);
        shared.sink.hold_until_sweep();
        let info = window(1);
        shared.publish(
            |registry| registry.upsert(info.clone()),
            Input::WindowAppeared(info.clone()),
        );
        shared.sink.send(Input::WindowFocused(WindowId(1)));
        shared.sink.send(Input::WindowFocused(WindowId(9)));
        assert_eq!(rx.try_iter().count(), 0);
        assert_eq!(shared.take_sweep(), vec![window(1)]);
        shared.sink.send(Input::WindowGone(WindowId(1)));
        let got: Vec<Input> = rx.try_iter().collect();
        assert_eq!(
            got,
            vec![
                Input::WindowFocused(WindowId(1)),
                Input::WindowGone(WindowId(1))
            ]
        );
    }

    #[test]
    fn held_inputs_never_precede_the_first_sweep_and_later_sweeps_stay_fresh() {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(shared(tx));
        shared.sink.hold_until_sweep();
        hammer(&shared);
        let mut inputs = rx.try_iter();
        // Nothing comes before the first sweep; from it on the usual guarantee holds.
        let first = inputs.next().unwrap();
        let Input::Sweep(first) = first else {
            panic!("the first input is {first:?}, not a sweep");
        };
        let replay = first
            .iter()
            .cloned()
            .map(Input::WindowAppeared)
            .chain(inputs);
        assert_eq!(stale_sweeps(replay), 0);
    }

    #[test]
    fn an_element_that_is_gone_is_no_failure() {
        let (tx, _rx) = mpsc::channel();
        let shared = shared(tx);
        failures::trace(Some(failures::Fault {
            call: failures::AxCall::Read,
            name: "AXRole",
            code: crate::ax_error::AX_INVALID_ELEMENT,
        }));
        shared.note(
            "com.example.app",
            AxError::Failed(AxFailure::InvalidElement),
        );
        assert_eq!(shared.counters.snapshot(), Stats::default());
        assert!(shared.failures().is_empty());
    }

    #[test]
    fn a_noted_error_is_counted_and_recorded_with_its_call() {
        let (tx, _rx) = mpsc::channel();
        let shared = shared(tx);
        let fault = failures::Fault {
            call: failures::AxCall::Read,
            name: "AXWindows",
            code: crate::ax_error::AX_FAILURE,
        };
        failures::trace(Some(fault));
        shared.note(
            "com.example.app",
            AxError::Failed(AxFailure::Other(fault.code)),
        );
        shared.note("com.example.app", AxError::TimedOut);
        assert_eq!(
            shared.counters.snapshot(),
            Stats {
                timeouts: 1,
                failures: 1
            }
        );
        let records = shared.failures();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].bundle_id, "com.example.app");
        assert_eq!(records[0].name, "AXWindows");
        assert_eq!(records[0].code, crate::ax_error::AX_FAILURE);
        assert_eq!(records[1].name, "?");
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
