//! `AppKit` and Foundation: running apps, screens, notifications, and the app run loop.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
    NSApplicationDidChangeScreenParametersNotification, NSEvent, NSEventMask, NSEventModifierFlags,
    NSEventType, NSRunningApplication, NSScreen, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength, NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification,
    NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
    NSWorkspaceDidWakeNotification,
};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
    NSPoint, NSString,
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

/// A text item in the menu bar. Removed from the bar when dropped.
pub struct StatusItem {
    item: Retained<NSStatusItem>,
    mtm: MainThreadMarker,
}

impl StatusItem {
    /// Adds an empty item to the system menu bar, sized to its text.
    pub fn new(mtm: MainThreadMarker) -> Self {
        // The status bar needs the application object, which `run_app` would otherwise
        // only create later.
        let _app = NSApplication::sharedApplication(mtm);
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        Self { item, mtm }
    }

    /// Replaces the text.
    pub fn set_title(&self, title: &str) {
        if let Some(button) = self.item.button(self.mtm) {
            button.setTitle(&NSString::from_str(title));
        }
    }
}

impl Drop for StatusItem {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
