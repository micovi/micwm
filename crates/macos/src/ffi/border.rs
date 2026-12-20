//! The window that draws the focus border: borderless, transparent, click-through,
//! with a view that strokes one rounded rectangle.

use std::cell::Cell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSColorSpace, NSScreen,
    NSSystemColorsDidChangeNotification, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize};

use crate::geometry::FloatRect;

/// The colour of the ring as the view draws it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    /// The system accent colour, read at every draw.
    Accent,
    /// A fixed sRGB colour, each channel 0 to 1.
    Srgb(f64, f64, f64),
}

/// The sRGB channels of `paint`, each 0 to 1. The system accent colour is read as it
/// is for the appearance being drawn, so this is for use while drawing; `None` when
/// it has no sRGB form.
pub fn srgb(paint: Paint) -> Option<(f64, f64, f64)> {
    match paint {
        Paint::Srgb(red, green, blue) => Some((red, green, blue)),
        Paint::Accent => {
            let color = NSColor::controlAccentColor()
                .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
            Some((
                color.redComponent(),
                color.greenComponent(),
                color.blueComponent(),
            ))
        }
    }
}

/// What the view draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// The thickness of the ring.
    pub width: f64,
    /// The corner radius of the window inside the ring.
    pub radius: f64,
    /// The colour.
    pub paint: Paint,
}

/// The instance variables of [`RingView`].
pub struct RingIvars {
    stroke: Cell<Stroke>,
}

define_class!(
    /// A view that strokes a rounded rectangle along its bounds.
    // SAFETY: `NSView` has no subclassing requirements beyond calling its designated
    // initializer, which `RingView::new` does, and `RingView` does not implement `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MicwmFocusRing"]
    #[ivars = RingIvars]
    pub struct RingView;

    impl RingView {
        // SAFETY: `-(void)drawRect:(NSRect)rect`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: NSRect) {
            let stroke = self.ivars().stroke.get();
            let bounds = self.bounds();
            let half = stroke.width / 2.0;
            let rect = NSRect::new(
                NSPoint::new(bounds.origin.x + half, bounds.origin.y + half),
                NSSize::new(
                    (bounds.size.width - stroke.width).max(0.0),
                    (bounds.size.height - stroke.width).max(0.0),
                ),
            );
            let radius = stroke.radius + half;
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
            path.setLineWidth(stroke.width);
            let color = match stroke.paint {
                Paint::Accent => NSColor::controlAccentColor(),
                Paint::Srgb(red, green, blue) => {
                    NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
                }
            };
            color.setStroke();
            path.stroke();
        }
    }
);

impl RingView {
    fn new(mtm: MainThreadMarker, stroke: Stroke) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RingIvars {
            stroke: Cell::new(stroke),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        // SAFETY: `initWithFrame:` is the designated initializer of `NSView`.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// The border window, its view, and the observer that redraws it when the accent
/// colour changes.
pub struct RingWindow {
    window: Retained<NSWindow>,
    view: Retained<RingView>,
    colors: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl RingWindow {
    /// Creates the window, hidden.
    pub fn new(mtm: MainThreadMarker) -> Self {
        let stroke = Stroke {
            width: 1.0,
            radius: 0.0,
            paint: Paint::Accent,
        };
        let view = RingView::new(mtm, stroke);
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
        // SAFETY: the window is kept in a `Retained` for as long as it exists, so
        // AppKit must not release it on close.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setIgnoresMouseEvents(true);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::Transient | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setContentView(Some(&view));
        let colors = redraw_on_color_change(&view);
        Self {
            window,
            view,
            colors,
        }
    }

    /// Puts the window at `frame` (Cocoa coordinates), directly above the window with
    /// the number `above`, and draws `stroke`.
    pub fn show(&self, frame: FloatRect, above: u32, stroke: Stroke) {
        let rect = NSRect::new(
            NSPoint::new(frame.x, frame.y),
            NSSize::new(frame.w, frame.h),
        );
        self.window.setFrame_display(rect, false);
        if self.view.ivars().stroke.replace(stroke) != stroke {
            self.view.setNeedsDisplay(true);
        }
        self.window.orderWindow_relativeTo(
            NSWindowOrderingMode::Above,
            isize::try_from(above).unwrap_or(0),
        );
    }

    /// Takes the window off the screen.
    pub fn hide(&self) {
        self.window.orderOut(None);
    }
}

impl Drop for RingWindow {
    fn drop(&mut self) {
        self.window.orderOut(None);
        let token: &AnyObject = self.colors.as_ref();
        // SAFETY: the token is the observer `addObserverForName:` returned.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(token) };
    }
}

fn redraw_on_color_change(
    view: &Retained<RingView>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let view = view.clone();
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| view.setNeedsDisplay(true));
    // SAFETY: the name is an immutable AppKit constant and the block has the
    // signature the method needs. AppKit posts the notification on the main thread,
    // where the view lives, so the non-`Send` block never leaves it.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSSystemColorsDidChangeNotification),
            None,
            None,
            &block,
        )
    }
}

/// The height of the primary screen, which turns Accessibility coordinates into Cocoa
/// ones. `None` without a screen.
pub fn primary_height(mtm: MainThreadMarker) -> Option<f64> {
    let screens = NSScreen::screens(mtm);
    let primary = screens.firstObject()?;
    Some(primary.frame().size.height)
}
