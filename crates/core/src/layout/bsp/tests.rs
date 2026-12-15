use proptest::prelude::*;

use super::*;
use crate::testing::check_tiling;

const SCREEN: Rect = Rect::new(0, 0, 1000, 600);

fn id(n: u32) -> WindowId {
    WindowId(n)
}

fn engine(windows: &[u32]) -> BspEngine {
    let mut engine = BspEngine::default();
    let mut anchor = None;
    for n in windows {
        engine.insert(id(*n), anchor, SCREEN, 0);
        anchor = Some(id(*n));
    }
    engine
}

fn frame(engine: &BspEngine, n: u32) -> Rect {
    engine.frames(SCREEN, 0)[&id(n)]
}

fn resize(direction: Direction, percent: i32) -> LayoutCommand {
    LayoutCommand::Resize {
        direction,
        percent: Percent::new(percent).unwrap(),
    }
}

#[test]
fn empty_engine_has_no_frames() {
    let engine = BspEngine::default();
    assert!(engine.frames(SCREEN, 8).is_empty());
    assert!(engine.windows().is_empty());
}

#[test]
fn one_window_fills_the_area_inside_the_gaps() {
    let engine = engine(&[1]);
    assert_eq!(
        engine.frames(SCREEN, 10)[&id(1)],
        Rect::new(10, 10, 980, 580)
    );
}

#[test]
fn new_window_splits_the_anchor_along_its_longer_side() {
    let engine = engine(&[1, 2, 3]);
    assert_eq!(frame(&engine, 1), Rect::new(0, 0, 500, 600));
    assert_eq!(frame(&engine, 2), Rect::new(500, 0, 500, 300));
    assert_eq!(frame(&engine, 3), Rect::new(500, 300, 500, 300));
    assert_eq!(engine.windows(), vec![id(1), id(2), id(3)]);
}

#[test]
fn gaps_separate_neighbors() {
    let engine = engine(&[1, 2]);
    let frames = engine.frames(SCREEN, 10);
    assert_eq!(frames[&id(1)], Rect::new(10, 10, 485, 580));
    assert_eq!(frames[&id(2)], Rect::new(505, 10, 485, 580));
}

#[test]
fn split_overrides_the_next_insertion_only() {
    let mut engine = engine(&[1]);
    assert!(engine.apply(id(1), LayoutCommand::Split(Direction::Up)));
    assert!(!engine.apply(id(1), LayoutCommand::Split(Direction::Up)));
    engine.insert(id(2), Some(id(1)), SCREEN, 0);
    assert_eq!(frame(&engine, 2), Rect::new(0, 0, 1000, 300));
    assert_eq!(frame(&engine, 1), Rect::new(0, 300, 1000, 300));
    engine.insert(id(3), Some(id(1)), SCREEN, 0);
    assert_eq!(frame(&engine, 3), Rect::new(500, 300, 500, 300));
}

#[test]
fn insert_without_a_known_anchor_splits_the_last_window() {
    let mut engine = engine(&[1, 2]);
    engine.insert(id(3), Some(id(99)), SCREEN, 0);
    engine.insert(id(4), None, SCREEN, 0);
    assert_eq!(engine.windows(), vec![id(1), id(2), id(3), id(4)]);
}

#[test]
fn inserting_twice_changes_nothing() {
    let mut engine = engine(&[1, 2]);
    engine.insert(id(2), Some(id(1)), SCREEN, 0);
    assert_eq!(engine.windows(), vec![id(1), id(2)]);
}

#[test]
fn remove_gives_the_space_to_the_sibling() {
    let mut engine = engine(&[1, 2, 3]);
    assert!(engine.remove(id(2)));
    assert_eq!(frame(&engine, 3), Rect::new(500, 0, 500, 600));
    assert!(!engine.remove(id(2)));
    assert!(engine.remove(id(1)));
    assert_eq!(frame(&engine, 3), SCREEN);
    assert!(engine.remove(id(3)));
    assert!(engine.windows().is_empty());
}

#[test]
fn resize_moves_the_edge_toward_the_direction() {
    let mut engine = engine(&[1, 2]);
    assert!(engine.apply(id(1), resize(Direction::Right, 10)));
    assert_eq!(frame(&engine, 1).w, 600);
    assert!(engine.apply(id(2), resize(Direction::Left, 20)));
    assert_eq!(frame(&engine, 2), Rect::new(400, 0, 600, 600));
    assert!(engine.apply(id(2), resize(Direction::Left, -20)));
    assert_eq!(frame(&engine, 1).w, 600);
}

#[test]
fn resize_falls_back_to_the_opposite_edge() {
    let mut engine = engine(&[1, 2]);
    assert!(engine.apply(id(1), resize(Direction::Left, 10)));
    assert_eq!(frame(&engine, 1).w, 400);
    assert!(engine.apply(id(2), resize(Direction::Right, 10)));
    assert_eq!(frame(&engine, 1).w, 500);
}

#[test]
fn resize_picks_the_nearest_divider_on_the_axis() {
    // 1 | (2 over 3): window 3 resized up moves the divider between 2 and 3.
    let mut engine = engine(&[1, 2, 3]);
    assert!(engine.apply(id(3), resize(Direction::Up, 10)));
    assert_eq!(frame(&engine, 3), Rect::new(500, 240, 500, 360));
    assert!(engine.apply(id(3), resize(Direction::Left, 10)));
    assert_eq!(frame(&engine, 1).w, 400);
}

#[test]
fn resize_without_a_divider_on_the_axis_changes_nothing() {
    let mut engine = engine(&[1, 2]);
    assert!(!engine.apply(id(1), resize(Direction::Up, 10)));
    assert!(!BspEngine::default().apply(id(1), resize(Direction::Up, 10)));
}

#[test]
fn resize_stops_at_the_ratio_limits() {
    let mut engine = engine(&[1, 2]);
    assert!(engine.apply(id(1), resize(Direction::Right, 100)));
    assert_eq!(frame(&engine, 1).w, 900);
    assert!(!engine.apply(id(1), resize(Direction::Right, 5)));
}

#[test]
fn move_exchanges_with_the_neighbor_in_that_direction() {
    let mut engine = engine(&[1, 2, 3]);
    assert!(engine.apply(id(3), LayoutCommand::Move(Direction::Left)));
    assert_eq!(engine.windows(), vec![id(3), id(2), id(1)]);
    assert!(engine.apply(id(3), LayoutCommand::Move(Direction::Right)));
    assert_eq!(engine.windows(), vec![id(2), id(3), id(1)]);
    assert!(engine.apply(id(3), LayoutCommand::Move(Direction::Down)));
    assert_eq!(engine.windows(), vec![id(2), id(1), id(3)]);
}

#[test]
fn move_at_the_edge_changes_nothing() {
    let mut engine = engine(&[1, 2, 3]);
    assert!(!engine.apply(id(1), LayoutCommand::Move(Direction::Left)));
    assert!(!engine.apply(id(1), LayoutCommand::Move(Direction::Up)));
    assert!(!engine.apply(id(9), LayoutCommand::Move(Direction::Left)));
}

#[test]
fn swap_exchanges_two_windows() {
    let mut engine = engine(&[1, 2, 3]);
    assert!(engine.apply(id(1), LayoutCommand::Swap(id(3))));
    assert_eq!(engine.windows(), vec![id(3), id(2), id(1)]);
    assert!(!engine.apply(id(1), LayoutCommand::Swap(id(1))));
    assert!(!engine.apply(id(1), LayoutCommand::Swap(id(9))));
}

#[test]
fn replace_keeps_the_place() {
    let mut engine = engine(&[1, 2]);
    assert!(engine.replace(id(1), id(5)));
    assert_eq!(engine.windows(), vec![id(5), id(2)]);
    assert!(!engine.replace(id(1), id(6)));
    assert!(!engine.replace(id(5), id(2)));
}

#[derive(Debug, Clone)]
enum Op {
    Insert(u32, u32),
    Remove(u32),
    Replace(u32, u32),
    Apply(u32, LayoutCommand),
}

fn direction() -> impl Strategy<Value = Direction> {
    prop::sample::select(Direction::ALL.to_vec())
}

fn layout_command() -> impl Strategy<Value = LayoutCommand> {
    prop_oneof![
        direction().prop_map(LayoutCommand::Move),
        (0u32..8).prop_map(|n| LayoutCommand::Swap(id(n))),
        (direction(), prop_oneof![-100i32..0, 1i32..=100]).prop_map(|(d, p)| resize(d, p)),
        direction().prop_map(LayoutCommand::Split),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0u32..8, 0u32..8).prop_map(|(w, a)| Op::Insert(w, a)),
        2 => (0u32..8).prop_map(Op::Remove),
        1 => (0u32..8, 0u32..8).prop_map(|(a, b)| Op::Replace(a, b)),
        4 => (0u32..8, layout_command()).prop_map(|(w, c)| Op::Apply(w, c)),
    ]
}

fn minimums(list: &[(u32, i32, i32)]) -> BTreeMap<WindowId, Size> {
    let mut map = BTreeMap::new();
    for (n, w, h) in list {
        map.insert(id(*n), Size::new(*w, *h));
    }
    map
}

#[test]
fn a_minimum_width_takes_room_from_the_sibling() {
    // The real case: 1800 points, Slack (668 wide at least) next to Chrome (500).
    let screen = Rect::new(0, 0, 1800, 1129);
    let mut engine = BspEngine::default();
    engine.insert(id(1), None, screen, 8);
    engine.insert(id(2), Some(id(1)), screen, 8);
    engine.insert(id(3), Some(id(2)), Rect::new(0, 0, 1800, 1129), 8);
    let frames = engine.frames_with_minimums(screen, 8, &minimums(&[(2, 668, 0)]));
    let (one, two, three) = (frames[&id(1)], frames[&id(2)], frames[&id(3)]);
    assert!(two.w >= 668, "{two}");
    assert_eq!(three.w, two.w);
    assert_eq!(one.w, 1800 - 8 * 3 - two.w);
    assert_eq!(check_tiling(&frames, screen, 8), Ok(()));
}

#[test]
fn minimums_of_a_subtree_add_up_along_its_split() {
    // 1 | (2 | 3): the right half needs 300 + 300.
    let mut engine = engine(&[1, 2]);
    engine.apply(id(2), LayoutCommand::Split(Direction::Right));
    engine.insert(id(3), Some(id(2)), SCREEN, 0);
    let frames = engine.frames_with_minimums(SCREEN, 0, &minimums(&[(2, 300, 0), (3, 300, 0)]));
    assert_eq!(frames[&id(1)], Rect::new(0, 0, 400, 600));
    assert_eq!(frames[&id(2)], Rect::new(400, 0, 300, 600));
    assert_eq!(frames[&id(3)], Rect::new(700, 0, 300, 600));
}

#[test]
fn minimums_across_a_split_take_the_larger_one() {
    // 1 | (2 over 3): the right side must be as wide as its widest window.
    let engine = engine(&[1, 2, 3]);
    let frames = engine.frames_with_minimums(SCREEN, 0, &minimums(&[(2, 600, 0), (3, 700, 0)]));
    assert_eq!(frames[&id(1)].w, 300);
    assert_eq!(frames[&id(3)].w, 700);
}

#[test]
fn minimums_that_cannot_both_fit_keep_the_ratio() {
    let engine = engine(&[1, 2]);
    let frames = engine.frames_with_minimums(SCREEN, 0, &minimums(&[(1, 600, 0), (2, 600, 0)]));
    assert_eq!(frames, engine.frames(SCREEN, 0));
}

#[test]
fn minimums_leave_the_stored_ratio_alone() {
    let engine = engine(&[1, 2]);
    let constrained = engine.frames_with_minimums(SCREEN, 0, &minimums(&[(2, 700, 0)]));
    assert_eq!(constrained[&id(2)], Rect::new(300, 0, 700, 600));
    // Without the constraint the user's split comes back.
    assert_eq!(
        engine.frames_with_minimums(SCREEN, 0, &BTreeMap::new()),
        engine.frames(SCREEN, 0)
    );
}

fn subtree_minimum(frames: &BTreeMap<WindowId, Rect>, minimums: &BTreeMap<WindowId, Size>) -> bool {
    for (window, frame) in frames {
        if let Some(minimum) = minimums.get(window)
            && (frame.w < minimum.w || frame.h < minimum.h)
        {
            return false;
        }
    }
    true
}

proptest! {
    #[test]
    fn frames_always_tile_the_area(
        ops in prop::collection::vec(op(), 0..60),
        (w, h) in (1i32..3000, 1i32..3000),
        gaps in 0u32..24,
    ) {
        let available = Rect::new(-50, 20, w, h);
        let mut engine = BspEngine::default();
        let mut expected: Vec<WindowId> = Vec::new();
        for op in ops {
            match op {
                Op::Insert(window, anchor) => {
                    engine.insert(id(window), Some(id(anchor)), available, gaps);
                    if !expected.contains(&id(window)) {
                        expected.push(id(window));
                    }
                }
                Op::Remove(window) => {
                    let held = expected.contains(&id(window));
                    prop_assert_eq!(engine.remove(id(window)), held);
                    expected.retain(|other| *other != id(window));
                }
                Op::Replace(old, new) => {
                    if engine.replace(id(old), id(new)) {
                        expected.retain(|other| *other != id(old));
                        expected.push(id(new));
                    }
                }
                Op::Apply(window, command) => {
                    engine.apply(id(window), command);
                }
            }
            let frames = engine.frames(available, gaps);
            let mut windows = engine.windows();
            prop_assert_eq!(frames.len(), windows.len(), "a window appears twice");
            windows.sort();
            expected.sort();
            prop_assert_eq!(&windows, &expected);
            prop_assert_eq!(check_tiling(&frames, available, gaps), Ok(()));
        }
    }

    #[test]
    fn minimums_that_fit_are_met_and_frames_still_tile(
        ops in prop::collection::vec(op(), 0..40),
        sizes in prop::collection::vec((0i32..400, 0i32..300), 8),
        gaps in 0u32..16,
    ) {
        let available = Rect::new(0, 0, 1800, 1129);
        let mut engine = BspEngine::default();
        for op in ops {
            match op {
                Op::Insert(window, anchor) => {
                    engine.insert(id(window), Some(id(anchor)), available, gaps);
                }
                Op::Remove(window) => {
                    engine.remove(id(window));
                }
                Op::Replace(old, new) => {
                    engine.replace(id(old), id(new));
                }
                Op::Apply(window, command) => {
                    engine.apply(id(window), command);
                }
            }
        }
        let mut minimums = BTreeMap::new();
        for (n, (w, h)) in (0u32..).zip(sizes) {
            minimums.insert(id(n), Size::new(w, h));
        }
        let frames = engine.frames_with_minimums(available, gaps, &minimums);
        prop_assert_eq!(check_tiling(&frames, available, gaps), Ok(()));
        let gap = i32::try_from(gaps).unwrap();
        let needed = engine
            .root
            .as_ref()
            .map_or_else(Size::default, |root| root.minimum(&minimums, gap));
        let inner = available.inset(gap);
        if needed.w <= inner.w && needed.h <= inner.h {
            prop_assert!(subtree_minimum(&frames, &minimums), "{:?}", frames);
        }
    }
}

#[test]
fn the_tree_round_trips() {
    let mut engine = engine(&[1, 2, 3]);
    engine.apply(id(3), resize(Direction::Left, 10));
    let tree = engine.tree().unwrap();
    assert_eq!(tree.windows(), vec![id(1), id(2), id(3)]);
    let mut copy = BspEngine::default();
    copy.set_tree(Some(&tree), SCREEN, 0);
    assert_eq!(copy.frames(SCREEN, 0), engine.frames(SCREEN, 0));
    copy.set_tree(None, SCREEN, 0);
    assert!(copy.windows().is_empty());
    assert_eq!(BspEngine::default().tree(), None);
}

#[test]
fn retain_collapses_splits_that_lose_a_side() {
    let tree = engine(&[1, 2, 3]).tree().unwrap();
    let kept = tree.retain(&|window| window != id(2)).unwrap();
    let mut pruned = BspEngine::default();
    pruned.set_tree(Some(&kept), SCREEN, 0);
    assert_eq!(pruned.frames(SCREEN, 0), engine(&[1, 3]).frames(SCREEN, 0));
    assert_eq!(tree.retain(&|_| false), None);
}
