//! Global hotkeys through Carbon's `RegisterEventHotKey`, declared by hand.
//!
//! This API needs no Accessibility or Input Monitoring permission. Events arrive on the
//! main thread while the application event loop runs.

use std::ffi::{c_ulong, c_void};
use std::ptr::{self, NonNull};

/// `'keyb'`: `kEventClassKeyboard`.
const EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
/// `kEventHotKeyPressed`.
const EVENT_HOT_KEY_PRESSED: u32 = 5;
/// `'----'`: `kEventParamDirectObject`.
const PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
/// `'hkid'`: `typeEventHotKeyID`.
const TYPE_EVENT_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
/// The signature that marks hotkeys registered by micwm.
const SIGNATURE: u32 = u32::from_be_bytes(*b"micw");
/// `noErr`.
const NO_ERR: i32 = 0;
/// `eventNotHandledErr`.
const EVENT_NOT_HANDLED: i32 = -9874;

/// `EventHotKeyID`.
#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

/// `EventTypeSpec`.
#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

/// `EventHandlerProcPtr`.
type EventHandlerProc = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        out_ref: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> i32;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: EventHandlerProc,
        num_types: c_ulong,
        list: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut *mut c_void,
    ) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
    fn GetEventParameter(
        event: *mut c_void,
        name: u32,
        param_type: u32,
        actual_type: *mut u32,
        buffer_size: c_ulong,
        actual_size: *mut c_ulong,
        data: *mut c_void,
    ) -> i32;
}

/// A registered hotkey (`EventHotKeyRef`).
pub struct HotKey(NonNull<c_void>);

/// Registers a system-wide hotkey. Presses reach the installed [`Handler`] with `id`.
///
/// # Errors
///
/// The `OSStatus` of the call, for example -9878 when the chord is already taken.
pub fn register(key_code: u32, modifiers: u32, id: u32) -> Result<HotKey, i32> {
    let hot_key_id = EventHotKeyId {
        signature: SIGNATURE,
        id,
    };
    let mut out: *mut c_void = ptr::null_mut();
    // SAFETY: the target comes from the system, the ID is passed by value, and `out` is
    // a valid out pointer.
    let status = unsafe {
        RegisterEventHotKey(
            key_code,
            modifiers,
            hot_key_id,
            GetApplicationEventTarget(),
            0,
            &raw mut out,
        )
    };
    if status != NO_ERR {
        return Err(status);
    }
    NonNull::new(out).map(HotKey).ok_or(status)
}

/// Removes a hotkey.
#[expect(
    clippy::needless_pass_by_value,
    reason = "consuming the handle makes a second unregister impossible"
)]
pub fn unregister(hot_key: HotKey) {
    // SAFETY: the reference came from `RegisterEventHotKey` and, being moved in here,
    // is unregistered exactly once.
    unsafe { UnregisterEventHotKey(hot_key.0.as_ptr()) };
}

type Callback = Box<dyn Fn(u32)>;

/// The installed hotkey event handler. Removing it happens on drop.
pub struct Handler {
    raw: NonNull<c_void>,
    callback: NonNull<Callback>,
}

impl Handler {
    /// Installs a handler that calls `on_press` with the ID of each pressed hotkey, on
    /// the main thread.
    ///
    /// # Errors
    ///
    /// The `OSStatus` of the call.
    pub fn install(on_press: impl Fn(u32) + 'static) -> Result<Self, i32> {
        let boxed: Box<Callback> = Box::new(Box::new(on_press));
        let callback = NonNull::from(Box::leak(boxed));
        let spec = EventTypeSpec {
            event_class: EVENT_CLASS_KEYBOARD,
            event_kind: EVENT_HOT_KEY_PRESSED,
        };
        let mut out: *mut c_void = ptr::null_mut();
        // SAFETY: the handler has the required signature; the spec list has one entry
        // and is copied by the call; the user data stays valid until `drop` removes the
        // handler.
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                hot_key_pressed,
                1,
                &raw const spec,
                callback.as_ptr().cast(),
                &raw mut out,
            )
        };
        let Some(raw) = NonNull::new(out).filter(|_| status == NO_ERR) else {
            // SAFETY: the handler was not installed, so nothing else holds the pointer
            // that `Box::leak` produced above.
            drop(unsafe { Box::from_raw(callback.as_ptr()) });
            return Err(status);
        };
        Ok(Self { raw, callback })
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        // SAFETY: the reference came from `InstallEventHandler`. Once the handler is
        // removed the system no longer uses the callback pointer, which came from
        // `Box::leak` in `install`, so the box can be rebuilt and freed.
        unsafe {
            RemoveEventHandler(self.raw.as_ptr());
            drop(Box::from_raw(self.callback.as_ptr()));
        }
    }
}

unsafe extern "C" fn hot_key_pressed(
    _call_ref: *mut c_void,
    event: *mut c_void,
    user_data: *mut c_void,
) -> i32 {
    let mut id = EventHotKeyId {
        signature: 0,
        id: 0,
    };
    // SAFETY: `event` is the event being handled; the buffer is an EventHotKeyID of
    // exactly the size passed, which is the type that is asked for.
    let status = unsafe {
        GetEventParameter(
            event,
            PARAM_DIRECT_OBJECT,
            TYPE_EVENT_HOT_KEY_ID,
            ptr::null_mut(),
            size_of::<EventHotKeyId>() as c_ulong,
            ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status != NO_ERR || id.signature != SIGNATURE {
        return EVENT_NOT_HANDLED;
    }
    // SAFETY: the user data is the callback pointer given to `InstallEventHandler`,
    // alive until the handler is removed. Handlers run on the main thread only.
    let callback = unsafe { user_data.cast::<Callback>().as_ref() };
    if let Some(callback) = callback {
        callback(id.id);
    }
    NO_ERR
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layouts of `CarbonEvents.h` and `CarbonEventsCore.h`: two 32-bit fields
    /// each. `EventHotKeyID` is passed by value, so its size decides the registers.
    #[test]
    fn structs_have_the_layout_of_the_headers() {
        assert_eq!(size_of::<EventHotKeyId>(), 8);
        assert_eq!(align_of::<EventHotKeyId>(), 4);
        assert_eq!(std::mem::offset_of!(EventHotKeyId, id), 4);
        assert_eq!(size_of::<EventTypeSpec>(), 8);
        assert_eq!(std::mem::offset_of!(EventTypeSpec, event_kind), 4);
        // `ItemCount` and `ByteCount` are `unsigned long`; handles are pointers.
        assert_eq!(size_of::<c_ulong>(), 8);
        assert_eq!(size_of::<HotKey>(), size_of::<*mut c_void>());
    }

    /// Four-character codes are big-endian: `'keyb'` is 0x6B657962.
    #[test]
    fn constants_have_the_values_of_the_headers() {
        let codes = [
            (EVENT_CLASS_KEYBOARD, 0x6B65_7962_u32),
            (PARAM_DIRECT_OBJECT, 0x2D2D_2D2D),
            (TYPE_EVENT_HOT_KEY_ID, 0x686B_6964),
            (SIGNATURE, 0x6D69_6377),
            (EVENT_HOT_KEY_PRESSED, 5),
        ];
        for (constant, expected) in codes {
            assert_eq!(constant, expected);
        }
        assert_eq!((NO_ERR, EVENT_NOT_HANDLED), (0, -9874));
    }
}
