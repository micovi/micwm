//! Monitors: identity, and the geometry that decides where things go.

use std::fmt;

use crate::geometry::{Direction, Orientation, Rect, Size};

/// The stable identity of a display: its UUID as text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonitorId(pub String);

impl fmt::Display for MonitorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One connected display, in Accessibility coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// The identity.
    pub id: MonitorId,
    /// The name macOS shows for it.
    pub name: String,
    /// The whole display.
    pub frame: Rect,
    /// The display without menu bar and Dock; layouts fill this.
    pub usable: Rect,
    /// Whether this is the primary display. With none marked, the first one counts.
    pub primary: bool,
}

impl MonitorInfo {
    /// A primary monitor whose frame is its usable area, for tests and examples.
    #[must_use]
    pub fn primary(usable: Rect) -> Self {
        Self {
            id: MonitorId("primary".to_owned()),
            name: "primary".to_owned(),
            frame: usable,
            usable,
            primary: true,
        }
    }
}

impl AsRef<Self> for MonitorInfo {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// The index of the primary monitor: the one marked, else the first. 0 for an empty
/// list.
#[must_use]
pub fn primary<M: AsRef<MonitorInfo>>(monitors: &[M]) -> usize {
    monitors
        .iter()
        .position(|m| m.as_ref().primary)
        .unwrap_or(0)
}

fn overlap(a: Rect, b: Rect) -> i64 {
    let w = a.right().min(b.right()).saturating_sub(a.x.max(b.x)).max(0);
    let h = a
        .bottom()
        .min(b.bottom())
        .saturating_sub(a.y.max(b.y))
        .max(0);
    i64::from(w) * i64::from(h)
}

/// The index of the monitor that holds the center of a rectangle, `None` when the
/// center is on no monitor.
#[must_use]
pub fn holding_center<M: AsRef<MonitorInfo>>(monitors: &[M], rect: Rect) -> Option<usize> {
    let center = Rect::new(
        rect.x.saturating_add(rect.w / 2),
        rect.y.saturating_add(rect.h / 2),
        1,
        1,
    );
    monitors
        .iter()
        .position(|m| m.as_ref().frame.intersects(center))
}

/// The index of the monitor a rectangle is on: the one holding its center, else the
/// one sharing the largest area with it, else the primary one.
#[must_use]
pub fn containing<M: AsRef<MonitorInfo>>(monitors: &[M], rect: Rect) -> usize {
    if let Some(index) = holding_center(monitors, rect) {
        return index;
    }
    let mut best = (0, primary(monitors));
    for (index, monitor) in monitors.iter().enumerate() {
        let shared = overlap(monitor.as_ref().frame, rect);
        if shared > best.0 {
            best = (shared, index);
        }
    }
    best.1
}

/// The monitor on one side of another: it must lie wholly beyond that edge and share
/// some span of it. The nearest wins, then the one sharing the largest span.
#[must_use]
pub fn neighbor<M: AsRef<MonitorInfo>>(
    monitors: &[M],
    from: usize,
    direction: Direction,
) -> Option<usize> {
    let origin = monitors.get(from)?.as_ref().frame;
    let along = direction.orientation();
    let across = match along {
        Orientation::Horizontal => Orientation::Vertical,
        Orientation::Vertical => Orientation::Horizontal,
    };
    let (start, end) = origin.span(along);
    let (across_start, across_end) = origin.span(across);
    let mut best: Option<((i32, i32), usize)> = None;
    for (index, monitor) in monitors.iter().enumerate() {
        if index == from {
            continue;
        }
        let frame = monitor.as_ref().frame;
        let (other_start, other_end) = frame.span(along);
        let distance = if direction.is_forward() {
            other_start.saturating_sub(end)
        } else {
            start.saturating_sub(other_end)
        };
        let (other_across_start, other_across_end) = frame.span(across);
        let shared = across_end
            .min(other_across_end)
            .saturating_sub(across_start.max(other_across_start));
        if distance < 0 || shared <= 0 {
            continue;
        }
        // Smaller distance first, then larger shared span.
        let score = (distance, shared.saturating_neg());
        if best.is_none_or(|(lowest, _)| score < lowest) {
            best = Some((score, index));
        }
    }
    best.map(|(_, index)| index)
}

/// The indexes of the monitors from left to right, then top to bottom.
#[must_use]
pub fn ordered<M: AsRef<MonitorInfo>>(monitors: &[M]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..monitors.len()).collect();
    order.sort_by_key(|index| {
        let frame = monitors[*index].as_ref().frame;
        (frame.x, frame.y)
    });
    order
}

/// Where a window of `size` is parked for the monitor at `index`: one point of it on
/// screen and the rest where no display is. `None` when the list has no such monitor.
///
/// 1. The bottom-right corner of the monitor's usable area, the window extending right
///    and down, when that meets no other monitor.
/// 2. Else the bottom-left corner, the window extending left and down, under the same
///    test.
/// 3. Else the bottom-right corner of the frame of the monitor with the greatest right
///    edge, then the greatest bottom edge. Nothing lies beyond that corner.
#[must_use]
pub fn park_frame<M: AsRef<MonitorInfo>>(monitors: &[M], index: usize, size: Size) -> Option<Rect> {
    let monitor = monitors.get(index)?.as_ref();
    let usable = monitor.usable;
    let free = |rect: Rect| {
        monitors
            .iter()
            .enumerate()
            .all(|(other, m)| other == index || !m.as_ref().frame.intersects(rect))
    };
    let y = usable.bottom().saturating_sub(1);
    let right = Rect::new(usable.right().saturating_sub(1), y, size.w, size.h);
    if free(right) {
        return Some(right);
    }
    let left = Rect::new(
        usable.x.saturating_add(1).saturating_sub(size.w),
        y,
        size.w,
        size.h,
    );
    if free(left) {
        return Some(left);
    }
    let mut outer = monitor.frame;
    for other in monitors {
        let frame = other.as_ref().frame;
        if (frame.right(), frame.bottom()) > (outer.right(), outer.bottom()) {
            outer = frame;
        }
    }
    Some(Rect::new(
        outer.right().saturating_sub(1),
        outer.bottom().saturating_sub(1),
        size.w,
        size.h,
    ))
}

#[cfg(test)]
mod tests;
