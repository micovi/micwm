//! macOS platform backend for micwm.
//!
//! [`Backend`] implements [`micwm_core::Platform`] with the Accessibility API and
//! reports what happens on the desktop as [`micwm_core::Input`] values on a channel.
//! [`Hotkeys`] registers global hotkeys with Carbon. [`MainLoop`] runs the main thread.
//!
//! # Wiring
//!
//! ```no_run
//! use std::sync::mpsc;
//! use micwm_core::Platform;
//! use micwm_macos::{Backend, Hotkeys, MainLoop};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! // All of this on the main thread.
//! let main_loop = MainLoop::new()?;
//! let waker = main_loop.waker(); // clone it into other threads
//! let (tx, rx) = mpsc::channel();
//! let mut backend = Backend::start(tx, waker.clone())?;
//! let monitors = backend.monitors()?;
//! let hotkeys = Hotkeys::new(|id| { /* look up the binding, apply the command */ })?;
//! main_loop.run(move || {
//!     let _keep = &hotkeys;
//!     for input in rx.try_iter() {
//!         // world.apply(input), then map the effects onto `backend`.
//!     }
//! });
//! # Ok(()) }
//! ```
//!
//! # Threads
//!
//! - **Main thread:** [`MainLoop`], [`Backend`], and [`Hotkeys`] are created and used
//!   here and are not `Send`. Notifications and hotkey presses arrive here.
//! - **One thread per app:** every Accessibility call for an app happens on its own
//!   thread with a one second messaging timeout, so [`micwm_core::Platform`] calls
//!   return at once and a hung app delays only its own windows.
//! - **Any thread:** [`Waker`] is `Send + Sync`. Other threads (the socket server) push
//!   onto their own queue and call [`Waker::wake`]; the `on_wake` callback of
//!   [`MainLoop::run`] then runs on the main thread.
//!
//! # Inputs the backend sends
//!
//! | When | Input |
//! |---|---|
//! | Start, wake, unlock, a change of the native Space, [`Backend::request_sweep`] | `Sweep`, then `WindowFocused` for the frontmost window |
//! | A window is created, or its title or classification changed, after the first sweep | `WindowAppeared` |
//! | A window is destroyed or its app terminated | `WindowGone` |
//! | The frontmost app or its focused window changed | `WindowFocused` |
//! | A window was minimized, restored, or entered or left native fullscreen | `NativeStateChanged` |
//! | A window stopped or started being shown: a background tab, another Space, a hidden app | `NativeStateChanged` with `Minimized` or `Normal` |
//! | A window moved or changed size, and after every frame write | `FrameObserved` |
//! | One second after a new window was described, or an ignored one became a tiled or floating one, after its frame if that changed | `WindowSettled` by `Time` |
//! | The user moved or resized such a window with the mouse before that, ahead of its new frame | `WindowSettled` by `User` |
//! | The left mouse button was released in another app, after the frame of the frontmost app's focused window | `PointerReleased` |
//! | Screens, the Dock, or the menu bar changed | `MonitorsChanged` with every screen |
//! | The screen was locked or unlocked | `LockChanged` |
//!
//! Until the first sweep after the Accessibility permission is there (at start, or
//! when it is granted later), nothing about single windows is sent: the windows of
//! the apps running then, and of apps that launch meanwhile, arrive only in that
//! sweep, so the daemon lays them out once. Native state and focus changes seen
//! meanwhile follow the sweep. Screen and lock changes are never held back.
//!
//! A timeout never produces `WindowGone`, and a sweep lists the windows of apps that
//! did not answer with their last known description. `WindowGone` is sent only when
//! the window's element reports itself destroyed or its app terminated. Apps do not
//! always send the destroyed notification, so after every mouse click in another app
//! each app's window list is compared with what is known.
//!
//! Only regular apps are managed. The daemon's own process and the lock screen
//! (`com.apple.loginwindow`) never get an Accessibility request.
//!
//! # What is pure
//!
//! [`mod@classify`], [`keycode`], [`coalesce`], [`geometry`], [`ax_error`], [`registry`],
//! [`failures`], [`apps`], `onboarding::art`, [`hud::layout`], and of the settings window
//! [`settings::board`], [`settings::layout`], [`settings::drag`] and `settings::state`,
//! and the private `enhanced`, `gate` and `settling` contain no system calls and are
//! unit tested. All `unsafe` code is in the private `ffi` module.

pub mod alert;
pub mod apps;
pub mod ax_error;
mod backend;
mod border;
pub mod classify;
pub mod coalesce;
mod enhanced;
mod error;
pub mod failures;
mod ffi;
mod gate;
pub mod geometry;
mod hotkeys;
pub mod hud;
mod input;
pub mod keycode;
mod main_loop;
pub mod menu_bar;
pub mod names;
pub mod onboarding;
pub mod probe;
pub mod registry;
mod reopen;
pub mod settings;
mod settling;
mod shared;
pub mod shortcuts;
mod window;
mod worker;

pub use crate::backend::Backend;
pub use crate::border::FocusBorder;
pub use crate::classify::{
    AppException, AxAttributes, BUILTIN_EXCEPTIONS, Button, ExceptionRule, Fixture, classify,
};
pub use crate::error::{Error, HotkeyError, RejectedChord};
pub use crate::failures::{AxCall, FailureRecord};
pub use crate::hotkeys::{HotkeySet, Hotkeys, Registrar};
pub use crate::input::{InputMonitor, Watched, modifiers_held, watch_input};
pub use crate::main_loop::{MainLoop, Waker};
pub use crate::menu_bar::{Chip, ChipStyle, MenuBarItem, MenuEntry, MenuId, MenuItem, Segment};
pub use crate::reopen::ReopenWatch;
pub use crate::shared::Stats;
pub use crate::shortcuts::ShortcutsOverlay;

/// Whether this process has the Accessibility permission. Never prompts.
#[must_use]
pub fn accessibility_trusted() -> bool {
    ffi::ax::is_trusted()
}

/// Like [`accessibility_trusted`], and when the answer is no, shows the system prompt
/// that sends the user to System Settings. Call it only from `micwm server run`.
#[must_use]
pub fn request_accessibility() -> bool {
    ffi::ax::request_trust()
}

/// The user's first preferred language as macOS stores it, such as `en-US` or
/// `zh-Hans-CN`; `None` when the list is empty.
#[must_use]
pub fn preferred_language() -> Option<String> {
    let languages = objc2_foundation::NSLocale::preferredLanguages();
    languages.firstObject().map(|tag| tag.to_string())
}
