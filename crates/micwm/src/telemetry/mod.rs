//! Anonymous telemetry to Aptabase: how many people run micwm, which versions, and
//! what breaks. `docs/superpowers/specs/2026-12-16-telemetry-design.md` is the
//! contract; the README's "Privacy" section says the same for users.
//!
//! Pure parts: [`event`] (the JSON), [`settings`] (consent and the file), [`schedule`]
//! (what a start sends, the 24 h rule), [`crash`] (the panic record), [`time`]. The
//! IO is in [`send`] (curl) and [`worker`] (the thread), which the daemon starts with
//! [`start`] for real runs only.
//!
//! Nothing is sent from a dry run, from a build without an app key, from an app that
//! is not the official signed release, or when the environment refuses.

pub(crate) mod command;
mod crash;
mod event;
mod schedule;
mod send;
pub(crate) mod settings;
mod time;
mod worker;

use std::path::Path;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use self::worker::{Files, Message, Worker};
use crate::cli::args::Writes;
use crate::log;

/// Where [`update_failed`] goes once [`start`] ran.
static QUEUE: OnceLock<Sender<Message>> = OnceLock::new();

/// The Aptabase app key compiled in from `MICWM_APTABASE_KEY`, when it looks like
/// one. Without it telemetry is inert.
#[must_use]
pub fn key() -> Option<&'static str> {
    option_env!("MICWM_APTABASE_KEY").filter(|key| plain_key(key))
}

/// Whether a key can go into a header as is: `A-`, then letters, digits and dashes.
fn plain_key(key: &str) -> bool {
    key.starts_with("A-")
        && key.len() <= 64
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Starts telemetry for the daemon whose state file is `state`: installs the panic
/// hook and the sending thread. Does nothing in a dry run or without an app key.
pub fn start(state: &Path, writes: Writes) {
    let key = match (writes, key()) {
        (Writes::Real, Some(key)) => key,
        (Writes::Real, None) | (Writes::DryRun, _) => return,
    };
    let files = Files::beside(state);
    crash::install_hook(files.crash.clone());
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("micwm-telemetry".to_owned())
        .spawn(move || run(key, files, &rx));
    match spawned {
        Ok(_) => {
            // Set once per process; a second start keeps the first queue.
            let _ = QUEUE.set(tx);
        }
        Err(error) => log::warn(&format!("cannot start telemetry: {error}")),
    }
}

/// Reports a failed update install. Sent only with crash reports on.
pub fn update_failed(stage: &'static str, reason: &str) {
    if let Some(queue) = QUEUE.get() {
        let message = Message::UpdateFailed {
            stage,
            reason: reason.to_owned(),
        };
        // The thread ends only when the build is not official.
        let _ = queue.send(message);
    }
}

/// The thread: only the official app sends; anything else just drops a crash record.
fn run(key: &str, files: Files, messages: &Receiver<Message>) {
    if !crate::update::official_build() {
        let _ = crash::take(&files.crash);
        return;
    }
    let locale = event::language(micwm_macos::preferred_language().as_deref());
    let worker = Worker {
        key: key.to_owned(),
        files,
        system: event::System::new(os_version(), locale),
        env: settings::environment(|name| std::env::var_os(name)),
        transport: send::Curl::new(),
        clock: Box::new(now),
        // arc4random through the crate's one libc wrapper: no new dependency, and
        // unlike time or pid hashing it cannot repeat across starts.
        random: Box::new(crate::sys::operation_id),
    };
    worker.run(messages);
}

/// `sw_vers -productVersion`, once per start; `unknown` when it fails.
fn os_version() -> String {
    let mut command = std::process::Command::new("/usr/bin/sw_vers");
    command.arg("-productVersion");
    crate::update::tools::run(&mut command, crate::update::tools::Pipe::Output, 64, 5)
        .ok()
        .and_then(|output| event::os_version(&output))
        .unwrap_or_else(|| "unknown".to_owned())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_must_be_plain() {
        assert!(plain_key("A-EU-1234567890"));
        assert!(!plain_key(""));
        assert!(!plain_key("B-EU-1"));
        assert!(!plain_key("A-EU-1\r\nX: y"));
        assert!(!plain_key(&format!("A-{}", "1".repeat(70))));
    }

    #[test]
    fn a_dry_run_or_a_build_without_a_key_starts_nothing() {
        let dir = crate::testing::TempDir::new();
        start(&dir.path().join("state.json"), Writes::DryRun);
        if key().is_none() {
            start(&dir.path().join("state.json"), Writes::Real);
        }
        assert!(QUEUE.get().is_none());
        update_failed("verify", "no queue: dropped");
    }

    #[test]
    fn the_os_version_is_read() {
        assert_ne!(os_version(), "");
    }
}
