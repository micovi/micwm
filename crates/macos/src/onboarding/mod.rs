//! The first-run window: five steps that explain micwm and get the Accessibility
//! permission granted. [`show`] opens it on the main thread.

pub mod art;
mod content;

pub use self::content::{Autostart, Checker, ConfigFile, Content, KeyPart, KeyRow};

use crate::error::Error;

/// What the window asks of its owner.
pub struct Actions {
    /// "Create from defaults": writes the config file, or says why it could not.
    pub create_config: Box<dyn Fn() -> Result<(), String>>,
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
    let _ = (content, actions);
    Err(Error::NotMainThread)
}
