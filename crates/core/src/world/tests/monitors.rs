use proptest::prelude::*;

use super::minimums::{app, settle_with};
use super::*;

/// Monitor A with settled tiled windows 1 and 2 on workspace 1, monitor B to its right.
pub(super) fn two() -> World {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    settle_windows(&mut world, &[1, 2]);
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
fn a_monitor_listed_twice_counts_once() {
    let mut world = two();
    let moved = mon("b", Rect::new(0, 600, 800, 600), false);
    world
        .apply(monitors_changed(vec![a(), b(), moved, a()]))
        .unwrap();
    assert_eq!(infos(&world), vec![a(), b()]);
    assert_eq!(world.workspaces().len(), 2);
    // The same list again, duplicates included, is the list already known.
    let again = vec![a(), a(), b()];
    assert_eq!(world.apply(monitors_changed(again)).unwrap(), vec![]);
}

fn workspace_changed(workspace: u32, name: &str) -> EventKind {
    EventKind::WorkspaceChanged {
        workspace: WorkspaceId(workspace),
        name: name.to_owned(),
    }
}

/// [`two`] with window 3 on B, which has the focus and the keyboard.
fn focused_on_b() -> World {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    world.apply(Input::WindowFocused(id(3))).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "b");
    world
}

#[test]
fn losing_the_focused_monitor_moves_the_focus_to_the_primary_one() {
    let mut world = focused_on_b();
    let effects = world.apply(monitors_changed(vec![a()])).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(shown_on(&world, "a"), "1");
    assert_eq!(world.focused_window(), Some(id(2)));
    // The keyboard is in window 3, which is parked now: it must go to window 2.
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(
        events(&effects),
        vec![
            workspace_changed(1, "1"),
            focused(2, 1),
            EventKind::MonitorsChanged
        ]
    );
}

#[test]
fn the_workspace_of_a_lost_monitor_is_not_shown_by_a_late_focus_report() {
    let mut world = focused_on_b();
    world.apply(monitors_changed(vec![a()])).unwrap();
    // A late or repeated report about window 3 does not show its workspace.
    assert_eq!(world.apply(Input::WindowFocused(id(3))).unwrap(), vec![]);
    assert_eq!(shown_on(&world, "a"), "1");
    // The workspace that had the focus is the one to go back to.
    run(&mut world, "workspace back");
    assert_eq!(shown_on(&world, "a"), "2");
}

#[test]
fn losing_the_focused_monitor_before_any_focus_report_still_drops_the_late_one() {
    let mut world = two();
    // No focus was reported yet. A, the primary monitor, goes.
    world
        .apply(monitors_changed(vec![mon("b", B, true)]))
        .unwrap();
    assert_eq!(shown_on(&world, "b"), "2");
    // Window 2 had the model's focus: a report about it is old news.
    assert_eq!(world.apply(Input::WindowFocused(id(2))).unwrap(), vec![]);
    assert_eq!(shown_on(&world, "b"), "2");
}

#[test]
fn the_focus_stays_on_the_primary_monitor_when_the_focused_one_returns() {
    let mut world = focused_on_b();
    world.apply(monitors_changed(vec![a()])).unwrap();
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(events(&effects), vec![EventKind::MonitorsChanged]);
    assert_eq!(shown_on(&world, "b"), "2");
}

#[test]
fn the_focus_follows_its_workspace_to_a_returning_monitor() {
    let mut world = focused_on_b();
    world.apply(monitors_changed(vec![a()])).unwrap();
    run(&mut world, "workspace 2");
    assert_eq!(world.focused_window(), Some(id(3)));
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    // Workspace 2 went home to B and took the focus along.
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(world.focused_window(), Some(id(3)));
    assert_eq!(shown_on(&world, "a"), "1");
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT), (3, B)]);
    // The same workspace and the same window: nothing to tell.
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(events(&effects), vec![EventKind::MonitorsChanged]);
}

#[test]
fn a_monitor_change_never_leaves_the_previous_workspace_as_the_current_one() {
    let mut world = focused_on_b();
    run(&mut world, "workspace 1");
    // Workspace 2 on B had the focus before. Now A, the primary monitor, goes.
    let alone = mon("b", B, true);
    let effects = world.apply(monitors_changed(vec![alone])).unwrap();
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(focus_effect(&effects), Some(3));
    assert!(events(&effects).contains(&workspace_changed(2, "2")));
    run(&mut world, "workspace back");
    assert_eq!(shown_on(&world, "b"), "1");
    assert_eq!(world.focused_window(), Some(id(2)));
}

/// [`two`] with window 3 on B, after A, the primary monitor, went.
fn without_the_primary_monitor() -> (World, Vec<Effect>) {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    let effects = world
        .apply(monitors_changed(vec![mon("b", B, true)]))
        .unwrap();
    (world, effects)
}

#[test]
fn when_the_primary_monitor_goes_its_workspaces_wait_on_the_new_one() {
    let (world, effects) = without_the_primary_monitor();
    // Workspace 1 is laid out for B, 800 wide, and parked in its bottom-right corner.
    let parked = Rect::new(1799, 599, 400, 600);
    assert_eq!(set_frames(&effects), vec![(1, parked), (2, parked)]);
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(
        world.workspace_by_id(WorkspaceId(1)).unwrap().monitor.0,
        "b"
    );
    assert_eq!(focus_effect(&effects), Some(3));
}

#[test]
fn when_the_primary_monitor_returns_its_workspaces_go_home() {
    let (mut world, _) = without_the_primary_monitor();
    // The focus stays with workspace 2 on B.
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(shown_on(&world, "a"), "1");
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(focus_effect(&effects), None);
}

#[test]
fn a_new_resolution_lays_out_and_parks_again_on_every_monitor() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    world
        .apply(appear_at(4, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    // Windows 1 and 2 are hidden on A, which parks bottom-left.
    run(&mut world, "workspace 9");
    // A grows, which moves B to the right, and B loses height.
    let larger = mon("a", Rect::new(0, 0, 1200, 800), true);
    let lower = mon("b", Rect::new(1200, 0, 800, 500), false);
    let effects = world.apply(monitors_changed(vec![larger, lower])).unwrap();
    // B no longer reaches down to A's bottom-right corner, so A parks there now.
    let parked = Rect::new(1199, 799, 600, 800);
    assert_eq!(
        set_frames(&effects),
        vec![
            (3, Rect::new(1200, 0, 400, 500)),
            (4, Rect::new(1600, 0, 400, 500)),
            (1, parked),
            (2, parked),
        ]
    );
    assert_eq!(shown_on(&world, "a"), "9");
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(world.focused_monitor().info.id.0, "a");
}

#[test]
fn a_guest_workspace_hidden_by_a_new_primary_monitor_hands_the_focus_on() {
    let mut world = focused_on_b();
    let c = mon("c", Rect::new(1800, 0, 800, 600), false);
    world
        .apply(monitors_changed(vec![a(), b(), c.clone()]))
        .unwrap();
    world
        .apply(appear_at(4, Rect::new(1900, 100, 400, 300)))
        .unwrap();
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    // Workspace 3, at home on C, is a guest on A and has the focus.
    run(&mut world, "workspace 3");
    assert_eq!(world.focused_window(), Some(id(4)));
    // B becomes the primary monitor and hosts workspace 3 from now on.
    let effects = world
        .apply(monitors_changed(vec![
            mon("a", A, false),
            mon("b", B, true),
        ]))
        .unwrap();
    assert_eq!(shown_on(&world, "a"), "1");
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(focus_effect(&effects), Some(3));
    assert!(events(&effects).contains(&workspace_changed(2, "2")));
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

/// The user drags a window to `frame` and lets go of it there.
fn drag(world: &mut World, window: u32, frame: Rect) -> Vec<Effect> {
    assert_eq!(observe(world, window, frame), vec![]);
    release(world)
}

fn release(world: &mut World) -> Vec<Effect> {
    world.apply(Input::PointerReleased).unwrap()
}

#[test]
fn a_window_dragged_to_another_monitor_joins_its_workspace() {
    let mut world = two();
    let effects = drag(&mut world, 2, Rect::new(1200, 50, 500, 600));
    assert_eq!(tiled(&world, 1), vec![1]);
    assert_eq!(tiled(&world, 2), vec![2]);
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
    // Letting go of the pointer again changes nothing more.
    assert_eq!(release(&mut world), vec![]);
}

#[test]
fn a_window_on_its_way_to_another_monitor_stays_on_its_workspace() {
    let mut world = two();
    // The pointer is still down: nothing is laid out again under the window.
    for x in [600, 900, 1200] {
        assert_eq!(observe(&mut world, 2, Rect::new(x, 50, 500, 600)), vec![]);
    }
    assert_eq!(tiled(&world, 1), vec![1, 2]);
    // The user takes it back before letting go.
    assert_eq!(drag(&mut world, 2, Rect::new(450, 50, 500, 600)), vec![]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn the_focus_follows_the_focused_window_dragged_to_another_monitor() {
    let mut world = two();
    let effects = drag(&mut world, 2, Rect::new(1200, 50, 500, 600));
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
    let effects = drag(&mut world, 1, Rect::new(1200, 50, 500, 600));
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
fn a_window_dragged_without_the_focus_leaves_a_zoom_where_it_lands() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    run(&mut world, "focus-monitor right");
    run(&mut world, "zoom");
    run(&mut world, "focus-monitor left");
    let effects = drag(&mut world, 1, Rect::new(1200, 50, 500, 600));
    let there = world.workspace_by_id(WorkspaceId(2)).unwrap();
    assert_eq!(there.zoomed, Some(id(3)));
    assert_eq!(there.focused, Some(id(3)));
    // Window 1 is tiled underneath the zoomed window, which keeps the whole area.
    assert_eq!(
        set_frames(&effects),
        vec![(2, A), (1, Rect::new(1400, 0, 400, 600))]
    );
}

#[test]
fn a_window_dragged_onto_the_empty_focused_monitor_is_focused() {
    let mut world = two();
    run(&mut world, "workspace 2");
    assert_eq!(world.focused_window(), None);
    let effects = drag(&mut world, 1, Rect::new(1200, 50, 500, 600));
    assert_eq!(world.focused_window(), Some(id(1)));
    assert_eq!(focus_effect(&effects), Some(1));
}

#[test]
fn a_floating_window_dragged_to_another_monitor_stays_where_it_was_dropped() {
    let mut world = two();
    world.apply(appear(3, WindowKind::Floating)).unwrap();
    let dropped = Rect::new(1200, 50, 400, 300);
    let effects = drag(&mut world, 3, dropped);
    assert_eq!(set_frames(&effects), vec![]);
    let view = world.workspace_by_id(WorkspaceId(2)).unwrap();
    assert_eq!(view.floating, vec![id(3)]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    // Its answer to nothing: the frame is the one it has.
    assert_eq!(drag(&mut world, 3, dropped), vec![]);
    assert_eq!(world.layout_frames(WorkspaceId(2)), vec![(id(3), dropped)]);
}

#[test]
fn a_window_dragged_within_its_monitor_stays_on_its_workspace() {
    let mut world = two();
    assert_eq!(drag(&mut world, 2, Rect::new(450, 50, 500, 600)), vec![]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn a_window_that_refuses_its_size_and_reaches_across_the_edge_is_not_dragged() {
    let mut world = two();
    // Asked for the right half of A, window 2 kept 1100 points of width: its center
    // is on B, but it did not move.
    observe(&mut world, 2, Rect::new(500, 0, 1100, 600));
    release(&mut world);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
    assert_eq!(tiled(&world, 2), Vec::<u32>::new());
}

#[test]
fn a_late_answer_from_the_monitor_a_window_left_does_not_send_it_back() {
    let mut world = two();
    drag(&mut world, 2, Rect::new(1200, 50, 500, 600));
    // The answer to the frame requested on A arrives after the window joined B.
    assert_eq!(drag(&mut world, 2, RIGHT), vec![]);
    assert_eq!(tiled(&world, 2), vec![2]);
    // So does the answer to the frame requested on B.
    assert_eq!(drag(&mut world, 2, B), vec![]);
    assert_eq!(tiled(&world, 2), vec![2]);
}

#[test]
fn a_report_from_the_parking_place_moves_no_window() {
    let mut world = two();
    run(&mut world, "workspace 3");
    let parked = Rect::new(-499, 599, 500, 600);
    assert_eq!(drag(&mut world, 1, parked), vec![]);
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
    assert_eq!(drag(&mut world, 1, parked), vec![]);
    assert_eq!(tiled(&world, 2), vec![1, 2]);
}

/// [`two`] with windows 3 and 4 on B, after B was unplugged: the system moved its
/// windows onto A and reported their frames before the new list of monitors arrived.
fn unplugged_after_the_frame_reports() -> World {
    let mut world = two();
    for n in [3, 4] {
        world
            .apply(appear_at(n, Rect::new(1100, 100, 400, 300)))
            .unwrap();
    }
    settle_windows(&mut world, &[3, 4]);
    for n in [3, 4] {
        assert_eq!(
            observe(&mut world, n, Rect::new(100, 100, 400, 300)),
            vec![]
        );
    }
    assert_eq!(tiled(&world, 2), vec![3, 4]);
    let parked = Rect::new(999, 599, 500, 600);
    let effects = world.apply(monitors_changed(vec![a()])).unwrap();
    assert_eq!(set_frames(&effects), vec![(3, parked), (4, parked)]);
    world
}

#[test]
fn frames_the_system_writes_before_a_monitor_goes_move_no_window() {
    let mut world = unplugged_after_the_frame_reports();
    // A click anywhere is not the end of a drag of these windows.
    assert_eq!(release(&mut world), vec![]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
    assert_eq!(tiled(&world, 2), vec![3, 4]);
}

#[test]
fn windows_the_system_moved_off_a_monitor_are_back_on_it_when_it_returns() {
    let mut world = unplugged_after_the_frame_reports();
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(
        set_frames(&effects),
        vec![
            (3, Rect::new(1000, 0, 400, 600)),
            (4, Rect::new(1400, 0, 400, 600)),
        ]
    );
    // A click before the windows answered ends no drag: they were last seen on A,
    // where the system had put them.
    assert_eq!(release(&mut world), vec![]);
    assert_eq!(tiled(&world, 2), vec![3, 4]);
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

fn c() -> MonitorInfo {
    mon("c", Rect::new(1800, 0, 800, 600), false)
}

fn focused_on(world: &World) -> &str {
    &world.focused_monitor().info.id.0
}

#[test]
fn focus_monitor_focuses_the_window_there() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    world.apply(Input::WindowFocused(id(1))).unwrap();
    let effects = run(&mut world, "focus-monitor right");
    assert_eq!(focus_effect(&effects), Some(3));
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(focused_on(&world), "b");
    assert!(events(&effects).contains(&focused(3, 2)));
}

#[test]
fn focus_monitor_reaches_an_empty_monitor() {
    let mut world = two();
    let effects = run(&mut world, "focus-monitor next");
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(focused_on(&world), "b");
    assert_eq!(world.focused_window(), None);
    // A new workspace is created on the monitor that has the focus.
    run(&mut world, "workspace 9");
    assert_eq!(shown_on(&world, "b"), "9");
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn monitor_commands_do_nothing_without_a_monitor_there() {
    let mut world = two();
    for text in [
        "focus-monitor left",
        "move-to-monitor up",
        "move-workspace-to-monitor down",
    ] {
        assert_eq!(run(&mut world, text), vec![], "{text}");
    }
    let mut alone = world_with(2);
    for text in [
        "focus-monitor next",
        "focus-monitor prev",
        "move-to-monitor next",
        "move-workspace-to-monitor prev",
        "move-workspace-to-monitor right",
    ] {
        assert_eq!(run(&mut alone, text), vec![], "{text}");
    }
    assert_eq!(alone.workspaces().len(), 1);
}

#[test]
fn next_and_prev_wrap() {
    let mut world = two();
    // Listed out of order: the order is by position, not by the platform's list.
    world.apply(monitors_changed(vec![a(), c(), b()])).unwrap();
    assert_eq!(focused_on(&world), "a");
    run(&mut world, "focus-monitor next");
    assert_eq!(focused_on(&world), "b");
    run(&mut world, "focus-monitor next");
    assert_eq!(focused_on(&world), "c");
    run(&mut world, "focus-monitor next");
    assert_eq!(focused_on(&world), "a");
    run(&mut world, "focus-monitor prev");
    assert_eq!(focused_on(&world), "c");
    run(&mut world, "focus-monitor prev");
    assert_eq!(focused_on(&world), "b");
}

#[test]
fn a_direction_names_the_adjacent_monitor() {
    let mut world = two();
    world.apply(monitors_changed(vec![a(), b(), c()])).unwrap();
    run(&mut world, "focus-monitor right");
    assert_eq!(focused_on(&world), "b");
    run(&mut world, "focus-monitor right");
    assert_eq!(focused_on(&world), "c");
    assert_eq!(run(&mut world, "focus-monitor right"), vec![]);
    assert_eq!(run(&mut world, "focus-monitor up"), vec![]);
    run(&mut world, "focus-monitor left");
    assert_eq!(focused_on(&world), "b");
}

#[test]
fn move_to_monitor_takes_the_focus_along() {
    let mut world = two();
    let effects = run(&mut world, "move-to-monitor right");
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(focused_on(&world), "b");
    assert_eq!(tiled(&world, 1), vec![1]);
    assert_eq!(tiled(&world, 2), vec![2]);
    assert!(events(&effects).contains(&focused(2, 2)));
}

#[test]
fn move_to_monitor_needs_a_focused_window_only_with_a_monitor_there() {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(
        fail(&mut world, "move-to-monitor right"),
        Error::NoFocusedWindow
    );
    // Without a monitor on that side there is nothing to do, so nothing to fail.
    assert_eq!(run(&mut world, "move-to-monitor left"), vec![]);
    let mut alone = world_with(0);
    for text in ["move-to-monitor next", "move-to-monitor up"] {
        assert_eq!(run(&mut alone, text), vec![], "{text}");
    }
}

#[test]
fn move_workspace_to_monitor_changes_its_home() {
    let mut world = two();
    let effects = run(&mut world, "move-workspace-to-monitor right");
    // 500x600 halves of A become 400x600 halves of B.
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(1000, 0, 400, 600)),
            (2, Rect::new(1400, 0, 400, 600))
        ]
    );
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(shown_on(&world, "b"), "1");
    // B's old workspace 2 is hidden on B; A got a new empty workspace.
    assert_eq!(shown_on(&world, "a"), "3");
    assert_eq!(focused_on(&world), "b");
    let view = world.workspace_by_id(WorkspaceId(1)).unwrap();
    assert_eq!(view.monitor.0, "b");
    // The home moved: after an unplug and replug it returns to B.
    world.apply(monitors_changed(vec![a()])).unwrap();
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(shown_on(&world, "b"), "1");
}

#[test]
fn move_workspace_to_monitor_parks_what_the_monitor_showed() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    let effects = run(&mut world, "move-workspace-to-monitor next");
    // Window 3 filled B. Its workspace stays at home on B, which has A on its left
    // and parks in its bottom-right corner.
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(1000, 0, 400, 600)),
            (2, Rect::new(1400, 0, 400, 600)),
            (3, Rect::new(1799, 599, 800, 600)),
        ]
    );
    assert_eq!(
        world.workspace_by_id(WorkspaceId(2)).unwrap().monitor.0,
        "b"
    );
}

#[test]
fn the_monitor_a_workspace_left_shows_the_previous_one() {
    let mut world = two();
    run(&mut world, "workspace 3");
    run(&mut world, "workspace 1");
    run(&mut world, "move-workspace-to-monitor right");
    assert_eq!(shown_on(&world, "b"), "1");
    assert_eq!(shown_on(&world, "a"), "3");
    assert_eq!(world.workspaces().len(), 3);
}

#[test]
fn focus_in_a_direction_crosses_to_the_next_monitor() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    world.apply(Input::WindowFocused(id(2))).unwrap();
    let effects = run(&mut world, "focus right");
    assert_eq!(focus_effect(&effects), Some(3));
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(focused_on(&world), "b");
    let effects = run(&mut world, "focus left");
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(focused_on(&world), "a");
}

#[test]
fn focus_in_a_direction_stays_on_the_monitor_while_a_window_is_there() {
    let mut world = two();
    world
        .apply(appear_at(3, Rect::new(1100, 100, 400, 300)))
        .unwrap();
    world.apply(Input::WindowFocused(id(1))).unwrap();
    let effects = run(&mut world, "focus right");
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(focused_on(&world), "a");
}

#[test]
fn focus_across_monitors_picks_the_nearest_window_not_the_focused_one() {
    let mut world = two();
    for n in [3, 4] {
        world
            .apply(appear_at(n, Rect::new(1100, 100, 400, 300)))
            .unwrap();
    }
    // B shows 3 | 4 and its workspace focuses 4.
    assert_eq!(
        world.workspace_by_id(WorkspaceId(2)).unwrap().focused,
        Some(id(4))
    );
    let effects = run(&mut world, "focus right");
    assert_eq!(focus_effect(&effects), Some(3));
}

#[test]
fn focus_across_monitors_takes_the_focused_window_when_none_is_tiled() {
    let mut world = two();
    let floating = WindowInfo {
        frame: Rect::new(1100, 100, 400, 300),
        ..info(3, "com.example.app3", WindowKind::Floating)
    };
    world.apply(Input::WindowAppeared(floating)).unwrap();
    let effects = run(&mut world, "focus right");
    assert_eq!(focus_effect(&effects), Some(3));
    assert_eq!(focused_on(&world), "b");
}

#[test]
fn focus_in_a_direction_reaches_an_empty_monitor() {
    let mut world = two();
    let effects = run(&mut world, "focus right");
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(focused_on(&world), "b");
    // From the empty monitor a direction leads back to a window.
    let effects = run(&mut world, "focus left");
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(focused_on(&world), "a");
}

#[test]
fn focus_in_a_direction_without_a_window_or_a_monitor_there_fails() {
    let mut world = two();
    run(&mut world, "focus-monitor right");
    assert_eq!(fail(&mut world, "focus right"), Error::NoFocusedWindow);
    assert_eq!(fail(&mut world, "focus up"), Error::NoFocusedWindow);
    // With a focused window it is not an error.
    run(&mut world, "focus-monitor left");
    assert_eq!(run(&mut world, "focus up"), vec![]);
}

#[test]
fn workspace_names_a_workspace_on_any_monitor() {
    let mut world = two();
    let effects = run(&mut world, "workspace 2");
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(focused_on(&world), "b");
    run(&mut world, "workspace back");
    assert_eq!(focused_on(&world), "a");
    run(&mut world, "workspace 9");
    assert_eq!(shown_on(&world, "a"), "9");
    assert_eq!(shown_on(&world, "b"), "2");
}

#[test]
fn move_to_workspace_shown_elsewhere_puts_the_window_on_screen_there() {
    let mut world = two();
    let effects = run(&mut world, "move-to-workspace 2");
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
    assert_eq!(focused_on(&world), "a");
    assert_eq!(focus_effect(&effects), Some(1));
}

proptest! {
    /// Apps that refuse frames are not dragging their windows: every request is
    /// answered in the end and each window stays on the monitor it opened on, also
    /// when the pointer is released after every single answer.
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
            let settled = settle_with(&mut world, &apps, &effects, 4000, &[Input::PointerReleased]);
            prop_assert!(settled.is_some(), "frame requests did not end");
        }
        for (n, on_b) in (1..=apps.len()).zip(&on_b) {
            let n = u32::try_from(n).unwrap();
            let workspace = world.window(id(n)).unwrap().workspace;
            prop_assert_eq!(workspace, WorkspaceId(if *on_b { 2 } else { 1 }));
        }
    }
}
