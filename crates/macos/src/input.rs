//! Watching modifiers, keys and the pointer in other apps.

use crate::ffi::appkit;
pub use crate::ffi::appkit::{InputMonitor, Watched};

/// Calls `handler` on the main thread for each modifier change, key press, mouse press
/// and drag in another app, until the returned monitor is dropped.
///
/// Key presses arrive only with the Accessibility permission, and a press that a
/// registered hotkey takes is not reported. The events are copies: nothing is changed
/// or swallowed, and no key code, character or position is passed on. Events in this
/// process's own windows are not reported.
///
/// Returns `None` off the main thread, and when the system installs no monitor.
#[must_use]
pub fn watch_input(handler: impl Fn(Watched) + 'static) -> Option<InputMonitor> {
    appkit::observe_input(appkit::main_thread()?, handler)
}
