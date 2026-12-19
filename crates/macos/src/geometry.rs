//! Conversions between the coordinate systems of macOS and the model.
//!
//! Accessibility uses global coordinates with the origin at the top-left corner of the
//! primary screen and y growing downwards. `NSScreen` uses the bottom-left corner of
//! the primary screen with y growing upwards. The model works in whole points in the
//! Accessibility space.

use micwm_core::Rect;

/// A rectangle in floating-point points, in whichever space the caller says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatRect {
    /// Left edge.
    pub x: f64,
    /// Top edge in Accessibility space; bottom edge in `NSScreen` space.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// Rounds a coordinate to the nearest whole point, saturating at the `i32` range.
/// NaN becomes 0.
#[must_use]
pub fn round_point(value: f64) -> i32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "float to int `as` saturates and maps NaN to 0, which is the intent"
    )]
    let rounded = value.round() as i32;
    rounded
}

/// Rounds a rectangle that is already in Accessibility space. The edges are rounded,
/// not the size, so adjacent rectangles stay adjacent.
#[must_use]
pub fn round_rect(rect: FloatRect) -> Rect {
    let left = round_point(rect.x);
    let top = round_point(rect.y);
    let right = round_point(rect.x + rect.w);
    let bottom = round_point(rect.y + rect.h);
    Rect::new(
        left,
        top,
        right.saturating_sub(left).max(0),
        bottom.saturating_sub(top).max(0),
    )
}

/// Converts a rectangle from `NSScreen` space to Accessibility space.
///
/// `primary_height` is the height of the frame of the primary screen (the first entry
/// of `NSScreen.screens`), whose bottom-left corner is the `NSScreen` origin and whose
/// top-left corner is the Accessibility origin.
#[must_use]
pub fn cocoa_to_ax(rect: FloatRect, primary_height: f64) -> Rect {
    round_rect(FloatRect {
        x: rect.x,
        y: primary_height - (rect.y + rect.h),
        w: rect.w,
        h: rect.h,
    })
}

/// Converts a rectangle from Accessibility space to `NSScreen` space, for a window on
/// any screen: both spaces are global and differ only in where y starts and which way
/// it grows.
///
/// `primary_height` is as in [`cocoa_to_ax`].
#[must_use]
pub fn ax_to_cocoa(rect: FloatRect, primary_height: f64) -> FloatRect {
    FloatRect {
        y: primary_height - (rect.y + rect.h),
        ..rect
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> FloatRect {
        FloatRect { x, y, w, h }
    }

    #[test]
    fn visible_frame_of_a_primary_screen_loses_the_menu_bar_and_the_dock() {
        // 1512x982 screen, 32 pt menu bar at the top, 70 pt Dock at the bottom.
        let visible = rect(0.0, 70.0, 1512.0, 880.0);
        assert_eq!(cocoa_to_ax(visible, 982.0), Rect::new(0, 32, 1512, 880));
    }

    #[test]
    fn a_dock_on_the_left_moves_the_left_edge_only() {
        let visible = rect(64.0, 0.0, 1448.0, 950.0);
        assert_eq!(cocoa_to_ax(visible, 982.0), Rect::new(64, 32, 1448, 950));
    }

    #[test]
    fn a_screen_above_the_primary_has_a_negative_top() {
        // A 1920x1080 screen sitting on top of a 982 pt high primary screen.
        let frame = rect(-200.0, 982.0, 1920.0, 1080.0);
        assert_eq!(
            cocoa_to_ax(frame, 982.0),
            Rect::new(-200, -1080, 1920, 1080)
        );
    }

    #[test]
    fn a_screen_left_of_and_above_the_primary_one_has_negative_coordinates() {
        // Primary 1440x900. A 1920x1080 screen to its left, bottoms aligned: in
        // NSScreen space it starts at (-1920, 0).
        let frame = rect(-1920.0, 0.0, 1920.0, 1080.0);
        assert_eq!(
            cocoa_to_ax(frame, 900.0),
            Rect::new(-1920, -180, 1920, 1080)
        );
    }

    #[test]
    fn a_screen_below_the_primary_starts_at_its_bottom() {
        let frame = rect(0.0, -1080.0, 1920.0, 1080.0);
        assert_eq!(cocoa_to_ax(frame, 982.0), Rect::new(0, 982, 1920, 1080));
    }

    #[test]
    fn rounding_keeps_edges_shared() {
        let left = round_rect(rect(0.0, 0.0, 100.5, 50.0));
        let right = round_rect(rect(100.5, 0.0, 99.5, 50.0));
        assert_eq!(left.right(), right.x);
        assert_eq!(right.right(), 200);
    }

    #[test]
    fn odd_values_do_not_panic() {
        assert_eq!(round_point(f64::NAN), 0);
        assert_eq!(round_point(f64::INFINITY), i32::MAX);
        assert_eq!(round_point(f64::NEG_INFINITY), i32::MIN);
        assert_eq!(round_point(-0.4), 0);
        assert_eq!(round_point(2.5), 3);
        let negative = round_rect(rect(10.0, 10.0, -5.0, -5.0));
        assert_eq!((negative.w, negative.h), (0, 0));
        let huge = round_rect(rect(-1e12, -1e12, 3e12, 3e12));
        assert!(huge.w >= 0 && huge.h >= 0);
    }

    proptest! {
        #[test]
        fn whole_rects_survive_the_flip(
            x in -5000i32..5000, y in -5000i32..5000,
            w in 0i32..5000, h in 0i32..5000, primary in 1i32..3000,
        ) {
            let cocoa = rect(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
            let ax = cocoa_to_ax(cocoa, f64::from(primary));
            prop_assert_eq!(ax, Rect::new(x, primary - (y + h), w, h));
            // Flipping is its own inverse.
            let back = cocoa_to_ax(
                rect(f64::from(ax.x), f64::from(ax.y), f64::from(ax.w), f64::from(ax.h)),
                f64::from(primary),
            );
            prop_assert_eq!(back, Rect::new(x, y, w, h));
        }

        #[test]
        fn a_rect_taken_to_cocoa_comes_back(
            x in -5000i32..5000, y in -5000i32..5000,
            w in 0i32..5000, h in 0i32..5000, primary in 1i32..3000,
        ) {
            let ax = rect(f64::from(x), f64::from(y), f64::from(w), f64::from(h));
            let cocoa = ax_to_cocoa(ax, f64::from(primary));
            prop_assert_eq!((cocoa.x, cocoa.w, cocoa.h), (ax.x, ax.w, ax.h));
            prop_assert_eq!(cocoa_to_ax(cocoa, f64::from(primary)), Rect::new(x, y, w, h));
        }

        #[test]
        fn rounding_never_yields_a_negative_size(
            x in -1e7f64..1e7, y in -1e7f64..1e7, w in -1e7f64..1e7, h in -1e7f64..1e7,
        ) {
            let rounded = round_rect(rect(x, y, w, h));
            prop_assert!(rounded.w >= 0 && rounded.h >= 0);
        }
    }
}
