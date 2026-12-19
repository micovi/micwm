use proptest::prelude::*;

use super::minimums::{app, settle};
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

fn appear_at(id: u32, frame: Rect) -> Input {
    Input::WindowAppeared(WindowInfo {
        frame,
        ..info(id, &format!("com.example.app{id}"), WindowKind::Tiled)
    })
}

fn observe(world: &mut World, window: u32, frame: Rect) -> Vec<Effect> {
    let input = Input::FrameObserved {
        id: id(window),
        frame,
    };
    world.apply(input).unwrap()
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

#[test]
fn disconnecting_parks_its_workspace_on_the_primary_monitor() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    let effects = world.apply(monitors_changed(vec![a()])).unwrap();
    // Window 3 filled B. Its workspace is now laid out for A, and A, alone, parks in
    // its bottom-right corner.
    assert_eq!(
        set_frames(&effects),
        vec![(3, Rect::new(999, 599, 1000, 600))]
    );
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn reconnecting_brings_its_workspace_back() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    let before = world.workspaces();
    world.apply(monitors_changed(vec![a()])).unwrap();
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(set_frames(&effects), vec![(3, B)]);
    assert_eq!(world.workspaces(), before);
}

#[test]
fn a_switch_on_one_monitor_writes_nothing_on_the_other() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    run(&mut world, "workspace 1");
    let effects = run(&mut world, "workspace 3");
    assert!(set_frames(&effects).iter().all(|(id, _)| *id != 3));
}

#[test]
fn a_new_window_joins_the_workspace_of_the_monitor_it_opens_on() {
    let mut world = two();
    let effects = world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    assert_eq!(set_frames(&effects), vec![(3, B)]);
    assert_eq!(tiled(&world, 2), vec![3]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn a_rule_still_decides_the_workspace() {
    let mut config = config();
    config.rules.push(crate::config::Rule {
        app: "com.example.app3".to_owned(),
        float: None,
        workspace: Some("1".to_owned()),
    });
    let mut world = World::new(config, a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    assert_eq!(tiled(&world, 1), vec![3]);
}

#[test]
fn a_window_dragged_to_another_monitor_joins_its_workspace() {
    let mut world = two();
    let effects = observe(&mut world, 2, Rect::new(1200, 50, 500, 600));
    assert_eq!(tiled(&world, 1), vec![1]);
    assert_eq!(tiled(&world, 2), vec![2]);
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
}

#[test]
fn the_focus_follows_the_focused_window_dragged_to_another_monitor() {
    let mut world = two();
    let effects = observe(&mut world, 2, Rect::new(1200, 50, 500, 600));
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(world.focused_window(), Some(id(2)));
    // The system has the focus on it already.
    assert_eq!(focus_effect(&effects), None);
    assert!(events(&effects).contains(&focused(2, 2)));
    // The workspace it left focuses the window that remains when it is next shown.
    assert_eq!(
        world.workspace_by_id(WorkspaceId(1)).unwrap().focused,
        Some(id(1))
    );
}

#[test]
fn a_window_dragged_without_the_focus_does_not_take_it() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    assert_eq!(world.focused_window(), Some(id(2)));
    // Window 1 goes to B, where window 3 has the focus of its workspace.
    let effects = observe(&mut world, 1, Rect::new(1200, 50, 500, 600));
    assert_eq!(tiled(&world, 2), vec![3, 1]);
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(
        world.workspace_by_id(WorkspaceId(2)).unwrap().focused,
        Some(id(3))
    );
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(events(&effects), vec![]);
}

#[test]
fn a_window_dragged_onto_the_empty_focused_monitor_is_focused() {
    let mut world = two();
    run(&mut world, "workspace 2");
    assert_eq!(world.focused_window(), None);
    let effects = observe(&mut world, 1, Rect::new(1200, 50, 500, 600));
    assert_eq!(world.focused_window(), Some(id(1)));
    assert_eq!(focus_effect(&effects), Some(1));
}

#[test]
fn a_floating_window_dragged_to_another_monitor_stays_where_it_was_dropped() {
    let mut world = two();
    world.apply(appear(3, WindowKind::Floating)).unwrap();
    let dropped = Rect::new(1200, 50, 400, 300);
    let effects = observe(&mut world, 3, dropped);
    assert_eq!(set_frames(&effects), vec![]);
    let view = world.workspace_by_id(WorkspaceId(2)).unwrap();
    assert_eq!(view.floating, vec![id(3)]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    // Its answer to nothing: the frame is the one it has.
    assert_eq!(observe(&mut world, 3, dropped), vec![]);
}

#[test]
fn a_window_dragged_within_its_monitor_stays_on_its_workspace() {
    let mut world = two();
    assert_eq!(observe(&mut world, 2, Rect::new(450, 50, 500, 600)), vec![]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn a_window_that_refuses_its_size_and_reaches_across_the_edge_is_not_dragged() {
    let mut world = two();
    // Asked for the right half of A, window 2 kept 1100 points of width: its center
    // is on B, but it did not move.
    observe(&mut world, 2, Rect::new(500, 0, 1100, 600));
    assert_eq!(tiled(&world, 1), vec![1, 2]);
    assert_eq!(tiled(&world, 2), Vec::<u32>::new());
}

#[test]
fn a_late_answer_from_the_monitor_a_window_left_does_not_send_it_back() {
    let mut world = two();
    observe(&mut world, 2, Rect::new(1200, 50, 500, 600));
    // The answer to the frame requested on A arrives after the window joined B.
    assert_eq!(observe(&mut world, 2, RIGHT), vec![]);
    assert_eq!(tiled(&world, 2), vec![2]);
    // So does the answer to the frame requested on B.
    assert_eq!(observe(&mut world, 2, B), vec![]);
    assert_eq!(tiled(&world, 2), vec![2]);
}

#[test]
fn a_report_from_the_parking_place_moves_no_window() {
    let mut world = two();
    run(&mut world, "workspace 3");
    let parked = Rect::new(-499, 599, 500, 600);
    assert_eq!(observe(&mut world, 1, parked), vec![]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn a_late_report_from_a_parking_place_on_another_monitor_moves_no_window() {
    // B lies between A and C: its windows are parked at the outer corner of C.
    let c = mon("c", Rect::new(1800, 0, 800, 600), false);
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b(), c])).unwrap();
    for n in [1, 2] {
        world
            .apply(appear_at(n, Rect::new(1100, 100, 400, 300)))
            .unwrap();
    }
    run(&mut world, "workspace 2");
    let parked = Rect::new(2599, 599, 400, 600);
    assert_eq!(
        set_frames(&run(&mut world, "workspace 9")),
        vec![(1, parked), (2, parked)]
    );
    run(&mut world, "workspace 2");
    // More frames are requested for window 1 than it remembers.
    run(&mut world, "focus window:1");
    for _ in 0..6 {
        assert_eq!(set_frames(&run(&mut world, "zoom")).len(), 1);
    }
    // The report of the parked frame arrives only now. One point of it is on C.
    assert_eq!(observe(&mut world, 1, parked), vec![]);
    assert_eq!(tiled(&world, 2), vec![1, 2]);
}

#[test]
fn focusing_a_window_on_the_other_monitor_focuses_that_monitor() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    world.apply(Input::WindowFocused(id(1))).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    let effects = world.apply(Input::WindowFocused(id(3))).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(shown_on(&world, "a"), "1");
}

proptest! {
    /// Apps that refuse frames are not dragging their windows: every request is
    /// answered in the end and each window stays on the monitor it opened on.
    #[test]
    fn answers_to_frame_requests_end_and_move_no_window_to_another_monitor(
        apps in prop::collection::vec(app(), 1..6),
        on_b in prop::collection::vec(any::<bool>(), 5),
    ) {
        let mut world = World::new(config(), a());
        world.apply(monitors_changed(vec![a(), b()])).unwrap();
        for (n, on_b) in (1..=apps.len()).zip(&on_b) {
            let n = u32::try_from(n).unwrap();
            let x = if *on_b { 1100 } else { 100 };
            let effects = world.apply(appear_at(n, Rect::new(x, 100, 400, 300))).unwrap();
            let settled = settle(&mut world, &apps, &effects, 4000);
            prop_assert!(settled.is_some(), "frame requests did not end");
        }
        for (n, on_b) in (1..=apps.len()).zip(&on_b) {
            let n = u32::try_from(n).unwrap();
            let workspace = world.window(id(n)).unwrap().workspace;
            prop_assert_eq!(workspace, WorkspaceId(if *on_b { 2 } else { 1 }));
        }
    }
}
