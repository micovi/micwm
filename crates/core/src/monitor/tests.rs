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
fn order_is_left_to_right_then_top_to_bottom() {
    assert_eq!(ordered(&three()), vec![0, 2, 1]);
}

#[test]
fn a_lone_monitor_parks_in_its_bottom_right_corner() {
    let monitors = vec![mon("a", Rect::new(0, 0, 1000, 600))];
    assert_eq!(
        park_frame(&monitors, 0, Size::new(400, 300)),
        Rect::new(999, 599, 400, 300)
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
        Rect::new(-399, 599, 400, 300)
    );
    assert_eq!(
        park_frame(&monitors, 1, Size::new(400, 300)),
        Rect::new(1799, 599, 400, 300)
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
        Rect::new(2999, 1199, 400, 300)
    );
}

/// Up to four monitors in a row or column grid, none overlapping.
fn arrangement() -> impl Strategy<Value = Vec<MonitorInfo>> {
    prop::collection::btree_set((0i32..3, 0i32..3), 1..=4).prop_map(|cells| {
        cells
            .into_iter()
            .enumerate()
            .map(|(index, (col, row))| {
                mon(
                    &format!("m{index}"),
                    Rect::new(col * 1000, row * 700, 1000, 700),
                )
            })
            .collect()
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
        let parked = park_frame(&monitors, index, Size::new(w, h));
        let met = monitors.iter().filter(|m| m.frame.intersects(parked)).count();
        prop_assert_eq!(met, 1);
    }

    #[test]
    fn containing_names_a_monitor(monitors in arrangement(), x in -500i32..4000, y in -500i32..3000) {
        prop_assert!(containing(&monitors, Rect::new(x, y, 300, 200)) < monitors.len());
    }
}
