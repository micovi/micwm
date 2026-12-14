//! Diagnostics of the daemon, written to stderr.

use std::io::Write;

/// Writes one line to stderr. A closed stderr is not an error worth stopping for.
pub fn warn(message: &str) {
    if cfg!(test) {
        // Tests trigger many warnings on purpose; keep their output readable.
        return;
    }
    let mut stderr = std::io::stderr().lock();
    // Nothing useful can be done when stderr is gone.
    let _ = writeln!(stderr, "micwm: {message}");
}
