//! The window of the shortcuts overlay: borderless, above normal windows, never key,
//! and click-through.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFloatingWindowLevel, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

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

    /// Shows `content`, `size` points large, at the right edge of the primary screen's
    /// usable area, `margin` from it and centered vertically.
    pub fn show(&self, mtm: MainThreadMarker, content: &NSView, size: (f64, f64), margin: f64) {
        let Some(screen) = NSScreen::screens(mtm).firstObject() else {
            return;
        };
        let area = screen.visibleFrame();
        let (width, height) = size;
        let x = area.origin.x + area.size.width - width - margin;
        let y = area.origin.y + (area.size.height - height) / 2.0;
        let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        self.window.setContentView(Some(content));
        self.window.setFrame_display(frame, true);
        self.window.orderFrontRegardless();
    }

    /// The height of the primary screen's usable area.
    pub fn usable_height(mtm: MainThreadMarker) -> Option<f64> {
        let screen = NSScreen::screens(mtm).firstObject()?;
        Some(screen.visibleFrame().size.height)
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
