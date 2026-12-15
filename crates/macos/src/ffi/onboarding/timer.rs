//! Timers on the main run loop.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

/// A repeating timer on the main run loop, also while a window is dragged. Stops when
/// dropped.
pub struct Ticker {
    timer: Retained<NSTimer>,
}

impl Ticker {
    /// Calls `tick` every `interval` seconds.
    #[must_use]
    pub fn every(_mtm: MainThreadMarker, interval: f64, tick: impl Fn() + 'static) -> Self {
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| tick());
        // SAFETY: the block takes the timer and returns nothing, as the method requires;
        // the timer retains it.
        let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(interval, true, &block) };
        // SAFETY: the mode is an immutable Foundation constant. The timer goes on the
        // main run loop from the main thread (`_mtm`), and a run loop fires its timers
        // on its own thread, so the non-`Send` closure never leaves the main thread.
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        Self { timer }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.timer.invalidate();
    }
}

/// Runs `run` once on the main run loop, after the event being handled.
pub fn soon(_mtm: MainThreadMarker, run: impl FnOnce() + 'static) {
    let run = RefCell::new(Some(run));
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let run = run.borrow_mut().take();
        if let Some(run) = run {
            run();
        }
    });
    // SAFETY: as in `Ticker::every`; a timer that does not repeat releases the block
    // after it has run.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(0.0, false, &block) };
    // SAFETY: as in `Ticker::every`: added from the main thread (`_mtm`) to the main
    // run loop, so the non-`Send` closure runs on the main thread only.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}
