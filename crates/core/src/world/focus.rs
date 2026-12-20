//! Picking the nearest window in a direction from frame geometry.

use std::collections::BTreeMap;

use crate::geometry::{Direction, Orientation, Rect};
use crate::ids::WindowId;

/// The window nearest to `origin` toward `direction`, `skip` left out.
///
/// A candidate must have its center beyond the origin's center and must overlap the
/// origin across the direction. The smallest gap between the facing edges wins; ties go
/// to the candidate most in line with the origin, then to the lower ID.
pub(super) fn nearest(
    origin: Rect,
    direction: Direction,
    candidates: &BTreeMap<WindowId, Rect>,
    skip: Option<WindowId>,
) -> Option<WindowId> {
    let mut best: Option<((i64, i64), WindowId)> = None;
    for (id, rect) in candidates {
        if Some(*id) == skip {
            continue;
        }
        let Some(score) = score(origin, *rect, direction) else {
            continue;
        };
        if best.is_none_or(|(lowest, _)| score < lowest) {
            best = Some((score, *id));
        }
    }
    best.map(|(_, id)| id)
}

/// The edge distance and the offset across the direction, or `None` for a rectangle
/// that is not a candidate.
fn score(origin: Rect, rect: Rect, direction: Direction) -> Option<(i64, i64)> {
    let along = direction.orientation();
    let across = match along {
        Orientation::Horizontal => Orientation::Vertical,
        Orientation::Vertical => Orientation::Horizontal,
    };
    let (from, to) = (Span::of(origin, along), Span::of(rect, along));
    let (from_across, to_across) = (Span::of(origin, across), Span::of(rect, across));
    let (ahead, distance) = if direction.is_forward() {
        (to.middle() > from.middle(), to.start - from.end)
    } else {
        (to.middle() < from.middle(), from.start - to.end)
    };
    let overlap = from_across.end.min(to_across.end) - from_across.start.max(to_across.start);
    if !ahead || overlap <= 0 {
        return None;
    }
    Some((
        distance.max(0),
        (to_across.middle() - from_across.middle()).abs(),
    ))
}

/// The extent of a rectangle along one axis.
struct Span {
    start: i64,
    end: i64,
}

impl Span {
    fn of(rect: Rect, orientation: Orientation) -> Self {
        let (start, end) = rect.span(orientation);
        Self {
            start: i64::from(start),
            end: i64::from(end),
        }
    }

    /// Twice the center, to stay in whole numbers.
    const fn middle(&self) -> i64 {
        self.start + self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(list: &[(u32, Rect)]) -> BTreeMap<WindowId, Rect> {
        list.iter()
            .map(|(id, rect)| (WindowId(*id), *rect))
            .collect()
    }

    #[test]
    fn picks_the_adjacent_window() {
        // 1 | 2 over 3
        let frames = frames(&[
            (1, Rect::new(0, 0, 500, 600)),
            (2, Rect::new(500, 0, 500, 300)),
            (3, Rect::new(500, 300, 500, 300)),
        ]);
        let go = |from: u32, direction| {
            nearest(
                frames[&WindowId(from)],
                direction,
                &frames,
                Some(WindowId(from)),
            )
            .map(|id| id.0)
        };
        assert_eq!(go(1, Direction::Right), Some(2));
        assert_eq!(go(2, Direction::Down), Some(3));
        assert_eq!(go(3, Direction::Up), Some(2));
        assert_eq!(go(3, Direction::Left), Some(1));
        assert_eq!(go(1, Direction::Left), None);
        assert_eq!(go(2, Direction::Right), None);
    }

    #[test]
    fn prefers_the_closest_edge_then_the_best_aligned() {
        let origin = Rect::new(0, 200, 100, 100);
        let frames = frames(&[
            (1, Rect::new(300, 200, 100, 100)),
            (2, Rect::new(150, 250, 100, 300)),
            (3, Rect::new(150, 0, 100, 250)),
            (4, Rect::new(150, 500, 100, 100)),
        ]);
        // 2 and 3 are equally close; 3 is better aligned. 4 does not overlap vertically.
        assert_eq!(
            nearest(origin, Direction::Right, &frames, None),
            Some(WindowId(3))
        );
    }
}
