//! The window server's view of a window, through the public `CGWindowList` API.

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowLayer};

/// The layer of a window; 0 is the layer of normal windows. `None` when the window
/// server does not know the window. Needs no permission.
#[must_use]
pub fn window_layer(window: u32) -> Option<i32> {
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, window)?;
    // SAFETY: the function is documented to return an array of dictionaries with
    // CFString keys; every value is type-checked by `downcast_ref` before use.
    let list: CFRetained<CFArray<CFDictionary<CFString, CFType>>> =
        unsafe { CFRetained::cast_unchecked(list) };
    let description = list.get(0)?;
    // SAFETY: the static is a valid CFString for the life of the process.
    let layer = description.get(unsafe { kCGWindowLayer })?;
    layer.downcast_ref::<CFNumber>()?.as_i32()
}
