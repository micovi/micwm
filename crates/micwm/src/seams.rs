//! The seams the integrator fills in: where the config comes from and where hotkeys go.
//!
//! The third seam is the window system itself, [`micwm_core::Platform`].

use micwm_core::{Config, KeyChord};

/// Loads the configuration, at start and on every `reload`.
///
/// The error is the message shown to the user; for `init.lua` it carries the line.
pub trait ConfigSource {
    /// Loads the configuration.
    ///
    /// # Errors
    ///
    /// The reason the configuration is invalid. The daemon then keeps what it has.
    fn load(&self) -> Result<Config, String>;

    /// The configuration the daemon starts with when the first [`ConfigSource::load`]
    /// fails. The model's built-in defaults unless overridden.
    fn fallback(&self) -> Config {
        Config::default()
    }
}

impl<F: Fn() -> Result<Config, String>> ConfigSource for F {
    fn load(&self) -> Result<Config, String> {
        self()
    }
}

/// Receives the key bindings that must be live.
///
/// The daemon calls [`HotkeySink::set`] with the bindings of the active mode when it
/// starts, after every config load, and after every mode change. Each call replaces
/// the previous set. When a chord is pressed the integrator reports its ID with
/// [`DaemonSender::hotkey`](crate::queue::DaemonSender::hotkey). IDs are never reused
/// for another binding, so a press that was queued before a mode change does nothing.
pub trait HotkeySink {
    /// Replaces the live bindings.
    ///
    /// # Errors
    ///
    /// The reason registration failed. The daemon logs it and carries on.
    fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), String>;
}

impl<F: FnMut(&[(KeyChord, u32)]) -> Result<(), String>> HotkeySink for F {
    fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), String> {
        self(bindings)
    }
}
