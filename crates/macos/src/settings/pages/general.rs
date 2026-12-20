//! The General page: gaps, the default layout, the focus border, the workspace strip,
//! starting at login and telemetry.
//!
//! Two cards of rows, a setting each: the settings of `settings.json` in the first,
//! what the app itself keeps in the second. A setting `init.lua` assigned is dimmed
//! and says so; a line under the first card says what that means.

use std::cell::Cell;
use std::ops::RangeInclusive;
use std::rc::Rc;

use micwm_core::{BorderColor, BorderStyle, LayoutKind};
use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};

use super::{frame, heading, row};
use crate::ffi::onboarding::{Canvas, Painter, Role};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::config::{CRASHES, USAGE};
use crate::onboarding::pages::draw::card;
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::controls::{self, SliderHandlers, Swatches, Switch};
use crate::settings::state::State;
use crate::settings::{Change, Locks, Page, Telemetry};

/// The height of a row: ten of them, the line about locked rows and the error banner
/// fit the window.
const ROW: f64 = 28.0;
/// The widest gaps the slider reaches; the file may hold more.
const GAPS: RangeInclusive<u32> = 0..=48;
/// The layouts, in the order of their segments.
const LAYOUTS: [&str; 2] = ["bsp", "niri"];
/// The width of the layouts' segments.
const LAYOUTS_WIDTH: f64 = 104.0;
/// The room for a slider's value, left of the slider.
const VALUE_GAP: f64 = 10.0;
/// The widest value a slider shows, for the note left of it: "48 pt".
const VALUE_WIDTH: f64 = 36.0;
/// What the workspace strip's row says after its name.
const HUD_HINT: &str = "Shows workspaces while the modifier is held";
/// The note on a telemetry choice the environment refuses.
const REFUSED: &str = "turned off by the environment";

/// The palette's tomato, amber, leaf and mint, as border colours.
const TOMATO: BorderColor = rgb(0xff, 0x63, 0x47);
const AMBER: BorderColor = rgb(0xf6, 0xba, 0x41);
const LEAF: BorderColor = rgb(0x60, 0xc9, 0x70);
const MINT: BorderColor = rgb(0xce, 0xff, 0xea);
/// The colours offered for the border: the system's accent, then the palette's.
const PRESETS: [BorderColor; 5] = [BorderColor::Accent, TOMATO, AMBER, LEAF, MINT];

const fn rgb(red: u8, green: u8, blue: u8) -> BorderColor {
    BorderColor::Rgb { red, green, blue }
}

/// A row of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// The gaps: a slider.
    Gaps,
    /// The layout of new workspaces: a choice.
    DefaultLayout,
    /// Whether the focused window has a border: a switch.
    Border,
    /// The border's width: a slider.
    BorderWidth,
    /// The border's corner radius: a slider.
    BorderRadius,
    /// The border's colour: swatches.
    BorderColor,
    /// Whether the workspaces show while the workspace modifier is held: a switch.
    Hud,
    /// Whether micwm starts at login: a switch.
    Login,
    /// Whether anonymous usage is shared: a switch.
    Usage,
    /// Whether crash reports are sent: a switch.
    Crashes,
}

/// The rows of the second card: what the app keeps outside `settings.json`.
const APP_ROWS: [Row; 3] = [Row::Login, Row::Usage, Row::Crashes];

/// The rows of the first card, top to bottom: the border's width, radius and colour
/// exist only while the border is on, and the workspace strip comes after them.
#[must_use]
pub fn rows(border_on: bool) -> Vec<Row> {
    let mut rows = vec![Row::Gaps, Row::DefaultLayout, Row::Border];
    if border_on {
        rows.extend([Row::BorderWidth, Row::BorderRadius, Row::BorderColor]);
    }
    rows.push(Row::Hud);
    rows
}

/// The colours the border can be given, left to right: the five presets, then
/// `current` when it is none of them, so a colour written into `settings.json` by hand
/// is shown and kept.
#[must_use]
pub fn swatches(current: Option<BorderColor>) -> Vec<BorderColor> {
    let mut colors = PRESETS.to_vec();
    if let Some(current) = current
        && !colors.contains(&current)
    {
        colors.push(current);
    }
    colors
}

/// A row and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    row: Row,
    frame: Box2,
    /// Whether it is its card's first row, which has no line above it.
    first: bool,
}

/// Where everything on the page is.
#[derive(Debug, Clone, PartialEq)]
struct Layout {
    /// The cards, top to bottom.
    cards: [Box2; 2],
    /// Every row of both cards.
    slots: Vec<Slot>,
    /// Whether the line that explains locked rows is under the first card.
    explained: bool,
}

/// One card's rows from `top`: the card, and its rows appended to `slots`.
fn stack(top: f64, rows: &[Row], slots: &mut Vec<Slot>) -> Box2 {
    let mut height = 0.0;
    for row in rows {
        let frame = row::card(top + height, ROW);
        slots.push(Slot {
            row: *row,
            frame,
            first: height == 0.0,
        });
        height += ROW;
    }
    row::card(top, height)
}

/// Lays the page out for the first card's `rows`; `explained` leaves room under that
/// card for the line about locked rows.
fn layout(rows: &[Row], explained: bool) -> Layout {
    let mut slots = Vec::new();
    let first = stack(row::TOP, rows, &mut slots);
    let between = if explained {
        row::why_locked_height() + style::CARD_GAP
    } else {
        style::CARD_GAP
    };
    let second = stack(first.y + first.h + between, &APP_ROWS, &mut slots);
    Layout {
        cards: [first, second],
        slots,
        explained,
    }
}

/// Whether `init.lua` assigned what `row` changes.
const fn locked(row: Row, locks: &Locks) -> bool {
    match row {
        Row::Gaps => locks.gaps,
        Row::DefaultLayout => locks.default_layout,
        Row::Border | Row::BorderWidth | Row::BorderRadius | Row::BorderColor => locks.border,
        Row::Hud => locks.hud,
        Row::Login | Row::Usage | Row::Crashes => false,
    }
}

/// The range of a row with a slider.
const fn range(row: Row) -> Option<RangeInclusive<u32>> {
    match row {
        Row::Gaps => Some(GAPS),
        Row::BorderWidth => Some(BorderStyle::WIDTHS),
        Row::BorderRadius => Some(BorderStyle::RADII),
        Row::DefaultLayout
        | Row::Border
        | Row::BorderColor
        | Row::Hud
        | Row::Login
        | Row::Usage
        | Row::Crashes => None,
    }
}

/// The size of a row's control; `colors` is how many swatches there are.
fn control_size(row: Row, colors: usize) -> (f64, f64) {
    match row {
        Row::Gaps | Row::BorderWidth | Row::BorderRadius => controls::SLIDER,
        Row::DefaultLayout => (LAYOUTS_WIDTH, controls::SEGMENTS_HEIGHT),
        Row::Border | Row::Hud | Row::Login | Row::Usage | Row::Crashes => controls::TOGGLE,
        Row::BorderColor => (controls::swatches_width(colors), controls::SWATCHES_HEIGHT),
    }
}

/// Where a row's control is. The swatches' canvas has room for a ring around each
/// disc; it is moved right by that room, so the last disc ends where the other
/// controls end.
fn control_frame(slot: &Slot, colors: usize) -> Box2 {
    let frame = row::control(slot.frame, control_size(slot.row, colors));
    match slot.row {
        Row::BorderColor => rect(frame.x + controls::SWATCH_MARGIN, frame.y, frame.w, frame.h),
        Row::Gaps
        | Row::DefaultLayout
        | Row::Border
        | Row::BorderWidth
        | Row::BorderRadius
        | Row::Hud
        | Row::Login
        | Row::Usage
        | Row::Crashes => frame,
    }
}

/// What the page's closures share.
struct View {
    state: Rc<State>,
    /// The page's canvas, to draw a slider's value again while it is dragged.
    page: Weak<Canvas>,
    /// The swatches, as they were when the page was built.
    colors: Vec<BorderColor>,
    /// The value of the slider that is being dragged.
    held: Cell<Option<(Row, u32)>>,
}

impl View {
    /// The border as it is, or as it would be turned on.
    fn style(&self) -> BorderStyle {
        self.state.snapshot().values.border.unwrap_or_default()
    }

    /// The number a row with a slider stands at.
    fn value(&self, row: Row) -> u32 {
        match row {
            Row::Gaps => self.state.snapshot().values.gaps,
            Row::BorderWidth => self.style().width,
            Row::BorderRadius => self.style().radius,
            Row::DefaultLayout
            | Row::Border
            | Row::BorderColor
            | Row::Hud
            | Row::Login
            | Row::Usage
            | Row::Crashes => 0,
        }
    }

    /// Whether a switch's row is on.
    fn on(&self, row: Row) -> bool {
        match row {
            Row::Border => self.state.snapshot().values.border.is_some(),
            Row::Hud => self.state.snapshot().values.hud,
            Row::Login => self.state.login.get(),
            Row::Usage => self.state.telemetry.get().usage,
            Row::Crashes => self.state.telemetry.get().crashes,
            Row::Gaps
            | Row::DefaultLayout
            | Row::BorderWidth
            | Row::BorderRadius
            | Row::BorderColor => false,
        }
    }

    /// Why a row's control does not react, apart from a file error.
    fn note(&self, row: Row) -> Option<&'static str> {
        if locked(row, &self.state.snapshot().locks) {
            return Some(row::LOCKED);
        }
        match row {
            Row::Usage | Row::Crashes if !self.state.telemetry_allowed() => Some(REFUSED),
            Row::Gaps
            | Row::DefaultLayout
            | Row::Border
            | Row::BorderWidth
            | Row::BorderRadius
            | Row::BorderColor
            | Row::Hud
            | Row::Login
            | Row::Usage
            | Row::Crashes => None,
        }
    }

    fn enabled(&self, row: Row) -> bool {
        self.note(row).is_none() && !self.state.frozen()
    }

    fn repaint(&self) {
        if let Some(page) = self.page.load() {
            page.setNeedsDisplay(true);
        }
    }

    /// A slider was let go at `value`. The file is written only for another value.
    fn commit(&self, row: Row, value: u32) {
        self.held.set(None);
        if value == self.value(row) {
            self.repaint();
            return;
        }
        let style = self.style();
        let change = match row {
            Row::Gaps => Change::Gaps(value),
            Row::BorderWidth => Change::Border(Some(BorderStyle {
                width: value,
                ..style
            })),
            Row::BorderRadius => Change::Border(Some(BorderStyle {
                radius: value,
                ..style
            })),
            Row::DefaultLayout
            | Row::Border
            | Row::BorderColor
            | Row::Hud
            | Row::Login
            | Row::Usage
            | Row::Crashes => return,
        };
        self.state.apply(change);
    }

    /// A switch was clicked.
    fn flip(&self, row: Row) {
        let telemetry = self.state.telemetry.get();
        match row {
            Row::Border => {
                let border = match self.state.snapshot().values.border {
                    Some(_) => None,
                    None => Some(BorderStyle::default()),
                };
                self.state.apply(Change::Border(border));
            }
            Row::Hud => {
                let hud = self.state.snapshot().values.hud;
                self.state.apply(Change::Hud(!hud));
            }
            Row::Login => self.set_login(!self.state.login.get()),
            Row::Usage => self.set_telemetry(Telemetry {
                usage: !telemetry.usage,
                ..telemetry
            }),
            Row::Crashes => self.set_telemetry(Telemetry {
                crashes: !telemetry.crashes,
                ..telemetry
            }),
            Row::Gaps
            | Row::DefaultLayout
            | Row::BorderWidth
            | Row::BorderRadius
            | Row::BorderColor => {}
        }
    }

    /// Starts micwm at login, or stops doing so; the switch moves only when that
    /// worked, and the banner says why when it did not.
    fn set_login(&self, login: bool) {
        match (self.state.actions.set_login)(login) {
            Ok(()) => {
                self.state.login.set(login);
                self.state.set_error(None);
            }
            Err(message) => self.state.set_error(Some(message)),
        }
    }

    /// Writes the telemetry choices, like [`View::set_login`].
    fn set_telemetry(&self, telemetry: Telemetry) {
        match (self.state.actions.set_telemetry)(telemetry) {
            Ok(()) => {
                self.state.telemetry.set(telemetry);
                self.state.set_error(None);
            }
            Err(message) => self.state.set_error(Some(message)),
        }
    }

    /// What a row says.
    fn text(&self, row: Row) -> row::Text<'static> {
        let note = self.note(row);
        let (label, hint) = match row {
            Row::Gaps => ("Gaps", None),
            Row::DefaultLayout => ("Default layout", None),
            Row::Border => ("Focus border", None),
            Row::BorderWidth => ("Border width", None),
            Row::BorderRadius => ("Border radius", None),
            Row::BorderColor => ("Border colour", None),
            Row::Hud => ("Workspace strip", Some(HUD_HINT)),
            Row::Login => ("Start at login", None),
            Row::Usage => (USAGE.0, Some(USAGE.1)),
            Row::Crashes => (CRASHES.0, Some(CRASHES.1)),
        };
        row::Text {
            label,
            // The note takes the hint's room.
            hint: hint.filter(|_| note.is_none()),
            note,
            dimmed: note.is_some(),
        }
    }
}

/// Builds the page from the state.
pub fn build(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, frame());
    let snapshot = state.snapshot();
    let border = snapshot.values.border;
    let view = Rc::new(View {
        state: Rc::clone(state),
        page: Weak::from_retained(&page),
        colors: swatches(border.map(|style| style.color)),
        held: Cell::new(None),
    });
    let first = rows(border.is_some());
    let mut explained = false;
    for row in &first {
        explained = explained || locked(*row, &snapshot.locks);
    }
    let layout = layout(&first, explained);
    for slot in &layout.slots {
        let frame = control_frame(slot, view.colors.len());
        page.addSubview(&control(mtm, &view, slot.row, frame));
    }
    page.on_draw(move |p| draw(p, &view, &layout));
    page
}

fn draw(p: &Painter, view: &View, layout: &Layout) {
    heading(p, Page::General);
    for frame in layout.cards {
        card(p, frame);
    }
    for slot in &layout.slots {
        if !slot.first {
            row::separator(p, slot.frame);
        }
        let control = control_frame(slot, view.colors.len());
        let right = value(p, view, slot, control.x);
        row::draw(p, slot.frame, &view.text(slot.row), right);
    }
    if layout.explained {
        let [first, _] = layout.cards;
        row::why_locked(p, first.y + first.h);
    }
}

/// Draws the value of a row with a slider, ending left of the slider at `left`;
/// returns the left edge of what the row has at its right.
fn value(p: &Painter, view: &View, slot: &Slot, left: f64) -> f64 {
    if range(slot.row).is_none() {
        return left;
    }
    let value = match view.held.get() {
        Some((row, value)) if row == slot.row => value,
        Some(_) | None => view.value(slot.row),
    };
    let role = if view.note(slot.row).is_some() {
        Role::Tertiary
    } else {
        Role::Secondary
    };
    let right = left - VALUE_GAP;
    let top = row::text_top(slot.frame, style::BODY);
    let start = row::text_ending(p, &format!("{value} pt"), right, top, (style::BODY, role));
    start.min(right - VALUE_WIDTH)
}

/// A row's control at `frame`.
fn control(mtm: MainThreadMarker, view: &Rc<View>, row: Row, frame: Box2) -> Retained<Canvas> {
    match row {
        Row::Gaps | Row::BorderWidth | Row::BorderRadius => slider(mtm, view, row, frame),
        Row::DefaultLayout => layouts(mtm, view, frame),
        Row::Border | Row::Hud | Row::Login | Row::Usage | Row::Crashes => {
            switch(mtm, view, row, frame)
        }
        Row::BorderColor => colors(mtm, view, frame),
    }
}

fn slider(mtm: MainThreadMarker, view: &Rc<View>, row: Row, frame: Box2) -> Retained<Canvas> {
    let (shown, previewed, committed) = (Rc::clone(view), Rc::clone(view), Rc::clone(view));
    let on = SliderHandlers {
        preview: Box::new(move |value| {
            previewed.held.set(Some((row, value)));
            previewed.repaint();
        }),
        commit: Box::new(move |value| committed.commit(row, value)),
    };
    let face = move || (shown.value(row), shown.enabled(row));
    controls::slider(mtm, frame, range(row).unwrap_or(GAPS), face, on)
}

fn layouts(mtm: MainThreadMarker, view: &Rc<View>, frame: Box2) -> Retained<Canvas> {
    let (shown, picked) = (Rc::clone(view), Rc::clone(view));
    let face = move || {
        let chosen = match shown.state.snapshot().values.default_layout {
            LayoutKind::Bsp => 0,
            LayoutKind::Niri => 1,
        };
        (chosen, shown.enabled(Row::DefaultLayout))
    };
    controls::segments(mtm, frame, &LAYOUTS, face, move |index| {
        let layout = if index == 0 {
            LayoutKind::Bsp
        } else {
            LayoutKind::Niri
        };
        picked.state.apply(Change::DefaultLayout(layout));
    })
}

fn switch(mtm: MainThreadMarker, view: &Rc<View>, row: Row, frame: Box2) -> Retained<Canvas> {
    let (shown, flipped) = (Rc::clone(view), Rc::clone(view));
    let face = move || Switch {
        on: shown.on(row),
        enabled: shown.enabled(row),
    };
    controls::toggle(mtm, frame, face, move || flipped.flip(row))
}

fn colors(mtm: MainThreadMarker, view: &Rc<View>, frame: Box2) -> Retained<Canvas> {
    let (shown, picked) = (Rc::clone(view), Rc::clone(view));
    let face = move || {
        let current = shown.style().color;
        Swatches {
            colors: shown.colors.clone(),
            chosen: shown.colors.iter().position(|color| *color == current),
            enabled: shown.enabled(Row::BorderColor),
        }
    };
    controls::swatches(mtm, frame, face, move |color| {
        let style = BorderStyle {
            color,
            ..picked.style()
        };
        picked.state.apply(Change::Border(Some(style)));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_rows_exist_only_while_the_border_is_on() {
        assert_eq!(
            rows(false),
            vec![Row::Gaps, Row::DefaultLayout, Row::Border, Row::Hud]
        );
        assert_eq!(
            rows(true),
            vec![
                Row::Gaps,
                Row::DefaultLayout,
                Row::Border,
                Row::BorderWidth,
                Row::BorderRadius,
                Row::BorderColor,
                Row::Hud,
            ]
        );
    }

    #[test]
    fn the_fullest_page_ends_above_the_banner() {
        let layout = layout(&rows(true), true);
        let [first, second] = layout.cards;
        assert!(first.y + first.h < second.y);
        let bottom = second.y + second.h;
        let banner = crate::settings::pages::banner_frame().y;
        assert!(bottom + style::CARD_GAP <= banner, "{bottom} {banner}");
    }

    #[test]
    fn the_strip_row_says_what_it_does_and_ends_before_its_switch() {
        let layout = layout(&rows(true), false);
        let mut seen = false;
        for slot in &layout.slots {
            if slot.row != Row::Hud {
                continue;
            }
            seen = true;
            let text = row::Text {
                label: "Workspace strip",
                hint: Some(HUD_HINT),
                note: None,
                dimmed: false,
            };
            let end = row::text_end(slot.frame, &text);
            let switch = control_frame(slot, PRESETS.len()).x;
            assert!(end + row::NOTE_GAP <= switch, "{end} {switch}");
        }
        assert!(seen);
    }

    #[test]
    fn every_control_fits_its_row() {
        let mut all = rows(true);
        all.extend(APP_ROWS);
        for row in all {
            let (_, height) = control_size(row, PRESETS.len() + 1);
            assert!(height <= ROW, "{row:?}");
        }
    }

    #[test]
    fn the_strip_row_is_locked_by_its_own_lock_only() {
        let locks = Locks {
            hud: true,
            ..Locks::default()
        };
        for row in rows(true) {
            assert_eq!(locked(row, &locks), row == Row::Hud, "{row:?}");
        }
        let locks = Locks {
            gaps: true,
            default_layout: true,
            border: true,
            ..Locks::default()
        };
        assert!(!locked(Row::Hud, &locks));
    }

    #[test]
    fn a_preset_colour_adds_no_swatch() {
        assert_eq!(swatches(None), PRESETS.to_vec());
        assert_eq!(swatches(Some(BorderColor::Accent)), PRESETS.to_vec());
        assert_eq!(swatches(Some(LEAF)), PRESETS.to_vec());
    }

    #[test]
    fn another_colour_is_the_last_swatch() {
        let custom = rgb(0x12, 0x34, 0x56);
        let mut expected = PRESETS.to_vec();
        expected.push(custom);
        assert_eq!(swatches(Some(custom)), expected);
    }

    #[test]
    fn the_presets_are_the_accent_and_the_palette() {
        assert_eq!(PRESETS[0], BorderColor::Accent);
        assert_eq!(PRESETS[1], rgb(255, 99, 71));
        assert_eq!(PRESETS[4], rgb(206, 255, 234));
    }

    #[test]
    fn a_locked_border_locks_every_border_row() {
        let locks = Locks {
            border: true,
            ..Locks::default()
        };
        for row in rows(true) {
            let expected = row != Row::Gaps && row != Row::DefaultLayout && row != Row::Hud;
            assert_eq!(locked(row, &locks), expected, "{row:?}");
        }
        for row in APP_ROWS {
            assert!(!locked(row, &locks), "{row:?}");
        }
        let locks = Locks {
            gaps: true,
            default_layout: true,
            ..Locks::default()
        };
        assert!(locked(Row::Gaps, &locks));
        assert!(locked(Row::DefaultLayout, &locks));
        assert!(!locked(Row::BorderColor, &locks));
    }

    #[test]
    fn only_the_rows_with_a_slider_have_a_range() {
        assert_eq!(range(Row::Gaps), Some(0..=48));
        assert_eq!(range(Row::BorderWidth), Some(1..=20));
        assert_eq!(range(Row::BorderRadius), Some(0..=40));
        assert_eq!(range(Row::Border), None);
        assert_eq!(range(Row::Login), None);
    }
}
