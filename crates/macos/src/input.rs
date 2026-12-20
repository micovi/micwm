//! Watching modifiers, keys and the pointer in other apps.

use micwm_core::Modifiers;

use crate::ffi::appkit;
pub use crate::ffi::appkit::{InputMonitor, Watched};

/// The modifiers held right now, whichever app is the active one. Unlike the reports
/// of [`watch_input`] this also covers what happens while one of this process's own
/// windows has the keyboard. Needs no permission and can be asked on any thread.
#[must_use]
pub fn modifiers_held() -> Modifiers {
    appkit::modifiers_held()
}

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
