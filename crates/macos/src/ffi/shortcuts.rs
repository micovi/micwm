//! The window of the shortcuts overlay: borderless, above normal windows, never key,
//! and click-through.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFloatingWindowLevel, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::geometry::FloatRect;

/// The overlay window.
pub struct OverlayWindow {
    window: Retained<NSWindow>,
}

impl OverlayWindow {
    /// A hidden window.
    pub fn new(mtm: MainThreadMarker) -> Self {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        // SAFETY: the designated initializer of `NSWindow` with valid arguments.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is kept in a `Retained` for as long as it exists, so AppKit
        // must not release it on close.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(true);
        window.setIgnoresMouseEvents(true);
        window.setLevel(NSFloatingWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        Self { window }
    }

    /// Shows `content` in a window at `frame` (Cocoa coordinates), on whichever screen
    /// that is.
    pub fn show(&self, content: &NSView, frame: FloatRect) {
        let frame = NSRect::new(
            NSPoint::new(frame.x, frame.y),
            NSSize::new(frame.w, frame.h),
        );
        self.window.setContentView(Some(content));
        self.window.setFrame_display(frame, true);
        self.window.orderFrontRegardless();
    }

    /// Lays the window out with `content` and the given appearance without showing it,
    /// and returns it as PNG data.
    pub fn render(&self, content: &NSView, size: (f64, f64), dark: bool) -> Option<Vec<u8>> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.0, size.1));
        self.window.setContentView(Some(content));
        self.window.setFrame_display(frame, false);
        super::onboarding::set_appearance(&self.window, dark);
        super::onboarding::redraw(content);
        super::onboarding::window_png(&self.window)
    }

    /// Takes the window off the screen.
    pub fn hide(&self) {
        self.window.orderOut(None);
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        self.window.orderOut(None);
    }
}
