//! What a real, asynchronous window system does that a fake one hides: late and
//! repeated focus reports, windows of hidden apps, and frames left by a crashed run.

use std::collections::BTreeMap;

use super::*;
use crate::config::Rule;

fn visible(world: &World) -> u32 {
    current(world).0
}

fn focus_report(world: &mut World, window: u32) -> Vec<Effect> {
    world.apply(Input::WindowFocused(id(window))).unwrap()
}

fn native(world: &mut World, window: u32, state: NativeState) -> Vec<Effect> {
    let input = Input::NativeStateChanged {
        id: id(window),
        state,
    };
    world.apply(input).unwrap()
}

/// Window 1 on workspace 1 and window 2 on workspace 2, with workspace 1 visible and
/// window 1 holding the native focus.
fn two_workspaces() -> World {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    focus_report(&mut world, 2);
    run(&mut world, "workspace 1");
    focus_report(&mut world, 1);
    world
}

#[test]
fn an_empty_workspace_stays_when_the_parked_window_reports_focus_again() {
    let mut world = world_with(1);
    focus_report(&mut world, 1);
    run(&mut world, "workspace 2");
    // macOS keeps the focus on the parked window; a sweep or an app coming back to
    // the front reports it again.
    assert_eq!(focus_report(&mut world, 1), vec![]);
    assert_eq!(visible(&world), 2);
}

#[test]
fn an_empty_workspace_stays_even_without_an_earlier_focus_report() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    assert_eq!(focus_report(&mut world, 1), vec![]);
    assert_eq!(visible(&world), 2);
}

#[test]
fn a_workspace_left_empty_by_a_move_stays() {
    let mut world = world_with(1);
    focus_report(&mut world, 1);
    run(&mut world, "move-to-workspace 2");
    assert_eq!(focus_report(&mut world, 1), vec![]);
    assert_eq!(visible(&world), 1);
}

#[test]
fn native_focus_moving_to_a_hidden_workspace_shows_it() {
    let mut world = two_workspaces();
    let effects = focus_report(&mut world, 2);
    assert_eq!(visible(&world), 2);
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(set_frames(&effects), vec![(2, SCREEN), (1, parked(SCREEN))]);
}

#[test]
fn a_focus_report_from_before_a_workspace_switch_is_dropped_once() {
    let mut world = two_workspaces();
    world.apply(appear(3, WindowKind::Tiled)).unwrap();
    focus_report(&mut world, 3);
    let effects = run(&mut world, "workspace 2");
    assert_eq!(focus_effect(&effects), Some(2));
    // The report for window 1 was on its way when the switch happened.
    assert_eq!(focus_report(&mut world, 1), vec![]);
    assert_eq!(visible(&world), 2);
    assert_eq!(focus_report(&mut world, 2), vec![]);
    // Later the user picks window 1 with Cmd-Tab.
    focus_report(&mut world, 1);
    assert_eq!(visible(&world), 1);
    assert_eq!(world.focused_window(), Some(id(1)));
}

#[test]
fn coming_back_from_an_empty_workspace_expects_no_focus_report() {
    let mut world = two_workspaces();
    run(&mut world, "workspace 3");
    // Window 1 kept the native focus while workspace 3 was shown, so focusing it
    // again makes the system report nothing.
    assert_eq!(focus_effect(&run(&mut world, "workspace 1")), Some(1));
    // The next report is the user picking window 2 with Cmd-Tab.
    focus_report(&mut world, 2);
    assert_eq!(visible(&world), 2);
}

#[test]
fn a_repeated_report_still_corrects_the_focus_within_the_visible_workspace() {
    let mut world = world_with(2);
    focus_report(&mut world, 1);
    world.apply(appear(3, WindowKind::Tiled)).unwrap();
    // The model moved its focus to the new window; macOS did not.
    assert_eq!(world.focused_window(), Some(id(3)));
    focus_report(&mut world, 1);
    assert_eq!(world.focused_window(), Some(id(1)));
}

/// Monitor A with window 1, which has the native focus, and an empty monitor B.
fn beside_an_empty_monitor() -> World {
    let mut world = World::new(config(), a());
    world.apply(Input::MonitorsChanged(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    focus_report(&mut world, 1);
    world
}

fn appear_on_b(window: u32) -> Input {
    Input::WindowAppeared(WindowInfo {
        frame: Rect::new(1100, 100, 400, 300),
        ..info(window, "com.example.app9", WindowKind::Tiled)
    })
}

#[test]
fn a_new_window_on_another_monitor_whose_focus_report_came_first_gets_the_focus() {
    let mut world = beside_an_empty_monitor();
    // The focus report overtakes the description of the new window.
    assert_eq!(focus_report(&mut world, 9), vec![]);
    let effects = world.apply(appear_on_b(9)).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(world.focused_window(), Some(id(9)));
    // The system focused it already.
    assert_eq!(focus_effect(&effects), None);
    assert!(events(&effects).contains(&focused(9, 2)));
    // The repeat of the report changes nothing.
    assert_eq!(focus_report(&mut world, 9), vec![]);
}

#[test]
fn a_new_window_on_another_monitor_without_the_native_focus_leaves_the_focus() {
    let mut world = beside_an_empty_monitor();
    world.apply(appear_on_b(9)).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(world.focused_window(), Some(id(1)));
    // Its focus report, when it comes, is followed.
    focus_report(&mut world, 9);
    assert_eq!(world.focused_window(), Some(id(9)));
}

#[test]
fn a_known_window_on_another_monitor_that_is_described_again_does_not_take_the_focus() {
    let mut world = beside_an_empty_monitor();
    world.apply(appear_on_b(9)).unwrap();
    focus_report(&mut world, 9);
    run(&mut world, "focus-monitor left");
    // Window 9 keeps the native focus until the answer to the request arrives; a new
    // title in between is no reason to go back to it.
    let mut renamed = info(9, "com.example.app9", WindowKind::Tiled);
    renamed.frame = Rect::new(1100, 100, 400, 300);
    renamed.title = "renamed".to_owned();
    world.apply(Input::WindowAppeared(renamed)).unwrap();
    assert_eq!(world.focused_window(), Some(id(1)));
}

#[test]
fn a_repeated_focus_report_for_a_window_on_another_monitor_is_not_followed() {
    let mut world = beside_an_empty_monitor();
    run(&mut world, "focus-monitor right");
    assert_eq!(world.focused_window(), None);
    // Window 1 still has the keyboard, and every sweep reports it again. Following
    // the repeat would take the focus off the empty monitor at once.
    assert_eq!(focus_report(&mut world, 1), vec![]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(fail(&mut world, "close"), Error::NoFocusedWindow);
    // A command or a report about another window in between brings it back.
    world.apply(appear_on_b(9)).unwrap();
    focus_report(&mut world, 9);
    focus_report(&mut world, 1);
    assert_eq!(world.focused_window(), Some(id(1)));
}

#[test]
fn the_system_s_pick_after_the_last_window_of_a_monitor_closed_is_not_followed() {
    let mut world = beside_an_empty_monitor();
    world.apply(appear_on_b(9)).unwrap();
    focus_report(&mut world, 9);
    world.apply(Input::WindowGone(id(9))).unwrap();
    // The system hands the keyboard to window 1 on the other monitor.
    assert_eq!(focus_report(&mut world, 1), vec![]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(world.focused_window(), None);
}

fn media_rule() -> Config {
    Config {
        rules: vec![Rule {
            app: "com.example.app2".to_owned(),
            float: None,
            workspace: Some("media".to_owned()),
        }],
        ..config()
    }
}

#[test]
fn a_window_for_a_hidden_workspace_is_parked_and_does_not_take_the_screen() {
    let mut world = World::new(media_rule(), MonitorInfo::primary(SCREEN));
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    focus_report(&mut world, 1);
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(set_frames(&effects), vec![(2, parked(SCREEN))]);
    // macOS gave the new window the focus; it goes back to the visible one.
    assert_eq!(focus_effect(&effects), Some(1));
    assert_eq!(focus_report(&mut world, 2), vec![]);
    assert_eq!(visible(&world), 1);
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(2), SCREEN)]));
}

#[test]
fn windows_found_at_start_do_not_move_the_focus() {
    let mut world = World::new(media_rule(), MonitorInfo::primary(SCREEN));
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    // No focus was reported yet: these are windows that existed before the daemon.
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(focus_effect(&effects), None);
}

#[test]
fn a_window_hidden_while_parked_is_still_put_back() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    // Its app was hidden with Cmd-H: the window leaves the layout at the corner.
    native(&mut world, 1, NativeState::Minimized);
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(1), SCREEN)]));
    run(&mut world, "workspace 1");
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(1), SCREEN)]));
    let effects = native(&mut world, 1, NativeState::Normal);
    assert_eq!(set_frames(&effects), vec![(1, SCREEN)]);
    assert!(world.restore_frames().is_empty());
}

#[test]
fn a_window_minimized_on_screen_needs_no_restore() {
    let mut world = world_with(1);
    native(&mut world, 1, NativeState::Minimized);
    run(&mut world, "workspace 2");
    assert!(world.restore_frames().is_empty());
}

#[test]
fn a_floating_window_found_at_the_parking_corner_comes_on_screen() {
    let mut world = world();
    let mut stranded = info(1, "com.example.app1", WindowKind::Floating);
    stranded.frame = parked(INITIAL);
    let effects = world.apply(Input::WindowAppeared(stranded)).unwrap();
    assert_eq!(
        set_frames(&effects),
        vec![(1, Rect::new(300, 150, 400, 300))]
    );
}

#[test]
fn a_frame_report_never_leads_to_another_frame_request() {
    let mut world = world_with(2);
    // A terminal snaps to character cells; another window has a maximum height.
    for (window, frame) in [
        (1, Rect::new(0, 0, 497, 595)),
        (2, Rect::new(500, 0, 500, 420)),
    ] {
        let input = Input::FrameObserved {
            id: id(window),
            frame,
        };
        assert_eq!(world.apply(input).unwrap(), vec![]);
        assert_eq!(world.window(id(window)).unwrap().frame, frame);
    }
}

#[test]
fn a_late_parked_frame_does_not_move_a_floating_window_that_came_back() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    run(&mut world, "workspace 2");
    run(&mut world, "workspace 1");
    let late = Input::FrameObserved {
        id: id(1),
        frame: parked(INITIAL),
    };
    assert_eq!(world.apply(late).unwrap(), vec![]);
    run(&mut world, "workspace 2");
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(1), INITIAL)]));
}

fn observe(world: &mut World, window: u32, frame: Rect) -> Vec<Effect> {
    let input = Input::FrameObserved {
        id: id(window),
        frame,
    };
    world.apply(input).unwrap()
}

#[test]
fn a_late_parked_frame_from_before_the_screen_changed_is_not_a_floating_place() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    run(&mut world, "workspace 2");
    // The screen grows: the corner the window was parked at is in the middle now.
    let large = MonitorInfo::primary(Rect::new(0, 0, 1400, 900));
    world.apply(Input::MonitorsChanged(vec![large])).unwrap();
    run(&mut world, "workspace 1");
    assert_eq!(observe(&mut world, 1, parked(INITIAL)), vec![]);
    assert_eq!(world.layout_frames(WorkspaceId(1)), vec![(id(1), INITIAL)]);
    assert_eq!(world.focus_frame(), None);
}

#[test]
fn a_late_parked_frame_with_another_size_is_not_a_floating_place() {
    let mut world = World::new(config(), a());
    world.apply(Input::MonitorsChanged(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    // With B on its right, A parks bottom-left: x = 0 + 1 - width.
    let corner = Rect::new(-399, 599, 400, 300);
    assert_eq!(
        set_frames(&run(&mut world, "workspace 9")),
        vec![(1, corner)]
    );
    run(&mut world, "workspace 1");
    // The window grew by itself while it was parked; a window 420 wide parks at -419.
    let grown = Rect { w: 420, ..corner };
    assert_eq!(observe(&mut world, 1, grown), vec![]);
    assert_eq!(world.layout_frames(WorkspaceId(1)), vec![(id(1), INITIAL)]);
    assert_eq!(world.focus_frame(), None);
}

#[test]
fn a_late_parked_frame_from_before_the_screen_changed_teaches_no_minimum() {
    let mut world = world_with(2);
    run(&mut world, "workspace 2");
    // The screen shrinks, so the frames the windows were parked with are larger
    // than any frame they get now.
    let small = MonitorInfo::primary(Rect::new(0, 0, 800, 500));
    world.apply(Input::MonitorsChanged(vec![small])).unwrap();
    run(&mut world, "workspace 1");
    // More frames are requested for window 1 than it remembers.
    run(&mut world, "focus window:1");
    for _ in 0..6 {
        assert_eq!(set_frames(&run(&mut world, "zoom")).len(), 1);
    }
    assert_eq!(observe(&mut world, 1, parked(LEFT)), vec![]);
    assert_eq!(
        world.layout_frames(WorkspaceId(1)),
        vec![
            (id(1), Rect::new(0, 0, 400, 500)),
            (id(2), Rect::new(400, 0, 400, 500))
        ]
    );
}

#[test]
fn a_sweep_from_before_a_window_appeared_drops_it_until_the_next_one() {
    let mut world = world_with(1);
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    let stale = vec![info(1, "com.example.app1", WindowKind::Tiled)];
    world.apply(Input::Sweep(stale)).unwrap();
    assert_eq!(world.window(id(2)), None);
    let all = vec![
        info(1, "com.example.app1", WindowKind::Tiled),
        info(2, "com.example.app2", WindowKind::Tiled),
    ];
    let effects = world.apply(Input::Sweep(all)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
}

#[test]
fn inputs_about_unknown_windows_change_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    let frame = Input::FrameObserved {
        id: id(9),
        frame: LEFT,
    };
    for input in [Input::WindowGone(id(9)), Input::WindowFocused(id(9)), frame] {
        assert_eq!(world.apply(input).unwrap(), vec![]);
    }
    assert_eq!(native(&mut world, 9, NativeState::Minimized), vec![]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn a_lock_with_an_empty_sweep_loses_nothing() {
    let mut world = two_workspaces();
    world.apply(Input::LockChanged(LockState::Locked)).unwrap();
    world.apply(Input::Sweep(Vec::new())).unwrap();
    world.apply(Input::WindowGone(id(1))).unwrap();
    world
        .apply(Input::LockChanged(LockState::Unlocked))
        .unwrap();
    assert_eq!(world.windows().len(), 2);
    assert_eq!(tiled(&world, 1), vec![1]);
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(2), SCREEN)]));
}
