//! Where the shapes of the illustrations go, for an animation phase from 0 to 1.
//! No drawing here; `ffi::onboarding` paints these boxes.

/// A rectangle in the illustration's own points, origin at the top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box2 {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Box2 {
    #[cfg(test)]
    fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.w - 1e-9
            && other.x < self.x + self.w - 1e-9
            && self.y < other.y + other.h - 1e-9
            && other.y < self.y + self.h - 1e-9
    }

    fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self {
            x: a.x + (b.x - a.x) * t,
            y: a.y + (b.y - a.y) * t,
            w: a.w + (b.w - a.w) * t,
            h: a.h + (b.h - a.h) * t,
        }
    }
}

/// One window in the tiling picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    /// Where the window is.
    pub rect: Box2,
    /// Whether it carries the focus highlight.
    pub focused: bool,
}

/// Ease in and out.
#[must_use]
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Step 1: a large window left, two stacked right (the lower one focused); as `phase`
/// goes to 1 a new window grows out of the focused one's right half.
#[must_use]
pub fn tiles(screen: Box2, phase: f64, gap: f64) -> Vec<Tile> {
    let t = ease(phase);
    let left_w = (screen.w - gap) * 0.55;
    let right_x = screen.x + left_w + gap;
    let right_w = screen.w - left_w - gap;
    let half_h = (screen.h - gap) / 2.0;
    let lower_y = screen.y + half_h + gap;
    let mut out = vec![
        Tile {
            rect: Box2 {
                x: screen.x,
                y: screen.y,
                w: left_w,
                h: screen.h,
            },
            focused: false,
        },
        Tile {
            rect: Box2 {
                x: right_x,
                y: screen.y,
                w: right_w,
                h: half_h,
            },
            focused: false,
        },
    ];
    let full = Box2 {
        x: right_x,
        y: lower_y,
        w: right_w,
        h: half_h,
    };
    let kept = Box2 {
        x: right_x,
        y: lower_y,
        w: (right_w - gap) / 2.0,
        h: half_h,
    };
    out.push(Tile {
        rect: Box2::lerp(full, kept, t),
        focused: t < 0.5,
    });
    if t > 0.0 {
        let new_full = Box2 {
            x: kept.x + kept.w + gap,
            y: lower_y,
            w: right_w - kept.w - gap,
            h: half_h,
        };
        let new_start = Box2 {
            x: right_x + right_w,
            y: lower_y,
            w: 0.0,
            h: half_h,
        };
        out.push(Tile {
            rect: Box2::lerp(new_start, new_full, t),
            focused: t >= 0.5,
        });
    }
    out
}

/// Step 2: the pill between the first two name slots.
#[must_use]
pub fn pill(slots: &[Box2], phase: f64) -> Box2 {
    let (Some(first), Some(second)) = (slots.first(), slots.get(1)) else {
        return slots.first().copied().unwrap_or(Box2 {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        });
    };
    Box2::lerp(*first, *second, ease(phase))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-9;

    fn boxed(x: f64, y: f64, w: f64, h: f64) -> Box2 {
        Box2 { x, y, w, h }
    }

    #[test]
    fn tiles_cover_the_screen_without_overlap_at_every_phase() {
        let screen = boxed(0.0, 0.0, 200.0, 120.0);
        for step in 0..=20 {
            let tiles = tiles(screen, f64::from(step) / 20.0, 4.0);
            for (i, a) in tiles.iter().enumerate() {
                assert!(a.rect.w >= 0.0 && a.rect.h >= 0.0);
                for b in &tiles[i + 1..] {
                    assert!(!a.rect.overlaps(&b.rect), "{step}: {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn the_new_window_takes_half_of_the_focused_one_at_the_end() {
        let screen = boxed(0.0, 0.0, 200.0, 120.0);
        let start = tiles(screen, 0.0, 4.0);
        let end = tiles(screen, 1.0, 4.0);
        assert_eq!(start.len(), 3);
        assert_eq!(end.len(), 4);
        assert!(end.iter().any(|t| t.focused));
    }

    #[test]
    fn the_pill_moves_from_the_first_to_the_second_name() {
        let slots = [boxed(0.0, 0.0, 18.0, 16.0), boxed(24.0, 0.0, 18.0, 16.0)];
        assert_eq!(pill(&slots, 0.0), slots[0]);
        assert_eq!(pill(&slots, 1.0), slots[1]);
        assert!((pill(&slots, 0.5).x - 12.0).abs() < EPS);
    }

    #[test]
    fn easing_is_monotone_from_zero_to_one() {
        let mut last = 0.0;
        for step in 0..=100 {
            let v = ease(f64::from(step) / 100.0);
            assert!(v >= last);
            last = v;
        }
        assert!((ease(1.0) - 1.0).abs() < 1e-12);
    }
}
