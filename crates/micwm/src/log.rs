//! Diagnostics of the daemon, written to stderr with the local time of day.
//!
//! Three levels: [`warn`] for things that went wrong, [`info`] for lifecycle lines
//! (start, stop, permission, what a dry run would have done), and [`debug`] for every
//! input and effect. The first two are always printed; `debug` only after
//! [`set_verbose`], which `micwm server run --verbose` calls.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::sys;

static VERBOSE: AtomicBool = AtomicBool::new(false);

/// Turns [`debug`] lines on or off for the whole process.
pub fn set_verbose(verbose: bool) {
    VERBOSE.store(verbose, Ordering::Relaxed);
}

/// Whether [`debug`] lines are printed.
#[must_use]
pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

/// Something went wrong. Always printed.
pub fn warn(message: &str) {
    emit("warn ", message);
}

/// A lifecycle line. Always printed.
pub fn info(message: &str) {
    emit("info ", message);
}

/// A detail line, built only when verbose logging is on.
pub fn debug(message: impl FnOnce() -> String) {
    if verbose() {
        emit("debug", &message());
    }
}

/// One log line: `HH:MM:SS.mmm level message`.
fn line(seconds_of_day: u32, millis: u32, level: &str, message: &str) -> String {
    let (hours, minutes, seconds) = (
        seconds_of_day / 3600,
        seconds_of_day / 60 % 60,
        seconds_of_day % 60,
    );
    format!("{hours:02}:{minutes:02}:{seconds:02}.{millis:03} {level} {message}")
}

fn emit(level: &str, message: &str) {
    if cfg!(test) {
        // Tests trigger many warnings on purpose; keep their output readable.
        return;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let text = line(
        sys::local_seconds_of_day(now.as_secs()),
        now.subsec_millis(),
        level,
        message,
    );
    let mut stderr = std::io::stderr().lock();
    // Nothing useful can be done when stderr is gone.
    let _ = writeln!(stderr, "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_starts_with_the_time_of_day() {
        assert_eq!(
            line(13 * 3600 + 5 * 60 + 9, 42, "warn ", "set frame failed"),
            "13:05:09.042 warn  set frame failed"
        );
        assert_eq!(line(0, 0, "debug", "x"), "00:00:00.000 debug x");
    }

    #[test]
    fn debug_lines_are_built_only_when_verbose() {
        // The only test that touches the flag, so it cannot race with another.
        assert!(!verbose());
        debug(|| unreachable!("built although verbose is off"));
        set_verbose(true);
        let mut built = false;
        debug(|| {
            built = true;
            String::new()
        });
        set_verbose(false);
        assert!(built);
    }
}
