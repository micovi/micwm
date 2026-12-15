//! `AppKit` and Foundation: running apps, screens, notifications, and the app run loop.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSApplicationDidChangeScreenParametersNotification, NSBezierPath, NSColor,
    NSCompositingOperation, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSFont,
    NSFontAttributeName, NSFontWeightMedium, NSFontWeightRegular, NSForegroundColorAttributeName,
    NSGraphicsContext, NSImage, NSRunningApplication, NSScreen, NSStatusBar, NSStatusItem,
    NSStringDrawing, NSVariableStatusItemLength, NSView, NSWorkspace,
    NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidLaunchApplicationNotification,
    NSWorkspaceDidTerminateApplicationNotification, NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{
    NSAttributedStringKey, NSDictionary, NSDistributedNotificationCenter, NSNotification,
    NSNotificationCenter, NSNotificationName, NSObject, NSPoint, NSRect, NSSize, NSString,
};

use crate::apps::{ActivationPolicy, AppInfo};
use crate::geometry::FloatRect;

/// Proof of being on the main thread, or `None`.
#[must_use]
pub fn main_thread() -> Option<MainThreadMarker> {
    MainThreadMarker::new()
}

fn describe(app: &NSRunningApplication) -> AppInfo {
    let policy = app.activationPolicy();
    let policy = if policy == NSApplicationActivationPolicy::Regular {
        ActivationPolicy::Regular
    } else if policy == NSApplicationActivationPolicy::Accessory {
        ActivationPolicy::Accessory
    } else {
        ActivationPolicy::Prohibited
    };
    AppInfo {
        pid: app.processIdentifier(),
        bundle_id: app
            .bundleIdentifier()
            .map(|id| id.to_string())
            .unwrap_or_default(),
        policy,
    }
}

/// Every running app the workspace knows.
#[must_use]
pub fn running_apps() -> Vec<AppInfo> {
    let apps = NSWorkspace::sharedWorkspace().runningApplications();
    let mut infos = Vec::with_capacity(apps.len());
    for app in apps.to_vec() {
        infos.push(describe(&app));
    }
    infos
}

/// The app that has keyboard focus.
#[must_use]
pub fn frontmost_app() -> Option<AppInfo> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(describe(&app))
}

/// Runs `work` inside an autorelease pool. Threads that are not run by `AppKit` have
/// none, and system frameworks autorelease objects behind C calls too; without a
/// pool those objects pile up until the thread ends.
pub fn with_pool<T>(work: impl FnOnce() -> T) -> T {
    autoreleasepool(|_| work())
}

/// Brings an app to the front. Returns whether the request was accepted.
///
/// May be called from any thread: `NSRunningApplication` is documented as thread
/// safe. Off the main thread, call it inside [`with_pool`].
pub fn activate(pid: i32) -> bool {
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
        return false;
    };
    app.activateWithOptions(NSApplicationActivationOptions::empty())
}

/// The frame and the visible frame (without menu bar and Dock) of the primary screen,
/// both in `NSScreen` coordinates. The primary screen is the one whose bottom-left
/// corner is the `NSScreen` origin and whose top-left corner is the Accessibility
/// origin.
#[must_use]
pub fn primary_screen(mtm: MainThreadMarker) -> Option<(FloatRect, FloatRect)> {
    let screens = NSScreen::screens(mtm);
    let screen = screens.firstObject()?;
    let frame = screen.frame();
    let visible = screen.visibleFrame();
    let convert = |rect: objc2_foundation::NSRect| FloatRect {
        x: rect.origin.x,
        y: rect.origin.y,
        w: rect.size.width,
        h: rect.size.height,
    };
    Some((convert(frame), convert(visible)))
}

/// Which notification center a notification comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Center {
    /// `NSWorkspace.shared.notificationCenter`.
    Workspace,
    /// `NSDistributedNotificationCenter.default`.
    Distributed,
    /// `NSNotificationCenter.default`.
    Default,
}

/// The notifications the backend listens to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// An app finished launching.
    AppLaunched,
    /// An app terminated.
    AppTerminated,
    /// An app became frontmost.
    AppActivated,
    /// The machine woke from sleep.
    Woke,
    /// The user switched to another native Space.
    SpaceChanged,
    /// The screen was locked.
    ScreenLocked,
    /// The screen was unlocked.
    ScreenUnlocked,
    /// Screens were added, removed, or resized, or the Dock or menu bar changed.
    ScreenParametersChanged,
}

impl Signal {
    fn center(self) -> Center {
        match self {
            Self::AppLaunched
            | Self::AppTerminated
            | Self::AppActivated
            | Self::Woke
            | Self::SpaceChanged => Center::Workspace,
            Self::ScreenLocked | Self::ScreenUnlocked => Center::Distributed,
            Self::ScreenParametersChanged => Center::Default,
        }
    }

    fn name(self) -> Retained<NSNotificationName> {
        // SAFETY: the statics are valid NSStrings for the life of the process.
        let name: &NSNotificationName = unsafe {
            match self {
                Self::AppLaunched => NSWorkspaceDidLaunchApplicationNotification,
                Self::AppTerminated => NSWorkspaceDidTerminateApplicationNotification,
                Self::AppActivated => NSWorkspaceDidActivateApplicationNotification,
                Self::Woke => NSWorkspaceDidWakeNotification,
                Self::SpaceChanged => NSWorkspaceActiveSpaceDidChangeNotification,
                Self::ScreenParametersChanged => NSApplicationDidChangeScreenParametersNotification,
                Self::ScreenLocked => return NSString::from_str("com.apple.screenIsLocked"),
                Self::ScreenUnlocked => return NSString::from_str("com.apple.screenIsUnlocked"),
            }
        };
        name.retain()
    }
}

fn center(kind: Center) -> Retained<NSNotificationCenter> {
    match kind {
        Center::Workspace => NSWorkspace::sharedWorkspace().notificationCenter(),
        Center::Distributed => {
            Retained::into_super(NSDistributedNotificationCenter::defaultCenter())
        }
        Center::Default => NSNotificationCenter::defaultCenter(),
    }
}

fn app_of(notification: &NSNotification) -> Option<AppInfo> {
    let info = notification.userInfo()?;
    // SAFETY: the static is a valid NSString for the life of the process.
    let key: &NSString = unsafe { NSWorkspaceApplicationKey };
    let key: &AnyObject = key;
    let value = info.objectForKey(key)?;
    let app = value.downcast::<NSRunningApplication>().ok()?;
    Some(describe(&app))
}

/// A registered notification observer. Dropping it stops the notifications.
pub struct Observation {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for Observation {
    fn drop(&mut self) {
        let token: &AnyObject = self.token.as_ref();
        // SAFETY: the token is the observer object the center returned at registration.
        unsafe { self.center.removeObserver(token) };
    }
}

/// Calls `handler` on the main thread for every `signal`. The app is given for the
/// app-related signals.
#[must_use]
pub fn observe(
    _mtm: MainThreadMarker,
    signal: Signal,
    handler: impl Fn(Option<AppInfo>) + 'static,
) -> Observation {
    let center = center(signal.center());
    let block = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: the center passes a valid notification that lives for the call.
        let notification = unsafe { notification.as_ref() };
        handler(app_of(notification));
    });
    // SAFETY: the block takes the one argument the method documents. With a nil queue
    // it runs on the posting thread, which for these notifications is the main thread,
    // where this registration happens (`_mtm`), so the non-`Send` handler never leaves
    // its thread.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(&signal.name()), None, None, &block)
    };
    Observation { center, token }
}

/// A global monitor for mouse clicks in other apps. Dropping it removes the monitor.
pub struct ClickMonitor(Retained<AnyObject>);

impl Drop for ClickMonitor {
    fn drop(&mut self) {
        // SAFETY: the object is the monitor `addGlobalMonitorForEvents` returned, and
        // it is removed exactly once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

/// Calls `handler` on the main thread each time the left mouse button is released in
/// another app. Watching mouse buttons needs no permission and never prompts; the
/// events are copies and cannot be changed or swallowed.
#[must_use]
pub fn observe_clicks(
    _mtm: MainThreadMarker,
    handler: impl Fn() + 'static,
) -> Option<ClickMonitor> {
    let block = RcBlock::new(move |_event: NonNull<NSEvent>| handler());
    // The monitor is installed on the main thread (`_mtm`) and its block runs there,
    // so the non-`Send` handler never leaves its thread.
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(NSEventMask::LeftMouseUp, &block)
        .map(ClickMonitor)
}

/// Runs the application event loop until [`stop_app`]. Carbon hotkey events and
/// notifications are delivered while it runs.
pub fn run_app(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.run();
}

/// Makes [`run_app`] return after the event being handled.
pub fn stop_app(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    app.stop(None);
    // `stop` only takes effect once an event has been processed; post an empty one.
    let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint { x: 0.0, y: 0.0 },
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    );
    if let Some(event) = event {
        app.postEvent_atStart(&event, true);
    }
}

/// How a [`Stroke`] of text is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    /// Cut out of a filled rounded rectangle that spans the stroke.
    CutOut,
    /// Dimmed text, centered in the stroke.
    Dimmed,
    /// Smaller dimmed text.
    Note,
}

/// One piece of text in a [`StatusItem`] drawing, with the span it is centered in.
#[derive(Debug, Clone)]
pub struct Stroke {
    pub text: String,
    pub style: TextStyle,
    pub x: f64,
    pub width: f64,
}

/// The opacity of everything that is not the cut-out chip.
const DIMMED_ALPHA: f64 = 0.6;
/// The corner radius of the filled chip.
const CORNER_RADIUS: f64 = 4.0;

type TextAttributes = NSDictionary<NSAttributedStringKey, AnyObject>;

/// Font and color for a style. The color is only an opacity: the drawing is a template
/// image, which the menu bar tints itself.
fn attributes(style: TextStyle) -> Retained<TextAttributes> {
    // SAFETY: both are immutable AppKit constants.
    let (medium, regular) = unsafe { (NSFontWeightMedium, NSFontWeightRegular) };
    let (font, alpha) = match style {
        TextStyle::CutOut => (
            NSFont::monospacedDigitSystemFontOfSize_weight(12.0, medium),
            1.0,
        ),
        TextStyle::Dimmed => (
            NSFont::monospacedDigitSystemFontOfSize_weight(12.0, medium),
            DIMMED_ALPHA,
        ),
        TextStyle::Note => (NSFont::systemFontOfSize_weight(11.0, regular), DIMMED_ALPHA),
    };
    let color = NSColor::blackColor().colorWithAlphaComponent(alpha);
    let font: &AnyObject = font.as_ref();
    let color: &AnyObject = color.as_ref();
    // SAFETY: both are immutable AppKit constants.
    let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    NSDictionary::from_slices(&keys, &[font, color])
}

/// The width and height of a text in a style, in points.
pub fn text_size(text: &str, style: TextStyle) -> (f64, f64) {
    let attributes = attributes(style);
    // SAFETY: the dictionary maps attribute names to a font and a color, as the names
    // require.
    let size = unsafe { NSString::from_str(text).sizeWithAttributes(Some(&attributes)) };
    (size.width, size.height)
}

fn draw(stroke: &Stroke, height: f64) {
    let attributes = attributes(stroke.style);
    let text = NSString::from_str(&stroke.text);
    // SAFETY: as in `text_size`.
    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
    let origin = NSPoint {
        x: stroke.x + (stroke.width - size.width) / 2.0,
        y: (height - size.height) / 2.0,
    };
    let context = match stroke.style {
        TextStyle::CutOut => {
            let rect = NSRect::new(
                NSPoint {
                    x: stroke.x,
                    y: 0.0,
                },
                NSSize {
                    width: stroke.width,
                    height,
                },
            );
            NSColor::blackColor().set();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                rect,
                CORNER_RADIUS,
                CORNER_RADIUS,
            )
            .fill();
            NSGraphicsContext::currentContext()
        }
        TextStyle::Dimmed | TextStyle::Note => None,
    };
    if let Some(context) = &context {
        context.setCompositingOperation(NSCompositingOperation::DestinationOut);
    }
    // SAFETY: as in `text_size`; called inside a drawing handler, so a context is
    // current.
    unsafe { text.drawAtPoint_withAttributes(origin, Some(&attributes)) };
    if let Some(context) = &context {
        context.setCompositingOperation(NSCompositingOperation::SourceOver);
    }
}

/// Where a left click on a [`StatusItem`] landed: `x` points from the left edge of its
/// button, which is `width` points wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonClick {
    pub x: f64,
    pub width: f64,
}

/// The instance variables of [`ClickTarget`].
pub struct ClickIvars {
    handler: Box<dyn Fn(ButtonClick)>,
}

define_class!(
    /// The target of the status item button's action. It turns the click that
    /// triggered the action into a [`ButtonClick`].
    // SAFETY: `NSObject` has no subclassing requirements and `ClickTarget` does not
    // implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MicwmStatusItemClickTarget"]
    #[ivars = ClickIvars]
    pub struct ClickTarget;

    impl ClickTarget {
        // SAFETY: an action method takes the sender and returns nothing, matching
        // the signature `-(void)clicked:(id)sender`.
        #[unsafe(method(clicked:))]
        fn clicked(&self, sender: Option<&AnyObject>) {
            let Some(view) = sender.and_then(|sender| sender.downcast_ref::<NSView>()) else {
                return;
            };
            if let Some(click) = left_click_in(view, self.mtm()) {
                (self.ivars().handler)(click);
            }
        }
    }
);

impl ClickTarget {
    fn new(mtm: MainThreadMarker, handler: Box<dyn Fn(ButtonClick)>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ClickIvars { handler });
        // SAFETY: `NSObject`'s `init` is the designated initializer and the ivars are
        // set.
        unsafe { msg_send![super(this), init] }
    }
}

/// The left click being handled, in the coordinates of `view`. `None` for any other
/// event, such as a key press that triggered the action.
fn left_click_in(view: &NSView, mtm: MainThreadMarker) -> Option<ButtonClick> {
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    let kind = event.r#type();
    if kind != NSEventType::LeftMouseUp && kind != NSEventType::LeftMouseDown {
        return None;
    }
    let point = view.convertPoint_fromView(event.locationInWindow(), None);
    Some(ButtonClick {
        x: point.x,
        width: view.bounds().size.width,
    })
}

/// An item in the menu bar. Removed from the bar when dropped.
pub struct StatusItem {
    item: Retained<NSStatusItem>,
    mtm: MainThreadMarker,
    /// Kept alive here: a control does not retain its target.
    target: Option<Retained<ClickTarget>>,
}

impl StatusItem {
    /// Adds an empty item to the system menu bar, sized to its content.
    pub fn new(mtm: MainThreadMarker) -> Self {
        // The status bar needs the application object, which `run_app` would otherwise
        // only create later.
        let _app = NSApplication::sharedApplication(mtm);
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        Self {
            item,
            mtm,
            target: None,
        }
    }

    /// Calls `handler` for each left click on the item. Returns `false`, and changes
    /// nothing, when the item has no button.
    pub fn set_click_handler(&mut self, handler: impl Fn(ButtonClick) + 'static) -> bool {
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        let target = ClickTarget::new(self.mtm, Box::new(handler));
        let object: &AnyObject = target.as_ref();
        // SAFETY: the target responds to the action selector with the action
        // signature, and `self.target` keeps it alive as long as the button can send
        // to it: the item, and with it the button, is removed in `drop`.
        unsafe {
            button.setTarget(Some(object));
            button.setAction(Some(sel!(clicked:)));
        }
        self.target = Some(target);
        true
    }

    /// Replaces the content with a drawing of the strokes. It is a template image, so
    /// the menu bar tints it for its light or dark appearance.
    pub fn set_drawing(&self, width: f64, height: f64, strokes: Vec<Stroke>) {
        let Some(button) = self.item.button(self.mtm) else {
            return;
        };
        let image = drawing(width, height, strokes);
        image.setTemplate(true);
        button.setTitle(&NSString::new());
        button.setImage(Some(&image));
    }
}

/// An image that draws the strokes whenever it is rendered.
fn drawing(width: f64, height: f64, strokes: Vec<Stroke>) -> Retained<NSImage> {
    let handler = RcBlock::new(move |_rect: NSRect| -> Bool {
        for stroke in &strokes {
            draw(stroke, height);
        }
        Bool::YES
    });
    let size = NSSize { width, height };
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &handler)
}

/// The strokes rendered to TIFF data, black on transparent, for looking at a drawing
/// without putting it in the menu bar.
pub fn drawing_tiff(width: f64, height: f64, strokes: Vec<Stroke>) -> Option<Vec<u8>> {
    let data = drawing(width, height, strokes).TIFFRepresentation()?;
    Some(data.to_vec())
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        if let Some(button) = self.item.button(self.mtm) {
            // SAFETY: clearing the target and action is always valid.
            unsafe {
                button.setTarget(None);
                button.setAction(None);
            }
        }
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
