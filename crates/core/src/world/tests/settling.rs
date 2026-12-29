//! New windows that their app places by itself just after opening them.

use proptest::prelude::*;

use super::*;
use crate::event::SettledBy;

/// Where an app that has its own idea puts a window of the size asked for.
const ELSEWHERE: Rect = Rect::new(49, 40, 500, 600);

fn observe(world: &mut World, window: u32, frame: Rect) -> Vec<Effect> {
    let input = Input::FrameObserved {
        id: id(window),
        frame,
    };
    world.apply(input).unwrap()
}

/// Reports a frame and returns the frames requested because of it.
fn answer(world: &mut World, window: u32, frame: Rect) -> Vec<(u32, Rect)> {
    set_frames(&observe(world, window, frame))
}

fn settle_by(world: &mut World, window: u32, by: SettledBy) -> Vec<Effect> {
    world.apply(settled(window, by)).unwrap()
}

/// Windows 1 and 2 side by side; 1 is settled and 2 just appeared.
fn with_a_new_window() -> World {
    let mut world = world_with(2);
    settle_windows(&mut world, &[1]);
    world
}

#[test]
fn a_new_window_that_its_app_moves_after_taking_its_frame_is_put_back() {
    let mut world = with_a_new_window();
    assert_eq!(answer(&mut world, 2, RIGHT), vec![]);
    let revision = world.revision();
    assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![(2, RIGHT)]);
    assert_eq!(world.revision(), revision.next());
    assert_eq!(answer(&mut world, 2, RIGHT), vec![]);
}

#[test]
fn a_new_window_that_answers_with_its_size_at_another_place_is_asked_again() {
    // The frames of a real Chrome window on a display of 1800 by 1169 points.
    let mut config = config();
    config.settings.gaps = 4;
    let usable = Rect::new(0, 39, 1800, 1130);
    let mut world = World::new(config, MonitorInfo::primary(usable));
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    let asked = Rect::new(902, 43, 894, 1122);
    assert_eq!(set_frames(&effects)[1], (2, asked));
    let put = Rect::new(49, 40, 894, 1122);
    assert_eq!(answer(&mut world, 2, put), vec![(2, asked)]);
}

#[test]
fn a_new_window_that_its_app_resizes_after_taking_its_frame_teaches_no_minimum() {
    let mut world = with_a_new_window();
    observe(&mut world, 2, RIGHT);
    let larger = Rect::new(500, 0, 640, 600);
    assert_eq!(answer(&mut world, 2, larger), vec![(2, RIGHT)]);
    assert!(world.minimums().is_empty());
    observe(&mut world, 2, RIGHT);
    let smaller = Rect::new(500, 0, 300, 200);
    assert_eq!(answer(&mut world, 2, smaller), vec![(2, RIGHT)]);
}

#[test]
fn a_new_window_put_back_to_the_frame_it_opened_at_is_asked_again() {
    let mut world = with_a_new_window();
    observe(&mut world, 2, RIGHT);
    assert_eq!(answer(&mut world, 2, INITIAL), vec![(2, RIGHT)]);
}

#[test]
fn a_new_window_that_opened_in_its_place_is_put_back_there() {
    let mut world = world();
    let info = WindowInfo {
        frame: SCREEN,
        ..info(1, "com.example.app1", WindowKind::Tiled)
    };
    let effects = world.apply(Input::WindowAppeared(info)).unwrap();
    assert_eq!(set_frames(&effects), vec![]);
    let larger = Rect { w: 1200, ..SCREEN };
    assert_eq!(answer(&mut world, 1, larger), vec![(1, SCREEN)]);
    assert!(world.minimums().is_empty());
}

#[test]
fn a_new_window_that_always_moves_away_is_asked_four_more_times() {
    let mut world = with_a_new_window();
    for _ in 0..3 {
        assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![(2, RIGHT)]);
    }
    assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![]);
    let effects = settle_by(&mut world, 2, SettledBy::Time);
    assert_eq!(set_frames(&effects), vec![(2, RIGHT)]);
    assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![]);
    assert_eq!(settle_by(&mut world, 2, SettledBy::Time), vec![]);
}

#[test]
fn a_new_window_that_refuses_its_size_is_not_asked_for_it_again() {
    let mut world = with_a_new_window();
    let wide = Rect::new(360, 0, 640, 600);
    assert_eq!(
        answer(&mut world, 2, Rect::new(500, 0, 640, 600)),
        vec![(1, Rect::new(0, 0, 360, 600)), (2, wide)]
    );
    assert_eq!(answer(&mut world, 2, wide), vec![]);
    assert_eq!(settle_by(&mut world, 2, SettledBy::Time), vec![]);
}

#[test]
fn a_new_window_that_stays_smaller_than_asked_gets_no_last_request() {
    let mut world = with_a_new_window();
    assert_eq!(answer(&mut world, 2, Rect::new(500, 0, 497, 595)), vec![]);
    assert_eq!(settle_by(&mut world, 2, SettledBy::Time), vec![]);
}

#[test]
fn late_answers_use_up_no_repeated_request() {
    let mut world = with_a_new_window();
    // The window still reports the frame it opened at.
    for _ in 0..5 {
        assert_eq!(answer(&mut world, 2, INITIAL), vec![]);
    }
    for _ in 0..3 {
        assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![(2, RIGHT)]);
    }
    assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![]);
}

#[test]
fn a_new_window_still_where_it_opened_gets_one_last_request() {
    let mut world = with_a_new_window();
    assert_eq!(answer(&mut world, 2, INITIAL), vec![]);
    let effects = settle_by(&mut world, 2, SettledBy::Time);
    assert_eq!(set_frames(&effects), vec![(2, RIGHT)]);
    assert_eq!(answer(&mut world, 2, INITIAL), vec![]);
}

#[test]
fn a_new_window_in_its_place_settles_without_a_request() {
    let mut world = with_a_new_window();
    observe(&mut world, 2, RIGHT);
    let revision = world.revision();
    assert_eq!(settle_by(&mut world, 2, SettledBy::Time), vec![]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn a_drag_of_a_new_window_is_not_undone() {
    let mut world = with_a_new_window();
    observe(&mut world, 2, RIGHT);
    let dropped = Rect::new(300, 80, 500, 600);
    assert_eq!(settle_by(&mut world, 2, SettledBy::User), vec![]);
    assert_eq!(observe(&mut world, 2, dropped), vec![]);
    assert_eq!(world.apply(Input::PointerReleased).unwrap(), vec![]);
    assert_eq!(settle_by(&mut world, 2, SettledBy::Time), vec![]);
    assert_eq!(world.window(id(2)).unwrap().frame, dropped);
}

#[test]
fn a_new_window_dragged_to_another_monitor_joins_its_workspace() {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    settle_by(&mut world, 1, SettledBy::User);
    assert_eq!(
        observe(&mut world, 1, Rect::new(1200, 50, 500, 500)),
        vec![]
    );
    let effects = world.apply(Input::PointerReleased).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, B)]);
}

#[test]
fn a_new_window_its_app_puts_on_another_monitor_stays_on_its_workspace() {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    let on_b = Rect::new(1200, 50, 500, 500);
    assert_eq!(answer(&mut world, 1, on_b), vec![(1, A)]);
    assert_eq!(world.apply(Input::PointerReleased).unwrap(), vec![]);
    assert_eq!(tiled(&world, 1), vec![1]);
}

#[test]
fn a_drag_of_a_settled_window_stays_until_retile() {
    let mut world = with_a_new_window();
    observe(&mut world, 2, RIGHT);
    settle_by(&mut world, 2, SettledBy::Time);
    assert_eq!(observe(&mut world, 2, ELSEWHERE), vec![]);
    assert_eq!(world.apply(Input::PointerReleased).unwrap(), vec![]);
    let effects = run(&mut world, "retile");
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
}

#[test]
fn a_new_zoomed_window_that_its_app_moves_is_put_back() {
    let mut world = with_a_new_window();
    run(&mut world, "zoom");
    observe(&mut world, 2, SCREEN);
    assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![(2, SCREEN)]);
}

#[test]
fn a_new_window_on_a_hidden_workspace_is_not_asked_again() {
    let mut world = with_a_new_window();
    run(&mut world, "workspace 2");
    observe(&mut world, 2, parked(RIGHT));
    assert_eq!(observe(&mut world, 2, ELSEWHERE), vec![]);
    assert_eq!(settle_by(&mut world, 2, SettledBy::Time), vec![]);
}

#[test]
fn a_report_from_the_parking_place_uses_up_no_repeated_request() {
    let mut world = with_a_new_window();
    run(&mut world, "workspace 2");
    run(&mut world, "workspace 1");
    for _ in 0..5 {
        assert_eq!(answer(&mut world, 2, parked(RIGHT)), vec![]);
    }
    assert_eq!(answer(&mut world, 2, ELSEWHERE), vec![(2, RIGHT)]);
}

#[test]
fn a_new_floating_window_stays_where_its_app_puts_it() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    assert_eq!(observe(&mut world, 1, ELSEWHERE), vec![]);
    assert_eq!(settle_by(&mut world, 1, SettledBy::Time), vec![]);
    assert_eq!(
        world.layout_frames(WorkspaceId(1)),
        vec![(id(1), ELSEWHERE)]
    );
}

#[test]
fn a_window_first_known_from_a_sweep_is_not_asked_again() {
    let mut world = world();
    let swept = info(1, "com.example.app1", WindowKind::Tiled);
    world.apply(Input::Sweep(vec![swept])).unwrap();
    observe(&mut world, 1, SCREEN);
    assert_eq!(observe(&mut world, 1, ELSEWHERE), vec![]);
    assert_eq!(settle_by(&mut world, 1, SettledBy::Time), vec![]);
}

#[test]
fn an_ignored_window_that_joins_the_layout_is_new() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Ignored)).unwrap();
    assert_eq!(settle_by(&mut world, 1, SettledBy::Time), vec![]);
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    observe(&mut world, 1, SCREEN);
    assert_eq!(answer(&mut world, 1, ELSEWHERE), vec![(1, SCREEN)]);
}

#[test]
fn an_unknown_window_that_settles_changes_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    for by in [SettledBy::Time, SettledBy::User] {
        assert_eq!(settle_by(&mut world, 9, by), vec![]);
    }
    assert_eq!(world.revision(), revision);
}

fn report() -> impl Strategy<Value = Rect> {
    prop_oneof![
        2 => Just(SCREEN),
        1 => Just(INITIAL),
        3 => (-50i32..900, -50i32..500, 1i32..1500, 1i32..900)
            .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h)),
    ]
}

proptest! {
    /// The frame of a window alone on its workspace never changes, so every request
    /// after the first is a repeated one.
    #[test]
    fn whatever_the_app_does_a_new_window_is_asked_at_most_four_more_times(
        before in prop::collection::vec(report(), 0..20),
        after in prop::collection::vec(report(), 0..10),
    ) {
        let mut world = world_with(1);
        let mut repeats = 0;
        for frame in before {
            repeats += answer(&mut world, 1, frame).len();
        }
        prop_assert!(repeats <= 3);
        repeats += set_frames(&settle_by(&mut world, 1, SettledBy::Time)).len();
        prop_assert!(repeats <= 4);
        for frame in after {
            prop_assert_eq!(answer(&mut world, 1, frame), vec![]);
        }
    }

    /// Two new windows whose apps answer every request with some other frame: each
    /// answer may change the layout for both, and still the requests end.
    #[test]
    fn requests_end_when_two_new_windows_keep_going_elsewhere(
        reports in prop::collection::vec(report(), 1..8),
    ) {
        let mut world = world();
        let mut pending = Vec::new();
        for n in [1, 2] {
            pending.extend(set_frames(&world.apply(appear(n, WindowKind::Tiled)).unwrap()));
        }
        let mut round = 0;
        while let Some((window, _)) = pending.pop() {
            pending.extend(answer(&mut world, window, reports[round % reports.len()]));
            round += 1;
            prop_assert!(round < 200, "frame requests did not end");
        }
    }
}
