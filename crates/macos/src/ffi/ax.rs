//! Safe wrappers over the Accessibility C API (`AXUIElement`, `AXObserver`, `AXValue`).
//!
//! Every call that messages another process returns an [`AxResult`]: ok, failed, or
//! timed out. Elements must be used on the thread of their app; nothing here is `Send`.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_application_services::{
    AXError as RawAxError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXObserver,
    AXUIElement, AXValue, AXValueType, kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFRetained, CFRunLoop, CFRunLoopSource, CFString, CFType,
    CGPoint, CGSize, kCFRunLoopDefaultMode,
};

use crate::ax_error::{AX_FAILURE, AX_SUCCESS, AxError, AxFailure, AxResult};
use crate::ax_error::{ax_check, ax_present, ax_registered};
use crate::failures::{self, AxCall, Fault};

/// Remembers how the call that just ended went, so a failure can later be explained by
/// [`failures::fault_of`]. Returns the code.
fn traced(call: AxCall, name: &'static str, code: i32) -> i32 {
    let fault = (code != AX_SUCCESS).then_some(Fault { call, name, code });
    failures::trace(fault);
    code
}

unsafe extern "C" {
    /// The one private symbol micwm uses: the `CGWindowID` behind a window element.
    fn _AXUIElementGetWindow(element: &AXUIElement, window: *mut u32) -> RawAxError;
}

/// Whether this process may use the Accessibility API. Never prompts.
#[must_use]
pub fn is_trusted() -> bool {
    // SAFETY: the function takes no arguments and only reads the trust database.
    unsafe { AXIsProcessTrusted() }
}

/// Like [`is_trusted`], and shows the system prompt when the answer is no.
#[must_use]
pub fn request_trust() -> bool {
    // SAFETY: the static is a valid CFString for the life of the process.
    let key: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
    let options = CFDictionary::<CFString, CFBoolean>::from_slices(&[key], &[CFBoolean::new(true)]);
    // SAFETY: the dictionary holds the one documented key with a CFBoolean value.
    unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) }
}

/// Sets how long every Accessibility call of this process waits for an answer, on
/// whichever element it is made.
///
/// `AXUIElementSetMessagingTimeout` on an app element covers that one element object
/// only: window elements, buttons, and observer registrations would keep the system
/// default of several seconds per call. Only the system-wide element sets the timeout
/// for the whole process. The call stores a value locally; it messages no app.
///
/// # Errors
///
/// The Accessibility error of the call.
pub fn set_global_timeout(seconds: f32) -> AxResult<()> {
    // SAFETY: the function takes no arguments and returns an element the caller owns.
    let system_wide = unsafe { AXUIElement::new_system_wide() };
    // SAFETY: the element is valid; the call only stores the value in this process.
    let code = unsafe { system_wide.set_messaging_timeout(seconds) }.0;
    ax_check(traced(AxCall::SetTimeout, "", code))
}

/// A retained `AXUIElementRef`.
#[derive(Clone)]
pub struct Element(CFRetained<AXUIElement>);

impl Element {
    /// The top-level element of an app.
    #[must_use]
    pub fn application(pid: i32) -> Self {
        // SAFETY: any pid is accepted; calls on an element of a dead pid return errors.
        Self(unsafe { AXUIElement::new_application(pid) })
    }

    /// Sets how long calls on this very element object wait for an answer. Other
    /// elements of the same app, its windows included, keep the process-wide timeout
    /// of [`set_global_timeout`].
    ///
    /// # Errors
    ///
    /// The Accessibility error of the call.
    pub fn set_timeout(&self, seconds: f32) -> AxResult<()> {
        // SAFETY: the element is valid; the call only stores the value locally.
        let code = unsafe { self.0.set_messaging_timeout(seconds) }.0;
        ax_check(traced(AxCall::SetTimeout, "", code))
    }

    fn copy(&self, attribute: &'static str) -> AxResult<Option<CFRetained<CFType>>> {
        let name = CFString::from_static_str(attribute);
        let mut value: *const CFType = ptr::null();
        // SAFETY: `value` is a valid place for the out pointer for the whole call.
        let code = unsafe {
            self.0
                .copy_attribute_value(&name, NonNull::from(&mut value))
        };
        if !ax_present(traced(AxCall::Read, attribute, code.0))? {
            return Ok(None);
        }
        // SAFETY: on success the function stored an object the caller owns (the Copy
        // rule), so adopting the +1 reference is correct. Null is handled by `map`.
        Ok(NonNull::new(value.cast_mut()).map(|value| unsafe { CFRetained::from_raw(value) }))
    }

    /// A string attribute. `None` when absent or not a string.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn string(&self, attribute: &'static str) -> AxResult<Option<String>> {
        let Some(value) = self.copy(attribute)? else {
            return Ok(None);
        };
        Ok(value.downcast_ref::<CFString>().map(ToString::to_string))
    }

    /// A boolean attribute. `None` when absent or not a boolean.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn boolean(&self, attribute: &'static str) -> AxResult<Option<bool>> {
        let Some(value) = self.copy(attribute)? else {
            return Ok(None);
        };
        Ok(value.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool))
    }

    /// An element attribute, such as a title bar button. `None` when absent.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn element(&self, attribute: &'static str) -> AxResult<Option<Self>> {
        let Some(value) = self.copy(attribute)? else {
            return Ok(None);
        };
        Ok(value.downcast::<AXUIElement>().ok().map(Self))
    }

    /// An attribute holding a list of elements, such as `AXWindows`. Empty when absent.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn elements(&self, attribute: &'static str) -> AxResult<Vec<Self>> {
        let Some(value) = self.copy(attribute)? else {
            return Ok(Vec::new());
        };
        let Ok(array) = value.downcast::<CFArray>() else {
            return Ok(Vec::new());
        };
        // SAFETY: a CFArray handed out by the Accessibility API holds CF objects; each
        // one is type-checked by `downcast` below before use.
        let array: CFRetained<CFArray<CFType>> = unsafe { CFRetained::cast_unchecked(array) };
        let mut elements = Vec::with_capacity(array.len());
        for item in array.iter() {
            if let Ok(element) = item.downcast::<AXUIElement>() {
                elements.push(Self(element));
            }
        }
        Ok(elements)
    }

    fn value(&self, attribute: &'static str) -> AxResult<Option<CFRetained<AXValue>>> {
        let Some(value) = self.copy(attribute)? else {
            return Ok(None);
        };
        Ok(value.downcast::<AXValue>().ok())
    }

    /// A `CGPoint` attribute as `(x, y)`.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn point(&self, attribute: &'static str) -> AxResult<Option<(f64, f64)>> {
        let Some(value) = self.value(attribute)? else {
            return Ok(None);
        };
        let mut point = CGPoint { x: 0.0, y: 0.0 };
        // SAFETY: the out pointer refers to a CGPoint, the type that is asked for; the
        // function writes nothing when the value has another type.
        let ok = unsafe { value.value(AXValueType::CGPoint, NonNull::from(&mut point).cast()) };
        Ok(ok.then_some((point.x, point.y)))
    }

    /// A `CGSize` attribute as `(width, height)`.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn size(&self, attribute: &'static str) -> AxResult<Option<(f64, f64)>> {
        let Some(value) = self.value(attribute)? else {
            return Ok(None);
        };
        let mut size = CGSize {
            width: 0.0,
            height: 0.0,
        };
        // SAFETY: the out pointer refers to a CGSize, the type that is asked for.
        let ok = unsafe { value.value(AXValueType::CGSize, NonNull::from(&mut size).cast()) };
        Ok(ok.then_some((size.width, size.height)))
    }

    fn set(&self, attribute: &'static str, value: &CFType) -> AxResult<()> {
        let name = CFString::from_static_str(attribute);
        // SAFETY: both arguments are valid CF objects for the duration of the call.
        let code = unsafe { self.0.set_attribute_value(&name, value) }.0;
        ax_check(traced(AxCall::Write, attribute, code))
    }

    /// Sets a boolean attribute.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn set_boolean(&self, attribute: &'static str, value: bool) -> AxResult<()> {
        self.set(attribute, CFBoolean::new(value))
    }

    /// Sets a `CGPoint` attribute.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn set_point(&self, attribute: &'static str, x: f64, y: f64) -> AxResult<()> {
        let mut point = CGPoint { x, y };
        // SAFETY: the pointer refers to a CGPoint, matching the declared type; the
        // value is copied before the call returns.
        let value = unsafe { AXValue::new(AXValueType::CGPoint, NonNull::from(&mut point).cast()) };
        let value = value.ok_or(AxError::Failed(AxFailure::Other(AX_FAILURE)))?;
        self.set(attribute, &value)
    }

    /// Sets a `CGSize` attribute.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn set_size(&self, attribute: &'static str, width: f64, height: f64) -> AxResult<()> {
        let mut size = CGSize { width, height };
        // SAFETY: the pointer refers to a CGSize, matching the declared type.
        let value = unsafe { AXValue::new(AXValueType::CGSize, NonNull::from(&mut size).cast()) };
        let value = value.ok_or(AxError::Failed(AxFailure::Other(AX_FAILURE)))?;
        self.set(attribute, &value)
    }

    /// Performs an action such as `AXRaise` or `AXPress`.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn perform(&self, action: &'static str) -> AxResult<()> {
        let name = CFString::from_static_str(action);
        // SAFETY: both arguments are valid CF objects for the duration of the call.
        let code = unsafe { self.0.perform_action(&name) }.0;
        ax_check(traced(AxCall::Action, action, code))
    }

    /// The `CGWindowID` of a window element.
    ///
    /// # Errors
    ///
    /// A failure when the element is not a window or no longer exists.
    pub fn window_id(&self) -> AxResult<u32> {
        let mut id: u32 = 0;
        // SAFETY: the element is valid and `id` is a valid out pointer. The symbol is
        // private but has kept this signature since macOS 10.10.
        let code = unsafe { _AXUIElementGetWindow(&self.0, &raw mut id) };
        ax_check(traced(AxCall::WindowId, "", code.0))?;
        if id == 0 {
            // Answered, but with no window: explained like a failed call.
            return Err(AxError::Failed(AxFailure::Other(traced(
                AxCall::WindowId,
                "",
                AX_FAILURE,
            ))));
        }
        Ok(id)
    }
}

/// A notification delivered by an [`Observer`], queued until [`take_events`].
pub struct ObserverEvent {
    /// The notification name, such as `AXWindowCreated`.
    pub notification: String,
    /// The value given to [`Observer::add`] for this registration.
    pub refcon: usize,
    /// The element the notification is about.
    pub element: Element,
}

thread_local! {
    /// Notifications received on this thread and not yet taken.
    static EVENTS: RefCell<Vec<ObserverEvent>> = const { RefCell::new(Vec::new()) };
}

/// Takes the notifications that observers on this thread received while its run loop
/// ran. Handling them outside the callback keeps Accessibility calls out of it.
#[must_use]
pub fn take_events() -> Vec<ObserverEvent> {
    EVENTS.with(RefCell::take)
}

unsafe extern "C-unwind" fn observer_callback(
    _observer: NonNull<AXObserver>,
    element: NonNull<AXUIElement>,
    notification: NonNull<CFString>,
    refcon: *mut c_void,
) {
    // SAFETY: the system passes valid objects that live for the duration of the call;
    // retaining the element keeps it alive after the callback returns.
    let (element, notification) = unsafe {
        (
            CFRetained::retain(element),
            notification.as_ref().to_string(),
        )
    };
    let event = ObserverEvent {
        notification,
        // The refcon is never dereferenced: it carries a window ID as an integer.
        refcon: refcon.addr(),
        element: Element(element),
    };
    EVENTS.with(|events| {
        if let Ok(mut events) = events.try_borrow_mut() {
            events.push(event);
        }
    });
}

/// An `AXObserver` for one app, scheduled on the run loop of the thread that made it.
pub struct Observer {
    raw: CFRetained<AXObserver>,
    source: CFRetained<CFRunLoopSource>,
}

impl Observer {
    /// Creates an observer for an app and adds it to the current thread's run loop.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn new(pid: i32) -> AxResult<Self> {
        let mut raw: *mut AXObserver = ptr::null_mut();
        // SAFETY: the callback has the required signature and never unwinds into C
        // with borrowed state; `raw` is a valid out pointer.
        let code =
            unsafe { AXObserver::create(pid, Some(observer_callback), NonNull::from(&mut raw)) };
        ax_check(traced(AxCall::CreateObserver, "", code.0))?;
        let raw = NonNull::new(raw).ok_or(AxError::Failed(AxFailure::Other(AX_FAILURE)))?;
        // SAFETY: on success the function stored an observer the caller owns.
        let raw = unsafe { CFRetained::from_raw(raw) };
        // SAFETY: the observer is valid.
        let source = unsafe { raw.run_loop_source() };
        if let Some(run_loop) = CFRunLoop::current() {
            // SAFETY: the static is a valid mode name for the life of the process.
            run_loop.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
        }
        Ok(Self { raw, source })
    }

    /// Asks for a notification about an element. `refcon` comes back in the event.
    /// Asking twice is not an error. Returns `false` when the element answered that it
    /// does not send this notification.
    ///
    /// # Errors
    ///
    /// A failure or a timeout of the call.
    pub fn add(
        &self,
        element: &Element,
        notification: &'static str,
        refcon: usize,
    ) -> AxResult<bool> {
        let name = CFString::from_static_str(notification);
        // SAFETY: the objects are valid; the refcon is an integer that the callback
        // never dereferences.
        let code = unsafe {
            self.raw
                .add_notification(&element.0, &name, ptr::without_provenance_mut(refcon))
        };
        ax_registered(traced(AxCall::Observe, notification, code.0))
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // Invalidating removes the source from every run loop it was added to.
        self.source.invalidate();
    }
}
