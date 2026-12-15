//! The arrangement across a restart, the layout file, and how it meets crash
//! recovery.

use std::fs;

use micwm_core::{Config, Input, Rect, WindowInfo};
use micwm_ipc::{Outcome, Reply, Request};

use super::{FULL, LEFT, RIGHT, Rig, parked, save_state};
use crate::layout_file::LayoutFile;
use crate::queue::DaemonInput;
use crate::seams::PlatformFailure;
use crate::testing::{Call, FakeConfig, FakePlatform, TempDir, info};

/// Each workspace as (name, visible, tiled window IDs).
fn arrangement(rig: &Rig) -> Vec<(String, bool, Vec<u32>)> {
    let mut workspaces = Vec::new();
    for workspace in rig.daemon.world().workspaces() {
        let tiled = workspace.tiled.iter().map(|id| id.0).collect();
        workspaces.push((workspace.name, workspace.visible, tiled));
    }
    workspaces
}

fn workspace(name: &str, visible: bool, tiled: &[u32]) -> (String, bool, Vec<u32>) {
    (name.to_owned(), visible, tiled.to_vec())
}

fn app(id: u32) -> WindowInfo {
    info(id, "com.example.app")
}

impl Rig {
    fn layout_file(&self) -> LayoutFile {
        LayoutFile::new(self.dir.path().join("state/layout.json"))
    }

    /// Stops the daemon the way `server stop` does, then starts a new one on the same
    /// files with `windows` on the desktop. The call record starts empty.
    fn restart(self, windows: Vec<WindowInfo>) -> Self {
        let Self {
            mut daemon,
            platform,
            source,
            dir,
            ..
        } = self;
        daemon.shutdown();
        drop(daemon);
        platform.take_calls();
        platform.state().windows = windows;
        let mut rig = Self::build(source, platform, dir);
        rig.daemon.start();
        rig
    }
}

/// Three windows: 1 and 2 on workspace 1, 3 on `web`, workspace 1 visible.
fn spread() -> Rig {
    let mut rig = Rig::with_windows(3);
    rig.ok("focus window:3");
    rig.ok("move-to-workspace web");
    rig.daemon.settle();
    rig.platform.take_calls();
    rig
}

#[test]
fn a_restart_restores_workspaces_and_parks_the_hidden_ones_again() {
    let rig = spread();
    let before = arrangement(&rig);
    assert_eq!(
        before,
        vec![workspace("1", true, &[1, 2]), workspace("web", false, &[3])]
    );

    let rig = rig.restart(vec![app(1), app(2), app(3)]);
    assert!(rig.layout_file().path().exists(), "a stop keeps the layout");
    assert_eq!(arrangement(&rig), before);
    let calls = rig.platform.take_calls();
    assert_eq!(calls.first(), Some(&Call::Sweep));
    for frame in [(1, LEFT), (2, RIGHT), (3, parked(FULL))] {
        assert!(
            calls.contains(&Call::SetFrame(frame.0, frame.1)),
            "{calls:?}"
        );
    }
    assert_eq!(
        rig.saved(),
        Some(vec![(3, FULL)]),
        "the parked one is on disk"
    );
}

#[test]
fn a_window_gone_since_is_dropped_and_a_new_one_is_tiled() {
    let rig = spread();
    let rig = rig.restart(vec![app(1), app(3), app(4)]);
    assert_eq!(
        arrangement(&rig),
        vec![workspace("1", true, &[1, 4]), workspace("web", false, &[3])]
    );
}

#[test]
fn a_window_id_reused_by_another_app_is_not_restored() {
    let rig = spread();
    let rig = rig.restart(vec![app(1), app(2), info(3, "com.example.other")]);
    assert_eq!(
        arrangement(&rig),
        vec![
            workspace("1", true, &[1, 2, 3]),
            workspace("web", false, &[])
        ]
    );
}

#[test]
fn a_corrupt_layout_file_falls_back_to_tiling_every_window() {
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("state")).unwrap();
    fs::write(dir.path().join("state/layout.json"), "{broken").unwrap();
    let platform = FakePlatform::new();
    platform.state().windows = vec![app(1), app(2)];
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, dir);
    rig.daemon.start();
    assert_eq!(
        rig.platform.take_calls(),
        vec![
            Call::Sweep,
            Call::SetFrame(1, LEFT),
            Call::SetFrame(2, RIGHT)
        ]
    );
    rig.daemon.settle();
    let saved = rig.layout_file().load().unwrap().unwrap();
    assert_eq!(
        saved,
        rig.daemon.world().snapshot(),
        "the next save replaces it"
    );
}

#[test]
fn a_layout_the_model_rejects_falls_back_to_tiling_every_window() {
    let rig = spread();
    let mut snapshot = rig.daemon.world().snapshot();
    snapshot.visible = "nowhere".to_owned();
    rig.layout_file().save(&snapshot).unwrap();
    let rig = rig.restart(vec![app(1), app(2), app(3)]);
    assert_eq!(arrangement(&rig), vec![workspace("1", true, &[1, 2, 3])]);
}

#[test]
fn nothing_is_saved_before_the_first_window_list() {
    let rig = spread();
    let saved = rig.layout_file().load().unwrap();
    let Rig {
        mut daemon,
        platform,
        source,
        dir,
        ..
    } = rig;
    daemon.shutdown();
    drop(daemon);
    // The list of all windows arrives late, as with the real backend.
    platform.state().background_sweeps = true;
    let mut rig = Rig::build(source, platform, dir);
    rig.daemon.start();
    rig.ok("workspace 5");
    rig.daemon.settle();
    assert_eq!(
        rig.layout_file().load().unwrap(),
        saved,
        "the old layout is kept"
    );

    rig.input(Input::Sweep(vec![app(1), app(2), app(3)]));
    assert_eq!(
        arrangement(&rig),
        vec![workspace("1", true, &[1, 2]), workspace("web", false, &[3])],
        "the first list restores, whatever happened before it"
    );
    rig.ok("workspace web");
    rig.daemon.settle();
    let now = rig.layout_file().load().unwrap().unwrap();
    assert_eq!(now.visible, "web");

    // A later list is a plain sweep, not a second restore.
    rig.input(Input::Sweep(vec![app(1), app(2), app(3)]));
    assert_eq!(rig.daemon.world().snapshot().visible, "web");
}

#[test]
fn the_layout_is_saved_once_per_change_not_per_settle() {
    let mut rig = spread();
    let path = rig.layout_file().path().to_path_buf();
    fs::remove_file(&path).unwrap();
    rig.daemon.settle();
    assert!(!path.exists(), "no change, no write");
    rig.ok("focus window:1");
    rig.ok("focus window:2");
    rig.daemon.settle();
    assert!(path.exists());
}

#[test]
fn update_handoff_requires_a_saved_layout() -> anyhow::Result<()> {
    let mut rig = spread();
    let path = rig.layout_file().path().to_path_buf();
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    rig.ok("focus window:1");
    rig.daemon.shutdown();
    anyhow::ensure!(!rig.daemon.shutdown_saved);
    Ok(())
}

#[test]
fn a_layout_that_cannot_be_written_is_tried_again_after_the_next_change() {
    let mut rig = spread();
    let path = rig.layout_file().path().to_path_buf();
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    rig.ok("focus window:1");
    rig.daemon.settle();
    assert!(path.is_dir(), "the failure is survived");
    fs::remove_dir(&path).unwrap();
    rig.ok("focus window:2");
    rig.daemon.settle();
    assert!(path.is_file());
}

#[test]
fn after_a_crash_hidden_windows_are_parked_again_and_visible_ones_stay_on_screen() {
    let rig = spread();
    // What a crash leaves while window 3 is parked and window 1 is on its way back on
    // screen: the layout, and a state file that holds both. The windows are still
    // where the crashed run put them.
    let Rig {
        mut daemon,
        platform,
        source,
        dir,
        ..
    } = rig;
    daemon.shutdown();
    drop(daemon);
    save_state(&dir, &[(1, LEFT), (3, FULL)]);
    platform.take_calls();
    let stranded = |id: u32, frame: Rect| WindowInfo {
        frame: parked(frame),
        ..app(id)
    };
    platform.state().windows = vec![stranded(1, LEFT), app(2), stranded(3, FULL)];
    let mut rig = Rig::build(source, platform, dir);
    rig.daemon.start();
    let calls = rig.platform.take_calls();
    assert_eq!(
        calls[..3],
        [
            Call::SetFrame(1, LEFT),
            Call::SetFrame(3, FULL),
            Call::Sweep
        ],
        "the recovery comes first"
    );
    let mut last = std::collections::BTreeMap::new();
    for call in &calls {
        if let Call::SetFrame(window, frame) = call {
            last.insert(*window, *frame);
        }
    }
    assert_eq!(last.get(&1), Some(&LEFT), "visible: on screen");
    assert_eq!(last.get(&3), Some(&parked(FULL)), "hidden: parked again");
    assert_eq!(rig.saved(), Some(vec![(3, FULL)]));
    assert_eq!(
        arrangement(&rig),
        vec![workspace("1", true, &[1, 2]), workspace("web", false, &[3])]
    );
}

#[test]
fn a_menu_bar_command_is_applied_and_a_failing_one_changes_nothing() {
    let mut rig = spread();
    let command = "workspace web".parse().unwrap();
    rig.daemon.handle(DaemonInput::Command(command));
    assert_eq!(rig.daemon.world().snapshot().visible, "web");
    let revision = rig.daemon.world().revision();
    let unknown = "focus window:99".parse().unwrap();
    rig.daemon.handle(DaemonInput::Command(unknown));
    assert_eq!(rig.daemon.world().revision(), revision);
}

#[test]
fn failures_show_in_status_and_each_is_logged_once() {
    let mut rig = Rig::with_windows(1);
    let failure = PlatformFailure {
        what: "com.example.app: read AXWindows: kAXErrorCannotComplete (-25204)".to_owned(),
        count: 3,
    };
    rig.platform.state().failures = vec![failure.clone()];
    let status = rig.status();
    assert_eq!(status.ax_recent_failures, vec![failure.to_string()]);
    assert!(status.ax_recent_failures[0].ends_with(" x3"));
    rig.daemon.settle();
    rig.daemon.settle();
    assert_eq!(rig.daemon.failures_logged.len(), 1);
    assert!(rig.daemon.failures_logged.contains(&failure.what));
    let once = PlatformFailure {
        count: 1,
        ..failure
    };
    assert_eq!(once.to_string(), once.what);
}

#[test]
fn run_and_stop_save_the_layout() {
    let mut rig = spread();
    let path = rig.layout_file().path().to_path_buf();
    fs::remove_file(&path).unwrap();
    let (sender, inputs) = crate::queue::queue();
    let (reply, answers) = std::sync::mpsc::channel();
    sender
        .send(DaemonInput::Command("workspace web".parse().unwrap()))
        .unwrap();
    sender
        .send(DaemonInput::Request {
            request: Request::Stop,
            reply,
        })
        .unwrap();
    rig.daemon.run(&inputs);
    assert_eq!(answers.recv().unwrap().result, Outcome::Ok(Reply::Done));
    let saved = LayoutFile::new(path).load().unwrap().unwrap();
    assert_eq!(saved.visible, "web", "a stop saves what changed");
}
