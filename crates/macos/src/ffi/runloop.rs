//! Run loop plumbing: a source that wakes a thread's run loop from any other thread.

use std::ffi::c_void;
use std::ptr;

use objc2_core_foundation::{
    CFRetained, CFRunLoop, CFRunLoopRunResult, CFRunLoopSource, CFRunLoopSourceContext,
    kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};

/// The function a [`WakeSource`] runs on its own thread after a wake.
pub type Perform = extern "C-unwind" fn(*mut c_void);

/// A version 0 run loop source installed on one thread's run loop.
///
/// [`WakeSource::wake`] may be called from any thread; the source's function then runs
/// once on the owning thread, however many wakes were requested in between.
#[derive(Clone)]
pub struct WakeSource {
    source: CFRetained<CFRunLoopSource>,
    run_loop: CFRetained<CFRunLoop>,
}

// SAFETY: the only operations exposed are CFRunLoopSourceSignal, CFRunLoopWakeUp,
// CFRunLoopSourceInvalidate, and retain/release, all of which Apple documents as safe
// to call from any thread.
unsafe impl Send for WakeSource {}
// SAFETY: as above; no method hands out a reference to non-thread-safe state.
unsafe impl Sync for WakeSource {}

impl WakeSource {
    /// Installs a source on the current thread's run loop, in the common modes.
    /// `perform` gets a null pointer.
    #[must_use]
    pub fn install(perform: Perform) -> Option<Self> {
        let run_loop = CFRunLoop::current()?;
        let mut context = CFRunLoopSourceContext {
            version: 0,
            info: ptr::null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(perform),
        };
        // SAFETY: the context is a valid version 0 context; it is copied by the call.
        // `info` is null and never dereferenced.
        let source = unsafe { CFRunLoopSource::new(None, 0, &raw mut context) }?;
        // SAFETY: the static is a valid mode name for the life of the process.
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        Some(Self { source, run_loop })
    }

    /// Marks the source as ready and wakes its run loop.
    pub fn wake(&self) {
        self.source.signal();
        self.run_loop.wake_up();
    }

    /// Removes the source from its run loop for good.
    pub fn invalidate(&self) {
        self.source.invalidate();
    }
}

/// How a call to [`run_once`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunEnd {
    /// A source was handled.
    HandledSource,
    /// The time ran out.
    TimedOut,
    /// The run loop was stopped or has no sources.
    Stopped,
}

/// Runs the current thread's run loop until one source was handled or `seconds` passed.
#[must_use]
pub fn run_once(seconds: f64) -> RunEnd {
    // SAFETY: the static is a valid mode name for the life of the process.
    let mode = unsafe { kCFRunLoopDefaultMode };
    let result = CFRunLoop::run_in_mode(mode, seconds, true);
    if result == CFRunLoopRunResult::HandledSource {
        RunEnd::HandledSource
    } else if result == CFRunLoopRunResult::TimedOut {
        RunEnd::TimedOut
    } else {
        RunEnd::Stopped
    }
}
