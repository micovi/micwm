//! A text item in the menu bar, for showing the workspaces in use.

use crate::error::Error;
use crate::ffi::appkit::{self, StatusItem};

/// A text item in the system menu bar. Main thread only; the item leaves the bar when
/// this is dropped.
pub struct MenuBarItem {
    item: StatusItem,
}

impl MenuBarItem {
    /// Adds an empty item to the menu bar.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] when not called on the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = appkit::main_thread().ok_or(Error::NotMainThread)?;
        Ok(Self {
            item: StatusItem::new(mtm),
        })
    }

    /// Replaces the text of the item.
    pub fn set_text(&mut self, text: &str) {
        self.item.set_title(text);
    }
}
