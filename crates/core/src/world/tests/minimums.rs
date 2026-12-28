//! Windows that refuse a frame smaller than their minimum size.

use std::collections::{BTreeMap, VecDeque};

use proptest::prelude::*;

use super::*;
use crate::geometry::Size;
use crate::testing::check_tiling;

fn observe(world: &mut World, window: u32, frame: Rect) -> Vec<Effect> {
    let input = Input::FrameObserved {
        id: id(window),
        frame,
    };
    world.apply(input).unwrap()
}

#[test]
fn a_window_wider_than_asked_pushes_its_neighbor_aside_once() {
    let mut world = world_with(2);
    // Window 2 was asked for the right half and kept 640 points of width.
    let effects = observe(&mut world, 2, Rect::new(500, 0, 640, 600));
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(0, 0, 360, 600)),
            (2, Rect::new(360, 0, 640, 600))
        ]
    );
    // Its answer to the new frame is the frame itself: nothing more happens.
    assert_eq!(observe(&mut world, 2, Rect::new(360, 0, 640, 600)), vec![]);
    assert_eq!(observe(&mut world, 1, Rect::new(0, 0, 360, 600)), vec![]);
}

#[test]
fn a_window_taller_than_asked_takes_its_height() {
    let mut world = world_with(3);
    // 1 | (2 over 3): window 3 needs 400 of the 600 points.
    let effects = observe(&mut world, 3, Rect::new(500, 300, 500, 400));
    assert_eq!(
        set_frames(&effects),
        vec![
            (2, Rect::new(500, 0, 500, 200)),
            (3, Rect::new(500, 200, 500, 400))
        ]
    );
}

#[test]
fn a_late_answer_to_an_earlier_request_is_not_a_refusal() {
    let mut world = world_with(2);
    run(&mut world, "focus window:1");
    let effects = run(&mut world, "resize left 10");
    assert_eq!(set_frames(&effects)[0], (1, Rect::new(0, 0, 400, 600)));
    // The report of the frame written before the resize arrives after it.
    assert_eq!(observe(&mut world, 1, LEFT), vec![]);
    assert_eq!(observe(&mut world, 1, Rect::new(0, 0, 400, 600)), vec![]);
    let frames = world.layout_frames(WorkspaceId(1));
    assert_eq!(frames[0], (id(1), Rect::new(0, 0, 400, 600)));
}

#[test]
fn reports_for_a_batch_of_requests_that_arrive_after_the_next_batch() {
    let mut world = world_with(3);
    // 1 | (2 over 3). Both 2 and 3 refuse their frames; 3's report answers the
    // request made before 2's refusal moved it.
    observe(&mut world, 2, Rect::new(500, 0, 500, 301));
    let effects = observe(&mut world, 3, Rect::new(500, 300, 501, 300));
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(0, 0, 499, 600)),
            (2, Rect::new(499, 0, 501, 301)),
            (3, Rect::new(499, 301, 501, 299))
        ]
    );
}

#[test]
fn a_window_smaller_than_asked_is_left_alone() {
    let mut world = world_with(2);
    let effects = observe(&mut world, 1, Rect::new(0, 0, 497, 595));
    assert_eq!(effects, vec![]);
    assert_eq!(
        world.window(id(1)).unwrap().frame,
        Rect::new(0, 0, 497, 595)
    );
}

#[test]
fn the_same_refusal_again_requests_nothing() {
    let mut world = world_with(2);
    observe(&mut world, 2, Rect::new(500, 0, 640, 600));
    // A late copy of the first answer: the minimum does not grow.
    assert_eq!(observe(&mut world, 2, Rect::new(500, 0, 640, 600)), vec![]);
}

#[test]
fn minimums_that_cannot_fit_keep_the_ratio() {
    let mut world = world_with(2);
    settle_windows(&mut world, &[1, 2]);
    observe(&mut world, 1, Rect::new(0, 0, 600, 600));
    let effects = observe(&mut world, 2, Rect::new(400, 0, 600, 600));
    // Both need 600 of 1000: back to the user's split, and they overlap.
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(observe(&mut world, 1, Rect::new(0, 0, 600, 600)), vec![]);
}

#[test]
fn a_minimum_that_goes_away_restores_the_split_at_the_next_change() {
    let mut world = world_with(2);
    observe(&mut world, 2, Rect::new(500, 0, 640, 600));
    // The window now takes less than its minimum: the minimum is cleared, without
    // a new request of its own.
    assert_eq!(observe(&mut world, 2, Rect::new(360, 0, 450, 600)), vec![]);
    let effects = run(&mut world, "focus window:1");
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
}

#[test]
fn the_minimum_leaves_with_the_window() {
    let mut world = world_with(2);
    observe(&mut world, 2, Rect::new(500, 0, 640, 600));
    world.apply(Input::WindowGone(id(2))).unwrap();
    // The window ID comes back for another window.
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
}

#[test]
fn observations_of_floating_parked_and_zoomed_windows_learn_nothing() {
    let mut world = world_with(2);
    world.apply(appear(3, WindowKind::Floating)).unwrap();
    assert_eq!(observe(&mut world, 3, Rect::new(10, 10, 900, 500)), vec![]);
    run(&mut world, "focus window:2");
    run(&mut world, "zoom");
    // Window 2 is zoomed to the whole screen; a larger report is not a minimum.
    assert_eq!(observe(&mut world, 2, Rect::new(0, 0, 1200, 600)), vec![]);
    run(&mut world, "zoom");
    run(&mut world, "workspace 2");
    assert_eq!(
        observe(&mut world, 1, Rect::new(999, 599, 800, 600)),
        vec![]
    );
    let effects = run(&mut world, "workspace 1");
    assert_eq!(
        set_frames(&effects),
        vec![(1, LEFT), (2, RIGHT), (3, Rect::new(10, 10, 900, 500))]
    );
}

#[test]
fn a_sweep_does_not_learn_minimums() {
    let mut world = world_with(2);
    let mut wide = info(2, "com.example.app2", WindowKind::Tiled);
    wide.frame = Rect::new(500, 0, 640, 600);
    let first = Input::Sweep(vec![info(1, "com.example.app1", WindowKind::Tiled), wide]);
    let effects = world.apply(first).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
}

/// How a simulated app answers a frame request.
#[derive(Debug, Clone)]
pub(super) enum App {
    /// Takes any frame at least this large; grows smaller ones to it.
    Minimum(Size),
    /// Always answers wider and taller than asked, by these steps in turn.
    Greedy(Vec<i32>),
}

impl App {
    fn answer(&self, frame: Rect, round: usize) -> Rect {
        match self {
            Self::Minimum(size) => Rect {
                w: frame.w.max(size.w),
                h: frame.h.max(size.h),
                ..frame
            },
            Self::Greedy(steps) => {
                let step = steps[round % steps.len()];
                Rect {
                    w: frame.w + step,
                    h: frame.h + step,
                    ..frame
                }
            }
        }
    }
}

pub(super) fn app() -> impl Strategy<Value = App> {
    prop_oneof![
        3 => (0i32..700, 0i32..400).prop_map(|(w, h)| App::Minimum(Size::new(w, h))),
        1 => prop::collection::vec(20i32..300, 1..4).prop_map(App::Greedy),
    ]
}

/// Answers every frame request with the app's answer until no request is left.
/// Returns how many requests there were, or `None` past `limit`.
pub(super) fn settle(
    world: &mut World,
    apps: &[App],
    first: &[Effect],
    limit: usize,
) -> Option<usize> {
    settle_with(world, apps, first, limit, &[])
}

/// Like [`settle`], with `between` applied after every answer; the frames those
/// inputs request are answered too.
pub(super) fn settle_with(
    world: &mut World,
    apps: &[App],
    first: &[Effect],
    limit: usize,
    between: &[Input],
) -> Option<usize> {
    let mut pending: VecDeque<(u32, Rect)> = set_frames(first).into();
    let mut requests = pending.len();
    let mut round = 0;
    while let Some((window, frame)) = pending.pop_front() {
        round += 1;
        let app = &apps[usize::try_from(window).unwrap() - 1];
        let mut frames = set_frames(&observe(world, window, app.answer(frame, round)));
        for input in between {
            frames.extend(set_frames(&world.apply(input.clone()).unwrap()));
        }
        requests += frames.len();
        if requests > limit {
            return None;
        }
        pending.extend(frames);
    }
    Some(requests)
}

fn fits(world: &World, apps: &[App]) -> bool {
    let (mut w, mut h) = (0, 0);
    for app in apps {
        match app {
            App::Minimum(size) => {
                w += size.w;
                h += size.h;
            }
            App::Greedy(_) => return false,
        }
    }
    // A sufficient condition whatever the tree: all minimums side by side and stacked.
    let screen = usable_of(world);
    w <= screen.w && h <= screen.h
}

proptest! {
    #[test]
    fn answers_to_frame_requests_end_and_never_overlap_when_they_fit(
        apps in prop::collection::vec(app(), 1..6),
    ) {
        let mut world = world();
        let mut requests = 0;
        for n in 1..=apps.len() {
            let n = u32::try_from(n).unwrap();
            let effects = world.apply(appear(n, WindowKind::Tiled)).unwrap();
            let settled = settle(&mut world, &apps, &effects, 2000);
            prop_assert!(settled.is_some(), "frame requests did not end");
            requests += settled.unwrap_or(0);
        }
        // Each greedy step is at least 20 points: a window can grow at most
        // (w + h) / 20 times before its minimum no longer fits anywhere.
        let windows = apps.len();
        let bound = windows * windows * (1 + (1000 + 600) / 20);
        prop_assert!(requests <= bound, "{} requests", requests);
        let frames = world.layout_frames(WorkspaceId(1));
        let frames: BTreeMap<WindowId, Rect> = frames.into_iter().collect();
        prop_assert_eq!(check_tiling(&frames, SCREEN, 0), Ok(()));
        if fits(&world, &apps) {
            for (n, app) in (1u32..).zip(&apps) {
                let (App::Minimum(size), Some(frame)) = (app, frames.get(&id(n))) else {
                    continue;
                };
                prop_assert!(frame.w >= size.w && frame.h >= size.h, "{} at {}", n, frame);
            }
        }
    }
}
