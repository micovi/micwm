//! Stable identity of displays.

use std::ptr::NonNull;

use objc2_core_foundation::{CFRetained, CFUUID};

#[link(name = "ColorSync", kind = "framework")]
unsafe extern "C" {
    /// Returns a +1 `CFUUID`, or null for a display that has none.
    fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *mut CFUUID;
}

/// The UUID of a display as text, the same across reconnects. `None` when macOS has
/// no UUID for it.
#[must_use]
pub fn uuid(display: u32) -> Option<String> {
    // SAFETY: the function takes any display ID and returns null or an owned UUID.
    let uuid = unsafe { CGDisplayCreateUUIDFromDisplayID(display) };
    let uuid = NonNull::new(uuid)?;
    // SAFETY: the pointer is non-null and owned by us (Create rule).
    let uuid = unsafe { CFRetained::from_raw(uuid) };
    let text = CFUUID::new_string(None, Some(&uuid))?;
    Some(text.to_string())
}
