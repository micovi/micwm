//! `crash.json`: what the panic hook leaves for the next start.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::event::clean;

/// The file's name, in the state file's directory.
pub const FILE: &str = "crash.json";

/// The largest file read back.
const READ_LIMIT: u64 = 4096;

/// Where the file goes for this state file.
#[must_use]
pub fn path(state: &Path) -> PathBuf {
    state.with_file_name(FILE)
}

/// Where and why the daemon panicked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crash {
    /// `file:line` in the source, without the build machine's directories.
    pub location: String,
    /// The panic message, cut and without paths.
    pub message: String,
    /// The version that panicked.
    pub version: String,
}

impl Crash {
    /// The record of a panic at `location` with `message`.
    #[must_use]
    pub fn new(location: Option<(&str, u32)>, message: Option<&str>) -> Self {
        let location = location.map_or_else(
            || "unknown".to_owned(),
            |(file, line)| format!("{}:{line}", source_file(file)),
        );
        Self {
            location,
            message: clean(message.unwrap_or("panic")),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

/// A source path as it may be sent: a relative path as is; of an absolute one (a
/// dependency's, on the build machine) only the last three parts.
#[must_use]
pub fn source_file(file: &str) -> String {
    if !file.starts_with('/') {
        return file.to_owned();
    }
    let parts: Vec<&str> = file
        .rsplit('/')
        .filter(|part| !part.is_empty())
        .take(3)
        .collect();
    let kept: Vec<&str> = parts.into_iter().rev().collect();
    kept.join("/")
}

/// Writes the record unless one is there already: the first panic is the cause.
///
/// # Errors
///
/// When the directory or the file cannot be written, or a record exists.
pub fn write(path: &Path, crash: &Crash) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&serde_json::to_vec(crash)?)
}

/// The record a panic left, removed from disk: `None` when there is none or it is not
/// valid. A file that cannot be removed is left for the next start.
#[must_use]
pub fn take(path: &Path) -> Option<Crash> {
    let meta = path.symlink_metadata().ok()?;
    let crash = if meta.is_file() && meta.len() <= READ_LIMIT {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    } else {
        None
    };
    if let Err(error) = fs::remove_file(path) {
        crate::log::warn(&format!("cannot remove {}: {error}", path.display()));
    }
    crash
}

/// Makes every panic of this process write its record to `path`, then go on as
/// before. Call once, in the daemon.
pub fn install_hook(path: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info.location().map(|at| (at.file(), at.line()));
        let crash = Crash::new(location, info.payload_as_str());
        // Nothing more can be done inside a panic.
        let _ = write(&path, &crash);
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_record_has_a_short_location_and_a_clean_message() {
        let crash = Crash::new(
            Some(("/Users/runner/.cargo/registry/src/objc2-0.6.5/src/x.rs", 7)),
            Some("cannot read /Users/me/secret.txt"),
        );
        assert_eq!(crash.location, "objc2-0.6.5/src/x.rs:7");
        assert_eq!(crash.message, "cannot read <path>");
        assert_eq!(crash.version, env!("CARGO_PKG_VERSION"));
        let unknown = Crash::new(None, None);
        assert_eq!(
            (unknown.location.as_str(), unknown.message.as_str()),
            ("unknown", "panic")
        );
        assert_eq!(
            source_file("crates/micwm/src/a.rs"),
            "crates/micwm/src/a.rs"
        );
        assert_eq!(source_file("/a.rs"), "a.rs");
    }

    #[test]
    fn the_first_record_is_kept_and_taking_removes_it() {
        let dir = TempDir::new();
        let file = path(&dir.path().join("state").join("state.json"));
        let first = Crash::new(Some(("a.rs", 1)), Some("first"));
        write(&file, &first).unwrap();
        assert!(write(&file, &Crash::new(None, Some("second"))).is_err());
        assert_eq!(take(&file), Some(first));
        assert!(!file.exists());
        assert_eq!(take(&file), None);
    }

    #[test]
    fn a_bad_record_is_removed_unread() {
        let dir = TempDir::new();
        let file = dir.path().join(FILE);
        fs::write(&file, "{").unwrap();
        assert_eq!(take(&file), None);
        assert!(!file.exists());
        fs::write(&file, vec![b' '; 5000]).unwrap();
        assert_eq!(take(&file), None);
        assert!(!file.exists());
    }

    #[test]
    fn a_record_that_cannot_be_removed_stays() {
        let dir = TempDir::new();
        let file = dir.path().join(FILE);
        fs::create_dir(&file).unwrap();
        fs::write(file.join("inside"), "").unwrap();
        assert_eq!(take(&file), None);
        assert!(file.exists());
    }

    #[test]
    fn the_hook_writes_the_record_and_calls_the_previous_hook() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let dir = TempDir::new();
        let file = dir.path().join(FILE);
        let called = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&called);
        std::panic::set_hook(Box::new(move |_| seen.store(true, Ordering::SeqCst)));
        install_hook(file.clone());
        let result = std::thread::spawn(|| panic!("boom /tmp/x")).join();
        // Back to the default hook for the other tests.
        drop(std::panic::take_hook());
        assert!(result.is_err());
        assert!(called.load(Ordering::SeqCst));
        let crash = take(&file).unwrap();
        assert_eq!(crash.message, "boom <path>");
        assert!(
            crash
                .location
                .starts_with("crates/micwm/src/telemetry/crash.rs:"),
            "{}",
            crash.location
        );
    }
}
