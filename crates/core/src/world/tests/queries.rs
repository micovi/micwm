use super::*;
use crate::ids::Pid;
use crate::key::KeyChord;
use crate::target::{ObjectId, Resolved, Target};

fn target(text: &str) -> Target {
    text.parse().unwrap()
}

/// Windows 1 and 2 of app `org.web`, ignored window 3, and a workspace named `web`
/// holding window 2.
fn sample() -> World {
    let mut world = world();
    world
        .apply(Input::WindowAppeared(info(1, "org.web", WindowKind::Tiled)))
        .unwrap();
    world
        .apply(Input::WindowAppeared(info(
            2,
            "org.web",
            WindowKind::Floating,
        )))
        .unwrap();
    world.apply(appear(3, WindowKind::Ignored)).unwrap();
    run(&mut world, "move-to-workspace web");
    world
}

#[test]
fn window_views_describe_every_window() {
    let world = sample();
    let views = world.windows();
    assert_eq!(views.len(), 3);
    let first = &views[0];
    assert_eq!(
        (first.id, first.pid, first.app_id.as_str()),
        (id(1), Pid(1001), "org.web")
    );
    assert_eq!(
        (first.title.as_str(), first.workspace),
        ("title 1", WorkspaceId(1))
    );
    assert_eq!(
        (first.state, first.focused, first.frame),
        (WindowState::Tiled, true, INITIAL)
    );
    assert_eq!(
        (views[1].state, views[1].focused),
        (WindowState::Floating, false)
    );
    assert_eq!(views[2].state, WindowState::Ignored);
    assert_eq!(world.window(id(9)), None);
}

#[test]
fn workspace_views_describe_every_workspace() {
    let world = sample();
    let views = world.workspaces();
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].tiled, vec![id(1)]);
    assert_eq!(views[1].floating, vec![id(2)]);
    assert_eq!(
        (views[1].name.as_str(), views[1].layout),
        ("web", LayoutKind::Bsp)
    );
    assert_eq!(world.workspace_by_id(WorkspaceId(9)), None);
    assert!(world.layout_frames(WorkspaceId(9)).is_empty());
}

#[test]
fn windows_resolve_by_focus_and_id() {
    let world = sample();
    assert_eq!(
        world.resolve_window(&target("focused")),
        Resolved::One(id(1))
    );
    assert_eq!(
        world.resolve_window(&target("window:2")),
        Resolved::One(id(2))
    );
    assert_eq!(
        world.resolve_window(&target("window:3")),
        Resolved::One(id(3))
    );
    assert_eq!(world.resolve_window(&target("window:9")), Resolved::None);
    assert_eq!(
        World::new(config(), MonitorInfo::primary(SCREEN)).resolve_window(&target("focused")),
        Resolved::None
    );
}

#[test]
fn windows_resolve_by_position_and_name() {
    let world = sample();
    assert_eq!(world.resolve_window(&target("#1")), Resolved::One(id(1)));
    assert_eq!(world.resolve_window(&target("#2")), Resolved::None);
    assert_eq!(
        world.resolve_window(&target("web")),
        Resolved::Several(vec![id(1), id(2)])
    );
    assert_eq!(world.resolve_window(&target("app3")), Resolved::None);
    assert_eq!(world.resolve_window(&target("workspace:1")), Resolved::None);
}

#[test]
fn workspaces_resolve_by_id_name_position_and_focus() {
    let world = sample();
    let (first, web) = (WorkspaceId(1), WorkspaceId(2));
    assert_eq!(
        world.resolve_workspace(&target("focused")),
        Resolved::One(first)
    );
    assert_eq!(
        world.resolve_workspace(&target("workspace:2")),
        Resolved::One(web)
    );
    assert_eq!(world.resolve_workspace(&target("web")), Resolved::One(web));
    assert_eq!(world.resolve_workspace(&target("#2")), Resolved::One(web));
    assert_eq!(world.resolve_workspace(&target("#3")), Resolved::None);
    assert_eq!(world.resolve_workspace(&target("window:1")), Resolved::None);
}

#[test]
fn inspect_targets_resolve_to_windows_and_workspaces() {
    let world = sample();
    assert_eq!(
        world.resolve(&target("focused")),
        Resolved::One(ObjectId::Window(id(1)))
    );
    assert_eq!(
        world.resolve(&target("#1")),
        Resolved::One(ObjectId::Window(id(1)))
    );
    assert_eq!(
        world.resolve(&target("workspace:1")),
        Resolved::One(ObjectId::Workspace(WorkspaceId(1)))
    );
    assert_eq!(
        world.resolve(&target("1")),
        Resolved::One(ObjectId::Workspace(WorkspaceId(1)))
    );
    assert_eq!(
        world.resolve(&target("web")),
        Resolved::Several(vec![
            ObjectId::Window(id(1)),
            ObjectId::Window(id(2)),
            ObjectId::Workspace(WorkspaceId(2)),
        ])
    );
    assert_eq!(world.resolve(&target("nothing")), Resolved::None);
}

#[test]
fn window_of_pid_prefers_the_focused_window() {
    let mut world = world();
    let mut second = info(2, "a", WindowKind::Tiled);
    second.pid = Pid(1001);
    let mut popup = info(3, "a", WindowKind::Ignored);
    popup.pid = Pid(77);
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    world.apply(Input::WindowAppeared(second)).unwrap();
    world.apply(Input::WindowAppeared(popup)).unwrap();
    assert_eq!(world.window_of_pid(Pid(1001)), Some(id(2)));
    world.apply(Input::WindowFocused(id(1))).unwrap();
    assert_eq!(world.window_of_pid(Pid(1001)), Some(id(1)));
    run(&mut world, "workspace 2");
    assert_eq!(world.window_of_pid(Pid(1001)), Some(id(1)));
    assert_eq!(world.window_of_pid(Pid(77)), None);
    assert_eq!(world.window_of_pid(Pid(5)), None);
}

#[test]
fn bindings_follow_the_mode() {
    let chord: KeyChord = "h".parse().unwrap();
    let mut config = config();
    config.bind("default", chord.clone(), "focus left".parse().unwrap());
    config.bind("resize", chord.clone(), "resize left 5".parse().unwrap());
    let mut world = World::new(config, MonitorInfo::primary(SCREEN));
    assert_eq!(world.binding(&chord).unwrap().to_string(), "focus left");
    run(&mut world, "mode resize");
    assert_eq!(world.binding(&chord).unwrap().to_string(), "resize left 5");
    assert_eq!(world.binding(&"j".parse().unwrap()), None);
}

#[test]
fn focus_frame_follows_the_focused_window_where_it_was_seen() {
    let mut world = world_with(2);
    let observed = Rect::new(500, 0, 500, 600);
    world
        .apply(Input::FrameObserved {
            id: id(2),
            frame: observed,
        })
        .unwrap();
    assert_eq!(world.focus_frame(), Some((id(2), observed)));
    run(&mut world, "focus left");
    assert_eq!(world.focus_frame(), Some((id(1), INITIAL)));
    run(&mut world, "zoom");
    assert_eq!(world.focus_frame().map(|(window, _)| window), Some(id(1)));
    run(&mut world, "zoom");
    run(&mut world, "float");
    assert_eq!(world.focus_frame().map(|(window, _)| window), Some(id(1)));
}

#[test]
fn focus_frame_is_none_without_a_framed_focused_window() {
    assert_eq!(world().focus_frame(), None);
    let mut world = world_with(1);
    world.apply(Input::LockChanged(LockState::Locked)).unwrap();
    assert_eq!(world.focus_frame(), None);
    world
        .apply(Input::LockChanged(LockState::Unlocked))
        .unwrap();
    assert!(world.focus_frame().is_some());
    world
        .apply(Input::NativeStateChanged {
            id: id(1),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    assert_eq!(world.focus_frame(), None);
    world
        .apply(Input::NativeStateChanged {
            id: id(1),
            state: NativeState::Normal,
        })
        .unwrap();
    run(&mut world, "workspace 2");
    assert_eq!(world.focus_frame(), None);
}

#[test]
fn focus_frame_skips_a_late_report_from_the_parking_corner() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    run(&mut world, "workspace 1");
    let corner = parked(LEFT);
    world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: corner,
        })
        .unwrap();
    assert_eq!(world.focus_frame(), None);
}
