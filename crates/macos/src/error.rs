//! Errors of the backend itself, as opposed to errors of one platform call.

use micwm_core::KeyChord;

/// Why the backend or the main loop could not be set up.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The call must happen on the main thread.
    #[error("must be called on the main thread")]
    NotMainThread,
    /// A second main loop was requested.
    #[error("the main loop already exists")]
    AlreadyRunning,
    /// The run loop source could not be created.
    #[error("the run loop source could not be created")]
    RunLoop,
}

/// A chord that could not be registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedChord {
    /// The chord.
    pub chord: KeyChord,
    /// The ID it was to be registered with.
    pub id: u32,
    /// The `OSStatus` of `RegisterEventHotKey`; -9878 means the chord is taken. 0 when
    /// the key has no keycode.
    pub status: i32,
}

/// Why hotkeys could not be set up or registered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    /// The call must happen on the main thread.
    #[error("must be called on the main thread")]
    NotMainThread,
    /// The event handler could not be installed; carries the `OSStatus`.
    #[error("the hotkey event handler could not be installed (status {0})")]
    Handler(i32),
    /// Some chords were not registered. The others are active.
    #[error("{} hotkeys could not be registered", .0.len())]
    Rejected(Vec<RejectedChord>),
}
