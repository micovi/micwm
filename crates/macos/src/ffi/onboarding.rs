//! `AppKit` pieces of the onboarding window: a drawing view that also serves as a
//! button, a repeating timer, the window itself, and small helpers for URLs, Finder,
//! the pasteboard, and rendering a view to PNG.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType,
    NSBezierPath, NSBitmapImageFileType, NSColor, NSEvent, NSFont, NSFontAttributeName,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName,
    NSGraphicsContext, NSLineCapStyle, NSLineJoinStyle, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSPasteboard, NSPasteboardTypeString, NSScrollView,
    NSStringDrawing, NSStringDrawingOptions, NSStringNSExtendedStringDrawing, NSTextAlignment,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindow, NSWindowStyleMask, NSWindowTitleVisibility,
    NSWindowWillCloseNotification, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSAttributedStringKey, NSDictionary, NSNotification, NSNotificationCenter, NSPoint,
    NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer, NSURL,
};

use crate::onboarding::art::Box2;

/// The colors the window draws with. Each resolves in the view's appearance, so a
/// drawing follows light and dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Primary text and the strongest shapes.
    Label,
    /// Secondary text.
    Secondary,
    /// Dimmed text and outlines.
    Tertiary,
    /// Inactive dots and the faintest shapes.
    Quaternary,
    /// Borders and dividers.
    Separator,
    /// The surface of a card.
    Card,
    /// A raised surface on a card: keycaps, the menu bar strip.
    Raised,
    /// The granted state.
    Green,
    /// An error.
    Red,
    /// Text on a `Label`-filled shape.
    OnLabel,
    /// White, for marks on green.
    White,
}

/// The weight of a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// Body text.
    Regular,
    /// Keycaps.
    Medium,
    /// Titles.
    Semibold,
}

/// A system font: size, weight, and whether it is the monospaced one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    /// Size in points.
    pub size: f64,
    /// Weight.
    pub weight: Weight,
    /// The monospaced system font instead of the proportional one.
    pub mono: bool,
}

/// How a line of text sits on its anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// The anchor is the left edge.
    Left,
    /// The anchor is the center.
    Center,
}

fn weight_value(weight: Weight) -> f64 {
    // SAFETY: the weights are immutable AppKit constants.
    unsafe {
        match weight {
            Weight::Regular => NSFontWeightRegular,
            Weight::Medium => NSFontWeightMedium,
            Weight::Semibold => NSFontWeightSemibold,
        }
    }
}

fn ns_font(font: Font) -> Retained<NSFont> {
    let weight = weight_value(font.weight);
    if font.mono {
        NSFont::monospacedSystemFontOfSize_weight(font.size, weight)
    } else {
        NSFont::systemFontOfSize_weight(font.size, weight)
    }
}

fn ns_color(role: Role, dark: bool) -> Retained<NSColor> {
    match role {
        Role::Label => NSColor::labelColor(),
        Role::Secondary => NSColor::secondaryLabelColor(),
        Role::Tertiary => NSColor::tertiaryLabelColor(),
        Role::Quaternary => NSColor::quaternaryLabelColor(),
        Role::Separator => NSColor::separatorColor(),
        Role::Card if dark => NSColor::colorWithWhite_alpha(1.0, 0.05),
        Role::Card => NSColor::colorWithWhite_alpha(1.0, 0.55),
        Role::Raised if dark => NSColor::colorWithWhite_alpha(1.0, 0.09),
        Role::Raised => NSColor::colorWithWhite_alpha(1.0, 0.9),
        Role::Green => NSColor::systemGreenColor(),
        Role::Red => NSColor::systemRedColor(),
        Role::OnLabel => NSColor::textBackgroundColor(),
        Role::White => NSColor::whiteColor(),
    }
}

type TextAttributes = NSDictionary<NSAttributedStringKey, AnyObject>;

fn attributes(font: Font, color: &NSColor, centered: bool) -> Retained<TextAttributes> {
    let font = ns_font(font);
    let style = NSMutableParagraphStyle::new();
    if centered {
        style.setAlignment(NSTextAlignment::Center);
    }
    let font: &AnyObject = font.as_ref();
    let color: &AnyObject = color.as_ref();
    let style: &AnyObject = style.as_ref();
    // SAFETY: the keys are immutable AppKit constants.
    let keys = unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
        ]
    };
    NSDictionary::from_slices(&keys, &[font, color, style])
}

/// The width and height of one line of text, in points.
#[must_use]
pub fn text_size(text: &str, font: Font) -> (f64, f64) {
    let attributes = attributes(font, &NSColor::labelColor(), false);
    // SAFETY: the dictionary maps attribute names to values of the types they require.
    let size = unsafe { NSString::from_str(text).sizeWithAttributes(Some(&attributes)) };
    (size.width.ceil(), size.height.ceil())
}

/// The height of a text wrapped to `width`, in points.
#[must_use]
pub fn wrapped_height(text: &str, width: f64, font: Font) -> f64 {
    let attributes = attributes(font, &NSColor::labelColor(), true);
    let size = NSSize {
        width,
        height: f64::MAX,
    };
    // SAFETY: as in `text_size`; no string drawing context is passed.
    let rect = unsafe {
        NSString::from_str(text).boundingRectWithSize_options_attributes_context(
            size,
            NSStringDrawingOptions::UsesLineFragmentOrigin,
            Some(&attributes),
            None,
        )
    };
    rect.size.height.ceil()
}

fn ns_rect(rect: Box2) -> NSRect {
    NSRect::new(
        NSPoint {
            x: rect.x,
            y: rect.y,
        },
        NSSize {
            width: rect.w,
            height: rect.h,
        },
    )
}

fn point((x, y): (f64, f64)) -> NSPoint {
    NSPoint { x, y }
}

/// Draws inside a [`Canvas`]: top-left origin, colors by [`Role`].
pub struct Painter {
    width: f64,
    height: f64,
    dark: bool,
    pressed: bool,
    alpha: Cell<f64>,
}

impl Painter {
    /// The canvas's width.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The canvas's height.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.height
    }

    /// Whether the mouse is down on the canvas.
    #[must_use]
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// Multiplies the opacity of everything drawn after it.
    pub fn set_alpha(&self, alpha: f64) {
        self.alpha.set(alpha);
    }

    fn color(&self, role: Role) -> Retained<NSColor> {
        let color = ns_color(role, self.dark);
        let alpha = self.alpha.get();
        if alpha < 1.0 {
            let base = color.alphaComponent();
            color.colorWithAlphaComponent(base * alpha)
        } else {
            color
        }
    }

    /// Fills a rounded rectangle.
    pub fn fill(&self, rect: Box2, radius: f64, role: Role) {
        self.color(role).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius)
            .fill();
    }

    /// Strokes a rounded rectangle with the line inside its edge.
    pub fn stroke(&self, rect: Box2, radius: f64, role: Role, width: f64) {
        let half = width / 2.0;
        let inner = Box2 {
            x: rect.x + half,
            y: rect.y + half,
            w: rect.w - width,
            h: rect.h - width,
        };
        self.color(role).setStroke();
        let radius = (radius - half).max(0.0);
        let path =
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(inner), radius, radius);
        path.setLineWidth(width);
        path.stroke();
    }

    /// Fills a circle.
    pub fn circle(&self, center: (f64, f64), radius: f64, role: Role) {
        self.color(role).setFill();
        let rect = Box2 {
            x: center.0 - radius,
            y: center.1 - radius,
            w: radius * 2.0,
            h: radius * 2.0,
        };
        NSBezierPath::bezierPathWithOvalInRect(ns_rect(rect)).fill();
    }

    /// Strokes an arc, angles in degrees, clockwise on screen from `start` to `end`.
    pub fn arc(&self, center: (f64, f64), radius: f64, angles: (f64, f64), pen: (f64, Role)) {
        let (width, role) = pen;
        self.color(role).setStroke();
        let path = NSBezierPath::bezierPath();
        path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
            point(center),
            radius,
            angles.0,
            angles.1,
            false,
        );
        path.setLineWidth(width);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.stroke();
    }

    /// Strokes a line through the points.
    pub fn line(&self, points: &[(f64, f64)], width: f64, role: Role) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        self.color(role).setStroke();
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(point(*first));
        for next in rest {
            path.lineToPoint(point(*next));
        }
        path.setLineWidth(width);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.setLineJoinStyle(NSLineJoinStyle::Round);
        path.stroke();
    }

    /// Fills the polygon through the points.
    pub fn polygon(&self, points: &[(f64, f64)], role: Role) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        self.color(role).setFill();
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(point(*first));
        for next in rest {
            path.lineToPoint(point(*next));
        }
        path.closePath();
        path.fill();
    }

    /// Draws one line of text with its top at `y`; returns its width.
    pub fn text(&self, text: &str, at: (f64, f64), ink: (Font, Role), align: Align) -> f64 {
        let (font, role) = ink;
        let attributes = attributes(font, &self.color(role), false);
        let string = NSString::from_str(text);
        // SAFETY: as in `text_size`.
        let size = unsafe { string.sizeWithAttributes(Some(&attributes)) };
        let x = match align {
            Align::Left => at.0,
            Align::Center => at.0 - size.width / 2.0,
        };
        // SAFETY: as in `text_size`; called while drawing, so a context is current.
        unsafe { string.drawAtPoint_withAttributes(point((x, at.1)), Some(&attributes)) };
        size.width
    }

    /// Draws text wrapped and centered in `rect`.
    pub fn text_in(&self, text: &str, rect: Box2, font: Font, role: Role) {
        let attributes = attributes(font, &self.color(role), true);
        // SAFETY: as in `text`.
        unsafe {
            NSString::from_str(text).drawInRect_withAttributes(ns_rect(rect), Some(&attributes));
        };
    }

    /// Runs `draw` with drawing limited to a rounded rectangle.
    pub fn clipped(rect: Box2, radius: f64, draw: impl FnOnce()) {
        NSGraphicsContext::saveGraphicsState_class();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius)
            .addClip();
        draw();
        NSGraphicsContext::restoreGraphicsState_class();
    }
}

type DrawFn = Rc<dyn Fn(&Painter)>;
type ClickFn = Rc<dyn Fn()>;
type KeyFn = Rc<dyn Fn(u16) -> bool>;

/// The instance variables of [`Canvas`].
pub struct CanvasIvars {
    draw: RefCell<Option<DrawFn>>,
    click: RefCell<Option<ClickFn>>,
    key: RefCell<Option<KeyFn>>,
    pressed: Cell<bool>,
}

define_class!(
    /// A flipped view that draws with a closure. With a click handler it is a button;
    /// with a key handler it takes the keyboard.
    // SAFETY: `NSView` has no subclassing requirements beyond calling its designated
    // initializer, which `Canvas::new` does, and `Canvas` does not implement `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MicwmOnboardingCanvas"]
    #[ivars = CanvasIvars]
    pub struct Canvas;

    impl Canvas {
        // SAFETY: `-(BOOL)isFlipped`.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: `-(void)drawRect:(NSRect)rect`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: NSRect) {
            let draw = self.ivars().draw.borrow().clone();
            if let Some(draw) = draw {
                draw(&self.painter());
            }
        }

        // SAFETY: `-(BOOL)acceptsFirstMouse:(NSEvent *)event`.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // SAFETY: `-(BOOL)mouseDownCanMoveWindow`.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn can_move_window(&self) -> bool {
            self.ivars().click.borrow().is_none()
        }

        // SAFETY: `-(void)mouseDown:(NSEvent *)event`.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if self.ivars().click.borrow().is_none() {
                // SAFETY: passing the event on to `NSView`'s own handler.
                unsafe { msg_send![super(self), mouseDown: event] }
            } else {
                self.ivars().pressed.set(true);
                self.setNeedsDisplay(true);
            }
        }

        // SAFETY: `-(void)mouseUp:(NSEvent *)event`.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let click = self.ivars().click.borrow().clone();
            let Some(click) = click else {
                // SAFETY: as in `mouseDown:`.
                unsafe { msg_send![super(self), mouseUp: event] }
                return;
            };
            self.ivars().pressed.set(false);
            self.setNeedsDisplay(true);
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let size = self.bounds().size;
            if at.x >= 0.0 && at.y >= 0.0 && at.x <= size.width && at.y <= size.height {
                click();
            }
        }

        // SAFETY: `-(BOOL)acceptsFirstResponder`.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.ivars().key.borrow().is_some()
        }

        // SAFETY: `-(void)keyDown:(NSEvent *)event`.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let key = self.ivars().key.borrow().clone();
            if key.is_some_and(|key| key(event.keyCode())) {
                return;
            }
            // SAFETY: as in `mouseDown:`.
            unsafe { msg_send![super(self), keyDown: event] }
        }
    }
);

impl Canvas {
    /// A canvas at `frame` in its future superview, drawing nothing yet.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, frame: Box2) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CanvasIvars {
            draw: RefCell::new(None),
            click: RefCell::new(None),
            key: RefCell::new(None),
            pressed: Cell::new(false),
        });
        // SAFETY: `initWithFrame:` is `NSView`'s designated initializer and the ivars
        // are set.
        unsafe { msg_send![super(this), initWithFrame: ns_rect(frame)] }
    }

    fn painter(&self) -> Painter {
        let size = self.bounds().size;
        // SAFETY: the names are immutable AppKit constants.
        let names = unsafe { [NSAppearanceNameAqua, NSAppearanceNameDarkAqua] };
        let names = NSArray::from_slice(&names);
        let dark = self
            .effectiveAppearance()
            .bestMatchFromAppearancesWithNames(&names)
            // SAFETY: as above.
            .is_some_and(|name| &*name == unsafe { NSAppearanceNameDarkAqua });
        Painter {
            width: size.width,
            height: size.height,
            dark,
            pressed: self.ivars().pressed.get(),
            alpha: Cell::new(1.0),
        }
    }

    /// Sets what the canvas draws.
    pub fn on_draw(&self, draw: impl Fn(&Painter) + 'static) {
        *self.ivars().draw.borrow_mut() = Some(Rc::new(draw));
        self.setNeedsDisplay(true);
    }

    /// Makes the canvas a button: a click that ends inside it calls `click`.
    pub fn on_click(&self, click: impl Fn() + 'static) {
        *self.ivars().click.borrow_mut() = Some(Rc::new(click));
    }

    /// Lets the canvas take the keyboard; `key` gets each key code and says whether it
    /// handled it.
    pub fn on_key(&self, key: impl Fn(u16) -> bool + 'static) {
        *self.ivars().key.borrow_mut() = Some(Rc::new(key));
    }

    /// Moves the canvas within its superview.
    pub fn place(&self, frame: Box2) {
        self.setFrame(ns_rect(frame));
    }
}

/// Marks a view and everything in it for drawing.
pub fn redraw(view: &NSView) {
    view.setNeedsDisplay(true);
    for child in view.subviews().to_vec() {
        redraw(&child);
    }
}

/// A scroll view at `frame` that scrolls `document` vertically, without a background.
#[must_use]
pub fn scroll_view(mtm: MainThreadMarker, frame: Box2, document: &NSView) -> Retained<NSView> {
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ns_rect(frame));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDocumentView(Some(document));
    Retained::into_super(scroll)
}

/// A repeating timer on the main run loop, also while a window is dragged. Stops when
/// dropped.
pub struct Ticker {
    timer: Retained<NSTimer>,
}

impl Ticker {
    /// Calls `tick` every `interval` seconds.
    pub fn every(interval: f64, tick: impl Fn() + 'static) -> Self {
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| tick());
        // SAFETY: the block takes the timer and returns nothing, as the method requires;
        // the timer retains it.
        let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(interval, true, &block) };
        // SAFETY: the mode is an immutable Foundation constant and this runs on the main
        // thread, whose run loop is the main one.
        unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        Self { timer }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.timer.invalidate();
    }
}

/// Runs `run` once on the main run loop, after the event being handled.
pub fn soon(run: impl FnOnce() + 'static) {
    let run = RefCell::new(Some(run));
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let run = run.borrow_mut().take();
        if let Some(run) = run {
            run();
        }
    });
    // SAFETY: as in `Ticker::every`; a timer that does not repeat releases the block
    // after it has run.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(0.0, false, &block) };
    // SAFETY: as in `Ticker::every`.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
}

/// A window with a transparent title bar over a vibrancy background, centered on the
/// screen and kept when closed. Returns the window and the view to put content in.
#[must_use]
pub fn new_window(
    mtm: MainThreadMarker,
    size: (f64, f64),
) -> (Retained<NSWindow>, Retained<NSView>) {
    let frame = Box2 {
        x: 0.0,
        y: 0.0,
        w: size.0,
        h: size.1,
    };
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: `initWithContentRect:styleMask:backing:defer:` is the designated
    // initializer; buffered backing is the only supported kind.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            ns_rect(frame),
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the window is owned by a `Retained` for as long as it is used, so it must
    // not release itself on close.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitlebarAppearsTransparent(true);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setMovableByWindowBackground(true);
    let background =
        NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), ns_rect(frame));
    background.setMaterial(NSVisualEffectMaterial::WindowBackground);
    background.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    background.setState(NSVisualEffectState::FollowsWindowActiveState);
    let background = Retained::into_super(background);
    window.setContentView(Some(&background));
    window.center();
    (window, background)
}

/// Forces the window's appearance to light or dark.
pub fn set_appearance(window: &NSWindow, dark: bool) {
    // SAFETY: the names are immutable AppKit constants.
    let name = unsafe {
        if dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    let appearance = NSAppearance::appearanceNamed(name);
    window.setAppearance(appearance.as_deref());
}

/// Watches a window closing. The watch ends when dropped.
pub struct CloseWatch {
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl CloseWatch {
    /// Calls `closed` when `window` is about to close.
    pub fn new(window: &NSWindow, closed: impl Fn() + 'static) -> Self {
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| closed());
        let object: &AnyObject = window.as_ref();
        // SAFETY: the name is an immutable AppKit constant, the object is the window
        // the notification is about, and the block has the signature the method needs.
        let token = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(NSWindowWillCloseNotification),
                Some(object),
                None,
                &block,
            )
        };
        Self { token }
    }
}

impl Drop for CloseWatch {
    fn drop(&mut self) {
        let token: &AnyObject = self.token.as_ref();
        // SAFETY: the token is the observer `addObserverForName:` returned.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(token) };
    }
}

/// Fades `from` out and `to` in over `seconds`; `done` runs when the fade ends.
pub fn cross_fade(from: &NSView, to: &NSView, seconds: f64, done: impl Fn() + 'static) {
    to.setAlphaValue(0.0);
    to.setHidden(false);
    let changes = RcBlock::new(|context: NonNull<NSAnimationContext>| {
        // SAFETY: AppKit passes the current, live animation context.
        unsafe { context.as_ref() }.setDuration(seconds);
        from.animator().setAlphaValue(0.0);
        to.animator().setAlphaValue(1.0);
    });
    let done = RcBlock::new(done);
    NSAnimationContext::runAnimationGroup_completionHandler(&changes, Some(&done));
}

/// Opens a URL with its default app; false when it is not a URL or nothing opened it.
#[must_use]
pub fn open_url(url: &str) -> bool {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return false;
    };
    NSWorkspace::sharedWorkspace().openURL(&url)
}

/// Opens a Finder window with the file selected.
pub fn reveal(path: &Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSWorkspace::sharedWorkspace()
        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
}

/// Puts the text on the general pasteboard.
pub fn copy(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    // SAFETY: the type is an immutable AppKit constant.
    pasteboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// Puts the window above every other app's windows and asks for the keyboard focus.
///
/// Activation is only a request since macOS 14: the frontmost app (the terminal that
/// ran `micwm onboarding --here`, or whatever app was in use when the daemon started)
/// keeps it while the user works there. `orderFrontRegardless` shows the window on top
/// anyway, so it is never hidden behind other windows.
pub fn bring_forward(window: &NSWindow, mtm: MainThreadMarker) {
    window.makeKeyAndOrderFront(None);
    window.orderFrontRegardless();
    NSApplication::sharedApplication(mtm).activate();
}

/// The window, title bar included, rendered to PNG at its backing scale.
#[must_use]
pub fn window_png(window: &NSWindow) -> Option<Vec<u8>> {
    let content = window.contentView()?;
    // SAFETY: the content view is in the window's view hierarchy; its superview is the
    // window's frame view, which draws the title bar.
    let view = unsafe { content.superview() }.unwrap_or(content);
    view.layoutSubtreeIfNeeded();
    let bounds = view.bounds();
    let rep = view.bitmapImageRepForCachingDisplayInRect(bounds)?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    // SAFETY: an empty property dictionary is valid for every file type.
    let data = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(data.to_vec())
}
