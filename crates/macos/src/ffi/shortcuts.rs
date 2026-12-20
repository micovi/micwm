//! The window of an overlay, the shortcuts and the workspace strip: borderless, above
//! normal windows, never key, and click-through. And a blurred background for one.

use std::cell::Cell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSBackingStoreType, NSBezierPath, NSColor,
    NSFloatingWindowLevel, NSImage, NSImageResizingMode, NSScreen, NSStatusWindowLevel, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};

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

/// How a window fades: how long it takes and how far it moves on the way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    /// Seconds from start to end.
    pub seconds: f64,
    /// Points: a window that fades in rises this far into its place, and one that
    /// fades out sinks this far under it.
    pub travel: f64,
}

/// What the end of a fade does to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// Nothing: another fade started after this one.
    Nothing,
    /// Puts the window at exactly the frame it was shown at.
    Settle,
    /// Takes the window off the screen.
    Leave,
}

/// What the end of a fade does. `ended` is the number of the fade that ended and
/// `latest` the number of the last one started: only the last fade started does
/// anything, so a show during a fade out wins, whatever order the ends arrive in.
const fn ending(fade: Fade, ended: u64, latest: u64) -> Ending {
    match (fade, ended == latest) {
        (Fade::In | Fade::Out, false) => Ending::Nothing,
        (Fade::In, true) => Ending::Settle,
        (Fade::Out, true) => Ending::Leave,
    }
}

/// The bottom edge a window starts a fade in at, when its place is `rest` and it is
/// `alpha` visible: `travel` under its place from nothing, and as much nearer as it is
/// visible, so a window caught in a fade out rises from where it is.
fn rise_from(rest: f64, alpha: f64, travel: f64) -> f64 {
    rest - travel * (1.0 - alpha.clamp(0.0, 1.0))
}

/// The bottom edge a fade ends at, for a window whose place is `rest`.
fn fade_to(fade: Fade, rest: f64, travel: f64) -> f64 {
    match fade {
        Fade::In => rest,
        Fade::Out => rest - travel,
    }
}

/// `frame` with its bottom edge at `y`.
const fn at_height(frame: NSRect, y: f64) -> NSRect {
    NSRect::new(NSPoint::new(frame.origin.x, y), frame.size)
}

/// The name `QuartzCore` has for the curve that starts fast and slows into place:
/// the value of `kCAMediaTimingFunctionEaseOut`.
const EASE_OUT: &str = "easeOut";

/// The `CAMediaTimingFunction` that starts fast and slows into place, or `None`
/// where the class is missing. The class is looked up by name: the crate does not
/// link `QuartzCore`'s bindings.
fn ease_out_curve() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"CAMediaTimingFunction")?;
    let name = NSString::from_str(EASE_OUT);
    // SAFETY: `+[CAMediaTimingFunction functionWithName:]` takes an `NSString` and
    // returns an autoreleased object, which is what the return type says. It raises
    // for a name it does not know; `EASE_OUT` is one of its five names.
    unsafe { msg_send![class, functionWithName: &*name] }
}

/// Makes the animations of `context` start fast and slow into place. Without the
/// curve they keep the default one.
fn ease_out(context: &NSAnimationContext) {
    let Some(function) = ease_out_curve() else {
        return;
    };
    // SAFETY: `-[NSAnimationContext setTimingFunction:]` takes a
    // `CAMediaTimingFunction`, which `function` is, and returns nothing.
    let _: () = unsafe { msg_send![context, setTimingFunction: &*function] };
}

/// The overlay window.
pub struct OverlayWindow {
    window: Retained<NSWindow>,
    /// The number of the fade started last; the end of each fade reads it.
    fades: Rc<Cell<u64>>,
    /// The frame the window was last shown at: where a fade in ends.
    rest: Rc<Cell<Option<NSRect>>>,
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
            rest: Rc::new(Cell::new(None)),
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
        self.rest.set(Some(frame));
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

    /// Ends a move that is under way and puts the window at the frame it was last
    /// shown at: for a window whose content changed while it was still rising. An
    /// animation group without a duration replaces the one that is running.
    pub fn settle(&self) {
        let Some(rest) = self.rest.get() else {
            return;
        };
        let window = &self.window;
        let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit passes the current, live animation context.
            unsafe { context.as_ref() }.setDuration(0.0);
            window.animator().setFrame_display(rest, true);
        });
        NSAnimationContext::runAnimationGroup_completionHandler(&changes, None);
        self.window.setFrame_display(rest, true);
    }

    /// Fades the window in or out as `motion` says. A window that fades in rises into
    /// the place it was shown at and ends at exactly that frame; one that fades out
    /// sinks under it and leaves the screen. Only the end of the last fade started
    /// does either, so a show during a fade out wins.
    pub fn fade(&self, fade: Fade, motion: Motion) {
        let window = &self.window;
        let alpha = fade.alpha();
        let number = self.fades.get().wrapping_add(1);
        self.fades.set(number);
        let target = self.rest.get().map(|rest| {
            if fade == Fade::In {
                let from = rise_from(rest.origin.y, window.alphaValue(), motion.travel);
                window.setFrame_display(at_height(rest, from), true);
            }
            at_height(rest, fade_to(fade, rest.origin.y, motion.travel))
        });
        let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
            // SAFETY: AppKit passes the current, live animation context.
            let context = unsafe { context.as_ref() };
            context.setDuration(motion.seconds);
            ease_out(context);
            window.animator().setAlphaValue(alpha);
            if let Some(target) = target {
                window.animator().setFrame_display(target, true);
            }
        });
        let faded = self.window.clone();
        let fades = Rc::clone(&self.fades);
        let rest = Rc::clone(&self.rest);
        let done = RcBlock::new(move || match ending(fade, number, fades.get()) {
            Ending::Nothing => {}
            Ending::Settle => {
                if let Some(rest) = rest.get() {
                    faded.setFrame_display(rest, true);
                }
            }
            Ending::Leave => faded.orderOut(None),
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
    fn only_the_end_of_the_latest_fade_does_anything() {
        let cases = [
            (Fade::Out, 1, 1, Ending::Leave),
            // A show started during the fade out.
            (Fade::Out, 1, 2, Ending::Nothing),
            (Fade::In, 2, 2, Ending::Settle),
            // A hide started during the fade in; the fade in ends first.
            (Fade::In, 1, 2, Ending::Nothing),
            (Fade::Out, 2, 2, Ending::Leave),
            // Hidden twice: the first end does nothing, the second leaves.
            (Fade::Out, 2, 3, Ending::Nothing),
            (Fade::Out, 3, 3, Ending::Leave),
            (Fade::Out, 2, 5, Ending::Nothing),
        ];
        for (fade, ended, latest, expected) in cases {
            assert_eq!(
                ending(fade, ended, latest),
                expected,
                "{fade:?} {ended} of {latest}"
            );
        }
    }

    #[test]
    fn a_hidden_window_rises_the_whole_way_and_a_visible_one_does_not_move() {
        assert!((rise_from(94.0, 0.0, 10.0) - 84.0).abs() < 1e-9);
        assert!((rise_from(94.0, 1.0, 10.0) - 94.0).abs() < 1e-9);
        // Caught half way through a fade out.
        assert!((rise_from(94.0, 0.5, 10.0) - 89.0).abs() < 1e-9);
        // An alpha outside its range does not put the window past its place.
        assert!((rise_from(94.0, 1.5, 10.0) - 94.0).abs() < 1e-9);
        assert!((rise_from(94.0, -1.0, 10.0) - 84.0).abs() < 1e-9);
        assert!((rise_from(94.0, 0.0, 0.0) - 94.0).abs() < 1e-9);
    }

    #[test]
    fn a_fade_in_ends_in_place_and_a_fade_out_under_it() {
        assert!((fade_to(Fade::In, 94.0, 10.0) - 94.0).abs() < 1e-9);
        assert!((fade_to(Fade::Out, 94.0, 6.0) - 88.0).abs() < 1e-9);
        assert!((fade_to(Fade::Out, 94.0, 0.0) - 94.0).abs() < 1e-9);
    }

    #[test]
    fn a_frame_moved_to_a_height_keeps_its_left_edge_and_its_size() {
        let frame = NSRect::new(NSPoint::new(500.0, 94.0), NSSize::new(512.0, 80.0));
        let moved = at_height(frame, 84.0);
        assert_eq!(moved.origin, NSPoint::new(500.0, 84.0));
        assert_eq!(moved.size, frame.size);
    }

    #[test]
    fn the_curve_that_slows_into_place_exists() {
        assert!(ease_out_curve().is_some());
    }

    #[test]
    fn an_animation_context_takes_the_curve() {
        NSAnimationContext::beginGrouping();
        let context = NSAnimationContext::currentContext();
        ease_out(&context);
        // SAFETY: `-[NSAnimationContext timingFunction]` takes nothing and returns an
        // object or nil.
        let set: Option<Retained<AnyObject>> = unsafe { msg_send![&*context, timingFunction] };
        NSAnimationContext::endGrouping();
        assert!(set.is_some());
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
