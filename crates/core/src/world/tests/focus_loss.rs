//! The focused window of the visible workspace goes away: closed, minimized, or its
//! app hidden. The focus stays on the workspace, and macOS's own choice of the next
//! window does not take the user to another workspace.

use super::*;

fn visible(world: &World) -> u32 {
    world.monitor().visible.0
}

fn focus_report(world: &mut World, window: u32) -> Vec<Effect> {
    world.apply(Input::WindowFocused(id(window))).unwrap()
}

fn gone(world: &mut World, window: u32) -> Vec<Effect> {
    world.apply(Input::WindowGone(id(window))).unwrap()
}

fn minimized(world: &mut World, window: u32) -> Vec<Effect> {
    let input = Input::NativeStateChanged {
        id: id(window),
        state: NativeState::Minimized,
    };
    world.apply(input).unwrap()
}

/// Window 1 alone on workspace 1 (visible, natively focused), windows 2 and 3 on
/// workspace 2.
fn last_window_on_screen() -> World {
    let mut world = world();
    run(&mut world, "workspace 2");
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    world.apply(appear(3, WindowKind::Tiled)).unwrap();
    run(&mut world, "workspace 1");
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    focus_report(&mut world, 1);
    world
}

#[test]
fn closing_the_focused_window_focuses_the_previously_focused_one() {
    let mut world = world_with(3);
    run(&mut world, "focus window:1");
    let effects = gone(&mut world, 1);
    // Window 3 had the focus before window 1; window 2 is only its layout neighbor.
    assert_eq!(focus_effect(&effects), Some(3));
    assert_eq!(world.focused_window(), Some(id(3)));
}

#[test]
fn minimizing_the_focused_window_focuses_the_previously_focused_one() {
    let mut world = world_with(3);
    run(&mut world, "focus window:1");
    assert_eq!(focus_effect(&minimized(&mut world, 1)), Some(3));
}

#[test]
fn closing_the_last_window_keeps_the_workspace() {
    let mut world = last_window_on_screen();
    let effects = gone(&mut world, 1);
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(visible(&world), 1);
    // macOS focuses another window of the app, on a hidden workspace.
    assert_eq!(focus_report(&mut world, 2), vec![]);
    assert_eq!(visible(&world), 1);
    // It keeps reporting that window on sweeps and app activations.
    assert_eq!(focus_report(&mut world, 2), vec![]);
    assert_eq!(visible(&world), 1);
}

#[test]
fn minimizing_the_last_window_keeps_the_workspace() {
    let mut world = last_window_on_screen();
    assert_eq!(focus_effect(&minimized(&mut world, 1)), None);
    assert_eq!(focus_report(&mut world, 3), vec![]);
    assert_eq!(visible(&world), 1);
}

#[test]
fn a_later_switch_with_cmd_tab_still_shows_the_other_workspace() {
    let mut world = last_window_on_screen();
    gone(&mut world, 1);
    focus_report(&mut world, 2);
    // The user picks the other app with Cmd-Tab.
    let effects = focus_report(&mut world, 3);
    assert_eq!(visible(&world), 2);
    assert_eq!(world.focused_window(), Some(id(3)));
    assert_eq!(focus_effect(&effects), None);
}

#[test]
fn only_the_first_report_after_the_close_is_taken_as_its_echo() {
    let mut world = last_window_on_screen();
    gone(&mut world, 1);
    // The system focused something the model does not track (the desktop).
    assert_eq!(focus_report(&mut world, 99), vec![]);
    focus_report(&mut world, 2);
    assert_eq!(visible(&world), 2);
}

#[test]
fn closing_a_window_that_did_not_have_focus_expects_no_echo() {
    let mut world = last_window_on_screen();
    world.apply(appear(4, WindowKind::Tiled)).unwrap();
    focus_report(&mut world, 4);
    gone(&mut world, 1);
    focus_report(&mut world, 2);
    assert_eq!(visible(&world), 2);
}

#[test]
fn closing_the_focused_window_of_a_hidden_workspace_expects_no_echo() {
    let mut world = last_window_on_screen();
    gone(&mut world, 3);
    focus_report(&mut world, 2);
    assert_eq!(visible(&world), 2);
}

#[test]
fn a_floating_window_left_on_the_workspace_takes_the_focus() {
    let mut world = last_window_on_screen();
    world.apply(appear(5, WindowKind::Floating)).unwrap();
    run(&mut world, "focus window:1");
    let effects = gone(&mut world, 1);
    assert_eq!(focus_effect(&effects), Some(5));
    assert_eq!(visible(&world), 1);
}

#[test]
fn switching_away_from_the_emptied_workspace_ends_the_wait_for_the_echo() {
    let mut world = last_window_on_screen();
    gone(&mut world, 1);
    run(&mut world, "workspace 3");
    // Cmd-Tab to window 2 is followed although no report came since the close.
    focus_report(&mut world, 2);
    assert_eq!(visible(&world), 2);
}
