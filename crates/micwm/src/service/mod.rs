//! `micwm service`: the launch agent that starts the daemon at login and again after a
//! crash.
//!
//! What to do is decided here from plain facts ([`install_plan`], [`uninstall_plan`],
//! [`plist_text`]); the steps are carried out through a [`Host`], which runs
//! `launchctl`, talks to the daemon, and sleeps. [`host::System`] is the real one.
//!
//! There are two ways to carry a change out ([`When`]):
//!
//! - **Now**, for `micwm service install|uninstall` and a setup window in its own
//!   process: a daemon that runs outside launchd is stopped (it holds the socket the
//!   agent's daemon needs), the agent is booted out and bootstrapped, and launchd starts
//!   the daemon at once.
//! - **At login**, from inside the daemon (its setup window, its menu): only the plist
//!   is written or removed. Booting the agent out would stop the very daemon that asks,
//!   and bootstrapping it would start a second daemon that cannot bind the socket.
//!   launchd reads the plist at the next login.

pub mod host;

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::cli::BUNDLE_ID;
use crate::onboarding::launch::bundle_of;

/// The log file of a daemon in the background, for a user whose home is `home`: the
/// launch agent and `server start` both write there.
#[must_use]
pub fn log_file(home: Option<&Path>) -> PathBuf {
    home.map_or_else(
        || PathBuf::from("/tmp/micwm.log"),
        |home| home.join("Library/Logs/micwm/micwm.log"),
    )
}

/// Where the plist of the launch agent is, for a user whose home is `home`.
#[must_use]
pub fn plist_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{BUNDLE_ID}.plist"))
}

/// Where this binary runs from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// Not inside an app bundle, for example `target/release/micwm`.
    Loose,
    /// Inside an app bundle on a mounted disk image or in App Translocation: a place
    /// that goes away, so the agent must not point there.
    Transient(PathBuf),
    /// Inside an app bundle that stays where it is.
    Bundle(PathBuf),
}

/// Where the executable `exe` runs from.
#[must_use]
pub fn locate(exe: &Path) -> Location {
    let Some(bundle) = bundle_of(exe) else {
        return Location::Loose;
    };
    let on_volume = bundle.starts_with("/Volumes");
    let translocated = bundle
        .components()
        .any(|part| part.as_os_str() == OsStr::new("AppTranslocation"));
    if on_volume || translocated {
        Location::Transient(bundle)
    } else {
        Location::Bundle(bundle)
    }
}

/// Why `service install` refuses outside an app bundle.
pub const NOT_IN_BUNDLE: &str = "this micwm does not run from inside micwm.app, and the \
     Accessibility permission belongs to the app; build the app with scripts/bundle.sh \
     and run its micwm (micwm.app/Contents/MacOS/micwm service install)";

/// Why `service install` refuses from a disk image or a translocated copy.
fn transient_message(bundle: &Path) -> String {
    format!(
        "{} runs from a disk image or a temporary copy macOS made of it; \
         move micwm.app to Applications and open it from there",
        bundle.display()
    )
}

/// Escapes text for an XML string element.
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The launch agent: `binary server run` at login, started again when it exits with
/// an error (a crash, or "Restart micwm"), logging to `log`.
#[must_use]
pub fn plist_text(binary: &Path, log: &Path) -> String {
    let binary = xml(&binary.to_string_lossy());
    let log = xml(&log.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{BUNDLE_ID}</string>
	<key>AssociatedBundleIdentifiers</key>
	<string>{BUNDLE_ID}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{binary}</string>
		<string>server</string>
		<string>run</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardOutPath</key>
	<string>{log}</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
    )
}

/// When a change takes effect. See the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// launchd is told at once.
    Now,
    /// Only the plist changes; launchd reads it at the next login.
    AtLogin,
}

/// One step of an install or uninstall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Stop the daemon with this pid, which runs outside launchd, and wait until it
    /// is gone.
    StopDaemon(u32),
    /// Write the plist (to a temporary file, then rename it into place).
    WritePlist,
    /// `launchctl bootout`, then wait until launchd has removed the service.
    Bootout,
    /// `launchctl bootstrap`, tried again a few times.
    Bootstrap,
    /// Remove the plist.
    RemovePlist,
}

/// What launchd and the socket say right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Facts {
    /// Whether launchd has the agent loaded.
    pub loaded: bool,
    /// The pid of the agent's daemon, when it runs.
    pub agent_pid: Option<u32>,
    /// The pid of the daemon that answers on the socket, when one does.
    pub daemon_pid: Option<u32>,
}

impl Facts {
    /// The daemon that answers on the socket but is not the agent's.
    #[must_use]
    pub fn foreign_daemon(self) -> Option<u32> {
        self.daemon_pid.filter(|pid| Some(*pid) != self.agent_pid)
    }
}

/// The steps of `service install`.
#[must_use]
pub fn install_plan(when: When, facts: Facts) -> Vec<Step> {
    match when {
        When::AtLogin => vec![Step::WritePlist],
        When::Now => {
            let mut steps = Vec::new();
            if let Some(pid) = facts.foreign_daemon() {
                steps.push(Step::StopDaemon(pid));
            }
            steps.push(Step::WritePlist);
            if facts.loaded {
                steps.push(Step::Bootout);
            }
            steps.push(Step::Bootstrap);
            steps
        }
    }
}

/// The steps of `service uninstall`.
#[must_use]
pub fn uninstall_plan(when: When, facts: Facts) -> Vec<Step> {
    match when {
        When::Now if facts.loaded => vec![Step::Bootout, Step::RemovePlist],
        When::Now | When::AtLogin => vec![Step::RemovePlist],
    }
}

/// How often something is tried, and how long to wait between tries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry {
    /// Tries in all.
    pub attempts: u32,
    /// The pause between two tries.
    pub interval: Duration,
}

/// Waiting for launchd to remove a booted-out service: at most ten seconds.
/// `bootout` returns before launchd is done, and a bootstrap in that window fails with
/// "5: Input/output error".
pub const GONE: Retry = Retry {
    attempts: 50,
    interval: Duration::from_millis(200),
};

/// `bootstrap`: five tries a second apart, for when launchd is still busy anyway.
pub const BOOTSTRAP: Retry = Retry {
    attempts: 5,
    interval: Duration::from_secs(1),
};

/// Waiting for a stopped daemon to let go of the socket: at most five seconds.
pub const DAEMON_GONE: Retry = Retry {
    attempts: 50,
    interval: Duration::from_millis(100),
};

/// What a service command needs from the system. [`host::System`] is the real one.
pub trait Host {
    /// Runs `launchctl` with the arguments: its stdout, or why it failed.
    ///
    /// # Errors
    ///
    /// When `launchctl` cannot be run or exits unsuccessfully.
    fn launchctl(&self, args: &[&str]) -> Result<String, String>;

    /// The pid of the daemon that answers on the socket, if one does.
    fn daemon_pid(&self) -> Option<u32>;

    /// Asks the daemon on the socket to stop.
    ///
    /// # Errors
    ///
    /// When it cannot be reached or refuses.
    fn stop_daemon(&self) -> Result<(), String>;

    /// Waits.
    fn sleep(&self, interval: Duration);
}

/// Tries `probe` until it says yes, at most `retry.attempts` times. Returns whether it
/// ever did.
fn wait(host: &dyn Host, retry: Retry, mut probe: impl FnMut() -> bool) -> bool {
    for attempt in 1..=retry.attempts {
        if probe() {
            return true;
        }
        if attempt < retry.attempts {
            host.sleep(retry.interval);
        }
    }
    false
}

/// The user, home, and binary a service command is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// The home directory; the plist and the log live below it.
    pub home: PathBuf,
    /// This executable: what the agent runs.
    pub exe: PathBuf,
    /// The user ID, for the launchd domain `gui/<uid>`.
    pub uid: u32,
}

impl Setup {
    fn domain(&self) -> String {
        format!("gui/{}", self.uid)
    }

    fn service(&self) -> String {
        format!("{}/{BUNDLE_ID}", self.domain())
    }

    fn plist(&self) -> PathBuf {
        plist_path(&self.home)
    }
}

/// The pid in the output of `launchctl print`, if the job runs.
#[must_use]
pub fn print_pid(text: &str) -> Option<u32> {
    for line in text.lines() {
        let mut words = line.split_whitespace();
        if let (Some("pid"), Some("="), Some(pid)) = (words.next(), words.next(), words.next()) {
            return pid.parse().ok();
        }
    }
    None
}

/// Where the agent stands, as `service status` and `--json` show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct State {
    /// Whether the plist exists.
    pub installed: bool,
    /// Whether launchd has the agent loaded.
    pub loaded: bool,
    /// The pid of the agent's daemon, when it runs.
    pub pid: Option<u32>,
    /// The plist.
    pub plist: PathBuf,
}

/// The result of a service command: what to tell people, and the state afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// One or more lines for people.
    pub message: String,
    /// The state after the command.
    pub state: State,
}

/// Whether launchd has the agent loaded, and the pid of its daemon.
fn agent(host: &dyn Host, setup: &Setup) -> (bool, Option<u32>) {
    let printed = host.launchctl(&["print", &setup.service()]);
    let pid = printed.as_deref().ok().and_then(print_pid);
    (printed.is_ok(), pid)
}

/// What launchd and the socket say. Only for [`When::Now`]: the daemon cannot ask its
/// own socket from its main thread, which is the one that answers.
fn facts(host: &dyn Host, setup: &Setup, when: When) -> Facts {
    match when {
        When::AtLogin => Facts::default(),
        When::Now => {
            let (loaded, agent_pid) = agent(host, setup);
            Facts {
                loaded,
                agent_pid,
                daemon_pid: host.daemon_pid(),
            }
        }
    }
}

/// The agent's state now. Asks launchd, never the socket.
#[must_use]
pub fn state(host: &dyn Host, setup: &Setup) -> State {
    let (loaded, pid) = agent(host, setup);
    State {
        installed: setup.plist().is_file(),
        loaded,
        pid,
        plist: setup.plist(),
    }
}

/// `service status`.
#[must_use]
pub fn status(host: &dyn Host, setup: &Setup) -> Report {
    let state = state(host, setup);
    Report {
        message: status_message(&state),
        state,
    }
}

/// The lines of `service status`.
#[must_use]
pub fn status_message(state: &State) -> String {
    let plist = state.plist.display();
    let installed = if state.installed {
        format!("launch agent: installed ({plist})")
    } else {
        format!("launch agent: not installed (no {plist})")
    };
    let launchd = match (state.loaded, state.pid) {
        (true, Some(pid)) => format!("launchd: loaded, the daemon runs as pid {pid}"),
        (true, None) => "launchd: loaded, the daemon does not run".to_owned(),
        (false, _) => "launchd: not loaded".to_owned(),
    };
    format!("{installed}\n{launchd}")
}

/// `service install`: the agent runs this binary from its app bundle.
///
/// # Errors
///
/// Outside an app bundle or from a transient one, and when a step fails.
pub fn install(host: &dyn Host, setup: &Setup, when: When) -> Result<Report, String> {
    match locate(&setup.exe) {
        Location::Loose => return Err(NOT_IN_BUNDLE.to_owned()),
        Location::Transient(bundle) => return Err(transient_message(&bundle)),
        Location::Bundle(_) => {}
    }
    let plan = install_plan(when, facts(host, setup, when));
    let mut said = Vec::new();
    for step in &plan {
        if let Some(line) = carry_out(host, setup, *step)? {
            said.push(line);
        }
    }
    said.push(match when {
        When::Now => format!(
            "installed {}; launchd started the daemon and starts it at every login",
            setup.plist().display()
        ),
        When::AtLogin => format!(
            "installed {}; launchd starts micwm at every login from the next one on",
            setup.plist().display()
        ),
    });
    Ok(Report {
        message: said.join("\n"),
        state: state(host, setup),
    })
}

/// `service uninstall`: the app, the config, and the logs stay.
///
/// # Errors
///
/// When the plist cannot be removed.
pub fn uninstall(host: &dyn Host, setup: &Setup, when: When) -> Result<Report, String> {
    let facts = facts(host, setup, when);
    let had = setup.plist().exists() || facts.loaded;
    let plan = uninstall_plan(when, facts);
    for step in &plan {
        carry_out(host, setup, *step)?;
    }
    let plist = setup.plist();
    let message = match (had, plan.contains(&Step::Bootout)) {
        (false, _) => "the launch agent was not installed; nothing to do".to_owned(),
        (true, true) => format!(
            "unloaded the launch agent, which stops its daemon, and removed {}; micwm no \
             longer starts at login",
            plist.display()
        ),
        (true, false) => format!(
            "removed {}; micwm no longer starts at login",
            plist.display()
        ),
    };
    Ok(Report {
        message,
        state: state(host, setup),
    })
}

/// Carries out one step; returns a line to tell people, if any.
fn carry_out(host: &dyn Host, setup: &Setup, step: Step) -> Result<Option<String>, String> {
    match step {
        Step::StopDaemon(pid) => stop_daemon(host, pid).map(Some),
        Step::WritePlist => {
            let log = log_file(Some(&setup.home));
            create_parent(&log)?;
            write_plist(&setup.plist(), &plist_text(&setup.exe, &log)).map(|()| None)
        }
        Step::Bootout => {
            bootout(host, setup);
            Ok(None)
        }
        Step::Bootstrap => bootstrap(host, setup).map(|()| None),
        Step::RemovePlist => remove_plist(&setup.plist()).map(|()| None),
    }
}

fn stop_daemon(host: &dyn Host, pid: u32) -> Result<String, String> {
    host.stop_daemon()
        .map_err(|error| format!("cannot stop the daemon (pid {pid}): {error}"))?;
    if wait(host, DAEMON_GONE, || host.daemon_pid().is_none()) {
        Ok(format!(
            "stopped the daemon that ran outside launchd (pid {pid})"
        ))
    } else {
        Err(format!(
            "the daemon (pid {pid}) did not stop; stop it with `micwm server stop` and \
             try again"
        ))
    }
}

/// Creates the directory `path` goes in: launchd opens the log but does not create its
/// directory.
fn create_parent(path: &Path) -> Result<(), String> {
    match path.parent() {
        Some(dir) => fs::create_dir_all(dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display())),
        None => Ok(()),
    }
}

/// Writes the plist next to its place and renames it there, so launchd never reads
/// half a file.
fn write_plist(plist: &Path, text: &str) -> Result<(), String> {
    create_parent(plist)?;
    let shown = plist.display();
    let cannot = |error: io::Error| format!("cannot write {shown}: {error}");
    let temp = plist.with_extension("plist.tmp");
    fs::write(&temp, text).map_err(cannot)?;
    fs::rename(&temp, plist).map_err(|error| {
        // Best effort: a leftover temporary file is overwritten by the next install.
        let _ = fs::remove_file(&temp);
        cannot(error)
    })
}

/// Not loaded is fine; when launchd does not let go in time the bootstrap still tries.
fn bootout(host: &dyn Host, setup: &Setup) {
    let service = setup.service();
    // Fails when the agent is not loaded, which is what is wanted.
    let _ = host.launchctl(&["bootout", &service]);
    wait(host, GONE, || host.launchctl(&["print", &service]).is_err());
}

fn bootstrap(host: &dyn Host, setup: &Setup) -> Result<(), String> {
    let domain = setup.domain();
    let plist = setup.plist();
    let plist = plist.to_string_lossy();
    let mut last = String::new();
    let loaded = wait(host, BOOTSTRAP, || {
        match host.launchctl(&["bootstrap", &domain, &plist]) {
            Ok(_) => true,
            Err(error) => {
                last = error;
                false
            }
        }
    });
    if loaded { Ok(()) } else { Err(last) }
}

fn remove_plist(plist: &Path) -> Result<(), String> {
    match fs::remove_file(plist) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot remove {}: {error}", plist.display())),
    }
}

#[cfg(test)]
mod tests;
