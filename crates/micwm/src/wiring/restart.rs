//! "Restart micwm" from the menu bar: what happens after the clean shutdown.
//!
//! The daemon first stops as for `micwm server stop`: parked windows go back on screen
//! and the arrangement is saved. Then:
//!
//! - **Under launchd** (`XPC_SERVICE_NAME` is the agent's label) the process exits with
//!   status 1. The agent's `KeepAlive { SuccessfulExit = false }` makes launchd start
//!   it again, as after a crash. This needs nothing besides the plist `micwm service
//!   install` writes; launchd waits only when the daemon ran for less than its
//!   throttle interval (10 seconds).
//! - **Otherwise** (a terminal, `server start` without an agent, `micwm.app` opened by
//!   hand) the process replaces itself with the same binary and arguments, so it keeps
//!   its terminal or log file and its process ID.

use std::ffi::OsStr;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

use anyhow::{Context, anyhow};

use crate::cli::BUNDLE_ID;
use crate::log;

/// The variable launchd sets to the label of the job a process runs for.
const SERVICE_ENV: &str = "XPC_SERVICE_NAME";

/// What `server run` does once the daemon stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterStop {
    /// Return: the process ends with status 0, and launchd leaves it stopped.
    Exit,
    /// Start the daemon again.
    Restart,
}

/// How the daemon starts again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartPlan {
    /// Exit unsuccessfully; launchd starts the agent again.
    Launchd,
    /// Run the same binary with the same arguments in this process.
    Exec,
}

/// Chooses how to restart, from the launchd job this process runs for, if any.
#[must_use]
pub fn plan(service: Option<&OsStr>) -> RestartPlan {
    if service == Some(OsStr::new(BUNDLE_ID)) {
        RestartPlan::Launchd
    } else {
        RestartPlan::Exec
    }
}

/// Starts the daemon again after it stopped. Call it only once everything of the old
/// daemon is gone: the socket, the menu bar item, the hotkeys.
///
/// # Errors
///
/// Under launchd always, with the reason for the exit status. Otherwise only when the
/// binary cannot be started again.
pub fn restart() -> anyhow::Result<()> {
    at(&std::env::current_exe()?)
}

pub(crate) fn at(exe: &std::path::Path) -> anyhow::Result<()> {
    with_plan(exe, plan(std::env::var_os(SERVICE_ENV).as_deref()))
}

pub(crate) fn with_plan(exe: &std::path::Path, plan: RestartPlan) -> anyhow::Result<()> {
    match plan {
        RestartPlan::Launchd => Err(anyhow!(
            "restarting: exiting with status 1 so that launchd starts micwm again"
        )),
        RestartPlan::Exec => Err(exec_self(exe)).context("cannot start micwm again"),
    }
}

/// Replaces this process with the same binary and arguments. Returns only on failure.
fn exec_self(exe: &std::path::Path) -> io::Error {
    log::info(&format!("restarting: running {} again", exe.display()));
    let mut args = std::env::args_os();
    let mut command = Command::new(exe);
    if let Some(name) = args.next() {
        command.arg0(name);
    }
    command.args(args).exec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_restarts_through_launchd() {
        assert_eq!(plan(Some(OsStr::new(BUNDLE_ID))), RestartPlan::Launchd);
    }

    #[test]
    fn anything_else_runs_the_binary_again() {
        assert_eq!(plan(None), RestartPlan::Exec);
        assert_eq!(plan(Some(OsStr::new(""))), RestartPlan::Exec);
        // What an app opened from the Finder gets.
        let app = OsStr::new("application.dev.micovi.micwm.1234.5678");
        assert_eq!(plan(Some(app)), RestartPlan::Exec);
    }
}
