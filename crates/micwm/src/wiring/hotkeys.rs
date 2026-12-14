//! Carbon hotkeys as the daemon's [`HotkeySink`], and the sink that registers nothing.

use std::fmt::Write;

use micwm_core::KeyChord;
use micwm_macos::{HotkeyError, Hotkeys, RejectedChord};

use crate::log;
use crate::queue::DaemonSender;
use crate::seams::HotkeySink;

/// `RegisterEventHotKey` answers this when another app holds the chord.
const STATUS_TAKEN: i32 = -9878;

/// Registers the active mode's bindings with the system. Lives on the main thread, in
/// the daemon, and unregisters everything when dropped.
pub struct CarbonSink {
    hotkeys: Hotkeys,
}

impl CarbonSink {
    /// Installs the hotkey handler. Presses go onto the daemon's queue.
    ///
    /// # Errors
    ///
    /// When called off the main thread or the handler cannot be installed.
    pub fn new(presses: DaemonSender) -> Result<Self, HotkeyError> {
        let hotkeys = Hotkeys::new(move |id| {
            // A press for a daemon that is gone has nowhere to go.
            let _ = presses.hotkey(id);
        })?;
        Ok(Self { hotkeys })
    }
}

impl HotkeySink for CarbonSink {
    /// Registers what the system accepts. Chords it refuses are named in the error,
    /// which the daemon logs and shows in `server status`; the others are live.
    fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), String> {
        match self.hotkeys.set(bindings) {
            Ok(()) => {
                log::debug(|| format!("registered {} hotkeys", bindings.len()));
                Ok(())
            }
            Err(HotkeyError::Rejected(rejected)) => Err(describe(&rejected, bindings.len())),
            Err(error @ (HotkeyError::NotMainThread | HotkeyError::Handler(_))) => {
                Err(error.to_string())
            }
        }
    }
}

/// Names the chords that were refused and why.
fn describe(rejected: &[RejectedChord], total: usize) -> String {
    let mut text = format!("{} of {total} not registered:", rejected.len());
    for (index, chord) in rejected.iter().enumerate() {
        let reason = match chord.status {
            STATUS_TAKEN => "in use by another app".to_owned(),
            0 => "this key has no keycode".to_owned(),
            status => format!("status {status}"),
        };
        let separator = if index == 0 { " " } else { ", " };
        // Writing to a String cannot fail.
        let _ = write!(text, "{separator}{} ({reason})", chord.chord);
    }
    text
}

/// The sink of `--no-hotkeys` and `--dry-run`: registers nothing and says why, so
/// `server status` shows that the bindings are not live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disabled {
    /// The option that turned hotkeys off.
    pub option: &'static str,
}

impl HotkeySink for Disabled {
    fn set(&mut self, _bindings: &[(KeyChord, u32)]) -> Result<(), String> {
        Err(format!("off ({})", self.option))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejected(chord: &str, status: i32) -> RejectedChord {
        RejectedChord {
            chord: chord.parse().unwrap(),
            id: 1,
            status,
        }
    }

    #[test]
    fn refused_chords_are_named_with_the_reason() {
        let list = [
            rejected("alt-h", STATUS_TAKEN),
            rejected("alt-j", 0),
            rejected("alt-k", -50),
        ];
        assert_eq!(
            describe(&list, 34),
            "3 of 34 not registered: alt-h (in use by another app), \
             alt-j (this key has no keycode), alt-k (status -50)"
        );
    }

    #[test]
    fn the_disabled_sink_registers_nothing_and_names_its_option() {
        let mut sink = Disabled {
            option: "--no-hotkeys",
        };
        let bindings = [("alt-h".parse().unwrap(), 1)];
        assert_eq!(sink.set(&bindings), Err("off (--no-hotkeys)".to_owned()));
        assert_eq!(sink.set(&[]), Err("off (--no-hotkeys)".to_owned()));
    }
}
