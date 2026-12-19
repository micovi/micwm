//! The window, its appearance, closing, fading pages, and rendering it.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType,
    NSBitmapImageFileType, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowDidBecomeKeyNotification,
    NSWindowStyleMask, NSWindowTitleVisibility, NSWindowWillCloseNotification,
};
use objc2_foundation::{NSDictionary, NSNotification, NSNotificationCenter, NSNotificationName};

use super::ns_rect;
use crate::onboarding::art::Box2;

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

/// What tells an observer of a window apart, to end the observing with.
type Token = Retained<ProtocolObject<dyn NSObjectProtocol>>;

/// Calls `call` each time `window` posts the notification `name`.
fn observe(window: &NSWindow, name: &NSNotificationName, call: impl Fn() + 'static) -> Token {
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| call());
    let object: &AnyObject = window.as_ref();
    // SAFETY: the object is the window the notification is about, and the block has
    // the signature the method needs. With a nil queue the block runs on the posting
    // thread; `NSWindow` posts its notifications on the main thread, where windows
    // live, so the non-`Send` closure never leaves the main thread.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            Some(object),
            None,
            &block,
        )
    }
}

fn unobserve(token: &Token) {
    let token: &AnyObject = token.as_ref();
    // SAFETY: the token is the observer `addObserverForName:` returned.
    unsafe { NSNotificationCenter::defaultCenter().removeObserver(token) };
}

/// Watches a window closing. The watch ends when dropped.
pub struct CloseWatch {
    token: Token,
}

impl CloseWatch {
    /// Calls `closed` when `window` is about to close.
    pub fn new(_mtm: MainThreadMarker, window: &NSWindow, closed: impl Fn() + 'static) -> Self {
        // SAFETY: the name is an immutable AppKit constant.
        let name = unsafe { NSWindowWillCloseNotification };
        Self {
            token: observe(window, name, closed),
        }
    }
}

impl Drop for CloseWatch {
    fn drop(&mut self) {
        unobserve(&self.token);
    }
}

/// Watches a window taking the keyboard. The watch ends when dropped.
pub struct KeyWatch {
    token: Token,
}

impl KeyWatch {
    /// Calls `became_key` each time `window` becomes the key window: when it is
    /// opened, and when the user comes back to it from another window or app.
    pub fn new(_mtm: MainThreadMarker, window: &NSWindow, became_key: impl Fn() + 'static) -> Self {
        // SAFETY: the name is an immutable AppKit constant.
        let name = unsafe { NSWindowDidBecomeKeyNotification };
        Self {
            token: observe(window, name, became_key),
        }
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        unobserve(&self.token);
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
