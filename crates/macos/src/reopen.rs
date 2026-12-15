//! Opening micwm.app again while the daemon runs.
//!
//! The daemon is micwm.app itself, so a double click on the app in the Finder does not
//! start a second copy: macOS sends the running one a reopen event instead. The
//! application delegate set here turns that event into a call.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};

/// What runs on a reopen.
type Handler = Rc<dyn Fn()>;

/// The instance variables of [`ReopenDelegate`].
pub struct ReopenIvars {
    handler: RefCell<Option<Handler>>,
}

define_class!(
    /// The application delegate: it answers only the reopen event.
    // SAFETY: `NSObject` has no subclassing requirements and `ReopenDelegate` does not
    // implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MicwmReopenDelegate"]
    #[ivars = ReopenIvars]
    struct ReopenDelegate;

    unsafe impl NSObjectProtocol for ReopenDelegate {}

    unsafe impl NSApplicationDelegate for ReopenDelegate {
        // SAFETY: the signature matches
        // `-(BOOL)applicationShouldHandleReopen:(NSApplication *)app hasVisibleWindows:(BOOL)flag`.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            // Cloned out first, so the handler may replace itself.
            let handler = self.ivars().handler.borrow().clone();
            if let Some(handler) = handler {
                handler();
            }
            false
        }
    }
);

/// Calls a handler each time micwm.app is opened again while running. The delegate
/// stays set while this value lives; the application does not retain its delegate.
pub struct ReopenWatch {
    delegate: Retained<ReopenDelegate>,
    mtm: MainThreadMarker,
}

impl ReopenWatch {
    /// Sets the application delegate that calls `handler` on a reopen; `None` off the
    /// main thread.
    #[must_use]
    pub fn new(handler: impl Fn() + 'static) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let this = ReopenDelegate::alloc(mtm).set_ivars(ReopenIvars {
            handler: RefCell::new(Some(Rc::new(handler))),
        });
        // SAFETY: `NSObject`'s `init` is the designated initializer and the ivars are
        // set.
        let delegate: Retained<ReopenDelegate> = unsafe { msg_send![super(this), init] };
        let app = NSApplication::sharedApplication(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        Some(Self { delegate, mtm })
    }
}

impl Drop for ReopenWatch {
    fn drop(&mut self) {
        let app = NSApplication::sharedApplication(self.mtm);
        let ours = app.delegate().is_some_and(|current| {
            let current = Retained::as_ptr(&current).cast::<NSObject>();
            let delegate = Retained::as_ptr(&self.delegate).cast::<NSObject>();
            std::ptr::eq(current, delegate)
        });
        if ours {
            app.setDelegate(None);
        }
    }
}
