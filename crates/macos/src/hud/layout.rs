//! Where everything goes on the workspace strip. No system calls: text is not
//! measured here, a name is as wide as its characters times [`NAME_CHAR`].

use crate::hud::{Pill, Strip};
use crate::onboarding::art::Box2;

/// The strip's height.
pub const HEIGHT: f64 = 80.0;
/// Between the strip's edge and its pills.
pub const PAD: f64 = 12.0;
/// Between two pills.
pub const PILL_GAP: f64 = 8.0;
/// A pill's height: the strip's without [`PAD`] above and below, so that a pill's
/// round ends follow the strip's.
pub const PILL_H: f64 = 56.0;
/// Between a pill's edge and what is in it.
pub const PILL_PAD: f64 = 16.0;
/// An icon's side.
pub const ICON: f64 = 36.0;
/// An icon's side when the strip is crowded.
pub const ICON_SMALL: f64 = 28.0;
/// Between two icons.
pub const ICON_GAP: f64 = 8.0;
/// The most icons a pill shows.
pub const MAX_ICONS: usize = 6;
/// The width one character of a name or a count takes: both are drawn in a font
/// whose characters all advance by this much.
pub const NAME_CHAR: f64 = 10.5;
/// The most characters of a name that are drawn before it is cut.
pub const NAME_MAX: usize = 8;
/// Between a name and what follows it.
pub const NAME_GAP: f64 = 10.0;
/// The width of a `+N` chip.
pub const MORE_W: f64 = 38.0;
/// Between the strip and the screen's edge.
pub const MARGIN: f64 = 24.0;

/// How much of each pill is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// Icons at [`ICON`].
    Full,
    /// Icons at [`ICON_SMALL`].
    Small,
    /// Small icons in the visible pill; a name and a number of apps in the others.
    Compact,
}

/// A strip with a place for everything. Coordinates are in the strip, top-left origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The strip's width; its height is [`HEIGHT`].
    pub width: f64,
    /// How much of each pill is drawn.
    pub fit: Fit,
    /// The pills drawn, left to right.
    pub pills: Vec<PlacedPill>,
    /// Where the chip for pills left out goes, and how many there are.
    pub left_out: Option<(Box2, usize)>,
}

/// One pill with a place for everything in it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPill {
    /// Index into `Strip::pills`.
    pub index: usize,
    /// The pill.
    pub rect: Box2,
    /// The name as drawn, cut to [`NAME_MAX`] characters with an ellipsis.
    pub name: String,
    /// The left edge of the name and the line its middle is on.
    pub name_at: (f64, f64),
    /// One box per icon drawn, in `Pill::apps` order.
    pub icons: Vec<Box2>,
    /// The `+N` chip of a crowded pill.
    pub more: Option<(Box2, usize)>,
    /// For a compact pill: the number of apps, drawn as text after the name, with
    /// its left edge and the line its middle is on.
    pub count: Option<(usize, (f64, f64))>,
}

/// `rect` moved by `by`.
const fn moved(rect: Box2, by: (f64, f64)) -> Box2 {
    Box2 {
        x: rect.x + by.0,
        y: rect.y + by.1,
        ..rect
    }
}

impl PlacedPill {
    /// The pill with everything in it moved by `by`: right and down.
    #[must_use]
    pub fn shifted(&self, by: (f64, f64)) -> Self {
        let mut icons = Vec::new();
        for icon in &self.icons {
            icons.push(moved(*icon, by));
        }
        Self {
            index: self.index,
            rect: moved(self.rect, by),
            name: self.name.clone(),
            name_at: (self.name_at.0 + by.0, self.name_at.1 + by.1),
            icons,
            more: self.more.map(|(chip, hidden)| (moved(chip, by), hidden)),
            count: self
                .count
                .map(|(apps, at)| (apps, (at.0 + by.0, at.1 + by.1))),
        }
    }

    /// The pill as it is drawn alone, with its top-left corner at the origin.
    #[must_use]
    pub fn alone(&self) -> Self {
        self.shifted((-self.rect.x, -self.rect.y))
    }
}

/// What follows the name in a pill.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Detail {
    /// Icons of this size.
    Icons(f64),
    /// The number of apps.
    Count,
}

const fn detail(pill: &Pill, fit: Fit) -> Detail {
    match fit {
        Fit::Full => Detail::Icons(ICON),
        Fit::Small => Detail::Icons(ICON_SMALL),
        Fit::Compact if pill.visible => Detail::Icons(ICON_SMALL),
        Fit::Compact => Detail::Count,
    }
}

/// What a pill holds, before it has a place.
#[derive(Debug, Clone, PartialEq)]
struct Shape {
    /// The name as drawn.
    name: String,
    /// The icons drawn and their size.
    icons: (usize, f64),
    /// The apps without an icon, for the `+N` chip.
    more: Option<usize>,
    /// The number of apps, when it is drawn in place of the icons.
    count: Option<usize>,
}

/// A count as a float; counts here are small.
pub(super) fn float(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// A name as drawn: its first [`NAME_MAX`] characters, and an ellipsis when that is
/// not all of it.
fn cut(name: &str) -> String {
    let mut drawn = String::new();
    for (index, letter) in name.chars().enumerate() {
        if index == NAME_MAX {
            drawn.push('…');
            break;
        }
        drawn.push(letter);
    }
    drawn
}

/// The width of `text` drawn as a name or a count.
fn text_width(text: &str) -> f64 {
    float(text.chars().count()) * NAME_CHAR
}

fn shape(pill: &Pill, fit: Fit) -> Shape {
    let apps = pill.apps.len();
    let name = cut(&pill.name);
    match detail(pill, fit) {
        Detail::Icons(size) => {
            let icons = apps.min(MAX_ICONS);
            Shape {
                name,
                icons: (icons, size),
                more: Some(apps - icons).filter(|&hidden| hidden > 0),
                count: None,
            }
        }
        Detail::Count => Shape {
            name,
            icons: (0, ICON_SMALL),
            more: None,
            count: Some(apps).filter(|&apps| apps > 0),
        },
    }
}

/// The width of what follows the name, the gap after the name included; nothing
/// follows the name of an empty workspace.
fn tail_width(shape: &Shape) -> f64 {
    if let Some(apps) = shape.count {
        return NAME_GAP + text_width(&apps.to_string());
    }
    let (icons, size) = shape.icons;
    if icons == 0 {
        return 0.0;
    }
    let chip = match shape.more {
        Some(_) => ICON_GAP + MORE_W,
        None => 0.0,
    };
    NAME_GAP + float(icons) * size + float(icons - 1) * ICON_GAP + chip
}

/// The width of what a pill holds with [`PILL_PAD`] on each side.
fn content_width(shape: &Shape) -> f64 {
    2.0 * PILL_PAD + text_width(&shape.name) + tail_width(shape)
}

/// The width of a pill: what it holds, and no less than its height, so that a short
/// name alone is on a circle and not on a standing oval.
fn shape_width(shape: &Shape) -> f64 {
    content_width(shape).max(PILL_H)
}

/// What a pill is as wide as when it is drawn with `fit`.
#[must_use]
pub fn pill_width(pill: &Pill, fit: Fit) -> f64 {
    shape_width(&shape(pill, fit))
}

/// The width of every pill of `strip` drawn with `fit`.
fn widths(strip: &Strip, fit: Fit) -> Vec<f64> {
    let mut widths = Vec::new();
    for pill in &strip.pills {
        widths.push(pill_width(pill, fit));
    }
    widths
}

/// The width of a strip of the pills `kept`, with a chip for pills left out or
/// without one. `widths` has the width of every pill of the strip.
fn total(widths: &[f64], kept: &[usize], chip: bool) -> f64 {
    let mut x = PAD;
    for &index in kept {
        x += widths[index] + PILL_GAP;
    }
    if chip {
        x + MORE_W + PAD
    } else if kept.is_empty() {
        2.0 * PAD
    } else {
        x - PILL_GAP + PAD
    }
}

/// Which pills stay when not all fit, and whether a chip counts the others: pills
/// go from the end, never the visible one, until the rest and the chip fit. When
/// the visible pill alone is too wide for the chip, it stays without one.
fn keep(strip: &Strip, widths: &[f64], max_width: f64) -> (Vec<usize>, bool) {
    let mut kept: Vec<usize> = (0..strip.pills.len()).collect();
    loop {
        let last = kept.iter().rposition(|&index| !strip.pills[index].visible);
        let Some(last) = last else {
            return (kept, false);
        };
        kept.remove(last);
        if total(widths, &kept, true) <= max_width {
            return (kept, true);
        }
    }
}

/// Places a pill whose left edge is at `x`.
fn place_pill(index: usize, shape: Shape, x: f64) -> PlacedPill {
    let middle = HEIGHT / 2.0;
    let rect = Box2 {
        x,
        y: (HEIGHT - PILL_H) / 2.0,
        w: shape_width(&shape),
        h: PILL_H,
    };
    // What a pill at its least width holds is in its middle.
    let spare = (rect.w - content_width(&shape)) / 2.0;
    let name_at = (x + spare + PILL_PAD, middle);
    let after_name = name_at.0 + text_width(&shape.name) + NAME_GAP;
    let (count, size) = shape.icons;
    let mut icons = Vec::new();
    let mut next = after_name;
    for _ in 0..count {
        icons.push(Box2 {
            x: next,
            y: middle - size / 2.0,
            w: size,
            h: size,
        });
        next += size + ICON_GAP;
    }
    let chip = Box2 {
        x: next,
        y: middle - size / 2.0,
        w: MORE_W,
        h: size,
    };
    PlacedPill {
        index,
        rect,
        name: shape.name,
        name_at,
        icons,
        more: shape.more.map(|hidden| (chip, hidden)),
        count: shape.count.map(|apps| (apps, (after_name, middle))),
    }
}

/// Places the pills `kept` of `strip`, drawn with `fit`, and a chip for the others
/// when `chip` says so.
fn build(strip: &Strip, fit: Fit, kept: &[usize], chip: bool) -> Placed {
    let widths = widths(strip, fit);
    let mut pills = Vec::new();
    let mut x = PAD;
    for &index in kept {
        let placed = place_pill(index, shape(&strip.pills[index], fit), x);
        x += placed.rect.w + PILL_GAP;
        pills.push(placed);
    }
    let left_out = Box2 {
        x,
        y: (HEIGHT - PILL_H) / 2.0,
        w: MORE_W,
        h: PILL_H,
    };
    Placed {
        width: total(&widths, kept, chip),
        fit,
        pills,
        left_out: chip.then_some((left_out, strip.pills.len() - kept.len())),
    }
}

/// Places `strip` in at most `max_width` points.
///
/// Icons shrink first, then every pill but the visible one shows a number in place
/// of its icons, then pills are left out from the end and a chip counts them. The
/// visible pill always stays, so a strip of that pill alone can be wider than
/// `max_width`.
#[must_use]
pub fn place(strip: &Strip, max_width: f64) -> Placed {
    let all: Vec<usize> = (0..strip.pills.len()).collect();
    for fit in [Fit::Full, Fit::Small, Fit::Compact] {
        if total(&widths(strip, fit), &all, false) <= max_width {
            return build(strip, fit, &all, false);
        }
    }
    let (kept, chip) = keep(strip, &widths(strip, Fit::Compact), max_width);
    build(strip, Fit::Compact, &kept, chip)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::hud::PillApp;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn apps(n: usize) -> Vec<PillApp> {
        let mut apps = Vec::new();
        for index in 0..n {
            apps.push(PillApp {
                app_id: format!("com.example.app{index}"),
                windows: 1,
                focused: false,
            });
        }
        apps
    }

    fn pill(name: &str, visible: bool, n: usize) -> Pill {
        Pill {
            name: name.to_owned(),
            visible,
            apps: apps(n),
        }
    }

    /// `n` workspaces named `1` to `n` with three apps each; the second is visible.
    fn many(n: usize) -> Strip {
        let mut pills = Vec::new();
        for index in 0..n {
            pills.push(pill(&(index + 1).to_string(), index == 1, 3));
        }
        Strip {
            pills,
            ..Strip::default()
        }
    }

    fn natural(strip: &Strip, fit: Fit) -> f64 {
        let mut width = 2.0 * PAD;
        for (index, pill) in strip.pills.iter().enumerate() {
            if index > 0 {
                width += PILL_GAP;
            }
            width += pill_width(pill, fit);
        }
        width
    }

    const fn rect(x: f64, y: f64, w: f64, h: f64) -> Box2 {
        Box2 { x, y, w, h }
    }

    fn indexes(placed: &Placed) -> Vec<usize> {
        let mut indexes = Vec::new();
        for pill in &placed.pills {
            indexes.push(pill.index);
        }
        indexes
    }

    // Every size here is a multiple of half a point, so the sums are exact and whole
    // values can be compared.
    #[test]
    fn a_small_strip_is_full_and_hugs_its_pills() {
        let strip = Strip {
            pills: vec![pill("1", true, 2), pill("2", false, 1)],
            ..Strip::default()
        };
        // name 10.5, gap 10, icons: two are 36 + 8 + 36, one is 36; 16 on each side.
        let first = 16.0 + 10.5 + 10.0 + 80.0 + 16.0;
        let second = 16.0 + 10.5 + 10.0 + 36.0 + 16.0;
        let expected = Placed {
            width: 12.0 + first + 8.0 + second + 12.0,
            fit: Fit::Full,
            pills: vec![
                PlacedPill {
                    index: 0,
                    rect: rect(12.0, 12.0, first, 56.0),
                    name: "1".to_owned(),
                    name_at: (28.0, 40.0),
                    icons: vec![rect(48.5, 22.0, 36.0, 36.0), rect(92.5, 22.0, 36.0, 36.0)],
                    more: None,
                    count: None,
                },
                PlacedPill {
                    index: 1,
                    rect: rect(12.0 + first + 8.0, 12.0, second, 56.0),
                    name: "2".to_owned(),
                    name_at: (36.0 + first, 40.0),
                    icons: vec![rect(36.0 + first + 20.5, 22.0, 36.0, 36.0)],
                    more: None,
                    count: None,
                },
            ],
            left_out: None,
        };
        assert_eq!(place(&strip, 1400.0), expected);
    }

    #[test]
    fn a_pill_is_as_far_from_every_edge_of_the_strip() {
        // With both drawn as capsules, the round ends of the first and the last pill
        // then follow the strip's.
        assert!(close(PILL_H, HEIGHT - 2.0 * PAD));
    }

    #[test]
    fn a_crowded_pill_shows_six_icons_and_the_rest_as_a_chip() {
        let strip = Strip {
            pills: vec![pill("1", true, 9)],
            ..Strip::default()
        };
        let placed = place(&strip, 1400.0);
        let only = &placed.pills[0];
        assert_eq!(only.icons.len(), MAX_ICONS);
        let Some((chip, hidden)) = only.more else {
            panic!("a chip expected");
        };
        assert_eq!(hidden, 3);
        let last = only.icons[MAX_ICONS - 1];
        assert!(close(chip.x, last.x + last.w + ICON_GAP));
        assert!(close(chip.w, MORE_W));
        assert!(close(chip.x + chip.w + PILL_PAD, only.rect.x + only.rect.w));
    }

    #[test]
    fn a_shifted_pill_moves_everything_in_it() {
        let pill = PlacedPill {
            index: 3,
            rect: rect(100.0, 12.0, 200.0, 56.0),
            name: "web".to_owned(),
            name_at: (116.0, 40.0),
            icons: vec![rect(160.0, 22.0, 36.0, 36.0)],
            more: Some((rect(204.0, 22.0, 38.0, 36.0), 2)),
            count: Some((4, (160.0, 40.0))),
        };
        let expected = PlacedPill {
            index: 3,
            rect: rect(0.0, 0.0, 200.0, 56.0),
            name: "web".to_owned(),
            name_at: (16.0, 28.0),
            icons: vec![rect(60.0, 10.0, 36.0, 36.0)],
            more: Some((rect(104.0, 10.0, 38.0, 36.0), 2)),
            count: Some((4, (60.0, 28.0))),
        };
        assert_eq!(pill.alone(), expected);
        assert_eq!(pill.shifted((0.0, 0.0)), pill);
        assert_eq!(pill.alone().shifted((100.0, 12.0)), pill);
    }

    #[test]
    fn six_apps_need_no_chip() {
        let strip = Strip {
            pills: vec![pill("1", true, 6)],
            ..Strip::default()
        };
        let placed = place(&strip, 1400.0);
        assert_eq!(placed.pills[0].icons.len(), 6);
        assert_eq!(placed.pills[0].more, None);
    }

    #[test]
    fn icons_shrink_before_anything_is_hidden() {
        let strip = many(6);
        let (full, small) = (natural(&strip, Fit::Full), natural(&strip, Fit::Small));
        assert!(small < full);
        let placed = place(&strip, f64::midpoint(small, full));
        assert_eq!((placed.fit, placed.pills.len()), (Fit::Small, 6));
        assert!(close(placed.width, small));
        // name 10.5, gap 10, then 28-point icons 36 apart, centered in the strip.
        let first = PlacedPill {
            index: 0,
            rect: rect(12.0, 12.0, 16.0 + 10.5 + 10.0 + 100.0 + 16.0, 56.0),
            name: "1".to_owned(),
            name_at: (28.0, 40.0),
            icons: vec![
                rect(48.5, 26.0, 28.0, 28.0),
                rect(84.5, 26.0, 28.0, 28.0),
                rect(120.5, 26.0, 28.0, 28.0),
            ],
            more: None,
            count: None,
        };
        assert_eq!(placed.pills[0], first);
        assert_eq!(place(&strip, full).fit, Fit::Full);
        assert_eq!(place(&strip, small).fit, Fit::Small);
    }

    #[test]
    fn other_pills_go_compact_and_the_visible_one_keeps_its_icons() {
        let strip = many(6);
        let (small, compact) = (natural(&strip, Fit::Small), natural(&strip, Fit::Compact));
        assert!(compact < small);
        let placed = place(&strip, f64::midpoint(compact, small));
        assert_eq!((placed.fit, placed.left_out), (Fit::Compact, None));
        assert!(close(placed.width, compact));
        assert_eq!(indexes(&placed), [0, 1, 2, 3, 4, 5]);
        // The name, a gap and one digit between the paddings.
        let other = PlacedPill {
            index: 0,
            rect: rect(12.0, 12.0, 16.0 + 10.5 + 10.0 + 10.5 + 16.0, 56.0),
            name: "1".to_owned(),
            name_at: (28.0, 40.0),
            icons: Vec::new(),
            more: None,
            count: Some((3, (48.5, 40.0))),
        };
        assert_eq!(placed.pills[0], other);
        let visible = &placed.pills[1];
        assert_eq!((visible.icons.len(), visible.count), (3, None));
        assert_eq!(visible.icons[0], rect(83.0 + 36.5, 26.0, 28.0, 28.0));
    }

    #[test]
    fn pills_are_left_out_from_the_end_but_never_the_visible_one() {
        let mut strip = many(14);
        strip.pills[1].visible = false;
        strip.pills[13].visible = true;
        let placed = place(&strip, 400.0);
        assert_eq!(placed.fit, Fit::Compact);
        assert!(placed.width <= 400.0);
        // The first pills in order, then the visible one.
        let kept = placed.pills.len() - 1;
        let mut expected: Vec<usize> = (0..kept).collect();
        expected.push(13);
        assert_eq!(indexes(&placed), expected);
        let last = placed.pills[kept].rect;
        let chip = rect(last.x + last.w + PILL_GAP, PAD, MORE_W, PILL_H);
        assert_eq!(placed.left_out, Some((chip, 13 - kept)));
        assert!(close(chip.x + chip.w + PAD, placed.width));
        // One more pill would not have fitted.
        let next = pill_width(&strip.pills[kept], Fit::Compact);
        assert!(placed.width + PILL_GAP + next > 400.0);
    }

    #[test]
    fn a_strip_narrower_than_one_pill_keeps_the_visible_pill_only() {
        let strip = Strip {
            pills: vec![pill("1", false, 3), pill("2", true, 9), pill("3", false, 3)],
            ..Strip::default()
        };
        let placed = place(&strip, 60.0);
        assert_eq!(placed.pills.len(), 1);
        assert_eq!(placed.pills[0].index, 1);
        assert_eq!(placed.left_out, None);
    }

    #[test]
    fn without_a_visible_pill_a_narrow_strip_is_only_the_chip() {
        let strip = Strip {
            pills: vec![pill("abcdefgh", false, 3), pill("abcdefgh", false, 3)],
            ..Strip::default()
        };
        let placed = place(&strip, 70.0);
        assert!(placed.pills.is_empty());
        let Some((chip, hidden)) = placed.left_out else {
            panic!("a chip expected");
        };
        assert_eq!(hidden, 2);
        assert!(close(chip.x, PAD));
        assert!(close(placed.width, 2.0 * PAD + MORE_W));
    }

    #[test]
    fn an_empty_visible_workspace_is_a_pill_with_only_its_name() {
        let strip = Strip {
            pills: vec![pill("1", false, 1), pill("web", true, 0)],
            ..Strip::default()
        };
        let placed = place(&strip, 1400.0);
        let empty = &placed.pills[1];
        assert!(empty.icons.is_empty());
        assert_eq!((empty.more, empty.count), (None, None));
        assert!(close(empty.rect.w, 2.0 * PILL_PAD + 3.0 * NAME_CHAR));
    }

    #[test]
    fn a_short_name_alone_is_in_the_middle_of_a_circle() {
        let strip = Strip {
            pills: vec![pill("1", false, 1), pill("3", true, 0)],
            ..Strip::default()
        };
        let placed = place(&strip, 1400.0);
        let (first, empty) = (&placed.pills[0], &placed.pills[1]);
        assert!(close(empty.rect.w, PILL_H));
        assert!(close(
            empty.name_at.0,
            empty.rect.x + (PILL_H - NAME_CHAR) / 2.0
        ));
        assert!(close(placed.width, empty.rect.x + PILL_H + PAD));
        // A pill wider than that starts its name at the padding.
        assert!(close(first.name_at.0, first.rect.x + PILL_PAD));
        assert!(close(pill_width(&strip.pills[1], Fit::Compact), PILL_H));
    }

    #[test]
    fn an_empty_compact_pill_has_no_count() {
        let pill = pill("web", false, 0);
        assert!(close(
            pill_width(&pill, Fit::Compact),
            2.0 * PILL_PAD + 3.0 * NAME_CHAR
        ));
    }

    #[test]
    fn a_compact_count_is_as_wide_as_its_digits() {
        let pill = pill("1", false, 12);
        let width = 2.0 * PILL_PAD + NAME_CHAR + NAME_GAP + 2.0 * NAME_CHAR;
        assert!(close(pill_width(&pill, Fit::Compact), width));
    }

    #[test]
    fn a_long_name_is_cut_with_an_ellipsis() {
        let strip = Strip {
            pills: vec![pill("development", true, 0), pill("eight888", false, 0)],
            ..Strip::default()
        };
        let placed = place(&strip, 1400.0);
        assert_eq!(placed.pills[0].name, "developm…");
        assert!(close(
            placed.pills[0].rect.w,
            2.0 * PILL_PAD + 9.0 * NAME_CHAR
        ));
        assert_eq!(placed.pills[1].name, "eight888");
    }

    #[test]
    fn an_empty_strip_has_no_pills_and_only_its_padding() {
        let placed = place(&Strip::default(), 1400.0);
        assert!(placed.pills.is_empty());
        assert_eq!(placed.left_out, None);
        assert_eq!(placed.fit, Fit::Full);
        assert!(close(placed.width, 2.0 * PAD));
    }

    fn strip() -> impl Strategy<Value = Strip> {
        let pill = ("[a-z]{1,12}", 0usize..=12);
        (
            prop::collection::vec(pill, 0..=14),
            any::<prop::sample::Index>(),
            any::<bool>(),
        )
            .prop_map(|(drafts, pick, any_visible)| {
                let visible = if any_visible && !drafts.is_empty() {
                    Some(pick.index(drafts.len()))
                } else {
                    None
                };
                let mut pills = Vec::new();
                for (index, (name, n)) in drafts.into_iter().enumerate() {
                    pills.push(Pill {
                        name,
                        visible: visible == Some(index),
                        apps: apps(n),
                    });
                }
                Strip {
                    pills,
                    ..Strip::default()
                }
            })
    }

    proptest! {
        #[test]
        fn nothing_leaves_the_strip(strip in strip(), max in 120.0f64..3000.0) {
            let placed = place(&strip, max);
            // One pill may be wider than a very narrow screen; nothing else may overflow.
            if placed.pills.len() > 1 || placed.left_out.is_some() {
                prop_assert!(placed.width <= max);
            }
            for pill in &placed.pills {
                prop_assert!(pill.rect.x >= 0.0 && pill.rect.x + pill.rect.w <= placed.width);
                prop_assert!(pill.rect.y >= 0.0 && pill.rect.y + pill.rect.h <= HEIGHT);
                let right = pill.rect.x + pill.rect.w;
                for icon in &pill.icons {
                    prop_assert!(icon.x >= pill.rect.x && icon.x + icon.w <= right);
                }
                if let Some((chip, _)) = pill.more {
                    prop_assert!(chip.x >= pill.rect.x && chip.x + chip.w <= right);
                }
                prop_assert!(pill.rect.w >= PILL_H);
                prop_assert!(pill.name_at.0 >= pill.rect.x + PILL_PAD);
                prop_assert!(pill.icons.len() <= MAX_ICONS);
                prop_assert!(pill.name.chars().count() <= NAME_MAX + 1);
            }
            if let Some((chip, hidden)) = placed.left_out {
                prop_assert!(chip.x >= 0.0 && chip.x + chip.w <= placed.width);
                prop_assert_eq!(hidden + placed.pills.len(), strip.pills.len());
            } else if placed.pills.len() > 1 {
                prop_assert_eq!(placed.pills.len(), strip.pills.len());
            }
            let visible = strip.pills.iter().position(|pill| pill.visible);
            if let Some(visible) = visible {
                prop_assert!(placed.pills.iter().any(|pill| pill.index == visible));
            }
        }

        #[test]
        fn pills_keep_their_order_and_do_not_overlap(strip in strip(), max in 120.0f64..3000.0) {
            let placed = place(&strip, max);
            for pair in placed.pills.windows(2) {
                prop_assert!(pair[0].index < pair[1].index);
                prop_assert!(pair[0].rect.x + pair[0].rect.w <= pair[1].rect.x);
            }
        }
    }
}
