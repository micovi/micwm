//! A modal question with buttons, for when the app runs without a window of its own.

use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::NSString;

use crate::error::Error;
use crate::ffi::appkit;

/// Shows an alert with `message`, `detail` under it, and `buttons` from most to least
/// prominent (the first answers Return), brings the app to the front, and waits for a
/// click. Returns the index of the button that was clicked; `None` when the alert ended
/// another way.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn ask(message: &str, detail: &str, buttons: &[&str]) -> Result<Option<usize>, Error> {
    let mtm = appkit::main_thread().ok_or(Error::NotMainThread)?;
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(message));
    alert.setInformativeText(&NSString::from_str(detail));
    for title in buttons {
        alert.addButtonWithTitle(&NSString::from_str(title));
    }
    NSApplication::sharedApplication(mtm).activate();
    let response = alert.runModal();
    let index = usize::try_from(response - NSAlertFirstButtonReturn).ok();
    Ok(index.filter(|index| *index < buttons.len()))
}
