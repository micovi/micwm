//! Global hotkeys.
//!
//! [`Hotkeys`] registers chords with Carbon. The bookkeeping lives in [`HotkeySet`],
//! which is generic over a [`Registrar`] so it can be tested without touching the
//! system.

use std::marker::PhantomData;

use micwm_core::KeyChord;

use crate::error::{HotkeyError, RejectedChord};
use crate::ffi::{appkit, carbon};
use crate::keycode::carbon_chord;

/// Something that can register and unregister system hotkeys.
pub trait Registrar {
    /// What identifies one registration.
    type Handle;

    /// Registers a keycode with a Carbon modifier mask under an ID.
    ///
    /// # Errors
    ///
    /// The status code of the system call.
    fn register(&mut self, key_code: u32, modifiers: u32, id: u32) -> Result<Self::Handle, i32>;

    /// Removes one registration.
    fn unregister(&mut self, handle: Self::Handle);
}

/// The set of registered hotkeys. Setting a new set removes the previous one.
pub struct HotkeySet<R: Registrar> {
    registrar: R,
    active: Vec<R::Handle>,
}

impl<R: Registrar> HotkeySet<R> {
    /// An empty set.
    pub const fn new(registrar: R) -> Self {
        Self {
            registrar,
            active: Vec::new(),
        }
    }

    /// Replaces the registered set. Every chord that can be registered is, even when
    /// others fail.
    ///
    /// # Errors
    ///
    /// [`HotkeyError::Rejected`] with the chords that were not registered.
    pub fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), HotkeyError> {
        self.clear();
        let mut rejected = Vec::new();
        for (chord, id) in bindings {
            match self.register(chord, *id) {
                Ok(handle) => self.active.push(handle),
                Err(status) => rejected.push(RejectedChord {
                    chord: chord.clone(),
                    id: *id,
                    status,
                }),
            }
        }
        if rejected.is_empty() {
            Ok(())
        } else {
            Err(HotkeyError::Rejected(rejected))
        }
    }

    fn register(&mut self, chord: &KeyChord, id: u32) -> Result<R::Handle, i32> {
        let (key_code, modifiers) = carbon_chord(chord).ok_or(0)?;
        self.registrar.register(key_code, modifiers, id)
    }

    /// Removes every registration.
    pub fn clear(&mut self) {
        for handle in self.active.drain(..) {
            self.registrar.unregister(handle);
        }
    }

    /// The number of registered hotkeys.
    pub const fn len(&self) -> usize {
        self.active.len()
    }

    /// Whether nothing is registered.
    pub const fn is_empty(&self) -> bool {
        self.active.is_empty()
    }
}

/// Registers with Carbon.
struct Carbon;

impl Registrar for Carbon {
    type Handle = carbon::HotKey;

    fn register(&mut self, key_code: u32, modifiers: u32, id: u32) -> Result<Self::Handle, i32> {
        carbon::register(key_code, modifiers, id)
    }

    fn unregister(&mut self, handle: Self::Handle) {
        carbon::unregister(handle);
    }
}

/// System-wide hotkeys through Carbon `RegisterEventHotKey`.
///
/// Create it on the main thread and keep it there (it is not `Send`). Presses are
/// delivered to the callback on the main thread while [`MainLoop::run`] runs. Dropping
/// it unregisters everything.
///
/// [`MainLoop::run`]: crate::MainLoop::run
pub struct Hotkeys {
    set: HotkeySet<Carbon>,
    _handler: carbon::Handler,
    _not_send: PhantomData<*const ()>,
}

impl Hotkeys {
    /// Installs the event handler. `on_press` gets the ID given to [`Hotkeys::set`] for
    /// the pressed chord. Nothing is registered yet.
    ///
    /// # Errors
    ///
    /// [`HotkeyError::NotMainThread`] off the main thread; [`HotkeyError::Handler`]
    /// when the handler cannot be installed.
    pub fn new(on_press: impl Fn(u32) + 'static) -> Result<Self, HotkeyError> {
        if appkit::main_thread().is_none() {
            return Err(HotkeyError::NotMainThread);
        }
        let handler = carbon::Handler::install(on_press).map_err(HotkeyError::Handler)?;
        Ok(Self {
            set: HotkeySet::new(Carbon),
            _handler: handler,
            _not_send: PhantomData,
        })
    }

    /// Replaces the registered hotkeys with `bindings`, pairs of a chord and the ID to
    /// report when it is pressed.
    ///
    /// # Errors
    ///
    /// [`HotkeyError::Rejected`] with the chords the system refused (usually because
    /// another app holds them). The rest are registered.
    pub fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), HotkeyError> {
        self.set.set(bindings)
    }

    /// Unregisters every hotkey.
    pub fn clear(&mut self) {
        self.set.clear();
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.set.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records calls; refuses the keycodes listed in `taken`.
    #[derive(Default)]
    struct Fake {
        next: u32,
        live: Vec<(u32, u32, u32, u32)>,
        taken: Vec<u32>,
        log: Vec<String>,
    }

    impl Registrar for &mut Fake {
        type Handle = u32;

        fn register(&mut self, key_code: u32, modifiers: u32, id: u32) -> Result<u32, i32> {
            if self.taken.contains(&key_code) {
                return Err(-9878);
            }
            self.next += 1;
            self.live.push((self.next, key_code, modifiers, id));
            self.log.push(format!("+{id}"));
            Ok(self.next)
        }

        fn unregister(&mut self, handle: u32) {
            let position = self.live.iter().position(|entry| entry.0 == handle);
            let (_, _, _, id) = self.live.remove(position.unwrap());
            self.log.push(format!("-{id}"));
        }
    }

    fn bindings(chords: &[(&str, u32)]) -> Vec<(KeyChord, u32)> {
        chords
            .iter()
            .map(|(text, id)| (text.parse().unwrap(), *id))
            .collect()
    }

    #[test]
    fn set_registers_keycode_modifiers_and_id() {
        let mut fake = Fake::default();
        let mut set = HotkeySet::new(&mut fake);
        set.set(&bindings(&[("alt-h", 1), ("alt-shift-1", 2)]))
            .unwrap();
        assert_eq!(set.len(), 2);
        drop(set);
        assert_eq!(fake.live, vec![(1, 4, 0x800, 1), (2, 18, 0xA00, 2)]);
    }

    #[test]
    fn a_new_set_replaces_the_old_one() {
        let mut fake = Fake::default();
        let mut set = HotkeySet::new(&mut fake);
        set.set(&bindings(&[("alt-h", 1), ("alt-l", 2)])).unwrap();
        set.set(&bindings(&[("escape", 7)])).unwrap();
        assert_eq!(set.len(), 1);
        drop(set);
        assert_eq!(fake.log, vec!["+1", "+2", "-1", "-2", "+7"]);
        assert_eq!(fake.live, vec![(3, 53, 0, 7)]);
    }

    #[test]
    fn a_refused_chord_is_reported_and_the_rest_are_registered() {
        let mut fake = Fake {
            taken: vec![49],
            ..Fake::default()
        };
        let mut set = HotkeySet::new(&mut fake);
        let error = set
            .set(&bindings(&[("alt-h", 1), ("cmd-space", 2), ("alt-l", 3)]))
            .unwrap_err();
        let HotkeyError::Rejected(rejected) = &error else {
            panic!("{error:?}");
        };
        assert_eq!(rejected.len(), 1);
        assert_eq!(rejected[0].chord.to_string(), "cmd-space");
        assert_eq!((rejected[0].id, rejected[0].status), (2, -9878));
        assert_eq!(error.to_string(), "1 hotkeys could not be registered");
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn clear_unregisters_everything() {
        let mut fake = Fake::default();
        let mut set = HotkeySet::new(&mut fake);
        set.set(&bindings(&[("alt-h", 1)])).unwrap();
        set.clear();
        assert!(set.is_empty());
        set.set(&[]).unwrap();
        drop(set);
        assert!(fake.live.is_empty());
    }
}
