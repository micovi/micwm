//! The daemon with more than one monitor, and with monitors it cannot read.

use super::*;

fn monitor(id: &str, frame: Rect, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary,
    }
}

fn left() -> MonitorInfo {
    monitor("left", Rect::new(0, 0, 1000, 600), true)
}

fn right() -> MonitorInfo {
    monitor("right", Rect::new(1000, 0, 800, 600), false)
}

/// A window description whose frame lies on a monitor.
fn on(monitor: &MonitorInfo, id: u32) -> WindowInfo {
    let mut window = info(id, "com.example.app");
    window.frame = Rect::new(monitor.usable.x + 100, monitor.usable.y + 100, 400, 300);
    window
}

/// A started daemon on these monitors with no windows and an empty call record.
fn rig_with_monitors(monitors: Vec<MonitorInfo>) -> Rig {
    let platform = FakePlatform::new();
    platform.set_monitors(monitors);
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, TempDir::new());
    rig.daemon.start();
    rig.platform.take_calls();
    rig
}

fn ids(rig: &Rig) -> Vec<String> {
    let monitors = rig.daemon.world().monitors();
    monitors.iter().map(|m| m.info.id.to_string()).collect()
}

fn both() -> Vec<String> {
    vec!["left".to_owned(), "right".to_owned()]
}

fn listing(rig: &mut Rig) -> micwm_ipc::Listing {
    let Reply::Listing(listing) = rig.request(Request::Ls).into_result().unwrap() else {
        panic!("ls answers with a listing");
    };
    listing
}

fn press(rig: &mut Rig, chord: &str) {
    let id = rig.hotkeys.id_of(chord);
    assert_eq!(rig.daemon.handle(DaemonInput::Hotkey(id)), Flow::Continue);
}

#[test]
fn a_start_reads_every_monitor_before_the_first_sweep() {
    let platform = FakePlatform::new();
    platform.set_monitors(vec![right(), left()]);
    platform.state().windows = vec![on(&left(), 1), on(&right(), 2)];
    let mut rig = Rig::build(FakeConfig::new(Config::default()), platform, TempDir::new());
    assert_eq!(ids(&rig).len(), 2, "known before the daemon starts");
    assert_eq!(rig.daemon.world().focused_monitor().info, left());
    rig.daemon.start();
    assert_eq!(
        rig.frames_set(),
        vec![
            (1, Rect::new(8, 8, 984, 584)),
            (2, Rect::new(1008, 8, 784, 584))
        ],
        "each window fills the monitor it is on"
    );
}

#[test]
fn a_switch_on_one_monitor_leaves_the_other_alone() {
    let mut rig = rig_with_monitors(vec![left(), right()]);
    rig.input(Input::WindowAppeared(on(&left(), 1)));
    rig.input(Input::WindowAppeared(on(&right(), 2)));
    rig.input(Input::WindowFocused(WindowId(1)));
    assert_eq!(rig.daemon.world().focused_monitor().info, left());
    rig.platform.take_calls();
    rig.ok("workspace 3");
    let frames = rig.frames_set();
    let written: Vec<u32> = frames.iter().map(|(window, _)| *window).collect();
    assert_eq!(
        written,
        vec![1],
        "only the window on the left one is parked"
    );
    assert_eq!(rig.daemon.world().focused_monitor().info, left());
}

fn workspace_of(rig: &Rig, window: u32) -> micwm_core::WorkspaceId {
    let window = rig.daemon.world().window(WindowId(window));
    window.unwrap().workspace
}

#[test]
fn a_window_follows_to_another_monitor_when_the_pointer_is_released() {
    let mut rig = rig_with_monitors(vec![left(), right()]);
    rig.input(Input::WindowAppeared(on(&left(), 1)));
    let dropped = on(&right(), 1).frame;
    rig.input(Input::WindowSettled {
        id: WindowId(1),
        by: SettledBy::User,
    });
    rig.input(Input::FrameObserved {
        id: WindowId(1),
        frame: dropped,
    });
    // Where a window is while it is dragged changes nothing.
    assert_eq!(workspace_of(&rig, 1).0, 1);
    rig.input(Input::PointerReleased);
    assert_eq!(workspace_of(&rig, 1).0, 2);
    assert_eq!(focused(&rig), right());
}

#[test]
fn an_unreadable_display_list_keeps_the_last_one() {
    let mut rig = rig_with_monitors(vec![left(), right()]);
    rig.platform.fail_monitors();
    rig.daemon.reread_monitors();
    assert_eq!(ids(&rig), both());
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(ids(&rig), both());
}

#[test]
fn an_empty_display_list_keeps_the_last_one() {
    let mut rig = rig_with_monitors(vec![left(), right()]);
    rig.platform.set_monitors(Vec::new());
    rig.daemon.reread_monitors();
    assert_eq!(ids(&rig), both());
}

#[test]
fn a_start_with_an_empty_display_list_assumes_one_monitor() {
    let platform = FakePlatform::new();
    platform.set_monitors(Vec::new());
    let rig = Rig::build(FakeConfig::new(Config::default()), platform, TempDir::new());
    let monitors = rig.daemon.world().monitors();
    assert_eq!(monitors.len(), 1);
    assert_eq!(monitors[0].info, MonitorInfo::primary(FALLBACK_SCREEN));
}

#[test]
fn sync_takes_up_a_monitor_that_was_connected_unnoticed() {
    let mut rig = rig_with_monitors(vec![left()]);
    rig.platform.set_monitors(vec![left(), right()]);
    assert_eq!(rig.request(Request::Sync).result, Outcome::Ok(Reply::Done));
    assert_eq!(ids(&rig), both());
}

#[test]
fn ls_lists_the_monitors_and_names_the_monitor_of_each_workspace() {
    let mut rig = rig_with_monitors(vec![right(), left()]);
    let listing = listing(&mut rig);
    let monitors: Vec<(&str, &str, bool)> = listing
        .monitors
        .iter()
        .map(|m| (m.name.as_str(), m.workspace.as_str(), m.focused))
        .collect();
    assert_eq!(
        monitors,
        vec![("left", "1", true), ("right", "2", false)],
        "from left to right"
    );
    assert_eq!(listing.monitors[1].usable, convert::frame(right().usable));
    let workspaces: Vec<(&str, &str, bool)> = listing
        .workspaces
        .iter()
        .map(|w| (w.name.as_str(), w.monitor.as_str(), w.visible))
        .collect();
    assert_eq!(workspaces, vec![("1", "left", true), ("2", "right", true)]);
    let inspected = rig.request(Request::Inspect {
        target: "workspace:2".to_owned(),
    });
    let Reply::Workspace(view) = inspected.into_result().unwrap() else {
        panic!("inspect answers with a workspace");
    };
    assert_eq!(view.monitor, "right");
}

/// A started daemon on both monitors with keys for the monitor commands, one window
/// on the left monitor, and the focus there.
fn rig_with_monitor_keys() -> Rig {
    let platform = FakePlatform::new();
    platform.set_monitors(vec![left(), right()]);
    let keys = config(&[
        ("default", "alt-o", "focus-monitor next"),
        ("default", "alt-shift-o", "move-to-monitor right"),
        ("default", "ctrl-alt-o", "move-workspace-to-monitor prev"),
    ]);
    let mut rig = Rig::build(FakeConfig::new(keys), platform, TempDir::new());
    rig.daemon.start();
    rig.input(Input::WindowAppeared(on(&left(), 1)));
    rig.input(Input::WindowFocused(WindowId(1)));
    rig.platform.take_calls();
    rig
}

fn focused(rig: &Rig) -> MonitorInfo {
    rig.daemon.world().focused_monitor().info.clone()
}

#[test]
fn focus_monitor_works_as_a_request_and_from_a_key_binding() {
    let mut rig = rig_with_monitor_keys();
    rig.ok("focus-monitor right");
    assert_eq!(focused(&rig), right());
    press(&mut rig, "alt-o");
    assert_eq!(focused(&rig), left());
    let (kind, message) = rig.error(Request::Command {
        text: "focus-monitor sideways".to_owned(),
    });
    assert_eq!(kind, ErrorKind::Parse);
    assert!(message.contains("sideways"), "{message}");
}

#[test]
fn move_to_monitor_works_as_a_request_and_from_a_key_binding() {
    let mut rig = rig_with_monitor_keys();
    press(&mut rig, "alt-shift-o");
    assert_eq!(focused(&rig), right());
    assert_eq!(rig.frames_set(), vec![(1, Rect::new(1008, 8, 784, 584))]);
    rig.ok("move-to-monitor left");
    assert_eq!(focused(&rig), left());
    assert_eq!(rig.frames_set(), vec![(1, Rect::new(8, 8, 984, 584))]);
}

#[test]
fn move_workspace_to_monitor_works_as_a_request_and_from_a_key_binding() {
    let mut rig = rig_with_monitor_keys();
    let shown = rig.daemon.world().focused_monitor().visible;
    press(&mut rig, "ctrl-alt-o");
    assert_eq!(focused(&rig), right());
    assert_eq!(rig.daemon.world().focused_monitor().visible, shown);
    assert_eq!(rig.frames_set(), vec![(1, Rect::new(1008, 8, 784, 584))]);
    rig.ok("move-workspace-to-monitor left");
    assert_eq!(focused(&rig), left());
    assert_eq!(rig.daemon.world().focused_monitor().visible, shown);
}

#[test]
fn a_monitor_change_reaches_subscribers() {
    let mut rig = rig_with_monitors(vec![left()]);
    let (events, got) = sync_channel(8);
    let (reply, _answers) = mpsc::channel();
    rig.daemon.handle(DaemonInput::Subscribe { events, reply });
    rig.input(Input::MonitorsChanged(vec![left(), right()]));
    let kinds: Vec<EventKind> = got.try_iter().map(|event: Event| event.kind).collect();
    assert!(kinds.contains(&EventKind::MonitorsChanged), "{kinds:?}");
}

fn indicator_text(rig: &Rig) -> String {
    rig.platform.state().indicators.last().cloned().unwrap()
}

#[test]
fn the_indicator_groups_workspaces_by_monitor_and_marks_the_focused_one() {
    let mut rig = rig_with_monitors(vec![right(), left()]);
    rig.input(Input::WindowAppeared(on(&left(), 1)));
    rig.input(Input::WindowAppeared(on(&left(), 2)));
    rig.input(Input::WindowFocused(WindowId(1)));
    let here = rig.daemon.world().focused_monitor().visible;
    let mut there = String::new();
    let mut name = String::new();
    for workspace in rig.daemon.world().workspaces() {
        if workspace.id == here {
            name = workspace.name;
        } else if workspace.visible {
            there = workspace.name;
        }
    }
    assert_eq!(indicator_text(&rig), format!("[{name}] | ({there})"));
    rig.ok("move-to-workspace C");
    assert_eq!(indicator_text(&rig), format!("[{name}] C | ({there})"));
    rig.ok("focus-monitor right");
    assert_eq!(indicator_text(&rig), format!("({name}) C | [{there}]"));
}

#[test]
fn the_shortcuts_overlay_opens_on_the_focused_monitor() {
    let narrow = MonitorInfo {
        usable: Rect::new(1000, 30, 800, 570),
        ..right()
    };
    let mut rig = rig_with_monitors(vec![left(), narrow.clone()]);
    rig.ok("shortcuts");
    rig.ok("shortcuts");
    rig.ok("focus-monitor right");
    rig.ok("shortcuts");
    assert_eq!(
        rig.platform.state().shortcut_areas,
        vec![left().usable, narrow.usable]
    );
}
