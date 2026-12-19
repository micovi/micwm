//! Drawing shared by the pages: headings, cards, small glyphs, and fitting text.

use crate::ffi::onboarding::{Align, Font, Painter, Role, Scene, text_size, wrapped_height};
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

/// A title's parts: plain text, and the words between `*` marks, which are emphasized.
#[must_use]
pub fn title_runs(title: &str) -> Vec<(&str, bool)> {
    title
        .split('*')
        .enumerate()
        .filter(|(_, run)| !run.is_empty())
        .map(|(i, run)| (run, i % 2 == 1))
        .collect()
}

/// The font of a title's run.
const fn title_font(em: bool) -> Font {
    if em { style::TITLE_EM } else { style::TITLE }
}

/// Draws a title's runs from `left` at `top`, sharing one baseline.
fn draw_runs(p: &Painter, top: f64, left: f64, runs: &[(&str, bool)]) {
    let base = line_height(style::TITLE);
    let mut x = left;
    for (run, em) in runs {
        let (ink, role) = (
            title_font(*em),
            if *em { Role::Accent } else { Role::Label },
        );
        // Text draws from its line's top; drop the shorter line onto the same baseline.
        let y = top + (base - line_height(ink)) * if *em { 0.75 } else { 0.0 };
        x += p.text(run, (x, y), (ink, role), Align::Left);
    }
}

/// The title centered on `center` at `top`: plain runs in the title font, emphasized
/// runs in the serif italic and the accent color, sharing one baseline.
pub fn title(p: &Painter, top: f64, center: f64, title: &str) {
    let runs = title_runs(title);
    let total: f64 = runs
        .iter()
        .map(|(run, em)| text_size(run, title_font(*em)).0)
        .sum();
    draw_runs(p, top, center - total / 2.0, &runs);
}

/// The title as [`title`] draws it, starting at `left`.
pub fn title_left(p: &Painter, top: f64, left: f64, title: &str) {
    draw_runs(p, top, left, &title_runs(title));
}

/// The title centered at `top` and the body wrapped under it at `wrap` points.
pub fn heading(p: &Painter, top: f64, text: &str, body: Option<(&str, f64)>) {
    let center = style::WIDTH / 2.0;
    title(p, top, center, text);
    let Some((body, wrap)) = body else {
        return;
    };
    let y = top + line_height(style::TITLE) + style::TITLE_GAP;
    let height = wrapped_height(body, wrap, style::BODY);
    let frame = rect(center - wrap / 2.0, y, wrap, height);
    p.text_in(body, frame, style::BODY, Role::Secondary);
}

/// A scene across the top of the page, `height` tall, with a thin ink line under it.
pub fn scene(p: &Painter, which: Scene, height: f64) {
    p.scene(which, rect(0.0, 0.0, style::WIDTH, height));
    p.fill(rect(0.0, height - 2.0, style::WIDTH, 2.0), 0.0, Role::Label);
}

/// Text on a scene, with the landing page's soft dark shadow under it.
pub fn scene_text(p: &Painter, text: &str, at: (f64, f64), font: Font, align: Align) {
    let (x, y) = at;
    p.set_alpha(0.35);
    p.text(text, (x, y + 2.0), (font, Role::Night), align);
    p.set_alpha(1.0);
    p.text(text, (x, y), (font, Role::White), align);
}

/// A card's surface and border.
pub fn card(p: &Painter, frame: Box2) {
    p.fill(frame, style::CARD_RADIUS, Role::Card);
    p.stroke(frame, style::CARD_RADIUS, Role::Separator, 1.0);
}

/// A soft block shadow under a shape on a scene.
pub fn drop_shadow(p: &Painter, frame: Box2, radius: f64) {
    p.set_alpha(0.28);
    p.fill(
        rect(frame.x + 4.0, frame.y + 7.0, frame.w, frame.h),
        radius,
        Role::Night,
    );
    p.set_alpha(1.0);
}

/// The height of a window's title bar in the pictures.
pub const TITLE_BAR: f64 = 20.0;

/// A window as on the landing page: a light title bar with the three colored dots, and
/// `body` filling the rest.
pub fn window_glyph(p: &Painter, frame: Box2, body: Role) {
    const RADIUS: f64 = 9.0;
    p.fill(frame, RADIUS, body);
    p.clipped(frame, RADIUS, || {
        let bar = rect(frame.x, frame.y, frame.w, TITLE_BAR.min(frame.h));
        p.fill(bar, 0.0, Role::Raised);
        if frame.w > 44.0 {
            let dots = [Role::Tomato, Role::Amber, Role::Leaf];
            for (i, role) in dots.into_iter().enumerate() {
                let x = frame.x + 11.0 + f64::from(u8::try_from(i).unwrap_or(0)) * 9.0;
                p.circle((x, frame.y + TITLE_BAR / 2.0), 3.0, role);
            }
        }
    });
}

/// The landing page's four-pointed pixel sparkle, `size` points across, at `center`.
pub fn sparkle(p: &Painter, center: (f64, f64), size: f64, role: Role) {
    const ROWS: [&str; 5] = ["..#..", ".###.", "#####", ".###.", "..#.."];
    let cell = (size / 5.0).round().max(1.0);
    let origin = (
        (center.0 - cell * 2.5).round(),
        (center.1 - cell * 2.5).round(),
    );
    p.pixels(origin, cell, &ROWS, |c| (c == '#').then_some(role));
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
    fn title_runs_split_at_the_marks() {
        assert_eq!(
            title_runs("Make it *yours*"),
            vec![("Make it ", false), ("yours", true)]
        );
        assert_eq!(title_runs("Plain"), vec![("Plain", false)]);
        assert_eq!(
            title_runs("*A* b *c*"),
            vec![("A", true), (" b ", false), ("c", true)]
        );
    }

    #[test]
    fn a_long_text_is_cut_at_the_width() {
        let width = |s: &str| f64::from(u32::try_from(s.chars().count()).unwrap_or(0));
        assert_eq!(ellipsize("Permission denied", 8.0, width), "Permiss…");
        assert_eq!(ellipsize("short", 8.0, width), "short");
    }
}
