//! How a placed strip is drawn.

use std::path::PathBuf;

use crate::ffi::border::{Paint, srgb};
use crate::ffi::onboarding::{Align, Family, Font, Painter, Role, Weight};
use crate::hud::layout::{HEIGHT, NAME_CHAR, PILL_H, Placed, PlacedPill, float};
use crate::hud::{Pill, PillApp, Strip};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::draw::line_height;
use crate::onboarding::pages::rect;

/// The corner radius of the strip: a capsule.
pub const RADIUS: f64 = HEIGHT / 2.0;
/// The corner radius of a pill: a capsule too.
pub const PILL_RADIUS: f64 = PILL_H / 2.0;
/// How much of what is behind the strip its paper hides.
const PAPER_ALPHA: f64 = 0.8;
/// How much of what is behind the stand-in for glass it hides.
const STAND_IN_ALPHA: f64 = 0.9;
/// The stand-in for light glass and for dark glass: neutral greys.
const STAND_IN: [Paint; 2] = [Paint::Srgb(0.92, 0.92, 0.94), Paint::Srgb(0.17, 0.17, 0.19)];
/// How much of the stand-in the fill of the visible pill hides, in place of a tint.
const TINT_ALPHA: f64 = 0.85;
/// How much of the accent colour is washed over the tinted glass of the visible pill.
/// How strong a tint comes out depends on what is behind the glass; with the wash the
/// pill has the accent's hue whatever is there, and the ink chosen for that colour can
/// be read.
const WASH_ALPHA: f64 = 0.3;
/// The opacity of the icons of a workspace that is not on screen.
const DIMMED: f64 = 0.7;
/// The same on glass, where what is behind already shows through everything.
const DIMMED_ON_GLASS: f64 = 0.85;
/// The height of the count on an icon, and its width for one digit.
const BADGE: f64 = 16.0;
/// The radius of the dot under the focused app.
const DOT: f64 = 2.5;
/// Between an icon and the dot under it.
const DOT_GAP: f64 = 3.0;
/// The height of the chip under the number of apps of a compact pill.
const COUNT_H: f64 = 22.0;
/// How far that chip reaches past the number on each side.
const COUNT_PAD: f64 = 6.0;
/// The corner radius of a `+N` chip.
const CHIP_RADIUS: f64 = 9.0;

/// A name and a count: every character advances by `layout::NAME_CHAR`.
const NAME: Font = Font {
    size: 17.0,
    weight: Weight::Semibold,
    family: Family::Mono,
    tracking: 0.0,
};
/// The text of a `+N` chip.
const CHIP: Font = Font {
    size: 13.0,
    weight: Weight::Medium,
    family: Family::Sans,
    tracking: 0.0,
};
/// The count on an icon.
const BADGE_FONT: Font = Font {
    size: 11.0,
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
        10.. => Some("9+".to_owned()),
    }
}

/// One sRGB channel, 0 to 1, as linear light (WCAG 2).
fn linear(channel: f64) -> f64 {
    if channel <= 0.039_28 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// The WCAG relative luminance above which white ink no longer reaches a contrast of
/// 3 to 1, the least WCAG asks of large text and of marks: `1.05 / (L + 0.05) = 3`.
const WHITE_INK_LIMIT: f64 = 0.3;

/// The WCAG relative luminance of the sRGB colour `(r, g, b)`, each channel 0 to 1.
fn luminance(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// Whether the sRGB colour `(r, g, b)`, each channel 0 to 1, is too light for white
/// ink, so that what is drawn on it has to be dark.
///
/// White stays for as long as it has a contrast of 3 to 1. The point where black and
/// white read alike (a luminance of 0.179) is not used: it would put dark ink on the
/// system's blue and on a pure red, where white is what every app shows.
#[must_use]
pub fn light(r: f64, g: f64, b: f64) -> bool {
    luminance(r, g, b) > WHITE_INK_LIMIT
}

/// What a pill is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ground {
    /// The strip's paper: a workspace that is not on screen.
    Strip,
    /// The accent colour, dark enough for white ink.
    DarkFill,
    /// The accent colour, so light that the ink has to be dark.
    LightFill,
}

/// The colours of a pill: the visible workspace is drawn on the strip's accent colour.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ink {
    /// The name.
    name: Role,
    /// Counts, `+N` and the dot under the focused app.
    detail: Role,
    /// The opacity of the icons.
    icons: f64,
    /// The chip under `+N`: its colour and opacity.
    chip: (Role, f64),
    /// What the pill is drawn on.
    ground: Ground,
}

/// The ink of a pill on `surface`. On a light fill everything is drawn with the day
/// palette (see [`on_fill`]), where `Label` is the dark ink. On glass the roles are
/// `AppKit`'s label colours (see [`inked`]), and a name has the strongest of them:
/// anything can be behind it.
const fn ink(visible: bool, light_fill: bool, surface: Surface) -> Ink {
    match (visible, light_fill, surface) {
        (false, _, Surface::Paper) => Ink {
            name: Role::Secondary,
            detail: Role::Tertiary,
            icons: DIMMED,
            chip: (Role::Quaternary, 0.6),
            ground: Ground::Strip,
        },
        (false, _, Surface::Glass | Surface::StandIn) => Ink {
            name: Role::Label,
            detail: Role::Secondary,
            icons: DIMMED_ON_GLASS,
            chip: (Role::Quaternary, 1.0),
            ground: Ground::Strip,
        },
        (true, false, _) => Ink {
            name: Role::White,
            detail: Role::White,
            icons: 1.0,
            chip: (Role::White, 0.25),
            ground: Ground::DarkFill,
        },
        (true, true, _) => Ink {
            name: Role::Label,
            detail: Role::Label,
            icons: 1.0,
            chip: (Role::Label, 0.15),
            ground: Ground::LightFill,
        },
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
        BADGE + 6.0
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
    match ink.ground {
        // The letter of a missing icon has to be read on the accent colour.
        Ground::DarkFill => p.night(|| p.app_icon(path.as_deref(), at, &fallback)),
        // A light fill already has the day palette.
        Ground::Strip | Ground::LightFill => p.app_icon(path.as_deref(), at, &fallback),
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
fn app_count(p: &Painter, apps: usize, at: (f64, f64), ink: Ink) {
    let text = apps.to_string();
    let width = float(text.chars().count()) * NAME_CHAR;
    let chip = rect(
        at.0 - COUNT_PAD,
        at.1 - COUNT_H / 2.0,
        width + 2.0 * COUNT_PAD,
        COUNT_H,
    );
    let (role, alpha) = ink.chip;
    p.set_alpha(alpha);
    p.fill(chip, COUNT_H / 2.0, role);
    p.set_alpha(1.0);
    let top = at.1 - line_height(CHIP) / 2.0;
    let middle = chip.x + chip.w / 2.0;
    p.text(&text, (middle, top), (CHIP, ink.name), Align::Center);
}

/// What the pill of the visible workspace is filled with.
pub(super) fn accent(strip: &Strip) -> Paint {
    crate::border::paint(strip.accent)
}

/// The fill of the visible pill.
#[derive(Debug, Clone, Copy)]
struct Fill {
    paint: Paint,
    /// Whether the colour is so light that the ink on it has to be dark.
    light: bool,
}

/// The fill of the visible pill of `strip`, worked out while drawing. A colour
/// without an sRGB form counts as dark.
fn fill(strip: &Strip) -> Fill {
    let paint = accent(strip);
    let light = srgb(paint).is_some_and(|(r, g, b)| light(r, g, b));
    Fill { paint, light }
}

/// Draws what is on a pill: the name, the apps, `+N` and the number of apps.
fn contents(
    p: &Painter,
    (pill, placed): (&Pill, &PlacedPill),
    ink: Ink,
    icon: &dyn Fn(&str) -> Option<PathBuf>,
) {
    text_at(p, &placed.name, placed.name_at, (NAME, ink.name));
    for (shown, at) in pill.apps.iter().zip(&placed.icons) {
        app(p, shown, *at, ink, icon);
    }
    if let Some((chip, hidden)) = placed.more {
        let (role, alpha) = ink.chip;
        p.set_alpha(alpha);
        p.fill(chip, CHIP_RADIUS, role);
        p.set_alpha(1.0);
        more(p, chip, hidden, ink.name);
    }
    if let Some((apps, at)) = placed.count {
        app_count(p, apps, at, ink);
    }
}

/// What the strip is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// Paper over a blur. The paper is drawn with the strip, and the ink is the
    /// palette's.
    Paper,
    /// Liquid Glass: a view behind the canvas, so nothing is drawn for it. The visible
    /// pill is a glass of its own with its own canvas (see [`draw_visible`]) and is
    /// left out here. The ink is `AppKit`'s label colours.
    Glass,
    /// A flat grey panel where glass cannot be rendered, in pictures: everything that
    /// is on the glass, with the visible pill filled.
    StandIn,
}

/// Runs `draw` with the ink of `surface`.
fn inked(p: &Painter, surface: Surface, draw: impl FnOnce()) {
    match surface {
        Surface::Paper => draw(),
        Surface::Glass | Surface::StandIn => p.on_glass(draw),
    }
}

/// Draws what is under the pills of a strip `width` wide.
fn ground(p: &Painter, width: f64, surface: Surface) {
    let whole = rect(0.0, 0.0, width, HEIGHT);
    match surface {
        Surface::Paper => {
            p.set_alpha(PAPER_ALPHA);
            p.fill(whole, RADIUS, Role::Paper);
            p.set_alpha(1.0);
            p.stroke(whole, RADIUS, Role::Separator, 1.0);
        }
        Surface::Glass => {}
        Surface::StandIn => {
            let [light, dark] = STAND_IN;
            p.set_alpha(STAND_IN_ALPHA);
            p.fill_paint(whole, RADIUS, if p.is_dark() { dark } else { light });
            p.set_alpha(1.0);
            p.on_glass(|| p.stroke(whole, RADIUS, Role::Quaternary, 1.0));
        }
    }
}

/// Draws what is on the visible pill. What is on a light fill is drawn with the day
/// palette whatever the appearance, dark on light.
fn on_fill(
    p: &Painter,
    pair: (&Pill, &PlacedPill),
    fill: Fill,
    icon: &dyn Fn(&str) -> Option<PathBuf>,
) {
    let ink = ink(true, fill.light, Surface::Paper);
    match ink.ground {
        Ground::LightFill => p.day(|| contents(p, pair, ink, icon)),
        Ground::Strip | Ground::DarkFill => contents(p, pair, ink, icon),
    }
}

/// Draws the visible pill: its fill, where the surface has none of its own, and
/// what is on it.
fn visible(
    p: &Painter,
    pair: (&Pill, &PlacedPill),
    (fill, surface): (Fill, Surface),
    icon: &dyn Fn(&str) -> Option<PathBuf>,
) {
    let frame = pair.1.rect;
    match surface {
        Surface::Paper => p.fill_paint(frame, PILL_RADIUS, fill.paint),
        // The pill's own glass has a canvas of its own.
        Surface::Glass => return,
        Surface::StandIn => {
            p.set_alpha(TINT_ALPHA);
            p.fill_paint(frame, PILL_RADIUS, fill.paint);
            p.set_alpha(1.0);
        }
    }
    on_fill(p, pair, fill, icon);
}

/// Draws one pill of a strip on `look.1`; the visible one is filled with `look.0`.
fn pill(
    p: &Painter,
    pair: (&Pill, &PlacedPill),
    look: (Fill, Surface),
    icon: &dyn Fn(&str) -> Option<PathBuf>,
) {
    if pair.0.visible {
        visible(p, pair, look, icon);
    } else {
        let ink = ink(false, look.0.light, look.1);
        inked(p, look.1, || contents(p, pair, ink, icon));
    }
}

/// A strip with a place for everything, and what it is drawn on.
#[derive(Debug, Clone, Copy)]
pub struct Sheet<'a> {
    /// What is shown.
    pub strip: &'a Strip,
    /// Where it goes.
    pub placed: &'a Placed,
    /// What it is drawn on.
    pub surface: Surface,
}

/// Draws a placed strip. `icon` gives the bundle path of an app, if it is installed.
pub fn draw(p: &Painter, sheet: Sheet<'_>, icon: &dyn Fn(&str) -> Option<PathBuf>) {
    let Sheet {
        strip,
        placed,
        surface,
    } = sheet;
    ground(p, placed.width, surface);
    let fill = fill(strip);
    for placed_pill in &placed.pills {
        // A placed pill always comes from the strip it was placed for.
        if let Some(shown) = strip.pills.get(placed_pill.index) {
            pill(p, (shown, placed_pill), (fill, surface), icon);
        }
    }
    if let Some((chip, hidden)) = placed.left_out {
        inked(p, surface, || more(p, chip, hidden, Role::Secondary));
    }
}

/// Draws what is on the visible pill of `strip` when the pill is a tinted glass with
/// a canvas of its own: `pair.1` is the pill placed alone. A thin wash of the accent
/// colour goes under everything, and the ink follows how light that colour is, as on
/// a fill.
pub fn draw_visible(
    p: &Painter,
    strip: &Strip,
    pair: (&Pill, &PlacedPill),
    icon: &dyn Fn(&str) -> Option<PathBuf>,
) {
    let fill = fill(strip);
    p.set_alpha(WASH_ALPHA);
    p.fill_paint(pair.1.rect, PILL_RADIUS, fill.paint);
    p.set_alpha(1.0);
    on_fill(p, pair, fill, icon);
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

    /// The channels of `0xRRGGBB`, each 0 to 1.
    fn channels(hex: u32) -> (f64, f64, f64) {
        let channel = |shift: u32| f64::from((hex >> shift) & 0xff) / 255.0;
        (channel(16), channel(8), channel(0))
    }

    #[test]
    fn a_colour_is_light_when_white_ink_on_it_falls_under_three_to_one() {
        let cases = [
            (0xff_dd_57, true),
            (0xff_8c_00, true),
            (0xff_00_33, false),
            (0x0a_84_ff, false),
            (0xff_ff_ff, true),
            (0x00_00_00, false),
        ];
        for (hex, expected) in cases {
            let (r, g, b) = channels(hex);
            assert_eq!(light(r, g, b), expected, "#{hex:06x}");
        }
    }

    #[test]
    fn luminance_runs_from_black_to_white() {
        assert!(luminance(0.0, 0.0, 0.0).abs() < 1e-9);
        assert!((luminance(1.0, 1.0, 1.0) - 1.0).abs() < 1e-9);
        // The two branches of the transfer curve meet.
        assert!((linear(0.039_28) - linear(0.039_281)).abs() < 1e-5);
        // Pure red and the system's blue are past 0.179 and still take white ink.
        assert!(luminance(1.0, 0.0, 0.0) > 0.179);
        assert!(!light(1.0, 0.0, 0.0));
    }

    #[test]
    fn a_pill_that_is_not_on_screen_ignores_the_fill() {
        for surface in [Surface::Paper, Surface::Glass, Surface::StandIn] {
            assert_eq!(ink(false, true, surface), ink(false, false, surface));
            assert_eq!(ink(false, false, surface).ground, Ground::Strip);
        }
    }

    #[test]
    fn the_stand_in_has_the_ink_of_the_glass() {
        for (visible, light_fill) in [(false, false), (true, false), (true, true)] {
            assert_eq!(
                ink(visible, light_fill, Surface::StandIn),
                ink(visible, light_fill, Surface::Glass)
            );
        }
    }

    #[test]
    fn a_name_on_glass_has_the_strongest_ink_and_paper_keeps_its_own() {
        let glass = ink(false, false, Surface::Glass);
        assert_eq!((glass.name, glass.detail), (Role::Label, Role::Secondary));
        assert!(glass.icons > DIMMED && glass.icons < 1.0);
        let paper = ink(false, false, Surface::Paper);
        assert_eq!(
            (paper.name, paper.detail),
            (Role::Secondary, Role::Tertiary)
        );
    }

    #[test]
    fn the_ink_on_the_fill_is_white_or_dark() {
        let cases = [
            (false, Ground::DarkFill, Role::White),
            (true, Ground::LightFill, Role::Label),
        ];
        for (light_fill, ground, role) in cases {
            for surface in [Surface::Paper, Surface::Glass, Surface::StandIn] {
                let ink = ink(true, light_fill, surface);
                assert_eq!(ink.ground, ground);
                assert_eq!((ink.name, ink.detail, ink.chip.0), (role, role, role));
            }
        }
    }

    #[test]
    fn a_fixed_colour_is_its_own_srgb_form() {
        assert_eq!(srgb(Paint::Srgb(1.0, 0.5, 0.0)), Some((1.0, 0.5, 0.0)));
        let yellow = Strip {
            accent: BorderColor::Rgb {
                red: 255,
                green: 221,
                blue: 87,
            },
            ..Strip::default()
        };
        assert!(fill(&yellow).light);
        let red = Strip {
            accent: BorderColor::Rgb {
                red: 255,
                green: 0,
                blue: 51,
            },
            ..Strip::default()
        };
        assert!(!fill(&red).light);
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
