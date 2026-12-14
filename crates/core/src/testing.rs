//! Helpers shared by the tests of this crate.

use std::collections::BTreeMap;

use crate::geometry::Rect;
use crate::ids::{Pid, WindowId};
use crate::window::{WindowInfo, WindowKind};

/// A window description for tests.
pub fn info(id: u32, app: &str, kind: WindowKind) -> WindowInfo {
    WindowInfo {
        id: WindowId(id),
        pid: Pid(1000 + i32::try_from(id).unwrap()),
        app_id: app.to_owned(),
        title: format!("title {id}"),
        frame: Rect::new(100, 100, 400, 300),
        kind,
    }
}

/// Checks the layout invariants: frames lie inside the available rectangle (less the
/// outer gap), do not overlap, and cover it up to the gaps.
pub fn check_tiling(
    frames: &BTreeMap<WindowId, Rect>,
    available: Rect,
    gaps: u32,
) -> Result<(), String> {
    if frames.is_empty() {
        return Ok(());
    }
    let gap = i32::try_from(gaps).unwrap();
    let inner = available.inset(gap);
    let list: Vec<(WindowId, Rect)> = frames.iter().map(|(id, rect)| (*id, *rect)).collect();
    let mut positive = true;
    for (id, rect) in &list {
        if rect.w < 0 || rect.h < 0 {
            return Err(format!("{id} has a negative size: {rect}"));
        }
        if !inner.contains(*rect) {
            return Err(format!("{id} at {rect} is outside {inner}"));
        }
        positive = positive && rect.w > 0 && rect.h > 0;
    }
    for (i, (a, rect_a)) in list.iter().enumerate() {
        for (b, rect_b) in &list[i + 1..] {
            if grown(*rect_a, gap).intersects(grown(*rect_b, gap)) {
                return Err(format!(
                    "{a} at {rect_a} and {b} at {rect_b} are closer than the gap"
                ));
            }
        }
    }
    // A split shorter than the gap collapses its children to nothing; the exact cover
    // only holds when that did not happen.
    if gaps == 0 || positive {
        let covered: i64 = list.iter().map(|(_, rect)| grown(*rect, gap).area()).sum();
        let expected = grown(inner, gap).area();
        if covered != expected {
            return Err(format!("frames cover {covered} of {expected}"));
        }
    }
    Ok(())
}

/// A rectangle extended right and down by the gap. Frames that tile with gaps tile
/// exactly once grown this way.
fn grown(rect: Rect, gap: i32) -> Rect {
    if rect.w == 0 || rect.h == 0 {
        return rect;
    }
    Rect::new(rect.x, rect.y, rect.w + gap, rect.h + gap)
}
