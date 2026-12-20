//! Hand-run check of the global input monitor.
//!
//! It installs the monitor, registers the hotkey `ctrl-alt-cmd-k`, runs for 30 seconds
//! and prints one line per event. It prints no key codes and no characters, and at
//! most one `pointer` line per second.
//!
//! ```sh
//! cargo run -p micwm-macos --example watch
//! ```
//!
//! With another app in front, look for:
//!
//! ```text
//! 1. Hold alt alone            -> "modifiers: alt", then "modifiers:" on release
//! 2. Type a letter with alt    -> "key"
//! 3. Press ctrl-alt-cmd-k      -> "hotkey" and NO "key" line
//! 3b. Hold ctrl-alt-cmd-k for two seconds -> only "hotkey" lines, no "key" lines
//! 4. Click somewhere           -> "pointer"
//! No dialog asking for Input Monitoring may appear.
//! ```
//!
//! `key` lines need the Accessibility permission; the example never asks for it.

use std::cell::Cell;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

use micwm_core::{KeyChord, Modifier, Modifiers};
use micwm_macos::{Hotkeys, MainLoop, Watched};

/// How long the example watches.
const RUN: Duration = Duration::from_secs(30);
/// The shortest time between two `pointer` lines.
const POINTER_PAUSE: Duration = Duration::from_secs(1);
/// The hotkey that must print `hotkey` and no `key` line.
const CHORD: &str = "ctrl-alt-cmd-k";

/// Prints one line. A closed pipe ends nothing: the check is read by eye.
fn say(line: &str) {
    let _ = writeln!(io::stdout(), "{line}");
}

fn modifier_name(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::Ctrl => "ctrl",
        Modifier::Alt => "alt",
        Modifier::Shift => "shift",
        Modifier::Cmd => "cmd",
    }
}

/// `modifiers: ctrl alt`, or `modifiers:` when none is held.
fn modifiers_line(held: Modifiers) -> String {
    let mut line = String::from("modifiers:");
    for modifier in held.to_vec() {
        line.push(' ');
        line.push_str(modifier_name(modifier));
    }
    line
}

/// Prints the line for one event; `last_pointer` limits the `pointer` lines.
fn report(event: Watched, last_pointer: &Cell<Option<Instant>>) {
    match event {
        Watched::Modifiers(held) => say(&modifiers_line(held)),
        Watched::Key => say("key"),
        Watched::Pointer => {
            let now = Instant::now();
            let recent = last_pointer
                .get()
                .is_some_and(|last| now.duration_since(last) < POINTER_PAUSE);
            if !recent {
                last_pointer.set(Some(now));
                say("pointer");
            }
        }
    }
}

fn main() -> io::Result<()> {
    let trusted = micwm_macos::accessibility_trusted();
    say(&format!(
        "accessibility trusted: {trusted} (\"key\" lines need it)"
    ));
    let main_loop = MainLoop::new().map_err(io::Error::other)?;
    let waker = main_loop.waker();

    let last_pointer = Cell::new(None);
    let monitor = micwm_macos::watch_input(move |event| report(event, &last_pointer))
        .ok_or_else(|| io::Error::other("the input monitor was not installed"))?;

    let chord: KeyChord = CHORD.parse().map_err(io::Error::other)?;
    let mut hotkeys = Hotkeys::new(|_id| say("hotkey")).map_err(io::Error::other)?;
    hotkeys.set(&[(chord, 1)]).map_err(io::Error::other)?;

    say(&format!(
        "watching for {} seconds; hotkey {CHORD}",
        RUN.as_secs()
    ));
    let timer = thread::spawn(move || {
        thread::sleep(RUN);
        waker.stop();
    });
    main_loop.run(move || {
        let _keep = (&monitor, &hotkeys);
    });
    let _ = timer.join();
    say("done");
    Ok(())
}
