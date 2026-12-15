//! The Finder start against a fake alert and fake programs, in a temporary folder.

use std::cell::RefCell;

use super::*;
use crate::testing::TempDir;

#[test]
fn a_transient_bundle_offers_the_move_whatever_else_is_true() {
    let bundle = PathBuf::from("/Volumes/micwm/micwm.app");
    for running in [false, true] {
        for agent in [false, true] {
            assert_eq!(
                next(&Location::Transient(bundle.clone()), running, agent),
                Next::OfferMove(bundle.clone())
            );
        }
    }
}

#[test]
fn a_running_daemon_gets_the_setup_window_then_the_agent_then_this_process() {
    let installed = Location::Bundle(PathBuf::from("/Applications/micwm.app"));
    for location in [installed, Location::Loose] {
        assert_eq!(next(&location, true, true), Next::Setup);
        assert_eq!(next(&location, true, false), Next::Setup);
        assert_eq!(next(&location, false, true), Next::StartAgent);
        assert_eq!(next(&location, false, false), Next::Run);
    }
}

fn folders(system_writable: bool) -> Folders {
    Folders {
        system: PathBuf::from("/Applications"),
        user: PathBuf::from("/Users/o/Applications"),
        system_writable,
    }
}

#[test]
fn the_target_is_an_existing_copy_then_the_writable_folder() {
    let system = PathBuf::from("/Applications/micwm.app");
    let user = PathBuf::from("/Users/o/Applications/micwm.app");
    assert_eq!(folders(true).target(|_| false), system);
    assert_eq!(folders(false).target(|_| false), user);
    assert_eq!(folders(true).target(|path| path == user), user);
    assert_eq!(folders(true).target(|_| true), system);
    // A copy in /Applications that cannot be replaced is left alone.
    assert_eq!(folders(false).target(|path| path == system), user);
}

#[test]
fn staging_sits_next_to_the_target() {
    let (new, old) = staging(Path::new("/Applications/micwm.app"));
    assert_eq!(new, PathBuf::from("/Applications/.micwm.app.new"));
    assert_eq!(old, PathBuf::from("/Applications/.micwm.app.old"));
}

/// Answers the alert, "copies" by writing a `version` file, and records every run.
struct FakeMover {
    answer: Result<Answer, String>,
    /// The program whose run fails.
    failing: Option<&'static str>,
    runs: RefCell<Vec<String>>,
}

impl FakeMover {
    fn answering(answer: Answer) -> Self {
        Self {
            answer: Ok(answer),
            failing: None,
            runs: RefCell::new(Vec::new()),
        }
    }

    fn failing(program: &'static str) -> Self {
        Self {
            failing: Some(program),
            ..Self::answering(Answer::Move)
        }
    }

    fn programs(&self) -> Vec<String> {
        self.runs
            .borrow()
            .iter()
            .map(|run| run.split(' ').next().unwrap().to_owned())
            .collect()
    }
}

impl Mover for FakeMover {
    fn ask(&self) -> Result<Answer, String> {
        self.answer.clone()
    }

    fn run(&self, program: &str, args: &[&OsStr]) -> Result<(), String> {
        let name = program.rsplit('/').next().unwrap();
        let shown: Vec<String> = args.iter().map(|a| a.to_string_lossy().into()).collect();
        self.runs
            .borrow_mut()
            .push(format!("{name} {}", shown.join(" ")));
        if name == "ditto" {
            // Even a failed copy may leave half a bundle.
            fs::create_dir_all(args[1]).unwrap();
            let version = fs::read_to_string(Path::new(args[0]).join("version")).unwrap();
            fs::write(Path::new(args[1]).join("version"), version).unwrap();
        }
        if self.failing == Some(name) {
            return Err(format!("{name} failed"));
        }
        Ok(())
    }
}

/// A source bundle with version `new`, and an Applications folder.
fn rig() -> (TempDir, PathBuf, PathBuf) {
    let temp = TempDir::new();
    let bundle = temp.path().join("Volumes/micwm/micwm.app");
    fs::create_dir_all(&bundle).unwrap();
    fs::write(bundle.join("version"), "new").unwrap();
    let target = temp.path().join("Applications/micwm.app");
    (temp, bundle, target)
}

fn version(app: &Path) -> String {
    fs::read_to_string(app.join("version")).unwrap()
}

#[test]
fn quit_changes_nothing() {
    let (_temp, bundle, target) = rig();
    let mover = FakeMover::answering(Answer::Quit);
    assert_eq!(relocate(&mover, &bundle, &target).unwrap(), "");
    assert!(mover.runs.borrow().is_empty());
    assert!(!target.exists());
}

#[test]
fn an_alert_that_cannot_be_shown_is_an_error() {
    let (_temp, bundle, target) = rig();
    let mover = FakeMover {
        answer: Err("not on the main thread".to_owned()),
        ..FakeMover::answering(Answer::Move)
    };
    assert_eq!(
        relocate(&mover, &bundle, &target).unwrap_err(),
        "not on the main thread"
    );
}

#[test]
fn a_move_copies_clears_the_quarantine_and_opens_the_copy() {
    let (_temp, bundle, target) = rig();
    let mover = FakeMover::answering(Answer::Move);
    let said = relocate(&mover, &bundle, &target).unwrap();
    assert_eq!(said, format!("moved micwm to {}", target.display()));
    assert_eq!(version(&target), "new");
    let (new, old) = staging(&target);
    assert_eq!(
        *mover.runs.borrow(),
        [
            format!("ditto {} {}", bundle.display(), new.display()),
            format!("xattr -dr com.apple.quarantine {}", new.display()),
            format!("open {}", target.display()),
        ]
    );
    assert!(!new.exists());
    assert!(!old.exists());
}

#[test]
fn an_older_copy_is_replaced_and_a_leftover_is_cleared_first() {
    let (_temp, bundle, target) = rig();
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("version"), "old").unwrap();
    let (new, old) = staging(&target);
    fs::create_dir_all(&new).unwrap();
    fs::write(new.join("stale"), "").unwrap();
    fs::create_dir_all(&old).unwrap();
    relocate(&FakeMover::answering(Answer::Move), &bundle, &target).unwrap();
    assert_eq!(version(&target), "new");
    assert!(!target.join("stale").exists());
    assert!(!old.exists());
}

#[test]
fn a_failed_copy_keeps_the_older_app_and_cleans_up() {
    let (_temp, bundle, target) = rig();
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("version"), "old").unwrap();
    let mover = FakeMover::failing("ditto");
    let error = relocate(&mover, &bundle, &target).unwrap_err();
    assert_eq!(error, "ditto failed");
    assert_eq!(version(&target), "old");
    assert!(!staging(&target).0.exists());
    assert_eq!(mover.programs(), ["ditto"]);
}

#[test]
fn a_quarantine_that_stays_does_not_stop_the_move() {
    let (_temp, bundle, target) = rig();
    let mover = FakeMover::failing("xattr");
    relocate(&mover, &bundle, &target).unwrap();
    assert_eq!(version(&target), "new");
    assert_eq!(mover.programs(), ["ditto", "xattr", "open"]);
}

#[test]
fn a_copy_that_does_not_open_is_an_error_but_stays() {
    let (_temp, bundle, target) = rig();
    let error = relocate(&FakeMover::failing("open"), &bundle, &target).unwrap_err();
    assert_eq!(error, "open failed");
    assert_eq!(version(&target), "new");
}

#[test]
fn an_applications_folder_that_cannot_be_made_is_an_error() {
    let (temp, bundle, _) = rig();
    fs::write(temp.path().join("Applications"), "a file").unwrap();
    let target = temp.path().join("Applications/micwm.app");
    let mover = FakeMover::answering(Answer::Move);
    let error = relocate(&mover, &bundle, &target).unwrap_err();
    assert!(error.starts_with("cannot create"), "{error}");
    assert!(mover.runs.borrow().is_empty());
}

#[test]
fn a_leftover_that_cannot_be_removed_is_an_error() {
    let (_temp, bundle, target) = rig();
    let (new, _) = staging(&target);
    fs::create_dir_all(new.parent().unwrap()).unwrap();
    // A file where a directory is expected cannot be removed as a directory.
    fs::write(&new, "a file").unwrap();
    let error = relocate(&FakeMover::answering(Answer::Move), &bundle, &target).unwrap_err();
    assert!(error.starts_with("cannot remove"), "{error}");
}

#[test]
fn a_swap_that_fails_puts_the_older_app_back() {
    let temp = TempDir::new();
    let target = temp.path().join("micwm.app");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("version"), "old").unwrap();
    let (new, old) = staging(&target);
    // Nothing at `new`: the second rename fails.
    let error = swap(&new, &target, &old).unwrap_err();
    assert!(error.starts_with("cannot move micwm.app to"), "{error}");
    assert_eq!(version(&target), "old");
    assert!(!old.exists());
}

#[test]
fn a_swap_into_an_empty_place_that_fails_is_an_error() {
    let temp = TempDir::new();
    let target = temp.path().join("micwm.app");
    let (new, old) = staging(&target);
    assert!(swap(&new, &target, &old).is_err());
}
