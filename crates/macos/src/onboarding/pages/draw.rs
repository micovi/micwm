//! Drawing shared by the pages: headings, cards, small glyphs, and fitting text.

use crate::ffi::onboarding::{Align, Font, Painter, Role, text_size, wrapped_height};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::rect;
use crate::onboarding::style;

/// The phase of a looping illustration after `seconds`: at 0 for 0.8 s, rising over
/// 0.7 s, at 1 for 1.5 s, falling over 0.7 s.
#[must_use]
pub fn loop_phase(seconds: f64) -> f64 {
    const REST: f64 = 0.8;
    const RISE: f64 = 0.7;
    const HOLD: f64 = 1.5;
    const FALL: f64 = 0.7;
    let t = seconds.rem_euclid(REST + RISE + HOLD + FALL);
    if t < REST {
        0.0
    } else if t < REST + RISE {
        (t - REST) / RISE
    } else if t < REST + RISE + HOLD {
        1.0
    } else {
        1.0 - (t - REST - RISE - HOLD) / FALL
    }
}

/// The text, cut and ended with "…" when `measure` says it is wider than `max`.
#[must_use]
pub fn ellipsize(text: &str, max: f64, measure: impl Fn(&str) -> f64) -> String {
    if measure(text) <= max {
        return text.to_owned();
    }
    let mut ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    while let Some(end) = ends.pop() {
        let cut = format!("{}…", text[..end].trim_end());
        if measure(&cut) <= max {
            return cut;
        }
    }
    "…".to_owned()
}

/// The height of one line of a font.
pub fn line_height(font: Font) -> f64 {
    text_size("Ag", font).1
}

/// The title centered at `top` and the body wrapped under it at `wrap` points.
pub fn heading(p: &Painter, top: f64, title: &str, body: Option<(&str, f64)>) {
    let center = style::WIDTH / 2.0;
    p.text(
        title,
        (center, top),
        (style::TITLE, Role::Label),
        Align::Center,
    );
    let Some((body, wrap)) = body else {
        return;
    };
    let y = top + line_height(style::TITLE) + style::TITLE_GAP;
    let height = wrapped_height(body, wrap, style::BODY);
    let frame = rect(center - wrap / 2.0, y, wrap, height);
    p.text_in(body, frame, style::BODY, Role::Secondary);
}

/// A card's surface and border.
pub fn card(p: &Painter, frame: Box2) {
    p.fill(frame, style::CARD_RADIUS, Role::Card);
    p.stroke(frame, style::CARD_RADIUS, Role::Separator, 1.0);
}

/// A small window outline with a title bar, as in the permission and config art.
pub fn window_glyph(p: &Painter, frame: Box2) {
    const RADIUS: f64 = 10.0;
    const TITLE_BAR: f64 = 20.0;
    p.fill(frame, RADIUS, Role::Card);
    p.clipped(frame, RADIUS, || {
        p.fill(
            rect(frame.x, frame.y, frame.w, TITLE_BAR),
            0.0,
            Role::Raised,
        );
    });
    let bar = frame.y + TITLE_BAR;
    p.line(
        &[(frame.x, bar), (frame.x + frame.w, bar)],
        1.0,
        Role::Separator,
    );
    for i in 0..3 {
        let x = frame.x + 13.0 + f64::from(i) * 11.0;
        p.circle((x, frame.y + TITLE_BAR / 2.0), 3.0, Role::Secondary);
    }
    p.stroke(frame, RADIUS, Role::Label, 2.5);
}

/// A ring with a turning arc, `seconds` into its turn.
pub fn spinner(p: &Painter, center: (f64, f64), seconds: f64) {
    p.arc(center, 10.0, (0.0, 360.0), (2.5, Role::Quaternary));
    let start = (seconds * 360.0).rem_euclid(360.0);
    p.arc(center, 10.0, (start, start + 100.0), (2.5, Role::Secondary));
}

/// A white check on a green disc.
pub fn check(p: &Painter, center: (f64, f64), radius: f64) {
    p.circle(center, radius, Role::Green);
    let (x, y) = center;
    let s = radius / 10.0;
    let mark = [
        (x - 4.5 * s, y + 0.5 * s),
        (x - 1.2 * s, y + 3.8 * s),
        (x + 4.8 * s, y - 3.5 * s),
    ];
    p.line(&mark, 2.2 * s, Role::White);
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn the_loop_rests_rises_holds_and_falls() {
        assert!(loop_phase(0.0).abs() < 1e-9);
        assert!(loop_phase(0.79).abs() < 1e-9);
        assert!((loop_phase(1.15) - 0.5).abs() < 1e-9);
        assert!((loop_phase(2.0) - 1.0).abs() < 1e-9);
        assert!((loop_phase(3.35) - 0.5).abs() < 1e-9);
        assert!(loop_phase(3.7).abs() < 1e-9);
        assert!((loop_phase(3.7 + 1.15) - 0.5).abs() < 1e-9);
    }

    proptest! {
        #[test]
        fn the_loop_stays_between_zero_and_one(seconds in 0.0f64..1.0e6) {
            let phase = loop_phase(seconds);
            prop_assert!((0.0..=1.0).contains(&phase), "{seconds}: {phase}");
        }

        #[test]
        fn ellipsized_text_fits_or_is_unchanged(text in "\\PC{0,40}", max in 0.0f64..50.0) {
            let width = |s: &str| f64::from(u32::try_from(s.chars().count()).unwrap_or(0));
            let cut = ellipsize(&text, max, width);
            if width(&text) <= max {
                prop_assert_eq!(cut, text);
            } else {
                prop_assert!(cut.ends_with('…'));
                prop_assert!(width(&cut) <= max || cut == "…");
            }
        }
    }

    #[test]
    fn a_long_text_is_cut_at_the_width() {
        let width = |s: &str| f64::from(u32::try_from(s.chars().count()).unwrap_or(0));
        assert_eq!(ellipsize("Permission denied", 8.0, width), "Permiss…");
        assert_eq!(ellipsize("short", 8.0, width), "short");
    }
}
