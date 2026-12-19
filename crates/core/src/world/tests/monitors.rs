use super::*;
use crate::monitor::MonitorId;

const A: Rect = Rect::new(0, 0, 1000, 600);
const B: Rect = Rect::new(1000, 0, 800, 600);

fn mon(id: &str, frame: Rect, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary,
    }
}

fn a() -> MonitorInfo {
    mon("a", A, true)
}

fn b() -> MonitorInfo {
    mon("b", B, false)
}

/// Monitor A with tiled windows 1 and 2 on workspace 1, monitor B to its right.
pub(super) fn two() -> World {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    world
}

fn shown_on(world: &World, monitor: &str) -> String {
    let monitor = world
        .monitors()
        .iter()
        .find(|m| m.info.id.0 == monitor)
        .unwrap();
    world.workspace_by_id(monitor.visible).unwrap().name
}

#[test]
fn a_second_monitor_gets_the_lowest_unused_number() {
    let world = two();
    assert_eq!(shown_on(&world, "a"), "1");
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(world.focused_monitor().info.id.0, "a");
}

#[test]
fn an_empty_monitor_list_is_dropped() {
    let mut world = two();
    assert_eq!(world.apply(monitors_changed(vec![])).unwrap(), vec![]);
    assert_eq!(world.monitors().len(), 2);
}

#[test]
fn losing_the_focused_monitor_moves_the_focus_to_the_primary_one() {
    let mut world = two();
    run(&mut world, "workspace 2");
    assert_eq!(world.focused_monitor().info.id.0, "b");
    world.apply(monitors_changed(vec![a()])).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn a_guest_workspace_can_be_shown_on_the_primary_monitor_and_goes_home_later() {
    let mut world = two();
    world.apply(monitors_changed(vec![a()])).unwrap();
    run(&mut world, "workspace 2");
    assert_eq!(shown_on(&world, "a"), "2");
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn hidden_workspaces_park_on_their_own_monitor() {
    let mut world = two();
    // With B on its right, A parks bottom-left: x = 0 + 1 - width.
    let effects = run(&mut world, "workspace 3");
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(-499, 599, 500, 600)),
            (2, Rect::new(-499, 599, 500, 600)),
        ]
    );
}
