//! The window's controls: a switch, a slider, a choice between labels and a choice
//! between colours. Each is a
//! canvas that asks for what it shows at every drawing, like the buttons, so a page
//! only has to hand it closures over the state.
//!
//! A control that is not `enabled` (locked by `init.lua`, or frozen by a file error)
//! is drawn dimmed and does not react.

use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use micwm_core::BorderColor;
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};

use crate::border::paint;

use crate::ffi::onboarding::{Align, Canvas, Painter, Pointer, Role, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::button::raised;
use crate::onboarding::pages::rect;
use crate::onboarding::style;

/// The size of a [`toggle`].
pub const TOGGLE: (f64, f64) = (34.0, 20.0);
/// The size of a [`slider`].
pub const SLIDER: (f64, f64) = (160.0, 20.0);
/// The height of [`segments`]; its width is the caller's.
pub const SEGMENTS_HEIGHT: f64 = 27.0;
/// The diameter of a swatch of [`swatches`].
pub const SWATCH: f64 = 20.0;
/// From one swatch to the next.
pub const SWATCH_STEP: f64 = 28.0;
/// The room around a swatch for the ring around the chosen one.
pub const SWATCH_MARGIN: f64 = RING_GAP + RING;
/// The height of [`swatches`]: a swatch and the ring around the chosen one.
pub const SWATCHES_HEIGHT: f64 = SWATCH + 2.0 * SWATCH_MARGIN;

/// How much of a control that does not react is left.
const DIMMED: f64 = 0.4;
/// The ledge under a knob and under the segments.
const LEDGE: f64 = 2.0;
/// A switch's knob, from the track's edge.
const KNOB_INSET: f64 = 3.0;
/// The side of a slider's knob.
const KNOB: f64 = 16.0;
/// A slider's track height.
const TRACK: f64 = 4.0;
/// Between a slider's knob and its track.
const TRACK_GAP: f64 = 3.0;
/// The corner radius of the segments.
const SEGMENTS_RADIUS: f64 = 8.0;
/// The width of the ring around the chosen swatch.
const RING: f64 = 2.0;
/// Between a swatch and its ring.
const RING_GAP: f64 = 1.5;

/// What a [`toggle`] shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switch {
    /// Whether it is on.
    pub on: bool,
    /// Whether a click flips it; a switch that is not enabled is dimmed.
    pub enabled: bool,
}

/// A switch, [`TOGGLE`] in size, that shows `state()` and calls `flip` on a click
/// while it is enabled.
pub fn toggle(
    mtm: MainThreadMarker,
    frame: Box2,
    state: impl Fn() -> Switch + 'static,
    flip: impl Fn() + 'static,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, frame);
    let state = Rc::new(state);
    let drawn = Rc::clone(&state);
    canvas.on_draw(move |p| draw_toggle(p, drawn()));
    canvas.on_click(move || {
        if state().enabled {
            flip();
        }
    });
    canvas
}

fn draw_toggle(p: &Painter, switch: Switch) {
    if !switch.enabled {
        p.set_alpha(DIMMED);
    }
    let (width, height) = (p.width(), p.height());
    let (track, knob) = if switch.on {
        (Role::Accent, Role::OnLabel)
    } else {
        (Role::Quaternary, Role::White)
    };
    p.fill(rect(0.0, 0.0, width, height), height / 2.0, track);
    let radius = height / 2.0 - KNOB_INSET;
    let x = if switch.on {
        width - height / 2.0
    } else {
        height / 2.0
    };
    let top = height / 2.0 - LEDGE / 2.0;
    if p.pressed() && switch.enabled {
        p.circle((x, top + LEDGE), radius, knob);
    } else {
        p.circle((x, top + LEDGE), radius, Role::Ledge);
        p.circle((x, top), radius, knob);
    }
}

/// What a [`slider`] reports.
pub struct SliderHandlers {
    /// The value under the pointer while the knob is dragged.
    pub preview: Box<dyn Fn(u32)>,
    /// The value the knob was let go at.
    pub commit: Box<dyn Fn(u32)>,
}

/// A slider over `range`, [`SLIDER`] in size. `face` gives the value and whether the
/// slider is enabled; a value beyond the range is drawn at the nearer end. While the
/// knob is dragged the slider shows the dragged value and passes it to `on.preview`;
/// on mouse up it passes it to `on.commit` and shows `face` again.
pub fn slider(
    mtm: MainThreadMarker,
    frame: Box2,
    range: RangeInclusive<u32>,
    face: impl Fn() -> (u32, bool) + 'static,
    on: SliderHandlers,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, frame);
    let face = Rc::new(face);
    let held = Rc::new(Cell::new(None));
    let (drawn, shown, limits) = (Rc::clone(&face), Rc::clone(&held), range.clone());
    canvas.on_draw(move |p| {
        let (value, enabled) = drawn();
        let part = slider_part(shown.get().unwrap_or(value), &limits);
        draw_slider(p, part, enabled, shown.get().is_some());
    });
    // The canvas owns the handler, so the handler must not own the canvas.
    let view = Weak::from_retained(&canvas);
    let travel = frame.w - KNOB;
    canvas.on_pointer(move |event| {
        let at = match event {
            Pointer::Down((x, _)) if face().1 => x,
            Pointer::Dragged((x, _)) | Pointer::Up((x, _)) if held.get().is_some() => x,
            Pointer::Down(_) | Pointer::Dragged(_) | Pointer::Up(_) | Pointer::Scrolled(_) => {
                return;
            }
        };
        let value = slider_value(at - KNOB / 2.0, travel, &range);
        match event {
            Pointer::Up(_) => {
                held.set(None);
                (on.commit)(value);
            }
            Pointer::Down(_) | Pointer::Dragged(_) | Pointer::Scrolled(_) => {
                held.set(Some(value));
                (on.preview)(value);
            }
        }
        if let Some(view) = view.load() {
            view.setNeedsDisplay(true);
        }
    });
    canvas
}

/// A slider with its knob `part` of the way along, sunk onto its ledge while `held`.
fn draw_slider(p: &Painter, part: f64, enabled: bool, held: bool) {
    if !enabled {
        p.set_alpha(DIMMED);
    }
    let (width, height) = (p.width(), p.height());
    let x = ((width - KNOB) * part).round();
    let y = (height - TRACK) / 2.0;
    let before = x - TRACK_GAP;
    if before > 0.0 {
        p.fill(rect(0.0, y, before, TRACK), TRACK / 2.0, Role::Accent);
    }
    let after = x + KNOB + TRACK_GAP;
    if after < width {
        let rest = rect(after, y, width - after, TRACK);
        p.fill(rest, TRACK / 2.0, Role::Quaternary);
    }
    let top = (height - KNOB - LEDGE) / 2.0;
    let face = if held {
        rect(x, top + LEDGE, KNOB, KNOB)
    } else {
        p.fill(
            rect(x, top + LEDGE, KNOB, KNOB),
            style::CAP_RADIUS,
            Role::Ledge,
        );
        rect(x, top, KNOB, KNOB)
    };
    p.fill(face, style::CAP_RADIUS, Role::Raised);
    p.stroke(face, style::CAP_RADIUS, Role::Tertiary, 1.0);
}

/// A choice between `labels`, drawn as joined segments [`SEGMENTS_HEIGHT`] tall.
/// `face` gives the chosen index and whether the choice is enabled; a click on
/// another segment calls `pick` with its index.
pub fn segments(
    mtm: MainThreadMarker,
    frame: Box2,
    labels: &'static [&'static str],
    face: impl Fn() -> (usize, bool) + 'static,
    pick: impl Fn(usize) + 'static,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, frame);
    let face = Rc::new(face);
    let drawn = Rc::clone(&face);
    canvas.on_draw(move |p| {
        let (chosen, enabled) = drawn();
        draw_segments(p, labels, chosen, enabled);
    });
    canvas.on_pointer(move |event| {
        let (x, y) = match event {
            Pointer::Up(at) => at,
            Pointer::Down(_) | Pointer::Dragged(_) | Pointer::Scrolled(_) => return,
        };
        let inside = x >= 0.0 && x <= frame.w && y >= 0.0 && y <= frame.h;
        let (chosen, enabled) = face();
        let index = segment_at(x, frame.w, labels.len());
        if inside && enabled && index != chosen {
            pick(index);
        }
    });
    canvas
}

fn draw_segments(p: &Painter, labels: &[&str], chosen: usize, enabled: bool) {
    if !enabled {
        p.set_alpha(DIMMED);
    }
    let (top, under) = raised(p, LEDGE);
    if let Some(under) = under {
        p.fill(under, SEGMENTS_RADIUS, Role::Ledge);
    }
    p.fill(top, SEGMENTS_RADIUS, Role::Raised);
    let width = top.w / count(labels.len().max(1));
    p.clipped(top, SEGMENTS_RADIUS, || {
        let x = top.x + width * count(chosen);
        p.fill(rect(x, top.y, width, top.h), 0.0, Role::Accent);
    });
    p.stroke(top, SEGMENTS_RADIUS, Role::Tertiary, 1.0);
    for (index, label) in labels.iter().enumerate() {
        let ink = if index == chosen {
            Role::OnLabel
        } else {
            Role::Secondary
        };
        let height = text_size(label, style::BUTTON_FONT).1;
        let at = (
            top.x + width * (count(index) + 0.5),
            (top.y + (top.h - height) / 2.0).round(),
        );
        p.text(label, at, (style::BUTTON_FONT, ink), Align::Center);
    }
}

/// What [`swatches`] shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swatches {
    /// The colours, left to right.
    pub colors: Vec<BorderColor>,
    /// The chosen one, ringed; `None` rings none.
    pub chosen: Option<usize>,
    /// Whether a click chooses; swatches that are not enabled are dimmed.
    pub enabled: bool,
}

/// The width [`swatches`] needs for `count` colours.
#[must_use]
pub fn swatches_width(count: usize) -> f64 {
    let steps = self::count(count.saturating_sub(1));
    steps * SWATCH_STEP + SWATCHES_HEIGHT
}

/// A choice between colours, drawn as discs [`SWATCH`] across in a canvas
/// [`SWATCHES_HEIGHT`] tall and [`swatches_width`] wide. `face` gives what is shown; a
/// click on another colour calls `pick` with it.
pub fn swatches(
    mtm: MainThreadMarker,
    frame: Box2,
    face: impl Fn() -> Swatches + 'static,
    pick: impl Fn(BorderColor) + 'static,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, frame);
    let face = Rc::new(face);
    let drawn = Rc::clone(&face);
    canvas.on_draw(move |p| draw_swatches(p, &drawn()));
    canvas.on_pointer(move |event| {
        let at = match event {
            Pointer::Up(at) => at,
            Pointer::Down(_) | Pointer::Dragged(_) | Pointer::Scrolled(_) => return,
        };
        let shown = face();
        let Some(index) = swatch_at(at, shown.colors.len()) else {
            return;
        };
        let Some(color) = shown.colors.get(index) else {
            return;
        };
        if shown.enabled && shown.chosen != Some(index) {
            pick(*color);
        }
    });
    canvas
}

/// The center of swatch `index` in the canvas of [`swatches`].
fn swatch_center(index: usize) -> (f64, f64) {
    let edge = SWATCH_MARGIN + SWATCH / 2.0;
    (edge + count(index) * SWATCH_STEP, edge)
}

fn draw_swatches(p: &Painter, shown: &Swatches) {
    if !shown.enabled {
        p.set_alpha(DIMMED);
    }
    let radius = SWATCH / 2.0;
    for (index, color) in shown.colors.iter().enumerate() {
        let center = swatch_center(index);
        p.disc(center, radius, paint(*color));
        // A pale colour would otherwise end where the card begins.
        let disc = rect(center.0 - radius, center.1 - radius, SWATCH, SWATCH);
        p.stroke(disc, radius, Role::Quaternary, 1.0);
        if shown.chosen == Some(index) {
            let out = radius + SWATCH_MARGIN;
            let ring = rect(center.0 - out, center.1 - out, 2.0 * out, 2.0 * out);
            p.stroke(ring, out, Role::Label, RING);
        }
    }
}

/// Which of `count` swatches holds the point `at` in the canvas of [`swatches`]: the
/// one whose disc, with half the room to its neighbours, is under it.
#[must_use]
pub fn swatch_at(at: (f64, f64), count: usize) -> Option<usize> {
    if at.1 < 0.0 || at.1 > SWATCHES_HEIGHT {
        return None;
    }
    for index in 0..count {
        let center = swatch_center(index).0;
        if (at.0 - center).abs() <= SWATCH_STEP / 2.0 {
            return Some(index);
        }
    }
    None
}

/// A count as a float; counts here are small.
fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The value of a slider `width` points wide over `range`, for a pointer `x` points
/// from its left end: the nearest whole value, the ends for a pointer beyond them.
#[must_use]
pub fn slider_value(x: f64, width: f64, range: &RangeInclusive<u32>) -> u32 {
    let mut nearest = *range.start();
    let mut least = f64::INFINITY;
    for value in range.clone() {
        let off = (slider_part(value, range) * width - x).abs();
        if off < least {
            least = off;
            nearest = value;
        }
    }
    nearest
}

/// How far along its travel a slider's knob is for `value`, from 0 to 1. A value
/// beyond the range sits at the nearer end.
#[must_use]
pub fn slider_part(value: u32, range: &RangeInclusive<u32>) -> f64 {
    let (start, end) = (*range.start(), *range.end());
    if end <= start {
        return 0.0;
    }
    let value = value.clamp(start, end);
    f64::from(value - start) / f64::from(end - start)
}

/// Which of `count` equal segments across `width` points holds `x`; the first or the
/// last for a point beyond them.
#[must_use]
pub fn segment_at(x: f64, width: f64, count: usize) -> usize {
    let each = width / self::count(count.max(1));
    for index in 0..count {
        if x < each * self::count(index + 1) {
            return index;
        }
    }
    count.saturating_sub(1)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_slider_reads_its_ends_and_its_middle() {
        assert_eq!(slider_value(0.0, 144.0, &(0..=48)), 0);
        assert_eq!(slider_value(144.0, 144.0, &(0..=48)), 48);
        assert_eq!(slider_value(72.0, 144.0, &(0..=48)), 24);
        assert_eq!(slider_value(72.0, 144.0, &(1..=20)), 11);
    }

    #[test]
    fn a_slider_stops_at_its_ends() {
        assert_eq!(slider_value(-30.0, 144.0, &(1..=20)), 1);
        assert_eq!(slider_value(500.0, 144.0, &(1..=20)), 20);
    }

    #[test]
    fn a_slider_rounds_to_the_nearest_value() {
        // Three points a value: 4 is from 10.5 to 13.5.
        assert_eq!(slider_value(10.4, 144.0, &(0..=48)), 3);
        assert_eq!(slider_value(10.6, 144.0, &(0..=48)), 4);
        assert_eq!(slider_value(13.4, 144.0, &(0..=48)), 4);
    }

    #[test]
    fn a_slider_without_room_or_values_reads_its_start() {
        assert_eq!(slider_value(10.0, 0.0, &(3..=9)), 3);
        assert_eq!(slider_value(10.0, 144.0, &(7..=7)), 7);
        assert_eq!(slider_value(f64::NAN, 144.0, &(3..=9)), 3);
    }

    #[test]
    fn a_knob_sits_where_its_value_is() {
        assert!(slider_part(0, &(0..=48)).abs() < 1e-9);
        assert!((slider_part(12, &(0..=48)) - 0.25).abs() < 1e-9);
        assert!((slider_part(48, &(0..=48)) - 1.0).abs() < 1e-9);
        assert!((slider_part(20, &(1..=20)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_knob_stays_at_the_end_for_a_value_beyond_the_range() {
        assert!((slider_part(120, &(0..=48)) - 1.0).abs() < 1e-9);
        assert!(slider_part(0, &(1..=20)).abs() < 1e-9);
        assert!(slider_part(5, &(5..=5)).abs() < 1e-9);
    }

    #[test]
    fn a_point_is_in_the_segment_it_is_over() {
        assert_eq!(segment_at(0.0, 120.0, 2), 0);
        assert_eq!(segment_at(59.0, 120.0, 2), 0);
        assert_eq!(segment_at(60.0, 120.0, 2), 1);
        assert_eq!(segment_at(119.0, 120.0, 2), 1);
        assert_eq!(segment_at(50.0, 120.0, 3), 1);
    }

    #[test]
    fn a_point_beyond_the_segments_is_in_the_nearest() {
        assert_eq!(segment_at(-5.0, 120.0, 3), 0);
        assert_eq!(segment_at(120.0, 120.0, 3), 2);
        assert_eq!(segment_at(900.0, 120.0, 3), 2);
        assert_eq!(segment_at(10.0, 120.0, 0), 0);
    }

    #[test]
    fn a_point_is_on_the_swatch_it_is_over() {
        let middle = SWATCHES_HEIGHT / 2.0;
        assert_eq!(swatch_at((middle, middle), 5), Some(0));
        assert_eq!(swatch_at((middle + SWATCH_STEP, middle), 5), Some(1));
        assert_eq!(swatch_at((middle + 4.0 * SWATCH_STEP, 1.0), 5), Some(4));
        assert_eq!(swatch_at((middle + SWATCH_STEP - 13.0, middle), 5), Some(1));
    }

    #[test]
    fn a_point_beside_the_swatches_is_on_none() {
        let middle = SWATCHES_HEIGHT / 2.0;
        assert_eq!(swatch_at((middle + 5.0 * SWATCH_STEP, middle), 5), None);
        assert_eq!(swatch_at((-20.0, middle), 5), None);
        assert_eq!(swatch_at((middle, -1.0), 5), None);
        assert_eq!(swatch_at((middle, SWATCHES_HEIGHT + 1.0), 5), None);
        assert_eq!(swatch_at((middle, middle), 0), None);
    }

    #[test]
    fn the_swatches_are_as_wide_as_their_discs_and_rings() {
        assert!((swatches_width(1) - SWATCHES_HEIGHT).abs() < 1e-9);
        let five = SWATCHES_HEIGHT + 4.0 * SWATCH_STEP;
        assert!((swatches_width(5) - five).abs() < 1e-9);
        assert!((swatches_width(0) - SWATCHES_HEIGHT).abs() < 1e-9);
    }

    proptest! {
        #[test]
        fn a_swatch_is_one_of_them(x in -500.0f64..500.0, count in 0usize..8) {
            let middle = SWATCHES_HEIGHT / 2.0;
            if let Some(index) = swatch_at((x, middle), count) {
                prop_assert!(index < count);
            }
        }

        #[test]
        fn a_slider_value_is_in_its_range(
            x in -500.0f64..500.0,
            start in 0u32..50,
            span in 0u32..60,
        ) {
            let range = start..=start + span;
            prop_assert!(range.contains(&slider_value(x, 144.0, &range)));
        }

        #[test]
        fn a_knob_at_a_value_reads_that_value(
            start in 0u32..50,
            span in 1u32..60,
            step in 0u32..60,
        ) {
            let range = start..=start + span;
            let value = start + step.min(span);
            let x = slider_part(value, &range) * 144.0;
            prop_assert_eq!(slider_value(x, 144.0, &range), value);
        }

        #[test]
        fn a_segment_is_one_of_them(x in -500.0f64..500.0, count in 1usize..6) {
            prop_assert!(segment_at(x, 120.0, count) < count);
        }
    }
}
