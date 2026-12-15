//! What opening `micwm.app` from the Finder does ([`crate::cli::args::Action::Open`]).
//!
//! From a disk image or a translocated copy it offers to move itself to Applications.
//! Otherwise it opens the setup window when the daemon runs, starts the launch agent
//! when one is installed, and else becomes the daemon itself. [`next`] decides;
//! [`relocate`] carries out the move through a [`Mover`].

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::log;
use crate::service::Location;

/// What opening the app does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Ask to move the bundle at this path to Applications.
    OfferMove(PathBuf),
    /// Open the setup window; the daemon runs already.
    Setup,
    /// Start the daemon through the installed launch agent.
    StartAgent,
    /// Run the daemon in this process, as `server run`.
    Run,
}

/// Chooses what opening the app does.
#[must_use]
pub fn next(location: &Location, daemon_running: bool, agent_installed: bool) -> Next {
    if let Location::Transient(bundle) = location {
        return Next::OfferMove(bundle.clone());
    }
    if daemon_running {
        Next::Setup
    } else if agent_installed {
        Next::StartAgent
    } else {
        Next::Run
    }
}

/// The name of the app bundle in Applications.
const APP: &str = "micwm.app";

/// The Applications folders and what is in them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    /// `/Applications`.
    pub system: PathBuf,
    /// `~/Applications`.
    pub user: PathBuf,
    /// Whether this user may write to `/Applications`.
    pub system_writable: bool,
}

impl Folders {
    /// Where the app goes: where a `micwm.app` already is, so an update replaces it;
    /// otherwise `/Applications` when it can be written, else `~/Applications`.
    #[must_use]
    pub fn target(&self, exists: impl Fn(&Path) -> bool) -> PathBuf {
        let system = self.system.join(APP);
        let user = self.user.join(APP);
        if self.system_writable && exists(&system) {
            system
        } else if exists(&user) {
            user
        } else if self.system_writable {
            system
        } else {
            user
        }
    }
}

/// Where the copy is made and where an older copy is put aside, next to `target`.
#[must_use]
pub fn staging(target: &Path) -> (PathBuf, PathBuf) {
    let dir = target.parent().unwrap_or_else(|| Path::new("/"));
    (dir.join(".micwm.app.new"), dir.join(".micwm.app.old"))
}

/// The answer to "Move micwm to Applications?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// "Move to Applications".
    Move,
    /// "Quit", or the alert went away.
    Quit,
}

/// What [`relocate`] needs from the system.
pub trait Mover {
    /// Asks whether to move the app.
    ///
    /// # Errors
    ///
    /// When the question cannot be shown.
    fn ask(&self) -> Result<Answer, String>;

    /// Runs a program and waits for it.
    ///
    /// # Errors
    ///
    /// When it cannot be started or exits unsuccessfully; the message names it.
    fn run(&self, program: &str, args: &[&OsStr]) -> Result<(), String>;
}

/// Asks, then copies `bundle` to `target` with `ditto`, clears the quarantine of the
/// copy (or macOS translocates it again), swaps it into place, and opens it. An
/// existing app at `target` is replaced only after the copy succeeded. Returns what
/// to print.
///
/// # Errors
///
/// When the question cannot be asked, or copying, swapping, or opening fails.
pub fn relocate(mover: &dyn Mover, bundle: &Path, target: &Path) -> Result<String, String> {
    match mover.ask()? {
        Answer::Quit => return Ok(String::new()),
        Answer::Move => {}
    }
    let (new, old) = staging(target);
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    }
    remove_leftover(&new)?;
    if let Err(error) = mover.run("/usr/bin/ditto", &[bundle.as_os_str(), new.as_os_str()]) {
        // Best effort: the next move starts by removing it anyway.
        let _ = fs::remove_dir_all(&new);
        return Err(error);
    }
    let quarantine = [OsStr::new("-dr"), OsStr::new("com.apple.quarantine")];
    let args = [quarantine[0], quarantine[1], new.as_os_str()];
    if let Err(error) = mover.run("/usr/bin/xattr", &args) {
        log::warn(&format!(
            "{error}; macOS may run the moved app from a temporary copy again"
        ));
    }
    swap(&new, target, &old)?;
    mover.run("/usr/bin/open", &[target.as_os_str()])?;
    Ok(format!("moved micwm to {}", target.display()))
}

/// Removes what an interrupted move left: `ditto` would merge into it.
fn remove_leftover(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove {}: {error}", path.display())),
    }
}

/// Puts `new` at `target`. An app already there is moved to `old` first, put back
/// when the rename fails, and removed after it worked.
fn swap(new: &Path, target: &Path, old: &Path) -> Result<(), String> {
    let cannot =
        |error: io::Error| format!("cannot move micwm.app to {}: {error}", target.display());
    if !target.exists() {
        return fs::rename(new, target).map_err(cannot);
    }
    remove_leftover(old)?;
    fs::rename(target, old).map_err(cannot)?;
    if let Err(error) = fs::rename(new, target) {
        // Best effort: puts the old app back where it was.
        let _ = fs::rename(old, target);
        return Err(cannot(error));
    }
    if let Err(error) = fs::remove_dir_all(old) {
        log::warn(&format!(
            "cannot remove the old app at {}: {error}",
            old.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
