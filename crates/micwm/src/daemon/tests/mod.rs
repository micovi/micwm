//! The daemon against the fake platform.

mod hud;
mod layout;
mod monitors;

use std::fs;
use std::sync::mpsc::{self, sync_channel};

use micwm_core::{
    BorderStyle, Config, Input, LockState, MonitorId, MonitorInfo, NativeState, Pid, PlatformError,
    Rect, SettledBy, WindowId, WindowInfo,
};
use micwm_ipc::{ErrorKind, Event, EventKind, Outcome, Reply, Request, Response, WindowState};

use super::*;
use crate::seams::{Border, DesktopStatus, SweepReason};
use crate::state_file::{Frames, StateFile};
use crate::testing::{
    Call, FakeConfig, FakeHotkeys, FakePlatform, SCREEN, TempDir, config, floating, info,
};
use crate::whoami::ParentLookup;

const FULL: Rect = Rect::new(8, 8, 784, 584);
const LEFT: Rect = Rect::new(8, 8, 388, 584);
const RIGHT: Rect = Rect::new(404, 8, 388, 584);

fn parked(frame: Rect) -> Rect {
    Rect::new(799, 599, frame.w, frame.h)
}

struct Rig {
    daemon: Daemon<FakePlatform>,
    platform: FakePlatform,
    hotkeys: FakeHotkeys,
    source: FakeConfig,
    dir: TempDir,
}

impl Rig {
    /// A daemon that is built and not started.
    fn build(source: FakeConfig, platform: FakePlatform, dir: TempDir) -> Self {
        let hotkeys = FakeHotkeys::default();
        let daemon = Daemon::new(
            platform.clone(),
            Box::new(source.clone()),
            Box::new(hotkeys.clone()),
            DaemonOptions {
                state_path: dir.path().join("state/state.json"),
                layout_path: dir.path().join("state/layout.json"),
            },
        );
        Self {
            daemon,
            platform,
            hotkeys,
            source,
            dir,
        }
    }

    /// A started daemon with no windows and an empty call record.
    fn started(config: Config) -> Self {
        let mut rig = Self::build(FakeConfig::new(config), FakePlatform::new(), TempDir::new());
        rig.daemon.start();
        rig.platform.take_calls();
        rig
    }

    fn with_windows(count: u32) -> Self {
        let mut rig = Self::started(Config::default());
        for id in 1..=count {
            rig.input(Input::WindowAppeared(info(id, "com.example.app")));
        }
        rig.platform.take_calls();
        rig
    }

    fn input(&mut self, input: Input) {
        assert_eq!(
            self.daemon.handle(DaemonInput::Platform(input)),
            Flow::Continue
        );
    }

    fn request(&mut self, request: Request) -> Response {
        let (reply, answers) = mpsc::channel();
        self.daemon.handle(DaemonInput::Request { request, reply });
        answers.recv().unwrap()
    }

    fn command(&mut self, text: &str) -> Response {
        self.request(Request::Command {
            text: text.to_owned(),
        })
    }

    fn ok(&mut self, text: &str) {
        let response = self.command(text);
        assert_eq!(response.result, Outcome::Ok(Reply::Done), "{text}");
    }

    fn error(&mut self, request: Request) -> (ErrorKind, String) {
        let error = self.request(request).into_result().unwrap_err();
        (error.kind, error.message)
    }

    fn frames_set(&self) -> Vec<(u32, Rect)> {
        let mut frames = Vec::new();
        for call in self.platform.take_calls() {
            if let Call::SetFrame(window, frame) = call {
                frames.push((window, frame));
            }
        }
        frames
    }

    fn state_file(&self) -> StateFile {
        StateFile::new(self.dir.path().join("state/state.json"))
    }

    fn saved(&self) -> Option<Vec<(u32, Rect)>> {
        let frames = self.state_file().load().unwrap()?;
        Some(frames.iter().map(|(id, frame)| (id.0, *frame)).collect())
    }

    fn window(&mut self, id: u32) -> micwm_ipc::WindowView {
        let reply = self
            .request(Request::Inspect {
                target: format!("window:{id}"),
            })
            .into_result()
            .unwrap();
        let Reply::Window(view) = reply else {
            panic!("not a window: {reply:?}");
        };
        view
    }

    fn status(&mut self) -> micwm_ipc::StatusView {
        let Reply::Status(status) = self.request(Request::Status).into_result().unwrap() else {
            panic!("not a status");
        };
        status
    }
}

fn save_state(dir: &TempDir, frames: &[(u32, Rect)]) {
    let frames: Frames = frames
        .iter()
        .map(|(id, frame)| (WindowId(*id), *frame))
        .collect();
    StateFile::new(dir.path().join("state/state.json"))
        .save(&frames)
        .unwrap();
}

// --- tiling -----------------------------------------------------------------------

#[test]
fn a_window_that_appears_gets_the_whole_area() {
    let mut rig = Rig::started(Config::default());
    rig.input(Input::WindowAppeared(info(1, "com.example.app")));
    assert_eq!(rig.platform.take_calls(), vec![Call::SetFrame(1, FULL)]);
}

#[test]
fn two_windows_tile_side_by_side() {
    let mut rig = Rig::started(Config::default());
    rig.input(Input::WindowAppeared(info(1, "com.example.app")));
    rig.input(Input::WindowAppeared(info(2, "com.example.app")));
    assert_eq!(
        rig.frames_set(),
        vec![(1, FULL), (1, LEFT), (2, RIGHT)],
        "the first window shrinks when the second arrives"
    );
}

#[test]
fn the_first_sweep_tiles_the_windows_that_already_exist() {
    let platform = FakePlatform::new();
    platform.state().windows = vec![info(1, "a"), info(2, "b")];
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, TempDir::new());
    assert_eq!(rig.platform.take_calls(), vec![], "new touches no window");
    rig.daemon.start();
    assert_eq!(
        rig.platform.take_calls(),
        vec![
            Call::Sweep,
            Call::SetFrame(1, LEFT),
            Call::SetFrame(2, RIGHT)
        ]
    );
}

#[test]
fn focus_and_close_commands_reach_the_platform() {
    let mut rig = Rig::with_windows(2);
    rig.ok("focus left");
    assert_eq!(rig.platform.take_calls(), vec![Call::Focus(1)]);
    rig.ok("close");
    assert_eq!(rig.platform.take_calls(), vec![Call::Close(1)]);
    rig.input(Input::WindowGone(WindowId(1)));
    assert_eq!(
        rig.platform.take_calls(),
        vec![Call::SetFrame(2, FULL), Call::Focus(2)]
    );
}

#[test]
fn exec_reaches_the_platform_and_a_failure_keeps_the_daemon_going() {
    let mut rig = Rig::with_windows(2);
    rig.ok("exec open -a Terminal");
    assert_eq!(
        rig.platform.take_calls(),
        vec![Call::Exec("open -a Terminal".to_owned())]
    );
    rig.platform.state().exec_error = Some("cannot start /bin/sh".to_owned());
    rig.ok("exec   say  hi ");
    assert_eq!(
        rig.platform.take_calls(),
        vec![Call::Exec("say  hi".to_owned())]
    );
    rig.ok("focus left");
    assert_eq!(rig.platform.take_calls(), vec![Call::Focus(1)]);
}

// --- the focus border ---------------------------------------------------------------

fn bordered() -> Config {
    let mut config = Config::default();
    config.settings.border = Some(BorderStyle::default());
    config
}

fn ring(window: u32, frame: Rect) -> Border {
    Border {
        window: WindowId(window),
        frame,
        style: BorderStyle::default(),
    }
}

#[test]
fn the_border_follows_the_focused_window_and_its_frame() {
    let mut rig = Rig::started(bordered());
    assert_eq!(rig.platform.take_borders(), vec![]);
    rig.input(Input::WindowAppeared(info(1, "a")));
    let seen = Rect::new(100, 100, 400, 300);
    assert_eq!(rig.platform.take_borders(), vec![Some(ring(1, seen))]);
    rig.input(Input::FrameObserved {
        id: WindowId(1),
        frame: FULL,
    });
    assert_eq!(rig.platform.take_borders(), vec![Some(ring(1, FULL))]);
    rig.input(Input::WindowAppeared(info(2, "b")));
    rig.input(Input::FrameObserved {
        id: WindowId(2),
        frame: RIGHT,
    });
    assert_eq!(
        rig.platform.take_borders(),
        vec![Some(ring(2, seen)), Some(ring(2, RIGHT))]
    );
    rig.ok("workspace 3");
    assert_eq!(rig.platform.take_borders(), vec![None]);
    rig.ok("workspace 3");
    rig.ok("mode default");
    assert_eq!(
        rig.platform.take_borders(),
        vec![],
        "unchanged: not sent again"
    );
}

#[test]
fn the_border_hides_while_locked_and_at_shutdown() {
    let mut rig = Rig::started(bordered());
    rig.input(Input::WindowAppeared(info(1, "a")));
    rig.platform.take_borders();
    rig.input(Input::LockChanged(LockState::Locked));
    assert_eq!(rig.platform.take_borders(), vec![None]);
    rig.input(Input::LockChanged(LockState::Unlocked));
    assert_eq!(rig.platform.take_borders().len(), 1);
    rig.daemon.shutdown();
    assert_eq!(rig.platform.take_borders(), vec![None]);
}

#[test]
fn a_reload_turns_the_border_on_and_off() {
    let mut rig = Rig::started(Config::default());
    rig.input(Input::WindowAppeared(info(1, "a")));
    assert_eq!(rig.platform.take_borders(), vec![]);
    rig.source.set(Ok(bordered()));
    assert_eq!(
        rig.request(Request::Reload).result,
        Outcome::Ok(Reply::Done)
    );
    assert_eq!(rig.platform.take_borders().len(), 1);
    rig.source.set(Ok(Config::default()));
    assert_eq!(
        rig.request(Request::Reload).result,
        Outcome::Ok(Reply::Done)
    );
    assert_eq!(rig.platform.take_borders(), vec![None]);
}

// --- the settings window -----------------------------------------------------------

#[test]
fn the_settings_command_opens_the_window_once_per_command() {
    let mut rig = Rig::started(overlay_keys());
    rig.ok("settings");
    rig.ok("settings");
    assert_eq!(rig.platform.take_settings(), 2);
    assert_eq!(rig.platform.take_settings(), 0);
}

// --- the shortcuts overlay ---------------------------------------------------------

fn overlay_keys() -> Config {
    config(&[
        ("default", "alt-h", "focus left"),
        ("default", "alt-slash", "shortcuts"),
    ])
}

#[test]
fn shortcuts_toggles_the_overlay_and_escape_while_it_shows() {
    let mut rig = Rig::started(overlay_keys());
    rig.ok("shortcuts");
    assert_eq!(
        rig.platform.take_shortcuts(),
        vec![Some((vec!["Keys".to_owned()], 1))]
    );
    assert_eq!(rig.hotkeys.chords(), vec!["alt-h", "alt-slash", "escape"]);
    let escape = rig.hotkeys.id_of("escape");
    rig.daemon.handle(DaemonInput::Hotkey(escape));
    assert_eq!(rig.platform.take_shortcuts(), vec![None]);
    assert_eq!(rig.hotkeys.chords(), vec!["alt-h", "alt-slash"]);
    let toggle = rig.hotkeys.id_of("alt-slash");
    rig.daemon.handle(DaemonInput::Hotkey(toggle));
    rig.daemon
        .handle(DaemonInput::Hotkey(rig.hotkeys.id_of("alt-slash")));
    assert_eq!(
        rig.platform.take_shortcuts(),
        vec![Some((vec!["Keys".to_owned()], 2)), None]
    );
}

#[test]
fn another_hotkey_hides_the_overlay_and_still_runs() {
    let mut rig = Rig::started(overlay_keys());
    rig.input(Input::WindowAppeared(info(1, "a")));
    rig.input(Input::WindowAppeared(info(2, "b")));
    rig.platform.take_calls();
    rig.ok("shortcuts");
    rig.daemon
        .handle(DaemonInput::Hotkey(rig.hotkeys.id_of("alt-h")));
    assert_eq!(rig.platform.take_shortcuts().last(), Some(&None));
    assert_eq!(rig.platform.take_calls(), vec![Call::Focus(1)]);
    assert_eq!(rig.hotkeys.chords(), vec!["alt-h", "alt-slash"]);
}

#[test]
fn the_overlay_expires_only_for_its_own_generation_and_hides_at_shutdown() {
    let mut rig = Rig::started(overlay_keys());
    rig.ok("shortcuts");
    rig.ok("shortcuts");
    rig.ok("shortcuts");
    rig.platform.take_shortcuts();
    rig.daemon.handle(DaemonInput::ShortcutsExpired(1));
    assert_eq!(
        rig.platform.take_shortcuts(),
        vec![],
        "a stale timer does nothing"
    );
    rig.daemon.handle(DaemonInput::ShortcutsExpired(2));
    assert_eq!(rig.platform.take_shortcuts(), vec![None]);
    rig.ok("shortcuts");
    rig.platform.take_shortcuts();
    rig.daemon.shutdown();
    assert_eq!(rig.platform.take_shortcuts(), vec![None]);
}

// --- workspaces, parking, the state file ------------------------------------------

#[test]
fn a_workspace_switch_parks_and_saves_then_restores_and_removes_the_file() {
    let mut rig = Rig::with_windows(2);
    assert_eq!(rig.saved(), None);

    rig.ok("workspace 2");
    assert_eq!(
        rig.frames_set(),
        vec![(1, parked(LEFT)), (2, parked(RIGHT))]
    );
    assert_eq!(rig.saved(), Some(vec![(1, LEFT), (2, RIGHT)]));

    rig.ok("workspace 1");
    assert_eq!(rig.frames_set(), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(rig.saved(), None);
    assert!(!rig.state_file().path().exists());
}

#[test]
fn the_state_file_holds_a_window_whenever_a_write_can_leave_it_parked() {
    let mut rig = Rig::with_windows(1);
    let path = rig.state_file().path().to_path_buf();
    rig.platform.state().watched_file = Some(path);
    let on_disk = |rig: &Rig| std::mem::take(&mut rig.platform.state().watched_contents);
    let holds_window_1 = |content: &Option<String>| {
        content
            .as_ref()
            .is_some_and(|text| text.contains("\"window\":1,"))
    };

    // A crash right after the parking write must find the frame on disk.
    rig.ok("workspace 2");
    let seen = on_disk(&rig);
    assert_eq!(seen.len(), 1);
    assert!(holds_window_1(&seen[0]), "{seen:?}");

    // A crash right after the write that brings it back must still find it: the
    // write may not have been carried out yet.
    rig.ok("workspace 1");
    let seen = on_disk(&rig);
    assert_eq!(seen.len(), 1);
    assert!(holds_window_1(&seen[0]), "{seen:?}");
    assert_eq!(rig.saved(), None);
}

#[test]
fn frames_that_were_not_confirmed_at_stop_stay_in_the_state_file() {
    let mut rig = Rig::with_windows(2);
    rig.ok("workspace 2");
    rig.platform.take_calls();
    // The platform took the writes, but an app did not carry them out in time.
    rig.platform.state().flush_fails = true;
    rig.daemon.shutdown();
    assert_eq!(rig.frames_set(), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(rig.saved(), Some(vec![(1, LEFT), (2, RIGHT)]));
    assert!(!rig.daemon.shutdown_saved);
}

#[test]
fn windows_coming_on_screen_are_written_before_the_ones_being_parked() {
    let mut rig = Rig::with_windows(1);
    rig.ok("workspace 2");
    rig.input(Input::WindowAppeared(info(2, "com.example.app")));
    rig.platform.take_calls();
    rig.ok("workspace 1");
    assert_eq!(rig.frames_set(), vec![(1, FULL), (2, parked(FULL))]);
    assert_eq!(rig.saved(), Some(vec![(2, FULL)]));
}

#[test]
fn stop_puts_parked_windows_back_deletes_the_file_and_releases_hotkeys() {
    let mut rig = Rig::with_windows(2);
    rig.ok("workspace 2");
    rig.platform.take_calls();
    let (reply, answers) = mpsc::channel();
    let flow = rig.daemon.handle(DaemonInput::Request {
        request: Request::Stop,
        reply,
    });
    assert_eq!(flow, Flow::Stop);
    assert_eq!(answers.recv().unwrap().result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.frames_set(), vec![(1, LEFT), (2, RIGHT)]);
    assert!(!rig.state_file().path().exists());
    assert_eq!(rig.hotkeys.sets().last().unwrap(), &vec![]);
}

#[test]
fn a_shutdown_input_restores_like_stop_and_later_inputs_are_dropped() {
    let mut rig = Rig::with_windows(1);
    rig.ok("workspace 2");
    rig.platform.take_calls();
    assert_eq!(rig.daemon.handle(DaemonInput::Shutdown), Flow::Stop);
    assert_eq!(rig.frames_set(), vec![(1, FULL)]);
    assert!(!rig.state_file().path().exists());

    let (reply, answers) = mpsc::channel();
    let flow = rig.daemon.handle(DaemonInput::Request {
        request: Request::Ls,
        reply,
    });
    assert_eq!(flow, Flow::Stop);
    assert!(answers.recv().is_err(), "no answer after the stop");
    assert_eq!(rig.platform.take_calls(), vec![]);
}

#[test]
fn a_window_that_cannot_be_reached_at_stop_stays_in_the_state_file() {
    let mut rig = Rig::with_windows(2);
    rig.ok("workspace 2");
    rig.platform.state().hung.insert(1);
    rig.platform.take_calls();
    rig.daemon.shutdown();
    assert_eq!(rig.frames_set(), vec![(2, RIGHT)]);
    assert_eq!(rig.saved(), Some(vec![(1, LEFT)]));
}

#[test]
fn dropping_a_daemon_that_was_not_stopped_restores_parked_windows() {
    let mut rig = Rig::with_windows(1);
    rig.ok("workspace 2");
    rig.platform.take_calls();
    let Rig {
        daemon,
        platform,
        dir,
        ..
    } = rig;
    drop(daemon);
    assert_eq!(platform.take_calls(), vec![Call::SetFrame(1, FULL)]);
    assert!(!dir.path().join("state/state.json").exists());
}

#[test]
fn a_state_file_that_cannot_be_written_does_not_stop_the_daemon() {
    let dir = TempDir::new();
    fs::write(
        dir.path().join("state"),
        "a file where the directory should be",
    )
    .unwrap();
    let mut rig = Rig::build(FakeConfig::new(Config::default()), FakePlatform::new(), dir);
    rig.daemon.start();
    rig.input(Input::WindowAppeared(info(1, "a")));
    rig.ok("workspace 2");
    rig.ok("workspace 1");
    assert_eq!(
        rig.frames_set(),
        vec![(1, FULL), (1, parked(FULL)), (1, FULL)]
    );
    assert!(!rig.dir.path().join("state").is_dir());
}

// --- crash recovery ---------------------------------------------------------------

#[test]
fn a_start_after_a_crash_writes_the_saved_frames_before_the_first_sweep() {
    let dir = TempDir::new();
    save_state(&dir, &[(1, LEFT), (2, RIGHT)]);
    let platform = FakePlatform::new();
    let parked_one = WindowInfo {
        frame: parked(LEFT),
        ..floating(1, "a")
    };
    platform.state().windows = vec![parked_one, info(2, "b")];
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, dir);
    rig.daemon.start();
    assert_eq!(
        rig.platform.take_calls(),
        vec![
            Call::SetFrame(1, LEFT),
            Call::SetFrame(2, RIGHT),
            Call::Sweep,
            Call::SetFrame(2, FULL),
        ]
    );
    assert_eq!(rig.saved(), None, "nothing is parked after the recovery");
    assert!(!rig.state_file().path().exists());
}

#[test]
fn a_corrupt_state_file_is_ignored() {
    let dir = TempDir::new();
    fs::create_dir_all(dir.path().join("state")).unwrap();
    fs::write(dir.path().join("state/state.json"), "{broken").unwrap();
    let mut rig = Rig::build(FakeConfig::new(Config::default()), FakePlatform::new(), dir);
    rig.daemon.start();
    assert_eq!(rig.platform.take_calls(), vec![Call::Sweep]);
}

#[test]
fn frames_the_platform_refused_before_the_sweep_are_tried_again_after_it() {
    let dir = TempDir::new();
    save_state(&dir, &[(1, LEFT), (2, RIGHT), (3, FULL)]);
    let platform = FakePlatform::new();
    platform.state().missing.insert(1);
    platform.state().hung.insert(2);
    platform.state().windows = vec![floating(2, "b"), floating(3, "c")];
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, dir);
    rig.daemon.start();
    assert_eq!(
        rig.platform.take_calls(),
        vec![Call::SetFrame(3, FULL), Call::Sweep]
    );
    assert_eq!(
        rig.saved(),
        Some(vec![(2, RIGHT)]),
        "the gone window is forgotten, the hung one is kept"
    );

    rig.platform.state().hung.clear();
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(
        rig.platform.take_calls(),
        vec![Call::Sweep, Call::SetFrame(2, RIGHT)]
    );
    assert_eq!(rig.saved(), None);
}

// --- error paths of the platform --------------------------------------------------

#[test]
fn a_timeout_does_not_remove_the_window() {
    let mut rig = Rig::started(Config::default());
    rig.platform.state().hung.insert(1);
    rig.input(Input::WindowAppeared(info(1, "a")));
    assert_eq!(rig.platform.take_calls(), vec![]);
    assert_eq!(rig.window(1).state, WindowState::Tiled);
    rig.ok("workspace 2");
    assert_eq!(rig.window(1).workspace, 1);
}

#[test]
fn a_window_that_refuses_its_size_is_accepted_as_it_is() {
    let mut rig = Rig::with_windows(2);
    // Smaller than asked; a larger window becomes a minimum size in the layout.
    let refused = Rect::new(404, 8, 380, 500);
    rig.input(Input::FrameObserved {
        id: WindowId(2),
        frame: refused,
    });
    assert_eq!(rig.platform.take_calls(), vec![], "no retry");
    let view = rig.window(2);
    assert_eq!((view.frame.w, view.frame.h), (380, 500));
    assert_eq!(
        rig.daemon.world().layout_frames(micwm_core::WorkspaceId(1))[0],
        (WindowId(1), LEFT)
    );
}

#[test]
fn while_locked_no_window_is_removed() {
    let mut rig = Rig::with_windows(2);
    rig.input(Input::LockChanged(LockState::Locked));
    assert!(rig.status().locked);
    rig.input(Input::WindowGone(WindowId(1)));
    rig.platform.state().windows = vec![info(2, "com.example.app")];
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.window(1).id, 1);
    rig.input(Input::LockChanged(LockState::Unlocked));
    rig.input(Input::WindowGone(WindowId(1)));
    let (kind, _) = rig.error(Request::Inspect {
        target: "window:1".to_owned(),
    });
    assert_eq!(kind, ErrorKind::UnknownTarget);
}

#[test]
fn sync_reconciles_with_a_sweep_and_reports_a_platform_failure() {
    let mut rig = Rig::with_windows(2);
    rig.platform.state().windows = vec![info(2, "com.example.app"), info(5, "com.example.new")];
    let response = rig.request(Request::Sync);
    assert_eq!(response.result, Outcome::Ok(Reply::Done));
    assert_eq!(response.revision, rig.daemon.world().revision().0);
    assert_eq!(rig.platform.take_calls()[0], Call::Sweep);
    let ids: Vec<u32> = rig
        .daemon
        .world()
        .windows()
        .iter()
        .map(|w| w.id.0)
        .collect();
    assert_eq!(ids, vec![2, 5]);

    rig.platform.state().sweep_error = Some(PlatformError::NotTrusted);
    let (kind, message) = rig.error(Request::Sync);
    assert_eq!(kind, ErrorKind::Platform);
    assert_eq!(message, "the Accessibility permission is not granted");
    assert_eq!(rig.daemon.world().windows().len(), 2);
}

#[test]
fn sync_reads_the_screen_again_and_survives_a_screen_that_cannot_be_read() {
    let mut rig = Rig::with_windows(1);
    rig.platform.state().windows = vec![info(1, "com.example.app")];
    let smaller = Rect::new(0, 0, 400, 300);
    rig.platform
        .set_monitors(vec![MonitorInfo::primary(smaller)]);
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.daemon.world().focused_monitor().info.usable, smaller);
    let calls = rig.platform.take_calls();
    assert_eq!(
        calls[..2],
        [Call::SetFrame(1, Rect::new(8, 8, 384, 284)), Call::Sweep],
        "the new screen is applied before the sweep"
    );

    rig.platform.fail_monitors();
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.daemon.world().focused_monitor().info.usable, smaller);
}

#[test]
fn a_platform_that_sweeps_in_the_background_is_asked_and_not_waited_for() {
    let platform = FakePlatform::new();
    platform.state().background_sweeps = true;
    platform.state().windows = vec![info(1, "com.example.app")];
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, TempDir::new());
    rig.daemon.start();
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.platform.take_calls(), vec![], "no blocking sweep");
    assert_eq!(
        rig.platform.state().sweep_reasons,
        vec![SweepReason::Start, SweepReason::Sync]
    );
    assert!(rig.daemon.world().windows().is_empty());

    // The list arrives later, as an input.
    rig.input(Input::Sweep(vec![info(1, "com.example.app")]));
    assert_eq!(rig.platform.take_calls(), vec![Call::SetFrame(1, FULL)]);
}

#[test]
fn a_floating_window_of_a_crashed_run_returns_to_its_own_frame() {
    let dir = TempDir::new();
    save_state(&dir, &[(1, LEFT)]);
    let platform = FakePlatform::new();
    platform.state().background_sweeps = true;
    platform.state().missing.insert(1);
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, dir);
    rig.daemon.start();

    // The platform finds the window where the crashed run parked it, first on its
    // own and then in the list of all windows.
    let stranded = WindowInfo {
        frame: parked(LEFT),
        ..floating(1, "a")
    };
    rig.platform.state().missing.clear();
    rig.input(Input::WindowAppeared(stranded.clone()));
    assert_eq!(rig.platform.take_calls(), vec![]);
    rig.input(Input::Sweep(vec![stranded]));
    assert_eq!(rig.platform.take_calls(), vec![Call::SetFrame(1, LEFT)]);
    assert_eq!(rig.saved(), None);
}

#[test]
fn a_sweep_that_arrives_as_an_input_retries_the_frames_of_a_crashed_run() {
    let dir = TempDir::new();
    save_state(&dir, &[(1, LEFT), (2, RIGHT)]);
    let platform = FakePlatform::new();
    platform.state().background_sweeps = true;
    // At start the platform cannot reach either window yet.
    platform.state().hung.insert(1);
    platform.state().missing.insert(2);
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, dir);
    rig.daemon.start();
    assert_eq!(rig.platform.take_calls(), vec![]);
    assert_eq!(rig.saved(), Some(vec![(1, LEFT), (2, RIGHT)]));

    rig.platform.state().hung.clear();
    rig.input(Input::Sweep(vec![floating(1, "a")]));
    assert_eq!(rig.platform.take_calls(), vec![Call::SetFrame(1, LEFT)]);
    assert_eq!(rig.saved(), None, "window 2 is gone for good and forgotten");
}

#[test]
fn status_reports_what_the_window_system_says_about_itself() {
    let mut rig = Rig::started(Config::default());
    rig.platform.state().status = DesktopStatus {
        accessibility: false,
        dry_run: true,
        timeouts: 3,
        failures: 5,
    };
    let status = rig.status();
    assert!(!status.accessibility);
    assert!(status.dry_run);
    assert_eq!((status.ax_timeouts, status.ax_failures), (3, 5));
    assert_eq!(rig.daemon.desktop_status(), rig.platform.state().status);
}

#[test]
fn stopping_waits_for_the_platform_once_and_a_slow_platform_does_not_prevent_it() {
    let mut rig = Rig::with_windows(2);
    rig.ok("move-to-workspace 2");
    rig.platform.take_calls();
    rig.platform.state().flush_fails = true;
    assert_eq!(rig.request(Request::Stop).result, Outcome::Ok(Reply::Done));
    assert!(rig.daemon.is_stopped());
    assert_eq!(
        rig.frames_set().len(),
        1,
        "the parked window is written back"
    );
    rig.daemon.shutdown();
    assert_eq!(rig.platform.state().flushes, 1);
}

#[test]
fn a_start_without_permission_or_screen_still_answers() {
    let platform = FakePlatform::new();
    platform.state().sweep_error = Some(PlatformError::NotTrusted);
    platform.fail_monitors();
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, TempDir::new());
    rig.platform.state().status.accessibility = false;
    rig.daemon.start();
    assert_eq!(rig.platform.take_calls(), vec![Call::Sweep]);
    assert_eq!(
        rig.daemon.world().focused_monitor().info.usable,
        FALLBACK_SCREEN
    );
    assert!(!rig.status().accessibility);
    rig.input(Input::MonitorsChanged(vec![MonitorInfo::primary(SCREEN)]));
    assert_eq!(rig.daemon.world().focused_monitor().info.usable, SCREEN);
}

#[test]
fn a_native_state_change_takes_the_window_out_of_the_layout() {
    let mut rig = Rig::with_windows(2);
    rig.input(Input::NativeStateChanged {
        id: WindowId(2),
        state: NativeState::Minimized,
    });
    assert_eq!(rig.window(2).state, WindowState::Minimized);
    assert_eq!(rig.frames_set(), vec![(1, FULL)]);
}

// --- config, hotkeys, modes -------------------------------------------------------

fn keymap() -> Config {
    config(&[
        ("default", "alt-2", "workspace 2"),
        ("default", "alt-r", "mode resize"),
        ("default", "alt-z", "zoom"),
        ("resize", "escape", "mode default"),
        ("resize", "h", "resize left 5"),
    ])
}

#[test]
fn the_default_mode_is_registered_at_start() {
    let rig = Rig::started(keymap());
    assert_eq!(rig.hotkeys.sets().len(), 1);
    assert_eq!(rig.hotkeys.chords(), vec!["alt-2", "alt-r", "alt-z"]);
}

#[test]
fn a_hotkey_press_runs_the_bound_command() {
    let mut rig = Rig::started(keymap());
    rig.input(Input::WindowAppeared(info(1, "a")));
    rig.platform.take_calls();
    let id = rig.hotkeys.id_of("alt-2");
    assert_eq!(rig.daemon.handle(DaemonInput::Hotkey(id)), Flow::Continue);
    assert_eq!(rig.frames_set(), vec![(1, parked(FULL))]);
    assert_eq!(rig.daemon.world().focused_monitor().visible.0, 2);
}

#[test]
fn an_unknown_hotkey_id_and_a_failing_bound_command_change_nothing() {
    let mut rig = Rig::started(keymap());
    let revision = rig.daemon.world().revision();
    rig.daemon.handle(DaemonInput::Hotkey(9999));
    let zoom = rig.hotkeys.id_of("alt-z");
    rig.daemon.handle(DaemonInput::Hotkey(zoom));
    assert_eq!(rig.daemon.world().revision(), revision);
    assert_eq!(rig.platform.take_calls(), vec![]);
}

#[test]
fn a_mode_change_sends_the_new_mode_s_bindings_to_the_sink() {
    let mut rig = Rig::started(keymap());
    let to_resize = rig.hotkeys.id_of("alt-r");
    rig.daemon.handle(DaemonInput::Hotkey(to_resize));
    assert_eq!(rig.status().mode, "resize");
    assert_eq!(rig.hotkeys.chords(), vec!["escape", "h"]);

    rig.daemon.handle(DaemonInput::Hotkey(to_resize));
    assert_eq!(rig.status().mode, "resize", "an ID of the old set is dead");

    rig.ok("mode default");
    assert_eq!(rig.hotkeys.chords(), vec!["alt-2", "alt-r", "alt-z"]);
    assert_eq!(rig.hotkeys.sets().len(), 3);
    rig.ok("mode default");
    assert_eq!(rig.hotkeys.sets().len(), 3, "no change, no registration");
}

#[test]
fn a_hotkey_id_is_never_issued_twice() {
    let mut rig = Rig::started(keymap());
    rig.ok("mode resize");
    rig.ok("mode default");
    rig.ok("mode resize");
    let mut ids: Vec<u32> = Vec::new();
    for set in rig.hotkeys.sets() {
        ids.extend(set.iter().map(|(_, id)| *id));
    }
    let issued = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), issued, "an ID is never issued twice");
}

#[test]
fn reload_replaces_the_bindings_and_the_settings() {
    let mut rig = Rig::started(keymap());
    rig.input(Input::WindowAppeared(info(1, "a")));
    rig.platform.take_calls();
    let mut next = config(&[("default", "alt-q", "close")]);
    next.settings.gaps = 0;
    rig.source.set(Ok(next));
    assert_eq!(
        rig.request(Request::Reload).result,
        Outcome::Ok(Reply::Done)
    );
    assert_eq!(rig.hotkeys.chords(), vec!["alt-q"]);
    assert_eq!(rig.frames_set(), vec![(1, SCREEN)]);

    assert_eq!(
        rig.request(Request::Reload).result,
        Outcome::Ok(Reply::Done)
    );
    assert_eq!(rig.hotkeys.sets().len(), 3, "every load registers again");
}

#[test]
fn a_failing_reload_keeps_the_old_bindings_and_reports_the_error() {
    let mut rig = Rig::started(keymap());
    let alt_2 = rig.hotkeys.id_of("alt-2");
    rig.source
        .set(Err("init.lua:3: unknown command `fcus`".to_owned()));
    let (kind, message) = rig.error(Request::Reload);
    assert_eq!(kind, ErrorKind::Config);
    assert_eq!(message, "init.lua:3: unknown command `fcus`");
    assert_eq!(rig.hotkeys.sets().len(), 1, "nothing was registered again");
    assert_eq!(
        rig.status().config_error.as_deref(),
        Some("init.lua:3: unknown command `fcus`")
    );
    rig.daemon.handle(DaemonInput::Hotkey(alt_2));
    assert_eq!(
        rig.daemon.world().focused_monitor().visible.0,
        2,
        "old binding works"
    );

    rig.source.set(Ok(keymap()));
    assert_eq!(
        rig.request(Request::Reload).result,
        Outcome::Ok(Reply::Done)
    );
    assert_eq!(rig.status().config_error, None);
}

fn shown_config_error(rig: &Rig) -> Option<String> {
    let state = rig.platform.state();
    state
        .indicator
        .as_ref()
        .and_then(|shown| shown.config_error.clone())
}

#[test]
fn the_menu_bar_item_learns_about_a_config_error_and_its_fix() {
    let mut rig = Rig::started(keymap());
    assert_eq!(shown_config_error(&rig), None);
    rig.source
        .set(Err("init.lua:3: unknown command `fcus`".to_owned()));
    let _ = rig.request(Request::Reload);
    assert_eq!(
        shown_config_error(&rig).as_deref(),
        Some("init.lua:3: unknown command `fcus`")
    );
    rig.source.set(Ok(keymap()));
    let _ = rig.request(Request::Reload);
    assert_eq!(shown_config_error(&rig), None);
}

#[test]
fn an_invalid_config_at_start_means_defaults_and_a_status_error() {
    let source = FakeConfig::failing("init.lua:1: syntax error");
    let mut rig = Rig::build(source, FakePlatform::new(), TempDir::new());
    rig.daemon.start();
    assert_eq!(rig.hotkeys.sets(), vec![vec![]]);
    assert_eq!(rig.daemon.update_policy(), micwm_core::UpdateCheck::Manual);
    assert_eq!(rig.daemon.world().config(), &Config::default());
    assert_eq!(
        rig.status(),
        micwm_ipc::StatusView {
            update_boot: None,
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            mode: "default".to_owned(),
            accessibility: true,
            locked: false,
            config_error: Some("init.lua:1: syntax error".to_owned()),
            hotkey_error: None,
            dry_run: false,
            ax_timeouts: 0,
            ax_failures: 0,
            ax_recent_failures: vec![],
        }
    );
}

struct BrokenWithFallback;

impl crate::seams::ConfigSource for BrokenWithFallback {
    fn load(&self) -> Result<Config, String> {
        Err("init.lua:1: syntax error".to_owned())
    }

    fn fallback(&self) -> Config {
        config(&[("default", "alt-q", "close")])
    }
}

#[test]
fn a_source_can_supply_its_own_fallback_config() {
    let hotkeys = FakeHotkeys::default();
    let dir = TempDir::new();
    let daemon = Daemon::new(
        FakePlatform::new(),
        Box::new(BrokenWithFallback),
        Box::new(hotkeys.clone()),
        DaemonOptions {
            state_path: dir.path().join("state.json"),
            layout_path: dir.path().join("layout.json"),
        },
    );
    assert_eq!(hotkeys.chords(), vec!["alt-q"]);
    assert!(!daemon.is_stopped());
}

#[test]
fn a_sink_that_fails_does_not_stop_the_daemon() {
    let mut rig = Rig::started(keymap());
    assert_eq!(rig.status().hotkey_error, None);
    rig.hotkeys.fail_with("carbon said no");
    rig.ok("mode resize");
    let status = rig.status();
    assert_eq!(status.mode, "resize");
    assert_eq!(status.hotkey_error.as_deref(), Some("carbon said no"));
}

// --- events -----------------------------------------------------------------------

#[test]
fn subscribers_receive_events_in_order_with_revisions() {
    let mut rig = Rig::started(keymap());
    let (events, stream) = sync_channel(64);
    let (reply, answers) = mpsc::channel();
    rig.daemon.handle(DaemonInput::Subscribe { events, reply });
    assert_eq!(answers.recv().unwrap().result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.daemon.subscriber_count(), 1);

    rig.input(Input::WindowAppeared(info(1, "a")));
    rig.ok("workspace 2");
    rig.ok("mode resize");
    let got: Vec<Event> = stream.try_iter().collect();
    let kinds: Vec<&EventKind> = got.iter().map(|event| &event.kind).collect();
    assert_eq!(
        kinds,
        vec![
            &EventKind::WindowAdded {
                window: 1,
                workspace: 1
            },
            &EventKind::WindowFocused {
                window: 1,
                workspace: 1
            },
            &EventKind::WorkspaceChanged {
                workspace: 2,
                name: "2".to_owned()
            },
            &EventKind::ModeChanged {
                mode: "resize".to_owned()
            },
        ]
    );
    let revisions: Vec<u64> = got.iter().map(|event| event.revision).collect();
    let mut sorted = revisions.clone();
    sorted.sort_unstable();
    assert_eq!(revisions, sorted, "revisions never go back");
    assert_eq!(revisions.last(), Some(&rig.daemon.world().revision().0));
    assert!(revisions[0] > 0);
}

#[test]
fn a_subscriber_that_hung_up_is_dropped_and_stop_ends_the_streams() {
    let mut rig = Rig::started(Config::default());
    let (gone, gone_stream) = sync_channel(4);
    let (live, live_stream) = sync_channel::<Event>(4);
    for events in [gone, live] {
        let (reply, _answers) = mpsc::channel();
        rig.daemon.handle(DaemonInput::Subscribe { events, reply });
    }
    drop(gone_stream);
    rig.input(Input::WindowAppeared(info(1, "a")));
    assert_eq!(rig.daemon.subscriber_count(), 1);
    rig.daemon.shutdown();
    assert_eq!(rig.daemon.subscriber_count(), 0);
    assert!(live_stream.try_iter().count() > 0);
    assert!(live_stream.recv().is_err(), "the stream ended");
}

// --- queries ----------------------------------------------------------------------

#[test]
fn ls_lists_windows_and_workspaces() {
    let mut rig = Rig::with_windows(2);
    rig.ok("workspace web");
    let response = rig.request(Request::Ls);
    assert_eq!(response.revision, rig.daemon.world().revision().0);
    let Reply::Listing(listing) = response.into_result().unwrap() else {
        panic!("not a listing");
    };
    let windows: Vec<(u32, i32, u32, &str)> = listing
        .windows
        .iter()
        .map(|w| (w.id, w.pid, w.workspace, w.app.as_str()))
        .collect();
    assert_eq!(
        windows,
        vec![
            (1, 1001, 1, "com.example.app"),
            (2, 1002, 1, "com.example.app")
        ]
    );
    let workspaces: Vec<(u32, &str, bool, usize)> = listing
        .workspaces
        .iter()
        .map(|w| (w.id, w.name.as_str(), w.visible, w.tiled.len()))
        .collect();
    assert_eq!(workspaces, vec![(1, "1", false, 2), (2, "web", true, 0)]);
}

#[test]
fn inspect_describes_a_window_or_a_workspace_and_explains_failures() {
    let mut rig = Rig::with_windows(2);
    let view = rig.window(2);
    assert_eq!((view.title.as_str(), view.focused), ("title 2", true));
    let reply = rig
        .request(Request::Inspect {
            target: "workspace:1".to_owned(),
        })
        .into_result()
        .unwrap();
    let Reply::Workspace(workspace) = reply else {
        panic!("not a workspace");
    };
    assert_eq!(workspace.tiled, vec![1, 2]);
    assert_eq!(workspace.focused, Some(2));

    let inspect = |target: &str| Request::Inspect {
        target: target.to_owned(),
    };
    assert_eq!(rig.error(inspect("a:b")).0, ErrorKind::Parse);
    assert_eq!(rig.error(inspect("window:99")).0, ErrorKind::UnknownTarget);
    let (kind, message) = rig.error(inspect("app"));
    assert_eq!(kind, ErrorKind::AmbiguousTarget);
    assert_eq!(message, "target `app` is ambiguous: 2 matches");
}

struct Parents(Vec<(i32, i32)>);

impl ParentLookup for Parents {
    fn parent(&self, pid: Pid) -> Option<Pid> {
        for (child, parent) in &self.0 {
            if *child == pid.0 {
                return Some(Pid(*parent));
            }
        }
        None
    }
}

#[test]
fn whoami_walks_the_parents_to_a_process_with_a_window() {
    let mut rig = Rig::with_windows(2);
    rig.daemon.set_parent_lookup(Box::new(Parents(vec![
        (5000, 4000),
        (4000, 1002),
        (7000, 1),
    ])));
    let reply = rig.request(Request::Whoami { pid: 5000 }).into_result();
    let Ok(Reply::Window(view)) = reply else {
        panic!("not a window: {reply:?}");
    };
    assert_eq!((view.id, view.pid), (2, 1002));

    let (kind, message) = rig.error(Request::Whoami { pid: 7000 });
    assert_eq!(kind, ErrorKind::UnknownTarget);
    assert_eq!(
        message,
        "no window belongs to process 7000 or its ancestors"
    );
}

// --- command and protocol errors --------------------------------------------------

#[test]
fn a_failed_command_reports_its_kind_and_changes_nothing() {
    let mut rig = Rig::with_windows(1);
    let revision = rig.daemon.world().revision().0;
    let cases = [
        ("fcus left", ErrorKind::Parse, "unknown command `fcus`"),
        ("mode nope", ErrorKind::UnknownMode, "unknown mode `nope`"),
        (
            "focus window:99",
            ErrorKind::UnknownTarget,
            "no match for target `window:99`",
        ),
        (
            "layout niri",
            ErrorKind::Unsupported,
            "layout `niri` is not supported yet",
        ),
    ];
    for (text, kind, message) in cases {
        let response = rig.command(text);
        assert_eq!(response.revision, revision, "{text}");
        let error = response.into_result().unwrap_err();
        assert_eq!(
            (error.kind, error.message.as_str()),
            (kind, message),
            "{text}"
        );
    }
    rig.ok("workspace 2");
    let response = rig.command("zoom");
    let error = response.into_result().unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidState);
    assert_eq!(error.message, "no focused window");
}

#[test]
fn a_mutating_response_carries_the_new_revision() {
    let mut rig = Rig::with_windows(2);
    let before = rig.daemon.world().revision().0;
    let response = rig.command("focus left");
    assert_eq!(response.revision, before + 1);
}

#[test]
fn a_rejected_line_and_a_bare_events_request_get_errors() {
    let mut rig = Rig::started(Config::default());
    let (reply, answers) = mpsc::channel();
    let flow = rig.daemon.handle(DaemonInput::Rejected {
        message: "invalid message: expected value".to_owned(),
        reply,
    });
    assert_eq!(flow, Flow::Continue);
    let error = answers.recv().unwrap().into_result().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Protocol);
    assert_eq!(error.message, "invalid message: expected value");
    assert_eq!(rig.error(Request::Events).0, ErrorKind::Internal);
}

#[test]
fn a_platform_input_the_model_rejects_is_survived() {
    let mut rig = Rig::started(Config::default());
    rig.input(Input::Command("zoom".parse().unwrap()));
    assert_eq!(rig.daemon.world().revision().0, 0);
}

// --- the loop ---------------------------------------------------------------------

#[test]
fn run_handles_the_queue_until_stop() {
    let mut rig = Rig::with_windows(1);
    let (sender, inputs) = crate::queue::queue();
    let (reply, answers) = mpsc::channel();
    sender
        .platform(Input::WindowAppeared(info(2, "b")))
        .unwrap();
    sender
        .send(DaemonInput::Request {
            request: Request::Stop,
            reply,
        })
        .unwrap();
    sender.hotkey(1).unwrap();
    rig.daemon.run(&inputs);
    assert_eq!(answers.recv().unwrap().result, Outcome::Ok(Reply::Done));
    assert_eq!(rig.daemon.world().windows().len(), 2);
}

#[test]
fn run_shuts_down_when_every_sender_is_gone() {
    let mut rig = Rig::with_windows(1);
    rig.ok("workspace 2");
    rig.platform.take_calls();
    let (sender, inputs) = crate::queue::queue();
    drop(sender);
    rig.daemon.run(&inputs);
    assert_eq!(rig.frames_set(), vec![(1, FULL)]);
}

fn indicator(rig: &Rig) -> String {
    rig.platform.state().indicators.last().cloned().unwrap()
}

#[test]
fn the_indicator_lists_workspaces_in_use_and_brackets_the_visible_one() {
    let mut rig = Rig::with_windows(2);
    assert_eq!(indicator(&rig), "[1]");
    rig.ok("move-to-workspace C");
    rig.ok("move-to-workspace 10");
    assert_eq!(indicator(&rig), "[1] 10 C");
    rig.ok("workspace 2");
    // 1 is empty now and no longer shown; 2 is empty but visible.
    assert_eq!(indicator(&rig), "[2] 10 C");
    rig.ok("workspace b");
    assert_eq!(indicator(&rig), "10 [b] C");
}

#[test]
fn the_indicator_names_a_mode_other_than_the_default() {
    let mut rig = Rig::started(config(&[("resize", "h", "resize left 5")]));
    rig.ok("mode resize");
    assert_eq!(indicator(&rig), "[1] (resize)");
    rig.ok("mode default");
    assert_eq!(indicator(&rig), "[1]");
}

#[test]
fn the_indicator_is_only_sent_when_its_text_changes() {
    let mut rig = Rig::with_windows(2);
    let before = rig.platform.state().indicators.len();
    rig.ok("focus left");
    rig.ok("focus right");
    assert_eq!(rig.platform.state().indicators.len(), before);
}
