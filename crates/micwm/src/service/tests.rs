//! The service commands against a fake launchd and daemon, in a temporary home.

use std::cell::{Cell, RefCell};
use std::fs;
use std::process::Command;

use super::*;
use crate::testing::TempDir;

const EXE: &str = "/Applications/micwm.app/Contents/MacOS/micwm";

/// launchd and the daemon as far as the service commands see them.
#[derive(Default)]
struct FakeHost {
    /// Whether the agent is loaded.
    loaded: Cell<bool>,
    /// The pid of the agent's daemon while it is loaded.
    agent_pid: Cell<Option<u32>>,
    /// How many `print`s still show an agent after its bootout.
    lingers: Cell<u32>,
    /// How many `bootstrap`s fail before one works; `u32::MAX` for all.
    bootstrap_failures: Cell<u32>,
    /// The daemon on the socket.
    daemon: Cell<Option<u32>>,
    /// Whether `stop_daemon` fails.
    stop_fails: Cell<bool>,
    /// Whether the daemon ignores a stop.
    stuck: Cell<bool>,
    /// Every launchctl call and stop, in order.
    calls: RefCell<Vec<String>>,
    /// The waits.
    sleeps: RefCell<Vec<Duration>>,
}

impl FakeHost {
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }

    fn print(&self) -> Result<String, String> {
        if !self.loaded.get() {
            if self.lingers.get() > 0 {
                self.lingers.set(self.lingers.get() - 1);
                return Ok("\tstate = stopping\n".to_owned());
            }
            return Err("Could not find service".to_owned());
        }
        Ok(self
            .agent_pid
            .get()
            .map_or_else(String::new, |pid| format!("\tpid = {pid}\n")))
    }

    fn bootstrap(&self) -> Result<String, String> {
        let left = self.bootstrap_failures.get();
        if left > 0 {
            self.bootstrap_failures.set(left.saturating_sub(1));
            return Err("Bootstrap failed: 5: Input/output error".to_owned());
        }
        self.loaded.set(true);
        self.agent_pid.set(Some(77));
        Ok(String::new())
    }
}

impl Host for FakeHost {
    fn launchctl(&self, args: &[&str]) -> Result<String, String> {
        self.calls.borrow_mut().push(args.join(" "));
        match args.first().copied() {
            Some("print") => self.print(),
            Some("bootstrap") => self.bootstrap(),
            Some("bootout") if self.loaded.get() => {
                self.loaded.set(false);
                self.agent_pid.set(None);
                Ok(String::new())
            }
            Some(other) => Err(format!("{other}: not loaded")),
            None => Err("no arguments".to_owned()),
        }
    }

    fn daemon_pid(&self) -> Option<u32> {
        self.daemon.get()
    }

    fn stop_daemon(&self) -> Result<(), String> {
        self.calls.borrow_mut().push("stop".to_owned());
        if self.stop_fails.get() {
            return Err("connection refused".to_owned());
        }
        if !self.stuck.get() {
            self.daemon.set(None);
        }
        Ok(())
    }

    fn sleep(&self, interval: Duration) {
        self.sleeps.borrow_mut().push(interval);
    }
}

fn setup(home: &Path) -> Setup {
    Setup {
        home: home.to_owned(),
        exe: PathBuf::from(EXE),
        uid: 501,
    }
}

const PRINT: &str = "print gui/501/dev.micovi.micwm";
const BOOTOUT: &str = "bootout gui/501/dev.micovi.micwm";

fn bootstrap_call(home: &Path) -> String {
    format!("bootstrap gui/501 {}", plist_path(home).display())
}

#[test]
fn the_location_tells_a_bundle_from_a_disk_image_and_a_loose_binary() {
    let at = |exe: &str| locate(Path::new(exe));
    assert_eq!(at("/r/target/release/micwm"), Location::Loose);
    assert_eq!(
        at(EXE),
        Location::Bundle(PathBuf::from("/Applications/micwm.app"))
    );
    assert_eq!(
        at("/Volumes/micwm 0.1/micwm.app/Contents/MacOS/micwm"),
        Location::Transient(PathBuf::from("/Volumes/micwm 0.1/micwm.app"))
    );
    let translocated = "/private/var/folders/x/T/AppTranslocation/1234/d/micwm.app";
    assert_eq!(
        at(&format!("{translocated}/Contents/MacOS/micwm")),
        Location::Transient(PathBuf::from(translocated))
    );
    // A folder that only starts with the name is no volume.
    assert_eq!(
        at("/VolumesX/micwm.app/Contents/MacOS/micwm"),
        Location::Bundle(PathBuf::from("/VolumesX/micwm.app"))
    );
}

#[test]
fn the_plist_runs_the_daemon_and_escapes_paths() {
    let text = plist_text(
        Path::new("/A & B/micwm.app/Contents/MacOS/micwm"),
        Path::new("/h/<log>"),
    );
    assert!(
        text.contains("<string>/A &amp; B/micwm.app/Contents/MacOS/micwm</string>"),
        "{text}"
    );
    assert!(text.contains("<string>/h/&lt;log&gt;</string>"), "{text}");
    for needle in [
        "<string>dev.micovi.micwm</string>",
        "<string>server</string>\n\t\t<string>run</string>",
        "<key>RunAtLoad</key>\n\t<true/>",
        "<key>SuccessfulExit</key>\n\t\t<false/>",
    ] {
        assert!(text.contains(needle), "{needle}");
    }
}

#[test]
fn the_plist_is_valid_for_plutil() {
    let temp = TempDir::new();
    let path = temp.path().join("agent.plist");
    fs::write(
        &path,
        plist_text(Path::new("/A & B/micwm"), Path::new("/l/x.log")),
    )
    .unwrap();
    let status = Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(&path)
        .output()
        .unwrap();
    assert!(status.status.success(), "{status:?}");
}

#[test]
fn the_pid_is_read_from_launchctl_print() {
    let text = "gui/501/dev.micovi.micwm = {\n\tstate = running\n\tpid = 4242\n}";
    assert_eq!(print_pid(text), Some(4242));
    assert_eq!(print_pid("\tstate = not running\n"), None);
    assert_eq!(print_pid("\tpid = x\n"), None);
}

#[test]
fn install_plans_stop_only_a_daemon_launchd_does_not_own() {
    let fresh = Facts::default();
    assert_eq!(
        install_plan(When::Now, fresh),
        [Step::WritePlist, Step::Bootstrap]
    );
    let foreign = Facts {
        loaded: true,
        agent_pid: None,
        daemon_pid: Some(9),
    };
    assert_eq!(
        install_plan(When::Now, foreign),
        [
            Step::StopDaemon(9),
            Step::WritePlist,
            Step::Bootout,
            Step::Bootstrap
        ]
    );
    let own = Facts {
        loaded: true,
        agent_pid: Some(9),
        daemon_pid: Some(9),
    };
    assert_eq!(
        install_plan(When::Now, own),
        [Step::WritePlist, Step::Bootout, Step::Bootstrap]
    );
    assert_eq!(install_plan(When::AtLogin, foreign), [Step::WritePlist]);
}

#[test]
fn uninstall_plans_boot_out_only_now_and_when_loaded() {
    let loaded = Facts {
        loaded: true,
        ..Facts::default()
    };
    assert_eq!(
        uninstall_plan(When::Now, loaded),
        [Step::Bootout, Step::RemovePlist]
    );
    assert_eq!(
        uninstall_plan(When::Now, Facts::default()),
        [Step::RemovePlist]
    );
    assert_eq!(uninstall_plan(When::AtLogin, loaded), [Step::RemovePlist]);
}

#[test]
fn install_refuses_outside_a_bundle_and_from_a_disk_image() {
    let temp = TempDir::new();
    let host = FakeHost::default();
    let mut loose = setup(temp.path());
    loose.exe = PathBuf::from("/r/target/release/micwm");
    let error = install(&host, &loose, When::Now).unwrap_err();
    assert!(error.contains("scripts/bundle.sh"), "{error}");
    let mut mounted = setup(temp.path());
    mounted.exe = PathBuf::from("/Volumes/micwm/micwm.app/Contents/MacOS/micwm");
    let error = install(&host, &mounted, When::Now).unwrap_err();
    assert!(error.contains("move micwm.app to Applications"), "{error}");
    assert!(host.calls().is_empty());
    assert!(!plist_path(temp.path()).exists());
}

#[test]
fn a_fresh_install_writes_the_plist_and_bootstraps_it() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    let report = install(&host, &setup(home), When::Now).unwrap();
    let plist = plist_path(home);
    let log = home.join("Library/Logs/micwm/micwm.log");
    assert_eq!(
        fs::read_to_string(&plist).unwrap(),
        plist_text(Path::new(EXE), &log)
    );
    assert!(!plist.with_extension("plist.tmp").exists());
    assert_eq!(host.calls(), [PRINT, &bootstrap_call(home), PRINT]);
    assert!(report.message.contains("launchd started the daemon"));
    assert_eq!(
        report.state,
        State {
            installed: true,
            loaded: true,
            pid: Some(77),
            plist,
        }
    );
}

#[test]
fn a_reinstall_stops_a_foreign_daemon_and_waits_for_launchd() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    host.loaded.set(true);
    host.daemon.set(Some(9));
    host.lingers.set(2);
    host.bootstrap_failures.set(2);
    let report = install(&host, &setup(home), When::Now).unwrap();
    let bootstrap = bootstrap_call(home);
    assert_eq!(
        host.calls(),
        [
            PRINT, "stop", BOOTOUT, PRINT, PRINT, PRINT, &bootstrap, &bootstrap, &bootstrap, PRINT
        ]
    );
    assert!(
        report
            .message
            .starts_with("stopped the daemon that ran outside launchd (pid 9)\n"),
        "{}",
        report.message
    );
    assert_eq!(
        *host.sleeps.borrow(),
        [
            GONE.interval,
            GONE.interval,
            BOOTSTRAP.interval,
            BOOTSTRAP.interval
        ]
    );
}

#[test]
fn a_bootstrap_that_keeps_failing_reports_launchctl() {
    let temp = TempDir::new();
    let host = FakeHost::default();
    host.bootstrap_failures.set(u32::MAX);
    let error = install(&host, &setup(temp.path()), When::Now).unwrap_err();
    assert_eq!(error, "Bootstrap failed: 5: Input/output error");
    let tries = host
        .calls()
        .iter()
        .filter(|call| call.starts_with("bootstrap"))
        .count();
    assert_eq!(tries, 5);
    assert_eq!(host.sleeps.borrow().len(), 4);
}

#[test]
fn launchd_that_never_lets_go_still_gets_the_bootstrap() {
    let temp = TempDir::new();
    let host = FakeHost::default();
    host.loaded.set(true);
    host.lingers.set(u32::MAX);
    host.bootstrap_failures.set(0);
    install(&host, &setup(temp.path()), When::Now).unwrap();
    let waits = host
        .sleeps
        .borrow()
        .iter()
        .filter(|wait| **wait == GONE.interval)
        .count();
    assert_eq!(waits, 49);
}

#[test]
fn a_daemon_that_cannot_be_stopped_stops_the_install() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    host.daemon.set(Some(9));
    host.stop_fails.set(true);
    let error = install(&host, &setup(home), When::Now).unwrap_err();
    assert_eq!(error, "cannot stop the daemon (pid 9): connection refused");
    assert!(!plist_path(home).exists());

    host.stop_fails.set(false);
    host.stuck.set(true);
    let error = install(&host, &setup(home), When::Now).unwrap_err();
    assert!(
        error.starts_with("the daemon (pid 9) did not stop"),
        "{error}"
    );
    assert_eq!(host.sleeps.borrow().len(), 49);
    assert!(!plist_path(home).exists());
}

#[test]
fn a_plist_that_cannot_be_written_is_an_error() {
    let temp = TempDir::new();
    let home = temp.path();
    fs::write(home.join("Library"), "a file where the directory should be").unwrap();
    let host = FakeHost::default();
    let error = install(&host, &setup(home), When::Now).unwrap_err();
    assert!(error.starts_with("cannot create"), "{error}");
    assert!(
        !host
            .calls()
            .iter()
            .any(|call| call.starts_with("bootstrap"))
    );
}

#[test]
fn a_plist_whose_place_is_taken_is_an_error() {
    let temp = TempDir::new();
    let home = temp.path();
    fs::create_dir_all(plist_path(home)).unwrap();
    let error = install(&FakeHost::default(), &setup(home), When::AtLogin).unwrap_err();
    assert!(error.starts_with("cannot write"), "{error}");
    assert!(!plist_path(home).with_extension("plist.tmp").exists());
}

#[test]
fn the_install_creates_the_log_directory() {
    let temp = TempDir::new();
    let home = temp.path();
    install(&FakeHost::default(), &setup(home), When::AtLogin).unwrap();
    assert!(home.join("Library/Logs/micwm").is_dir());
}

#[test]
fn at_login_only_writes_and_removes_the_plist() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    // A daemon on the socket is the caller itself; it is never asked.
    host.daemon.set(Some(9));
    let report = install(&host, &setup(home), When::AtLogin).unwrap();
    assert!(plist_path(home).is_file());
    assert!(report.message.contains("from the next one on"));
    assert!(report.state.installed);
    assert_eq!(host.calls(), [PRINT]);

    host.loaded.set(true);
    let report = uninstall(&host, &setup(home), When::AtLogin).unwrap();
    assert!(!plist_path(home).exists());
    assert!(!report.state.installed);
    assert!(!host.calls().contains(&BOOTOUT.to_owned()));
}

#[test]
fn uninstall_boots_out_and_removes_the_plist() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    install(&host, &setup(home), When::Now).unwrap();
    host.calls.borrow_mut().clear();
    let report = uninstall(&host, &setup(home), When::Now).unwrap();
    assert_eq!(host.calls(), [PRINT, BOOTOUT, PRINT, PRINT]);
    assert!(!plist_path(home).exists());
    assert!(
        report.message.starts_with("unloaded the launch agent"),
        "{}",
        report.message
    );
    assert!(!report.state.loaded);
}

#[test]
fn uninstall_without_an_agent_has_nothing_to_do() {
    let temp = TempDir::new();
    let host = FakeHost::default();
    let report = uninstall(&host, &setup(temp.path()), When::Now).unwrap();
    assert_eq!(
        report.message,
        "the launch agent was not installed; nothing to do"
    );
}

#[test]
fn a_plist_that_cannot_be_removed_is_an_error() {
    let temp = TempDir::new();
    let home = temp.path();
    fs::create_dir_all(plist_path(home)).unwrap();
    let host = FakeHost::default();
    let error = uninstall(&host, &setup(home), When::AtLogin).unwrap_err();
    assert!(error.starts_with("cannot remove"), "{error}");
}

#[test]
fn uninstall_at_login_says_it_only_removed_the_plist() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    host.loaded.set(true);
    install(&host, &setup(home), When::AtLogin).unwrap();
    let report = uninstall(&host, &setup(home), When::AtLogin).unwrap();
    assert!(report.message.starts_with("removed"), "{}", report.message);
}

#[test]
fn status_says_where_the_agent_stands() {
    let temp = TempDir::new();
    let home = temp.path();
    let host = FakeHost::default();
    let report = status(&host, &setup(home));
    assert!(!report.state.installed);
    let plist = plist_path(home);
    assert_eq!(
        report.message,
        format!(
            "launch agent: not installed (no {})\nlaunchd: not loaded",
            plist.display()
        )
    );
    install(&host, &setup(home), When::Now).unwrap();
    assert_eq!(
        status(&host, &setup(home)).message,
        format!(
            "launch agent: installed ({})\nlaunchd: loaded, the daemon runs as pid 77",
            plist.display()
        )
    );
    host.agent_pid.set(None);
    assert!(
        status(&host, &setup(home))
            .message
            .ends_with("launchd: loaded, the daemon does not run")
    );
}

#[test]
fn the_state_serializes_for_json() {
    let state = State {
        installed: true,
        loaded: false,
        pid: None,
        plist: PathBuf::from("/h/a.plist"),
    };
    assert_eq!(
        serde_json::to_string(&state).unwrap(),
        r#"{"installed":true,"loaded":false,"pid":null,"plist":"/h/a.plist"}"#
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
