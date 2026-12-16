//! The first-run window: five steps that explain micwm and get the Accessibility
//! permission granted. [`show`] opens it on the main thread.

pub mod art;
pub use self::pages::update;
mod content;
mod flow;
pub(crate) mod pages;
pub(crate) mod style;
mod window;

pub use self::content::{Autostart, Checker, ConfigFile, Content, KeyPart, KeyRow, Telemetry};

use crate::error::Error;

/// What the window asks of its owner.
pub struct Actions {
    /// "Create from defaults": writes the config file, or says why it could not.
    pub create_config: Box<dyn Fn() -> Result<(), String>>,
    /// "Turn on": installs the launch agent, or says why it could not.
    pub install_service: Box<dyn Fn() -> Result<(), String>>,
    /// A telemetry checkbox: writes the new choices, or says why it could not.
    pub set_telemetry: Box<dyn Fn(Telemetry) -> Result<(), String>>,
    /// Runs once when the window closes, by "Done" or the close button.
    pub closed: Box<dyn Fn()>,
}

/// Opens the window, or brings the open one to the front. Returns at once; the window
/// lives while the app's run loop runs.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn show(content: Content, actions: Actions) -> Result<(), Error> {
    window::show(content, actions)
}

/// Renders every step in light and dark to PNG files in `dir`, for looking at the
/// window without opening it. Never asks for the permission.
///
/// # Errors
///
/// When not on the main thread, a step cannot be rendered, or a file cannot be written.
#[doc(hidden)]
pub fn snapshot(content: Content, dir: &std::path::Path) -> std::io::Result<()> {
    window::snapshot(content, dir)
}
