//! `AppKit` and Foundation: running apps, screens, notifications, and the app run loop.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSApplicationDidChangeScreenParametersNotification, NSBezierPath, NSColor,
    NSCompositingOperation, NSControlStateValueOff, NSControlStateValueOn, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSForegroundColorAttributeName, NSGraphicsContext, NSImage, NSMenu,
    NSMenuItem, NSRunningApplication, NSScreen, NSStatusBar, NSStatusItem, NSStringDrawing,
    NSVariableStatusItemLength, NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification,
    NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
    NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{
    NSAttributedStringKey, NSDictionary, NSDistributedNotificationCenter, NSNotification,
    NSNotificationCenter, NSNotificationName, NSNumber, NSObject, NSPoint, NSRect, NSSize,
    NSString, ns_string,
};

use micwm_core::{Modifier, Modifiers};

use crate::apps::{ActivationPolicy, AppInfo};
use crate::geometry::FloatRect;
use crate::settling::LeftButton;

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

/// The name of the running app with this process ID, as the Dock shows it.
#[must_use]
pub fn app_name(pid: i32) -> Option<String> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    Some(app.localizedName()?.to_string())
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

/// One `NSScreen`, in `NSScreen` coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenInfo {
    /// The `CGDirectDisplayID`.
    pub display: u32,
    /// `localizedName`.
    pub name: String,
    /// `frame`.
    pub frame: FloatRect,
    /// `visibleFrame`: without menu bar and Dock.
    pub visible: FloatRect,
    /// `backingScaleFactor`: pixels per point.
    pub scale: f64,
}

/// Every screen. The first is the primary one: its bottom-left corner is the
/// `NSScreen` origin and its top-left corner the Accessibility origin. A screen
/// without a display number is skipped.
#[must_use]
pub fn screens(mtm: MainThreadMarker) -> Vec<ScreenInfo> {
    let convert = |rect: NSRect| FloatRect {
        x: rect.origin.x,
        y: rect.origin.y,
        w: rect.size.width,
        h: rect.size.height,
    };
    let mut found = Vec::new();
    for screen in NSScreen::screens(mtm).to_vec() {
        let description = screen.deviceDescription();
        let Some(number) = description.objectForKey(ns_string!("NSScreenNumber")) else {
            continue;
        };
        let Ok(number) = number.downcast::<NSNumber>() else {
            continue;
        };
        found.push(ScreenInfo {
            display: number.unsignedIntValue(),
            name: screen.localizedName().to_string(),
            frame: convert(screen.frame()),
            visible: convert(screen.visibleFrame()),
            scale: screen.backingScaleFactor(),
        });
    }
    found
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

/// A global monitor for releases of the left mouse button in other apps: the end of a
/// click or of a drag. Dropping it removes the monitor.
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

/// What a global monitor saw in another app. It carries no key code and no position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watched {
    /// The modifiers held changed; these are held now.
    Modifiers(Modifiers),
    /// A key went down that no hotkey took.
    Key,
    /// A mouse button went down, or the mouse moved with one held.
    Pointer,
}

/// A global monitor for modifiers, keys and the pointer. Dropping it removes it.
pub struct InputMonitor(Retained<AnyObject>);

impl Drop for InputMonitor {
    fn drop(&mut self) {
        // SAFETY: the object is the monitor `addGlobalMonitorForEvents` returned, and
        // it is removed exactly once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

impl std::fmt::Debug for InputMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputMonitor").finish_non_exhaustive()
    }
}

/// Calls `handler` on the main thread for each modifier change, key press, mouse press
/// and drag in another app. Key events arrive only with the Accessibility permission.
/// The events are copies and cannot be changed or swallowed.
#[must_use]
pub fn observe_input(
    _mtm: MainThreadMarker,
    handler: impl Fn(Watched) + 'static,
) -> Option<InputMonitor> {
    let mask = NSEventMask::FlagsChanged
        | NSEventMask::KeyDown
        | NSEventMask::LeftMouseDown
        | NSEventMask::RightMouseDown
        | NSEventMask::OtherMouseDown
        | NSEventMask::LeftMouseDragged;
    let block = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a valid event that lives for the call.
        let event = unsafe { event.as_ref() };
        if let Some(watched) = watched(event) {
            handler(watched);
        }
    });
    // The monitor is installed on the main thread (`_mtm`) and its block runs there,
    // so the non-`Send` handler never leaves its thread.
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block).map(InputMonitor)
}

/// The kinds of event [`observe_input`] reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    Modifiers,
    Key,
    Pointer,
}

/// What an event of `kind` is reported as. Each kind the mask of [`observe_input`]
/// asks for is named; any other is `None`, so a mask that grows reports nothing new
/// until its kinds are named here.
fn seen(kind: NSEventType) -> Option<Seen> {
    if kind == NSEventType::FlagsChanged {
        return Some(Seen::Modifiers);
    }
    if kind == NSEventType::KeyDown {
        return Some(Seen::Key);
    }
    let pointer = [
        NSEventType::LeftMouseDown,
        NSEventType::RightMouseDown,
        NSEventType::OtherMouseDown,
        NSEventType::LeftMouseDragged,
    ];
    pointer.contains(&kind).then_some(Seen::Pointer)
}

/// What `event` is; `None` for an event [`observe_input`] does not report.
fn watched(event: &NSEvent) -> Option<Watched> {
    Some(match seen(event.r#type())? {
        Seen::Modifiers => Watched::Modifiers(modifiers(event.modifierFlags())),
        Seen::Key => Watched::Key,
        Seen::Pointer => Watched::Pointer,
    })
}

/// The modifiers held right now, from the state of the keyboard.
pub fn modifiers_held() -> Modifiers {
    modifiers(NSEvent::modifierFlags_class())
}

/// Whether the left mouse button is held right now, whichever app has the pointer. Can
/// be asked on any thread.
pub fn left_button() -> LeftButton {
    // Bit 0 is the left button.
    if NSEvent::pressedMouseButtons() & 1 == 0 {
        LeftButton::Up
    } else {
        LeftButton::Down
    }
}

/// The four modifiers micwm knows. Caps lock, fn and the keypad flag are left out.
fn modifiers(flags: NSEventModifierFlags) -> Modifiers {
    let pairs = [
        (NSEventModifierFlags::Control, Modifier::Ctrl),
        (NSEventModifierFlags::Option, Modifier::Alt),
        (NSEventModifierFlags::Shift, Modifier::Shift),
        (NSEventModifierFlags::Command, Modifier::Cmd),
    ];
    let mut held = Modifiers::NONE;
    for (flag, modifier) in pairs {
        if flags.contains(flag) {
            held = held.with(modifier);
        }
    }
    held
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
    /// Inside the outline of a rounded rectangle that spans the stroke.
    Outlined,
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

/// One thing in a [`StatusItem`] drawing.
#[derive(Debug, Clone)]
pub enum Mark {
    /// A piece of text.
    Text(Stroke),
    /// A faint vertical line, `width` thick, whose left edge is at `x`.
    Rule { x: f64, width: f64 },
}

/// The opacity of everything that is not a chip with a shape.
const DIMMED_ALPHA: f64 = 0.6;
/// The opacity of a rule.
const RULE_ALPHA: f64 = 0.3;
/// How far a rule stays from the top and the bottom of the drawing.
const RULE_INSET: f64 = 2.0;
/// The corner radius of the filled and the outlined chip.
const CORNER_RADIUS: f64 = 4.0;
/// The thickness of the outline of the outlined chip.
const OUTLINE_WIDTH: f64 = 1.0;

type TextAttributes = NSDictionary<NSAttributedStringKey, AnyObject>;

/// Font and color for a style. The color is only an opacity: the drawing is a template
/// image, which the menu bar tints itself.
fn attributes(style: TextStyle) -> Retained<TextAttributes> {
    // SAFETY: both are immutable AppKit constants.
    let (medium, regular) = unsafe { (NSFontWeightMedium, NSFontWeightRegular) };
    let (font, alpha) = match style {
        TextStyle::CutOut | TextStyle::Outlined => (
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

fn draw(mark: &Mark, height: f64) {
    match mark {
        Mark::Text(stroke) => draw_text(stroke, height),
        Mark::Rule { x, width } => draw_rule(*x, *width, height),
    }
}

fn draw_rule(x: f64, width: f64, height: f64) {
    let rect = NSRect::new(
        NSPoint { x, y: RULE_INSET },
        NSSize {
            width,
            height: (height - 2.0 * RULE_INSET).max(0.0),
        },
    );
    NSColor::blackColor()
        .colorWithAlphaComponent(RULE_ALPHA)
        .set();
    NSBezierPath::fillRect(rect);
}

/// Draws the shape behind a stroke. Returns the graphics context when the text must be
/// cut out of the shape.
fn draw_shape(stroke: &Stroke, height: f64) -> Option<Retained<NSGraphicsContext>> {
    match stroke.style {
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
        TextStyle::Outlined => {
            // The line is centered on the path, so the path lies half a line inside
            // the rectangle the filled chip covers.
            let half = OUTLINE_WIDTH / 2.0;
            let rect = NSRect::new(
                NSPoint {
                    x: stroke.x + half,
                    y: half,
                },
                NSSize {
                    width: (stroke.width - OUTLINE_WIDTH).max(0.0),
                    height: (height - OUTLINE_WIDTH).max(0.0),
                },
            );
            let radius = CORNER_RADIUS - half;
            let path =
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
            path.setLineWidth(OUTLINE_WIDTH);
            NSColor::blackColor().set();
            path.stroke();
            None
        }
        TextStyle::Dimmed | TextStyle::Note => None,
    }
}

fn draw_text(stroke: &Stroke, height: f64) {
    let attributes = attributes(stroke.style);
    let text = NSString::from_str(&stroke.text);
    // SAFETY: as in `text_size`.
    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
    let origin = NSPoint {
        x: stroke.x + (stroke.width - size.width) / 2.0,
        y: (height - size.height) / 2.0,
    };
    let context = draw_shape(stroke, height);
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

/// One line of a [`StatusItem`]'s menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuLine<'a> {
    /// A line that can be chosen; choosing it reports `tag`.
    Item {
        title: &'a str,
        tag: isize,
        checked: bool,
        enabled: bool,
    },
    /// A disabled line of text.
    Label(&'a str),
    /// A thin line between groups.
    Separator,
}

/// The handler of the menu's items: it gets the tag of the item chosen.
type MenuHandler = Rc<dyn Fn(isize)>;

/// The instance variables of [`MenuTarget`].
pub struct MenuIvars {
    handler: RefCell<Option<MenuHandler>>,
}

define_class!(
    /// The target of every item of the status item's menu. It reports the tag of the
    /// item that sent the action.
    // SAFETY: `NSObject` has no subclassing requirements and `MenuTarget` does not
    // implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MicwmStatusMenuTarget"]
    #[ivars = MenuIvars]
    pub struct MenuTarget;

    impl MenuTarget {
        // SAFETY: an action method takes the sender and returns nothing, matching
        // the signature `-(void)selected:(id)sender`.
        #[unsafe(method(selected:))]
        fn selected(&self, sender: Option<&AnyObject>) {
            let Some(item) = sender.and_then(|sender| sender.downcast_ref::<NSMenuItem>()) else {
                return;
            };
            // Cloned out first, so the handler may replace itself or the menu.
            let handler = self.ivars().handler.borrow().clone();
            if let Some(handler) = handler {
                handler(item.tag());
            }
        }
    }
);

impl MenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(MenuIvars {
            handler: RefCell::new(None),
        });
        // SAFETY: `NSObject`'s `init` is the designated initializer and the ivars are
        // set.
        unsafe { msg_send![super(this), init] }
    }
}

/// An item in the menu bar that opens a menu when clicked. Removed from the bar when
/// dropped.
pub struct StatusItem {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    mtm: MainThreadMarker,
    /// Kept alive here: a menu item does not retain its target.
    target: Retained<MenuTarget>,
}

impl StatusItem {
    /// Adds an item with an empty menu to the system menu bar, sized to its content.
    pub fn new(mtm: MainThreadMarker) -> Self {
        // The status bar needs the application object, which `run_app` would otherwise
        // only create later.
        let _app = NSApplication::sharedApplication(mtm);
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let menu = NSMenu::new(mtm);
        // Each item is enabled or disabled as the owner says, not by AppKit's check
        // whether its target responds.
        menu.setAutoenablesItems(false);
        item.setMenu(Some(&menu));
        Self {
            item,
            menu,
            mtm,
            target: MenuTarget::new(mtm),
        }
    }

    /// Calls `handler` with the tag of each menu item the user chooses. A second call
    /// replaces the handler.
    pub fn set_menu_handler(&self, handler: impl Fn(isize) + 'static) {
        *self.target.ivars().handler.borrow_mut() = Some(Rc::new(handler));
    }

    /// Replaces the menu's lines. A menu that is open shows the new lines at once.
    pub fn set_menu(&self, lines: &[MenuLine<'_>]) {
        self.menu.removeAllItems();
        for line in lines {
            let item = match *line {
                MenuLine::Item {
                    title,
                    tag,
                    checked,
                    enabled,
                } => self.menu_item(title, tag, checked, enabled),
                MenuLine::Label(title) => {
                    let item = NSMenuItem::new(self.mtm);
                    item.setTitle(&NSString::from_str(title));
                    item.setEnabled(false);
                    item
                }
                MenuLine::Separator => NSMenuItem::separatorItem(self.mtm),
            };
            self.menu.addItem(&item);
        }
    }

    fn menu_item(
        &self,
        title: &str,
        tag: isize,
        checked: bool,
        enabled: bool,
    ) -> Retained<NSMenuItem> {
        let item = NSMenuItem::new(self.mtm);
        item.setTitle(&NSString::from_str(title));
        item.setTag(tag);
        item.setEnabled(enabled);
        item.setState(if checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        let target: &AnyObject = self.target.as_ref();
        // SAFETY: the target responds to the action selector with the action
        // signature, and `self.target` keeps it alive as long as the item can send to
        // it: `drop` empties the menu before the target is released.
        unsafe {
            item.setTarget(Some(target));
            item.setAction(Some(sel!(selected:)));
        }
        item
    }

    /// Replaces the content with a drawing of the marks. It is a template image, so
    /// the menu bar tints it for its light or dark appearance.
    pub fn set_drawing(&self, width: f64, height: f64, marks: Vec<Mark>) {
        let Some(button) = self.item.button(self.mtm) else {
            return;
        };
        let image = drawing(width, height, marks);
        image.setTemplate(true);
        button.setTitle(&NSString::new());
        button.setImage(Some(&image));
    }
}

/// An image that draws the marks whenever it is rendered.
fn drawing(width: f64, height: f64, marks: Vec<Mark>) -> Retained<NSImage> {
    let handler = RcBlock::new(move |_rect: NSRect| -> Bool {
        for mark in &marks {
            draw(mark, height);
        }
        Bool::YES
    });
    let size = NSSize { width, height };
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &handler)
}

/// The marks rendered to TIFF data, black on transparent, for looking at a drawing
/// without putting it in the menu bar.
pub fn drawing_tiff(width: f64, height: f64, marks: Vec<Mark>) -> Option<Vec<u8>> {
    let data = drawing(width, height, marks).TIFFRepresentation()?;
    Some(data.to_vec())
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        // No item may point at the target once it is released.
        self.menu.removeAllItems();
        self.item.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_kinds_the_monitor_asks_for_are_reported() {
        let cases = [
            (NSEventType::FlagsChanged, Some(Seen::Modifiers)),
            (NSEventType::KeyDown, Some(Seen::Key)),
            (NSEventType::LeftMouseDown, Some(Seen::Pointer)),
            (NSEventType::RightMouseDown, Some(Seen::Pointer)),
            (NSEventType::OtherMouseDown, Some(Seen::Pointer)),
            (NSEventType::LeftMouseDragged, Some(Seen::Pointer)),
            (NSEventType::KeyUp, None),
            (NSEventType::MouseMoved, None),
            (NSEventType::LeftMouseUp, None),
            (NSEventType::RightMouseDragged, None),
            (NSEventType::ScrollWheel, None),
        ];
        for (kind, expected) in cases {
            assert_eq!(seen(kind), expected, "{kind:?}");
        }
    }

    #[test]
    fn caps_lock_and_fn_are_not_modifiers() {
        let flags = NSEventModifierFlags::Option
            | NSEventModifierFlags::CapsLock
            | NSEventModifierFlags::Function;
        assert_eq!(modifiers(flags), Modifiers::NONE.with(Modifier::Alt));
    }

    #[test]
    fn all_four_modifiers_are_read() {
        let flags = NSEventModifierFlags::Control
            | NSEventModifierFlags::Option
            | NSEventModifierFlags::Shift
            | NSEventModifierFlags::Command;
        assert_eq!(modifiers(flags).to_vec(), Modifier::ALL.to_vec());
    }

    #[test]
    fn no_flags_are_no_modifiers() {
        assert_eq!(modifiers(NSEventModifierFlags::empty()), Modifiers::NONE);
    }
}
