use proptest::prelude::*;

use super::*;
use crate::geometry::{Direction, Rect, Size};

fn mon(id: &str, frame: Rect) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary: false,
    }
}

/// A at the origin, B to its right, C below A.
fn three() -> Vec<MonitorInfo> {
    vec![
        mon("a", Rect::new(0, 0, 1000, 600)),
        mon("b", Rect::new(1000, 0, 800, 600)),
        mon("c", Rect::new(0, 600, 1000, 500)),
    ]
}

#[test]
fn a_rect_is_on_the_monitor_that_holds_its_center() {
    let monitors = three();
    assert_eq!(containing(&monitors, Rect::new(900, 100, 400, 300)), 1);
    assert_eq!(containing(&monitors, Rect::new(100, 500, 400, 300)), 2);
}

#[test]
fn a_rect_with_its_center_nowhere_is_on_the_monitor_it_overlaps_most() {
    let monitors = three();
    // One point of it is on B; the center is below B.
    assert_eq!(containing(&monitors, Rect::new(1799, 599, 400, 300)), 1);
}

#[test]
fn a_rect_that_touches_no_monitor_is_on_the_primary_one() {
    let mut monitors = three();
    monitors[2].primary = true;
    assert_eq!(containing(&monitors, Rect::new(5000, 5000, 10, 10)), 2);
}

#[test]
fn neighbors_follow_the_arrangement() {
    let monitors = three();
    assert_eq!(neighbor(&monitors, 0, Direction::Right), Some(1));
    assert_eq!(neighbor(&monitors, 0, Direction::Down), Some(2));
    assert_eq!(neighbor(&monitors, 0, Direction::Left), None);
    assert_eq!(neighbor(&monitors, 1, Direction::Left), Some(0));
    assert_eq!(neighbor(&monitors, 2, Direction::Up), Some(0));
    // B and C share no edge span: no neighbor.
    assert_eq!(neighbor(&monitors, 1, Direction::Down), None);
}

#[test]
fn the_nearest_monitor_on_a_side_wins_over_one_that_shares_more_of_the_edge() {
    // B touches A's right edge along 800 points; C lies beyond B and spans all of it.
    let monitors = vec![
        mon("a", Rect::new(0, 0, 1920, 1080)),
        mon("b", Rect::new(1920, 200, 1280, 800)),
        mon("c", Rect::new(3200, 0, 1920, 1200)),
    ];
    assert_eq!(neighbor(&monitors, 0, Direction::Right), Some(1));
    assert_eq!(neighbor(&monitors, 1, Direction::Right), Some(2));
    assert_eq!(neighbor(&monitors, 2, Direction::Left), Some(1));
}

#[test]
fn of_two_monitors_equally_near_the_one_sharing_more_of_the_edge_wins() {
    let monitors = vec![
        mon("a", Rect::new(0, 0, 1000, 1000)),
        mon("b", Rect::new(1000, 0, 800, 300)),
        mon("c", Rect::new(1000, 300, 800, 700)),
    ];
    assert_eq!(neighbor(&monitors, 0, Direction::Right), Some(2));
}

#[test]
fn a_monitor_that_is_not_in_the_list_has_no_parking_place() {
    assert_eq!(park_frame(&three(), 3, Size::new(400, 300)), None);
}

#[test]
fn order_is_left_to_right_then_top_to_bottom() {
    assert_eq!(ordered(&three()), vec![0, 2, 1]);
}

#[test]
fn a_lone_monitor_parks_in_its_bottom_right_corner() {
    let monitors = vec![mon("a", Rect::new(0, 0, 1000, 600))];
    assert_eq!(
        park_frame(&monitors, 0, Size::new(400, 300)),
        Some(Rect::new(999, 599, 400, 300))
    );
}

#[test]
fn a_monitor_with_a_neighbor_on_the_right_parks_bottom_left() {
    let monitors = vec![
        mon("a", Rect::new(0, 0, 1000, 600)),
        mon("b", Rect::new(1000, 0, 800, 600)),
    ];
    assert_eq!(
        park_frame(&monitors, 0, Size::new(400, 300)),
        Some(Rect::new(-399, 599, 400, 300))
    );
    assert_eq!(
        park_frame(&monitors, 1, Size::new(400, 300)),
        Some(Rect::new(1799, 599, 400, 300))
    );
}

#[test]
fn a_monitor_with_both_bottom_corners_taken_parks_on_the_outermost_one() {
    // B is between A and C, and D lies below all three.
    let monitors = vec![
        mon("a", Rect::new(0, 0, 1000, 600)),
        mon("b", Rect::new(1000, 0, 1000, 600)),
        mon("c", Rect::new(2000, 0, 1000, 600)),
        mon("d", Rect::new(0, 600, 3000, 600)),
    ];
    assert_eq!(
        park_frame(&monitors, 1, Size::new(400, 300)),
        Some(Rect::new(2999, 1199, 400, 300))
    );
}

/// One monitor inside its cell of the grid: how much of the cell it leaves free on
/// each axis, where it sits in that room, and its menu bar and Dock.
#[derive(Debug, Clone)]
struct Placement {
    cell: (usize, usize),
    /// Per mille of the cell left free, and of that room left before the monitor.
    slack: (i32, i32),
    shift: (i32, i32),
    menu_bar: i32,
    /// The Dock: 1 for the side it is on (left, bottom, right), and its thickness.
    dock: ((i32, i32, i32), i32),
}

fn placement() -> impl Strategy<Value = Placement> {
    (
        (0usize..3, 0usize..3),
        (0i32..500, 0i32..500),
        (0i32..=1000, 0i32..=1000),
        0i32..40,
        (
            prop::sample::select(vec![(1, 0, 0), (0, 1, 0), (0, 0, 1)]),
            0i32..120,
        ),
    )
        .prop_map(|(cell, slack, shift, menu_bar, dock)| Placement {
            cell,
            slack,
            shift,
            menu_bar,
            dock,
        })
}

fn part(length: i32, per_mille: i32) -> i32 {
    i32::try_from(i64::from(length) * i64::from(per_mille) / 1000).unwrap()
}

/// Up to four monitors of different sizes, none overlapping: a grid of columns and
/// rows of any width and height, each monitor somewhere inside its own cell, with a
/// usable area smaller than its frame by a menu bar and a Dock.
fn arrangement() -> impl Strategy<Value = Vec<MonitorInfo>> {
    let columns = prop::collection::vec(600i32..3000, 3);
    let rows = prop::collection::vec(400i32..2000, 3);
    let origin = (-3000i32..3000, -3000i32..3000);
    let placements = prop::collection::vec(placement(), 1..=4);
    (columns, rows, origin, placements).prop_map(|(columns, rows, origin, placements)| {
        let mut taken = std::collections::BTreeSet::new();
        let mut monitors = Vec::new();
        for placed in placements {
            if !taken.insert(placed.cell) {
                continue;
            }
            let (col, row) = placed.cell;
            let x: i32 = origin.0 + columns[..col].iter().sum::<i32>();
            let y: i32 = origin.1 + rows[..row].iter().sum::<i32>();
            let free = (
                part(columns[col], placed.slack.0),
                part(rows[row], placed.slack.1),
            );
            let frame = Rect::new(
                x + part(free.0, placed.shift.0),
                y + part(free.1, placed.shift.1),
                columns[col] - free.0,
                rows[row] - free.1,
            );
            let (side, dock) = placed.dock;
            let (left, bottom, right) = (side.0 * dock, side.1 * dock, side.2 * dock);
            let usable = Rect::new(
                frame.x + left,
                frame.y + placed.menu_bar,
                frame.w - left - right,
                frame.h - placed.menu_bar - bottom,
            );
            monitors.push(MonitorInfo {
                id: MonitorId(format!("m{}", monitors.len())),
                name: String::new(),
                frame,
                usable,
                primary: false,
            });
        }
        monitors
    })
}

proptest! {
    #[test]
    fn a_parked_frame_meets_at_most_one_monitor(
        monitors in arrangement(),
        pick in 0usize..4,
        w in 1i32..3000,
        h in 1i32..3000,
    ) {
        let index = pick % monitors.len();
        let parked = park_frame(&monitors, index, Size::new(w, h)).unwrap();
        let met = monitors.iter().filter(|m| m.frame.intersects(parked)).count();
        prop_assert_eq!(met, 1);
        // One point of it is on a display, so the system does not move it.
        let corner = Rect::new(parked.x, parked.y, 1, 1);
        let mirrored = Rect::new(parked.right() - 1, parked.y, 1, 1);
        let on_screen = |point: Rect| monitors.iter().any(|m| m.frame.intersects(point));
        prop_assert!(on_screen(corner) || on_screen(mirrored));
    }

    #[test]
    fn containing_names_a_monitor(monitors in arrangement(), x in -500i32..4000, y in -500i32..3000) {
        prop_assert!(containing(&monitors, Rect::new(x, y, 300, 200)) < monitors.len());
    }
}
