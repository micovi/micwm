//! How a placed strip is drawn.

use std::path::PathBuf;

use crate::ffi::border::Paint;
use crate::ffi::onboarding::{Align, Family, Font, Painter, Role, Weight};
use crate::hud::layout::{HEIGHT, NAME_CHAR, Placed, PlacedPill};
use crate::hud::{Pill, PillApp, Strip};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::draw::line_height;
use crate::onboarding::pages::rect;

/// The corner radius of the strip.
pub const RADIUS: f64 = 20.0;
/// The corner radius of a pill.
const PILL_RADIUS: f64 = 12.0;
/// How much of what is behind the strip its paper hides.
const PAPER_ALPHA: f64 = 0.8;
/// The opacity of the icons of a workspace that is not on screen.
const DIMMED: f64 = 0.7;
/// The height of the count on an icon, and its width for one digit.
const BADGE: f64 = 13.0;
/// The radius of the dot under the focused app.
const DOT: f64 = 2.0;
/// Between an icon and the dot under it.
const DOT_GAP: f64 = 3.0;
/// The height of the chip under the number of apps of a compact pill.
const COUNT_H: f64 = 18.0;
/// How far that chip reaches past the number on each side.
const COUNT_PAD: f64 = 4.0;
/// The corner radius of a `+N` chip.
const CHIP_RADIUS: f64 = 7.0;

/// A name and a count: every character advances by `layout::NAME_CHAR`.
const NAME: Font = Font {
    size: 14.0,
    weight: Weight::Semibold,
    family: Family::Mono,
    tracking: 0.0,
};
/// The text of a `+N` chip.
const CHIP: Font = Font {
    size: 11.0,
    weight: Weight::Medium,
    family: Family::Sans,
    tracking: 0.0,
};
/// The count on an icon.
const BADGE_FONT: Font = Font {
    size: 9.0,
    weight: Weight::Bold,
    family: Family::Sans,
    tracking: 0.0,
};

/// The letter drawn for an app without an icon: the first character after the last
/// dot of its bundle ID, in upper case, and `?` when there is none.
#[must_use]
pub fn letter(app_id: &str) -> String {
    let last = match app_id.rsplit_once('.') {
        Some((_, last)) => last,
        None => app_id,
    };
    match last.chars().next() {
        Some(first) => first.to_uppercase().collect(),
        None => "?".to_owned(),
    }
}

/// The count drawn on the icon of an app with `windows` windows: nothing for one
/// window, `9+` above nine.
#[must_use]
pub fn badge(windows: usize) -> Option<String> {
    match windows {
        0 | 1 => None,
        2..=9 => Some(windows.to_string()),
        _ => Some("9+".to_owned()),
    }
}

/// The colours of a pill: the visible workspace is drawn on the strip's accent colour.
#[derive(Debug, Clone, Copy)]
struct Ink {
    /// The name.
    name: Role,
    /// Counts, `+N` and the dot under the focused app.
    detail: Role,
    /// The opacity of the icons.
    icons: f64,
    /// Whether the pill is filled with the accent colour.
    on_accent: bool,
}

const fn ink(visible: bool) -> Ink {
    if visible {
        Ink {
            name: Role::White,
            detail: Role::White,
            icons: 1.0,
            on_accent: true,
        }
    } else {
        Ink {
            name: Role::Secondary,
            detail: Role::Tertiary,
            icons: DIMMED,
            on_accent: false,
        }
    }
}

/// Draws one line of text with its left edge at `at.0` and its middle on `at.1`.
fn text_at(p: &Painter, text: &str, at: (f64, f64), ink: (Font, Role)) {
    let top = at.1 - line_height(ink.0) / 2.0;
    p.text(text, (at.0, top), ink, Align::Left);
}

/// Draws `+N` in the middle of `chip`.
fn more(p: &Painter, chip: Box2, hidden: usize, role: Role) {
    let top = chip.y + (chip.h - line_height(CHIP)) / 2.0;
    let middle = chip.x + chip.w / 2.0;
    p.text(
        &format!("+{hidden}"),
        (middle, top),
        (CHIP, role),
        Align::Center,
    );
}

/// Draws the number of windows on the top right corner of `icon`.
fn count_badge(p: &Painter, icon: Box2, text: &str) {
    let width = if text.chars().count() > 1 {
        BADGE + 5.0
    } else {
        BADGE
    };
    let frame = rect(icon.x + icon.w - width + 4.0, icon.y - 4.0, width, BADGE);
    p.fill(frame, BADGE / 2.0, Role::Label);
    let top = frame.y + (BADGE - line_height(BADGE_FONT)) / 2.0;
    let middle = frame.x + frame.w / 2.0;
    p.text(
        text,
        (middle, top),
        (BADGE_FONT, Role::OnLabel),
        Align::Center,
    );
}

/// Draws an app: its icon, the number of its windows, and a dot when it has the focus.
fn app(p: &Painter, app: &PillApp, at: Box2, ink: Ink, icon: &dyn Fn(&str) -> Option<PathBuf>) {
    let path = icon(&app.app_id);
    let fallback = letter(&app.app_id);
    p.set_alpha(ink.icons);
    if ink.on_accent {
        // The letter of a missing icon has to be read on the accent colour.
        p.night(|| p.app_icon(path.as_deref(), at, &fallback));
    } else {
        p.app_icon(path.as_deref(), at, &fallback);
    }
    p.set_alpha(1.0);
    if let Some(text) = badge(app.windows) {
        count_badge(p, at, &text);
    }
    if app.focused {
        let center = (at.x + at.w / 2.0, at.y + at.h + DOT_GAP + DOT);
        p.circle(center, DOT, ink.detail);
    }
}

/// Draws the number of apps of a compact pill on a small chip, so that it does not
/// read as part of the name. The chip is `COUNT_PAD` wider than the text on each side.
fn app_count(p: &Painter, apps: usize, at: (f64, f64)) {
    let text = apps.to_string();
    let width = count(text.chars().count()) * NAME_CHAR;
    let chip = rect(
        at.0 - COUNT_PAD,
        at.1 - COUNT_H / 2.0,
        width + 2.0 * COUNT_PAD,
        COUNT_H,
    );
    p.set_alpha(0.6);
    p.fill(chip, COUNT_H / 2.0, Role::Quaternary);
    p.set_alpha(1.0);
    let top = at.1 - line_height(CHIP) / 2.0;
    let middle = chip.x + chip.w / 2.0;
    p.text(&text, (middle, top), (CHIP, Role::Secondary), Align::Center);
}

/// A count as a float; counts here are small.
fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// What the pill of the visible workspace is filled with.
fn accent(strip: &Strip) -> Paint {
    crate::border::paint(strip.accent)
}

/// Draws one pill; the visible one is filled with `accent`.
fn pill(
    p: &Painter,
    (pill, placed): (&Pill, &PlacedPill),
    accent: Paint,
    icon: &dyn Fn(&str) -> Option<PathBuf>,
) {
    let ink = ink(pill.visible);
    if pill.visible {
        p.fill_paint(placed.rect, PILL_RADIUS, accent);
    }
    text_at(p, &placed.name, placed.name_at, (NAME, ink.name));
    for (shown, at) in pill.apps.iter().zip(&placed.icons) {
        app(p, shown, *at, ink, icon);
    }
    if let Some((chip, hidden)) = placed.more {
        p.set_alpha(if pill.visible { 0.25 } else { 0.6 });
        p.fill(
            chip,
            CHIP_RADIUS,
            if pill.visible {
                Role::White
            } else {
                Role::Quaternary
            },
        );
        p.set_alpha(1.0);
        more(p, chip, hidden, ink.name);
    }
    if let Some((apps, at)) = placed.count {
        app_count(p, apps, at);
    }
}

/// Draws a placed strip. `icon` gives the bundle path of an app, if it is installed.
pub fn draw(p: &Painter, strip: &Strip, placed: &Placed, icon: &dyn Fn(&str) -> Option<PathBuf>) {
    let whole = rect(0.0, 0.0, placed.width, HEIGHT);
    p.set_alpha(PAPER_ALPHA);
    p.fill(whole, RADIUS, Role::Paper);
    p.set_alpha(1.0);
    p.stroke(whole, RADIUS, Role::Separator, 1.0);
    let accent = accent(strip);
    for placed_pill in &placed.pills {
        // A placed pill always comes from the strip it was placed for.
        if let Some(shown) = strip.pills.get(placed_pill.index) {
            pill(p, (shown, placed_pill), accent, icon);
        }
    }
    if let Some((chip, hidden)) = placed.left_out {
        more(p, chip, hidden, Role::Secondary);
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::BorderColor;

    use super::*;

    #[test]
    fn the_letter_is_the_first_of_the_last_part_of_the_bundle_id() {
        assert_eq!(letter("com.apple.Safari"), "S");
        assert_eq!(letter("com.googlecode.iterm2"), "I");
        assert_eq!(letter("finder"), "F");
    }

    #[test]
    fn a_bundle_id_without_a_last_part_has_a_question_mark() {
        assert_eq!(letter(""), "?");
        assert_eq!(letter("com.apple."), "?");
    }

    #[test]
    fn the_visible_pill_is_filled_with_the_strip_s_colour() {
        assert_eq!(accent(&Strip::default()), Paint::Accent);
        let strip = Strip {
            accent: BorderColor::Rgb {
                red: 255,
                green: 0,
                blue: 51,
            },
            ..Strip::default()
        };
        assert_eq!(accent(&strip), Paint::Srgb(1.0, 0.0, 0.2));
    }

    #[test]
    fn one_window_has_no_badge() {
        assert_eq!(badge(0), None);
        assert_eq!(badge(1), None);
    }

    #[test]
    fn a_badge_counts_up_to_nine() {
        assert_eq!(badge(2).as_deref(), Some("2"));
        assert_eq!(badge(9).as_deref(), Some("9"));
        assert_eq!(badge(10).as_deref(), Some("9+"));
        assert_eq!(badge(usize::MAX).as_deref(), Some("9+"));
    }
}
