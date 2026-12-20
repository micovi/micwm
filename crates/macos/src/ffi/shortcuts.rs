//! The window of an overlay, the shortcuts and the workspace strip: borderless, above
//! normal windows, never key, and click-through. And a blurred background for one.

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSBackingStoreType, NSBezierPath, NSColor,
    NSFloatingWindowLevel, NSImage, NSImageResizingMode, NSScreen, NSStatusWindowLevel, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRect, NSSize};

/// Where an overlay sits in the primary screen's usable area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// At the right edge, centered vertically, this far from the edge.
    Right(f64),
    /// At the bottom, centered horizontally, this far from the edge.
    Bottom(f64),
}

/// The bottom-left corner of an overlay of `size` placed in `area`, which is given as
/// `(x, y, width, height)`. `AppKit` coordinates: the origin is at the bottom left.
fn origin(area: (f64, f64, f64, f64), size: (f64, f64), place: Place) -> (f64, f64) {
    let (left, bottom, area_width, area_height) = area;
    let (width, height) = size;
    match place {
        Place::Right(margin) => (
            left + area_width - width - margin,
            bottom + (area_height - height) / 2.0,
        ),
        Place::Bottom(margin) => (left + (area_width - width) / 2.0, bottom + margin),
    }
}

/// Which way a window fades.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fade {
    /// To fully visible.
    In,
    /// To nothing, and then off the screen.
    Out,
}

impl Fade {
    /// The alpha the window ends at.
    const fn alpha(self) -> f64 {
        match self {
            Self::In => 1.0,
            Self::Out => 0.0,
        }
    }
}

/// Whether the end of a fade takes the window off the screen: only a fade out, and
/// only when no fade started after it. `ended` is the number of the fade that ended
/// and `latest` the number of the last one started, so a show during a fade out
/// wins, whatever order the ends arrive in.
const fn leaves_the_screen(fade: Fade, ended: u64, latest: u64) -> bool {
    match fade {
        Fade::In => false,
        Fade::Out => ended == latest,
    }
}

/// The overlay window.
pub struct OverlayWindow {
    window: Retained<NSWindow>,
    /// The number of the fade started last; the end of each fade reads it.
    fades: Rc<Cell<u64>>,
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
        Self {
            window,
            fades: Rc::new(Cell::new(0)),
        }
    }

    /// Shows `content`, `size` points large, at `place` in the primary screen's usable
    /// area.
    pub fn show(&self, mtm: MainThreadMarker, content: &NSView, size: (f64, f64), place: Place) {
        let Some(screen) = NSScreen::screens(mtm).firstObject() else {
            return;
        };
        let area = screen.visibleFrame();
        let area = (
            area.origin.x,
            area.origin.y,
            area.size.width,
            area.size.height,
        );
        let (x, y) = origin(area, size, place);
        let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(size.0, size.1));
        self.window.setContentView(Some(content));
        self.window.setFrame_display(frame, true);
        self.window.orderFrontRegardless();
    }

    /// The height of the primary screen's usable area.
    pub fn usable_height(mtm: MainThreadMarker) -> Option<f64> {
        let screen = NSScreen::screens(mtm).firstObject()?;
        Some(screen.visibleFrame().size.height)
    }

    /// The width of the primary screen's usable area.
    pub fn usable_width(mtm: MainThreadMarker) -> Option<f64> {
        let screen = NSScreen::screens(mtm).firstObject()?;
        Some(screen.visibleFrame().size.width)
    }

    /// Raises the window above full-screen apps and the Dock.
    pub fn float_above_everything(&self) {
        self.window.setLevel(NSStatusWindowLevel);
    }

    /// Takes the window's shadow away, for content that has a shadow of its own.
    pub fn without_shadow(&self) {
        self.window.setHasShadow(false);
    }

    /// Makes a window that is off the screen fully transparent, so that a fade in
    /// starts from nothing. A window on the screen, also one that is fading out, keeps
    /// what it shows.
    pub fn clear_if_hidden(&self) {
        if !self.window.isVisible() {
            self.window.setAlphaValue(0.0);
        }
    }

    /// Draws the window's shadow again, after the shape of its content changed.
    pub fn refresh_shadow(&self) {
        self.window.invalidateShadow();
    }

    /// Fades the window in or out over `seconds`. A fade out takes it off the screen
    /// when it ends, unless another fade started in the meantime.
    pub fn fade(&self, fade: Fade, seconds: f64) {
        let window = &self.window;
        let alpha = fade.alpha();
        let number = self.fades.get().wrapping_add(1);
        self.fades.set(number);
        let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit passes the current, live animation context.
            unsafe { context.as_ref() }.setDuration(seconds);
            window.animator().setAlphaValue(alpha);
        });
        let faded = self.window.clone();
        let fades = Rc::clone(&self.fades);
        let done = RcBlock::new(move || {
            if leaves_the_screen(fade, number, fades.get()) {
                faded.orderOut(None);
            }
        });
        NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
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

/// A blurred picture of what is behind the window, with rounded corners, to put an
/// overlay's content on.
pub struct Backdrop {
    view: Retained<NSVisualEffectView>,
}

/// `NSImageResizingModeStretch`. `NSImage.h` gives it the value 1 everywhere but on
/// Intel Macs, where it is 0; `objc2-app-kit` 0.3.2 has the two the wrong way round,
/// and `AppKit` refuses a mask that is not stretched.
const STRETCH: NSImageResizingMode =
    NSImageResizingMode(if cfg!(target_arch = "x86_64") { 0 } else { 1 });

/// An image that masks a view to a rounded rectangle of any size: the corners keep
/// their size and the middle stretches.
fn rounded_mask(radius: f64) -> Retained<NSImage> {
    let side = 2.0 * radius + 1.0;
    let draw = RcBlock::new(move |rect: NSRect| {
        NSColor::blackColor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        Bool::YES
    });
    let image =
        NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &draw);
    image.setCapInsets(NSEdgeInsets {
        top: radius,
        left: radius,
        bottom: radius,
        right: radius,
    });
    image.setResizingMode(STRETCH);
    image
}

impl Backdrop {
    /// A backdrop whose corners have `radius`, with nothing on it.
    pub fn new(mtm: MainThreadMarker, radius: f64) -> Self {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        let view = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
        view.setMaterial(NSVisualEffectMaterial::Popover);
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        // An overlay is never the active window; following it would turn the blur off.
        view.setState(NSVisualEffectState::Active);
        view.setMaskImage(Some(&rounded_mask(radius)));
        Self { view }
    }

    /// Makes `content` the only thing on the backdrop, both `size` points large.
    pub fn hold(&self, content: &NSView, size: (f64, f64)) {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.0, size.1));
        self.view.setFrame(frame);
        for old in self.view.subviews().to_vec() {
            old.removeFromSuperview();
        }
        content.setFrame(frame);
        self.view.addSubview(content);
    }

    /// The view to show.
    pub fn view(&self) -> &NSView {
        &self.view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1512x982 screen with a 32 pt menu bar and a 70 pt Dock at the bottom.
    const AREA: (f64, f64, f64, f64) = (0.0, 70.0, 1512.0, 880.0);

    #[test]
    fn an_overlay_at_the_right_is_centered_vertically() {
        let at = origin(AREA, (440.0, 600.0), Place::Right(12.0));
        assert_eq!(at, (1512.0 - 440.0 - 12.0, 70.0 + 140.0));
    }

    #[test]
    fn an_overlay_at_the_bottom_is_centered_horizontally_above_the_dock() {
        let at = origin(AREA, (512.0, 64.0), Place::Bottom(24.0));
        assert_eq!(at, (500.0, 94.0));
    }

    /// The binding has `Stretch` and `Tile` the wrong way round, which is why
    /// [`STRETCH`] exists. When this fails the binding was fixed: remove `STRETCH`
    /// and this test, and use `NSImageResizingMode::Stretch`.
    #[test]
    fn the_binding_s_stretch_is_still_the_wrong_one() {
        assert_ne!(STRETCH, NSImageResizingMode::Stretch);
        assert_eq!(STRETCH, NSImageResizingMode::Tile);
    }

    #[test]
    fn only_the_latest_fade_out_takes_the_window_off_the_screen() {
        let cases = [
            (Fade::Out, 1, 1, true),
            // A show started during the fade out.
            (Fade::Out, 1, 2, false),
            (Fade::In, 2, 2, false),
            // A hide started during the fade in; the fade in ends first.
            (Fade::In, 1, 2, false),
            (Fade::Out, 2, 2, true),
            (Fade::Out, 2, 5, false),
        ];
        for (fade, ended, latest, expected) in cases {
            assert_eq!(
                leaves_the_screen(fade, ended, latest),
                expected,
                "{fade:?} {ended} of {latest}"
            );
        }
    }

    #[test]
    fn a_fade_ends_fully_visible_or_at_nothing() {
        assert!((Fade::In.alpha() - 1.0).abs() < f64::EPSILON);
        assert!(Fade::Out.alpha().abs() < f64::EPSILON);
    }

    #[test]
    fn the_area_of_a_dock_at_the_left_moves_the_overlay() {
        let area = (64.0, 0.0, 1448.0, 950.0);
        assert_eq!(
            origin(area, (448.0, 64.0), Place::Bottom(24.0)),
            (564.0, 24.0)
        );
        assert_eq!(
            origin(area, (440.0, 600.0), Place::Right(12.0)),
            (1060.0, 175.0)
        );
    }
}
