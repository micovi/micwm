//! Floating windows across monitors: a floating window is on screen on the monitor
//! that hosts its workspace, and goes back to its place when that monitor returns.

use std::collections::BTreeMap;

use super::monitors::two;
use super::*;

/// A floating window that appears at `frame`.
fn float_at(window: u32, frame: Rect) -> Input {
    Input::WindowAppeared(WindowInfo {
        frame,
        ..info(
            window,
            &format!("com.example.app{window}"),
            WindowKind::Floating,
        )
    })
}

fn observe(world: &mut World, window: u32, frame: Rect) -> Vec<Effect> {
    let input = Input::FrameObserved {
        id: id(window),
        frame,
    };
    world.apply(input).unwrap()
}

/// Where window 3 floats on A, and the same place on B.
const ON_A: Rect = Rect::new(100, 100, 400, 300);
const ON_B: Rect = Rect::new(1100, 100, 400, 300);

/// [`two`] with the floating window 3 on A, which has the focus.
fn floating_on_a() -> World {
    let mut world = two();
    world.apply(float_at(3, ON_A)).unwrap();
    assert_eq!(world.focused_window(), Some(id(3)));
    world
}

/// [`two`] with the floating window 3 on B.
fn floating_on_b() -> World {
    let mut world = two();
    world.apply(float_at(3, ON_B)).unwrap();
    assert_eq!(world.window(id(3)).unwrap().workspace, WorkspaceId(2));
    world
}

fn frame_for(effects: &[Effect], window: u32) -> Option<Rect> {
    let frames = set_frames(effects);
    let found = frames.iter().find(|(id, _)| *id == window);
    found.map(|(_, frame)| *frame)
}

#[test]
fn move_to_monitor_takes_a_floating_window_to_the_same_place_there() {
    let mut world = floating_on_a();
    let effects = run(&mut world, "move-to-monitor right");
    assert_eq!(set_frames(&effects), vec![(3, ON_B)]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    // And back again, to exactly where it was.
    let effects = run(&mut world, "move-to-monitor left");
    assert_eq!(set_frames(&effects), vec![(3, ON_A)]);
}

#[test]
fn a_floating_window_that_would_reach_beyond_its_new_monitor_is_moved_inside() {
    let mut world = two();
    // B is 800 wide: the same place there would end 300 points beyond its edge.
    world
        .apply(float_at(3, Rect::new(700, 350, 400, 300)))
        .unwrap();
    let effects = run(&mut world, "move-to-monitor right");
    assert_eq!(
        set_frames(&effects),
        vec![(3, Rect::new(1400, 300, 400, 300))]
    );
}

#[test]
fn a_floating_window_larger_than_its_new_monitor_shrinks_to_it() {
    let mut world = two();
    world
        .apply(float_at(3, Rect::new(50, 0, 900, 600)))
        .unwrap();
    let effects = run(&mut world, "move-to-monitor right");
    assert_eq!(set_frames(&effects), vec![(3, B)]);
}

#[test]
fn move_to_workspace_shows_a_floating_window_on_the_monitor_of_that_workspace() {
    let mut world = floating_on_a();
    let effects = run(&mut world, "move-to-workspace 2");
    assert_eq!(set_frames(&effects), vec![(3, ON_B)]);
    assert_eq!(world.focused_monitor().info.id.0, "a");
}

#[test]
fn move_workspace_to_monitor_takes_its_floating_windows_along() {
    let mut world = floating_on_a();
    let effects = run(&mut world, "move-workspace-to-monitor right");
    assert_eq!(frame_for(&effects, 3), Some(ON_B));
    // A report of that frame is its answer, not a move by the user.
    assert_eq!(observe(&mut world, 3, ON_B), vec![]);
    assert_eq!(world.window(id(3)).unwrap().workspace, WorkspaceId(1));
}

#[test]
fn a_floating_window_of_a_lost_monitor_is_on_screen_on_the_primary_one() {
    let mut world = floating_on_b();
    let effects = world.apply(monitors_changed(vec![a()])).unwrap();
    // Hidden on A, alone now, which parks in its bottom-right corner.
    assert_eq!(
        set_frames(&effects),
        vec![(3, Rect::new(999, 599, 400, 300))]
    );
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(3), ON_A)]));
    let effects = run(&mut world, "workspace 2");
    assert_eq!(frame_for(&effects, 3), Some(ON_A));
}

#[test]
fn a_floating_window_is_back_in_its_place_when_its_monitor_returns() {
    // B is larger than A here, and the window sits where A has nothing.
    let wide = mon("b", Rect::new(1000, 0, 2000, 1200), false);
    let place = Rect::new(2500, 800, 400, 300);
    let mut world = World::new(config(), a());
    world
        .apply(monitors_changed(vec![a(), wide.clone()]))
        .unwrap();
    world.apply(float_at(3, place)).unwrap();
    world.apply(monitors_changed(vec![a()])).unwrap();
    // As a guest on A it is moved inside: the bottom-right corner is the nearest.
    let effects = run(&mut world, "workspace 2");
    let guest = Rect::new(600, 300, 400, 300);
    assert_eq!(frame_for(&effects, 3), Some(guest));
    // The answer to that request does not become its place.
    assert_eq!(observe(&mut world, 3, guest), vec![]);
    let effects = world.apply(monitors_changed(vec![a(), wide])).unwrap();
    assert_eq!(frame_for(&effects, 3), Some(place));
}

#[test]
fn a_floating_window_moved_while_a_guest_keeps_that_place_relative_to_its_monitor() {
    let mut world = floating_on_b();
    world.apply(monitors_changed(vec![a()])).unwrap();
    run(&mut world, "workspace 2");
    // The user moves it on A.
    assert_eq!(
        observe(&mut world, 3, Rect::new(300, 200, 400, 300)),
        vec![]
    );
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(frame_for(&effects, 3), Some(Rect::new(1300, 200, 400, 300)));
}

#[test]
fn a_floating_window_follows_its_monitor_when_the_arrangement_changes() {
    let mut world = floating_on_b();
    // B moves from the right of A to below it.
    let below = mon("b", Rect::new(0, 600, 800, 600), false);
    let effects = world.apply(monitors_changed(vec![a(), below])).unwrap();
    assert_eq!(frame_for(&effects, 3), Some(Rect::new(100, 700, 400, 300)));
}

#[test]
fn a_floating_window_stays_on_its_monitor_when_the_resolution_changes() {
    let mut world = two();
    let place = Rect::new(1350, 250, 400, 300);
    world.apply(float_at(3, place)).unwrap();
    let small = mon("b", Rect::new(1000, 0, 600, 400), false);
    let effects = world.apply(monitors_changed(vec![a(), small])).unwrap();
    assert_eq!(frame_for(&effects, 3), Some(Rect::new(1200, 100, 400, 300)));
    // The old resolution brings the old place back.
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(frame_for(&effects, 3), Some(place));
}

#[test]
fn a_dock_or_menu_bar_change_leaves_a_floating_window_where_it_is() {
    let mut world = floating_on_b();
    let with_dock = MonitorInfo {
        usable: Rect::new(1000, 25, 800, 500),
        ..b()
    };
    let effects = world.apply(monitors_changed(vec![a(), with_dock])).unwrap();
    assert_eq!(set_frames(&effects), vec![]);
}

#[test]
fn a_new_floating_window_sent_to_another_monitor_by_a_rule_appears_there() {
    let mut config = config();
    config.rules.push(crate::config::Rule {
        app: "com.example.app3".to_owned(),
        float: None,
        workspace: Some("2".to_owned()),
    });
    let mut world = World::new(config, a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    let effects = world.apply(float_at(3, ON_A)).unwrap();
    assert_eq!(set_frames(&effects), vec![(3, ON_B)]);
}

#[test]
fn a_restore_without_its_monitor_puts_a_floating_window_on_the_primary_one() {
    let world = floating_on_b();
    let snapshot = world.snapshot();
    let present = vec![WindowInfo {
        frame: ON_B,
        ..info(3, "com.example.app3", WindowKind::Floating)
    }];
    let mut back = World::new(config(), a());
    let effects = back.restore(&snapshot, &present).unwrap();
    assert_eq!(
        set_frames(&effects),
        vec![(3, Rect::new(999, 599, 400, 300))]
    );
    assert_eq!(back.restore_frames(), BTreeMap::from([(id(3), ON_A)]));
    // The snapshot taken now still has its place on B, where it goes when B connects.
    assert_eq!(back.snapshot().windows.last(), snapshot.windows.last());
    let effects = back.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(frame_for(&effects, 3), Some(ON_B));
}

#[test]
fn a_file_without_the_display_of_a_floating_window_takes_its_frame_as_it_is() {
    let world = floating_on_a();
    let mut value = serde_json::to_value(world.snapshot()).unwrap();
    for window in value["windows"].as_array_mut().unwrap() {
        let window = window.as_object_mut().unwrap();
        assert!(window.remove("floating_display").is_some());
    }
    let snapshot: crate::Snapshot = serde_json::from_value(value).unwrap();
    let present = vec![WindowInfo {
        frame: ON_A,
        ..info(3, "com.example.app3", WindowKind::Floating)
    }];
    let mut back = World::new(config(), a());
    back.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(back.restore(&snapshot, &present).unwrap(), vec![]);
    assert_eq!(back.layout_frames(WorkspaceId(1)), vec![(id(3), ON_A)]);
}

#[test]
fn a_window_minimized_while_parked_is_put_back_on_a_connected_monitor() {
    let mut world = floating_on_b();
    run(&mut world, "workspace 2");
    run(&mut world, "workspace 9");
    // Parked on B, its app is hidden: it leaves the layout at the corner.
    world
        .apply(Input::NativeStateChanged {
            id: id(3),
            state: NativeState::Minimized,
        })
        .unwrap();
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(3), ON_B)]));
    world.apply(monitors_changed(vec![a()])).unwrap();
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(3), ON_A)]));
}
