//! The main-thread run loop and the handle that wakes it.

use std::cell::RefCell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::Error;
use crate::ffi::appkit;
use crate::ffi::runloop::WakeSource;

struct WakerInner {
    source: WakeSource,
    stop: AtomicBool,
}

/// Wakes the main thread. Cheap to clone; `Send` and `Sync`.
#[derive(Clone)]
pub struct Waker(Arc<WakerInner>);

impl Waker {
    /// Asks the main thread to run the `on_wake` callback of [`MainLoop::run`] soon.
    /// Several wakes before the callback runs lead to one call, so the callback must
    /// handle everything that is pending. Must not be called from a signal handler.
    pub fn wake(&self) {
        self.0.source.wake();
    }

    /// Makes [`MainLoop::run`] return. Works from any thread, also before `run` starts.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::SeqCst);
        self.0.source.wake();
    }
}

#[cfg(test)]
impl Waker {
    /// A waker on the calling thread's run loop that runs nothing, for tests of code
    /// that sends inputs.
    pub(crate) fn detached() -> Option<Self> {
        extern "C-unwind" fn nothing(_info: *mut c_void) {}
        let source = WakeSource::install(nothing)?;
        Some(Self(Arc::new(WakerInner {
            source,
            stop: AtomicBool::new(false),
        })))
    }
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Waker").finish_non_exhaustive()
    }
}

type OnWake = Box<dyn FnMut()>;

#[derive(Default)]
struct MainState {
    waker: Option<Waker>,
    on_wake: Option<OnWake>,
}

thread_local! {
    /// The state of the main loop; only ever filled on the main thread.
    static MAIN: RefCell<MainState> = RefCell::new(MainState::default());
}

fn stop_requested() -> bool {
    MAIN.with(|main| {
        main.try_borrow().is_ok_and(|main| {
            main.waker
                .as_ref()
                .is_some_and(|waker| waker.0.stop.load(Ordering::SeqCst))
        })
    })
}

fn take_on_wake() -> Option<OnWake> {
    MAIN.with(|main| main.try_borrow_mut().ok()?.on_wake.take())
}

fn put_on_wake(on_wake: Option<OnWake>) {
    MAIN.with(|main| {
        if let Ok(mut main) = main.try_borrow_mut() {
            main.on_wake = on_wake;
        }
    });
}

/// Runs on the main thread each time the wake source fires.
extern "C-unwind" fn perform(_info: *mut c_void) {
    if stop_requested() {
        if let Some(mtm) = appkit::main_thread() {
            appkit::stop_app(mtm);
        }
        return;
    }
    // The callback is taken out while it runs, so a nested run of the run loop cannot
    // call it again.
    let Some(mut on_wake) = take_on_wake() else {
        return;
    };
    on_wake();
    put_on_wake(Some(on_wake));
}

/// The main-thread run loop. Not `Send`: it is created and run on the main thread.
pub struct MainLoop {
    waker: Waker,
    _not_send: PhantomData<*const ()>,
}

impl MainLoop {
    /// Prepares the main thread's run loop. Call once, before [`Backend::start`].
    ///
    /// [`Backend::start`]: crate::Backend::start
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] off the main thread, [`Error::AlreadyRunning`] when
    /// called twice, [`Error::RunLoop`] when the wake source cannot be made.
    pub fn new() -> Result<Self, Error> {
        if appkit::main_thread().is_none() {
            return Err(Error::NotMainThread);
        }
        if MAIN.with(|main| main.borrow().waker.is_some()) {
            return Err(Error::AlreadyRunning);
        }
        let source = WakeSource::install(perform).ok_or(Error::RunLoop)?;
        let waker = Waker(Arc::new(WakerInner {
            source,
            stop: AtomicBool::new(false),
        }));
        MAIN.with(|main| main.borrow_mut().waker = Some(waker.clone()));
        Ok(Self {
            waker,
            _not_send: PhantomData,
        })
    }

    /// A handle that wakes or stops this loop from any thread.
    #[must_use]
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Runs the application event loop until [`Waker::stop`]. `on_wake` runs on the
    /// main thread after every [`Waker::wake`]; it is dropped before `run` returns.
    ///
    /// Hotkey presses, workspace notifications, and the backend's own inputs are only
    /// delivered while this runs.
    pub fn run(self, on_wake: impl FnMut() + 'static) {
        put_on_wake(Some(Box::new(on_wake)));
        // Handle whatever was queued before the loop started.
        self.waker.wake();
        if let Some(mtm) = appkit::main_thread() {
            appkit::run_app(mtm);
        }
        drop(take_on_wake());
        self.waker.0.source.invalidate();
        MAIN.with(|main| main.borrow_mut().waker = None);
    }
}
