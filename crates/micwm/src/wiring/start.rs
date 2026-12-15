//! `micwm server start`: the daemon in the background, through its launch agent when
//! one is installed, otherwise as a detached process.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use std::os::unix::process::CommandExt;

use crate::cli::BUNDLE_ID;
use crate::cli::client::Client;
use crate::sys;

/// How often the daemon's socket is tried after the start.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// How many times: five seconds in all.
const POLL_ATTEMPTS: u32 = 50;

/// How the daemon gets started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// It already answers; nothing to do.
    AlreadyRunning,
    /// Through the launch agent at this path, so launchd keeps restarting it after a
    /// crash, as at login.
    Launchd(PathBuf),
    /// As a detached child of this command, logging to this file.
    Detached(PathBuf),
}

/// The log file of a daemon in the background, for a user whose home is `home`: the
/// launch agent and `server start` both write there.
#[must_use]
pub fn log_file(home: Option<&Path>) -> PathBuf {
    home.map_or_else(
        || PathBuf::from("/tmp/micwm.log"),
        |home| home.join("Library/Logs/micwm/micwm.log"),
    )
}

/// Chooses how to start the daemon.
#[must_use]
pub fn plan(running: bool, agent: Option<PathBuf>, log: PathBuf) -> Plan {
    if running {
        return Plan::AlreadyRunning;
    }
    match agent {
        Some(plist) => Plan::Launchd(plist),
        None => Plan::Detached(log),
    }
}

/// Tries `probe` up to `attempts` times, sleeping `interval` between tries. Returns
/// whether it ever succeeded.
pub fn wait_until(mut probe: impl FnMut() -> bool, attempts: u32, interval: Duration) -> bool {
    for attempt in 0..attempts {
        if probe() {
            return true;
        }
        if attempt + 1 < attempts {
            thread::sleep(interval);
        }
    }
    false
}

/// What `micwm server start` prints once the daemon answers.
#[must_use]
pub fn started_message(plan: &Plan) -> String {
    match plan {
        Plan::AlreadyRunning => "the daemon is already running".to_owned(),
        Plan::Launchd(_) => {
            "started through launchd; it restarts after a crash and starts at login".to_owned()
        }
        Plan::Detached(log) => format!(
            "started in the background; it logs to {} and does not restart by itself",
            log.display()
        ),
    }
}

/// Runs `micwm server start` for the daemon behind `socket`.
///
/// # Errors
///
/// Why the daemon could not be started, or that it did not answer in time.
pub fn start_server(socket: &Path) -> Result<String, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let agent = home
        .as_ref()
        .map(|home| home.join(format!("Library/LaunchAgents/{BUNDLE_ID}.plist")))
        .filter(|plist| plist.is_file());
    let log = log_file(home.as_deref());
    let answers = || Client::connect(socket).is_ok();
    let plan = plan(answers(), agent, log);
    match &plan {
        Plan::AlreadyRunning => return Ok(started_message(&plan)),
        Plan::Launchd(plist) => launchd(plist)?,
        Plan::Detached(log) => detached(log)?,
    }
    if wait_until(answers, POLL_ATTEMPTS, POLL_INTERVAL) {
        Ok(started_message(&plan))
    } else {
        Err(format!(
            "the daemon was started but does not answer on {}; see the log for why",
            socket.display()
        ))
    }
}

/// `launchctl kickstart`, and `launchctl bootstrap` first when the agent is not loaded
/// (it was booted out, or the plist was copied in by hand).
fn launchd(plist: &Path) -> Result<(), String> {
    let domain = format!("gui/{}", sys::current_uid());
    let service = format!("{domain}/{BUNDLE_ID}");
    if launchctl(&["kickstart", &service]).is_ok() {
        return Ok(());
    }
    let plist = plist.to_string_lossy();
    launchctl(&["bootstrap", &domain, &plist])?;
    launchctl(&["kickstart", &service])
}

fn launchctl(args: &[&str]) -> Result<(), String> {
    let output = Command::new("/bin/launchctl")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("cannot run launchctl: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "launchctl {} failed: {}",
            args.join(" "),
            stderr.trim()
        ))
    }
}

/// This binary with `server run`, in its own process group so the terminal's Ctrl-C
/// and hangup do not reach it, with output appended to `log`.
fn detached(log: &Path) -> Result<(), String> {
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|error| format!("cannot open {}: {error}", log.display()))?;
    let err = file
        .try_clone()
        .map_err(|error| format!("cannot open {}: {error}", log.display()))?;
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot find the micwm binary: {error}"))?;
    Command::new(exe)
        .args(["server", "run"])
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(err)
        .process_group(0)
        .spawn()
        .map(drop)
        .map_err(|error| format!("cannot start the daemon: {error}"))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_running_daemon_is_left_alone() {
        let agent = Some(PathBuf::from("/a.plist"));
        assert_eq!(plan(true, agent, PathBuf::from("/l")), Plan::AlreadyRunning);
    }

    #[test]
    fn an_installed_agent_is_preferred_over_a_detached_process() {
        let agent = Some(PathBuf::from("/a.plist"));
        assert_eq!(
            plan(false, agent, PathBuf::from("/l")),
            Plan::Launchd(PathBuf::from("/a.plist"))
        );
        assert_eq!(
            plan(false, None, PathBuf::from("/l")),
            Plan::Detached(PathBuf::from("/l"))
        );
    }

    #[test]
    fn the_log_file_is_in_the_user_library() {
        assert_eq!(
            log_file(Some(Path::new("/Users/a"))),
            PathBuf::from("/Users/a/Library/Logs/micwm/micwm.log")
        );
        assert_eq!(log_file(None), PathBuf::from("/tmp/micwm.log"));
    }

    #[test]
    fn waiting_stops_at_the_first_success() {
        let tries = Cell::new(0);
        let ok = wait_until(
            || {
                tries.set(tries.get() + 1);
                tries.get() == 3
            },
            10,
            Duration::ZERO,
        );
        assert!(ok);
        assert_eq!(tries.get(), 3);
    }

    #[test]
    fn waiting_gives_up_after_the_attempts() {
        let tries = Cell::new(0);
        let ok = wait_until(
            || {
                tries.set(tries.get() + 1);
                false
            },
            4,
            Duration::ZERO,
        );
        assert!(!ok);
        assert_eq!(tries.get(), 4);
    }

    #[test]
    fn the_messages_say_how_it_was_started() {
        assert!(started_message(&Plan::AlreadyRunning).contains("already running"));
        assert!(started_message(&Plan::Launchd(PathBuf::from("/a"))).contains("launchd"));
        let detached = started_message(&Plan::Detached(PathBuf::from("/x/micwm.log")));
        assert!(detached.contains("/x/micwm.log"));
    }
}
