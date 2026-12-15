//! One builder per step. A page is a canvas that draws its illustration and texts, with
//! its buttons as subviews. Pages are laid out with fixed frames.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::ffi::onboarding::{
    Align, Canvas, Font, Painter, Role, scroll_view, text_size, wrapped_height,
};
use crate::onboarding::art::{self, Box2};
use crate::onboarding::content::{Autostart, Checker, ConfigFile, KeyPart, KeyRow};
use crate::onboarding::style;
use crate::onboarding::window::{Copied, Event, State, Step};

/// Sends what the user did to the window.
pub type Dispatch = Rc<dyn Fn(Event)>;

/// The command shown on the config step.
pub const RELOAD: &str = "micwm reload";
/// The command that installs the launch agent.
pub const INSTALL: &str = "scripts/install.sh --yes";

/// A rectangle.
#[must_use]
pub const fn rect(x: f64, y: f64, w: f64, h: f64) -> Box2 {
    Box2 { x, y, w, h }
}

/// A count as a float; counts here are small.
fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The frame of every page: the window above the footer.
#[must_use]
pub const fn page_frame() -> Box2 {
    rect(0.0, 0.0, style::WIDTH, style::HEIGHT - style::FOOTER_HEIGHT)
}

/// Builds the page of a step.
#[must_use]
pub fn build(
    mtm: MainThreadMarker,
    step: Step,
    state: &Rc<State>,
    dispatch: &Dispatch,
) -> Retained<Canvas> {
    match step {
        Step::Tiling => tiling(mtm, state),
        Step::Workspaces => workspaces(mtm, state),
        Step::Permission => permission(mtm, state, dispatch),
        Step::Keys => keys(mtm, &state.content.keys, &state.content.keys_note),
        Step::Config => config(mtm, state, dispatch),
    }
}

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

// --- Buttons ---

/// How a button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The primary button: filled.
    Filled,
    /// A secondary button: outlined.
    Bordered,
    /// Text only.
    Plain,
    /// Underlined text.
    Link,
}

/// What a button shows right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    /// The label.
    pub label: String,
    /// Whether a click does anything; a disabled button is dimmed.
    pub enabled: bool,
    /// Green instead of the label color (filled buttons).
    pub accent: bool,
    /// Whether it is drawn at all.
    pub visible: bool,
}

impl Face {
    /// An enabled, visible, plain face.
    #[must_use]
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_owned(),
            enabled: true,
            accent: false,
            visible: true,
        }
    }
}

/// A button at `frame` whose face is asked for at each drawing.
pub fn button(
    mtm: MainThreadMarker,
    frame: Box2,
    look: Look,
    face: impl Fn() -> Face + 'static,
    on: impl Fn() + 'static,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, frame);
    let face = Rc::new(face);
    let drawn = Rc::clone(&face);
    canvas.on_draw(move |p| draw_button(p, look, &drawn()));
    canvas.on_click(move || {
        let face = face();
        if face.enabled && face.visible {
            on();
        }
    });
    canvas
}

/// The width a button needs for a label.
#[must_use]
pub fn button_width(label: &str, look: Look) -> f64 {
    let font = match look {
        Look::Filled => style::STRONG,
        Look::Bordered | Look::Plain | Look::Link => style::BUTTON_FONT,
    };
    text_size(label, font).0 + 28.0
}

fn draw_button(p: &Painter, look: Look, face: &Face) {
    if !face.visible {
        return;
    }
    if p.pressed() {
        p.set_alpha(0.7);
    }
    let full = rect(0.0, 0.0, p.width(), p.height());
    let (font, ink) = match look {
        Look::Filled => {
            let (fill, ink) = if !face.enabled {
                (Role::Quaternary, Role::Tertiary)
            } else if face.accent {
                (Role::Green, Role::White)
            } else {
                (Role::Label, Role::OnLabel)
            };
            p.fill(full, style::BUTTON_RADIUS, fill);
            (style::STRONG, ink)
        }
        Look::Bordered => {
            p.fill(full, style::BUTTON_RADIUS, Role::Raised);
            p.stroke(full, style::BUTTON_RADIUS, Role::Separator, 1.0);
            (style::BUTTON_FONT, Role::Label)
        }
        Look::Plain | Look::Link => (style::BUTTON_FONT, Role::Label),
    };
    let height = text_size(&face.label, font).1;
    let top = ((p.height() - height) / 2.0).round();
    let width = p.text(
        &face.label,
        (p.width() / 2.0, top),
        (font, ink),
        Align::Center,
    );
    if look == Look::Link {
        let y = top + height - 1.5;
        let x = (p.width() - width) / 2.0;
        p.line(&[(x, y), (x + width, y)], 1.0, ink);
    }
}

// --- Shared drawing ---

fn line_height(font: Font) -> f64 {
    text_size("Ag", font).1
}

/// The title centered at `top` and the body wrapped under it at `wrap` points.
fn heading(p: &Painter, top: f64, title: &str, body: Option<(&str, f64)>) {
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

fn card(p: &Painter, frame: Box2) {
    p.fill(frame, style::CARD_RADIUS, Role::Card);
    p.stroke(frame, style::CARD_RADIUS, Role::Separator, 1.0);
}

/// A small window outline with a title bar, as in the permission and config art.
fn window_glyph(p: &Painter, frame: Box2) {
    p.fill(frame, 10.0, Role::Card);
    Painter::clipped(frame, 10.0, || {
        p.fill(rect(frame.x, frame.y, frame.w, 20.0), 0.0, Role::Raised);
    });
    p.line(
        &[
            (frame.x, frame.y + 20.0),
            (frame.x + frame.w, frame.y + 20.0),
        ],
        1.0,
        Role::Separator,
    );
    for i in 0..3 {
        let x = frame.x + 13.0 + f64::from(i) * 11.0;
        p.circle((x, frame.y + 10.0), 3.0, Role::Secondary);
    }
    p.stroke(frame, 10.0, Role::Label, 2.5);
}

fn spinner(p: &Painter, center: (f64, f64), seconds: f64) {
    p.arc(center, 10.0, (0.0, 360.0), (2.5, Role::Quaternary));
    let start = (seconds * 360.0).rem_euclid(360.0);
    p.arc(center, 10.0, (start, start + 100.0), (2.5, Role::Secondary));
}

fn check(p: &Painter, center: (f64, f64), radius: f64) {
    p.circle(center, radius, Role::Green);
    let (x, y) = center;
    let s = radius / 10.0;
    p.line(
        &[
            (x - 4.5 * s, y + 0.5 * s),
            (x - 1.2 * s, y + 3.8 * s),
            (x + 4.8 * s, y - 3.5 * s),
        ],
        2.2 * s,
        Role::White,
    );
}

// --- Step 1 ---

fn tiling(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let state = Rc::clone(state);
    page.on_draw(move |p| {
        monitor(p, loop_phase(state.seconds()));
        heading(
            p,
            238.0,
            "Windows that arrange themselves",
            Some((
                "Every new window splits the space of the focused one. No dragging, no overlap.",
                style::BODY_WIDTH,
            )),
        );
    });
    page
}

fn monitor(p: &Painter, phase: f64) {
    let center = style::WIDTH / 2.0;
    let screen = rect(center - 118.0, 62.0, 236.0, 132.0);
    p.fill(screen, 12.0, Role::Card);
    let inner = rect(
        screen.x + 10.0,
        screen.y + 10.0,
        screen.w - 20.0,
        screen.h - 20.0,
    );
    for tile in art::tiles(inner, phase, 6.0) {
        if tile.rect.w < 1.0 {
            continue;
        }
        if tile.focused {
            p.fill(tile.rect, 5.0, Role::Label);
        } else {
            p.fill(tile.rect, 5.0, Role::Raised);
            p.stroke(tile.rect, 5.0, Role::Tertiary, 1.5);
        }
    }
    p.stroke(screen, 12.0, Role::Tertiary, 3.0);
    p.fill(
        rect(center - 22.0, screen.y + screen.h, 44.0, 9.0),
        0.0,
        Role::Quaternary,
    );
    p.fill(
        rect(center - 40.0, screen.y + screen.h + 9.0, 80.0, 6.0),
        3.0,
        Role::Tertiary,
    );
}

// --- Step 2 ---

const BAR: Box2 = rect(113.0, 72.0, 334.0, 76.0);
const BAR_HEIGHT: f64 = 46.0;
const CHIP_HEIGHT: f64 = 22.0;
const CHIP_FONT: Font = Font {
    size: 13.0,
    weight: crate::ffi::onboarding::Weight::Medium,
    mono: false,
};

/// Lays chips of the widths out left to right so the last ends at `right`.
#[must_use]
pub fn chip_slots(widths: &[f64], right: f64, y: f64, gap: f64) -> Vec<Box2> {
    let total: f64 = widths.iter().sum::<f64>() + gap * count(widths.len().saturating_sub(1));
    let mut x = right - total;
    let mut slots = Vec::with_capacity(widths.len());
    for width in widths {
        slots.push(rect(x, y, *width, CHIP_HEIGHT));
        x += width + gap;
    }
    slots
}

fn workspaces(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let names: Vec<String> = state.content.workspaces.iter().take(3).cloned().collect();
    let widths: Vec<f64> = names
        .iter()
        .map(|name| (text_size(name, CHIP_FONT).0 + 18.0).max(30.0))
        .collect();
    let chip_y = BAR.y + (BAR_HEIGHT - CHIP_HEIGHT) / 2.0;
    let slots = chip_slots(&widths, BAR.x + BAR.w - 110.0, chip_y, 6.0);
    let state = Rc::clone(state);
    page.on_draw(move |p| {
        menu_bar(p, &names, &slots, loop_phase(state.seconds()));
        let caption = BAR.y + BAR.h + 7.0;
        p.text(
            "your menu bar",
            (style::WIDTH / 2.0, caption),
            (style::CAPTION, Role::Secondary),
            Align::Center,
        );
        heading(
            p,
            204.0,
            "Workspaces, without Spaces",
            Some((
                "Each workspace is its own set of windows. The menu bar shows them; \
                 the filled one is on screen. Click one to switch.",
                style::BODY_NARROW,
            )),
        );
    });
    page
}

fn menu_bar(p: &Painter, names: &[String], slots: &[Box2], phase: f64) {
    Painter::clipped(BAR, 12.0, || {
        p.fill(BAR, 0.0, Role::Card);
        p.fill(rect(BAR.x, BAR.y, BAR.w, BAR_HEIGHT), 0.0, Role::Quaternary);
    });
    let divider = BAR.y + BAR_HEIGHT;
    p.line(
        &[(BAR.x, divider), (BAR.x + BAR.w, divider)],
        1.0,
        Role::Separator,
    );
    p.stroke(BAR, 12.0, Role::Separator, 1.0);
    let chip_names = || {
        for (name, slot) in names.iter().zip(slots) {
            let top = slot.y + (CHIP_HEIGHT - line_height(CHIP_FONT)) / 2.0;
            let center = slot.x + slot.w / 2.0;
            p.text(
                name,
                (center, top),
                (CHIP_FONT, Role::Secondary),
                Align::Center,
            );
        }
    };
    for slot in slots {
        p.fill(*slot, 6.0, Role::Raised);
        p.stroke(*slot, 6.0, Role::Separator, 1.0);
    }
    chip_names();
    let pill = art::pill(slots, phase);
    p.fill(pill, 6.0, Role::Label);
    Painter::clipped(pill, 6.0, || {
        for (name, slot) in names.iter().zip(slots) {
            let top = slot.y + (CHIP_HEIGHT - line_height(CHIP_FONT)) / 2.0;
            let center = slot.x + slot.w / 2.0;
            p.text(
                name,
                (center, top),
                (CHIP_FONT, Role::OnLabel),
                Align::Center,
            );
        }
    });
    let icons_y = BAR.y + BAR_HEIGHT / 2.0;
    wifi(p, (BAR.x + BAR.w - 76.0, icons_y + 6.0));
    search(p, (BAR.x + BAR.w - 38.0, icons_y - 1.5));
}

fn wifi(p: &Painter, base: (f64, f64)) {
    for radius in [4.5, 8.5, 12.5] {
        p.arc(base, radius, (228.0, 312.0), (2.0, Role::Label));
    }
    p.circle(base, 1.6, Role::Label);
}

fn search(p: &Painter, center: (f64, f64)) {
    p.arc(center, 6.0, (0.0, 360.0), (2.0, Role::Label));
    let (x, y) = center;
    p.line(&[(x + 4.5, y + 4.5), (x + 9.5, y + 9.5)], 2.2, Role::Label);
}

// --- Step 3 ---

const PERMISSION_CARD: Box2 = rect(style::INSET, 226.0, style::WIDTH - 2.0 * style::INSET, 60.0);
const HELP_TOP: f64 = 298.0;

/// What the permission row says about the checked app: its name and the waiting text.
#[must_use]
pub fn checker_texts(checker: &Checker) -> (String, String) {
    match checker {
        Checker::App(_) => ("micwm.app".to_owned(), "Waiting for permission…".to_owned()),
        Checker::Host(name) => (
            format!("{name} (this terminal)"),
            format!("Checking {name}, not micwm.app"),
        ),
    }
}

fn help_text(checker: &Checker) -> String {
    let name = match checker {
        Checker::App(_) => "micwm.app",
        Checker::Host(name) => name,
    };
    format!("Not in the list? Click + and choose {name}")
}

fn permission(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let drawn = Rc::clone(state);
    page.on_draw(move |p| {
        lock_art(p);
        heading(
            p,
            160.0,
            "Allow micwm to move windows",
            Some((
                "macOS asks once. micwm needs nothing else.",
                style::BODY_NARROW,
            )),
        );
        permission_row(p, &drawn);
        if !drawn.trusted.get() {
            let help = help_text(&drawn.content.checker);
            p.text(
                &help,
                (style::INSET, HELP_TOP),
                (style::BODY, Role::Secondary),
                Align::Left,
            );
            let hint = "Privacy & Security › Accessibility \
                        (on macOS 27: Device Control and Data Access)";
            p.text(
                hint,
                (style::INSET, HELP_TOP + 20.0),
                (style::NOTE, Role::Tertiary),
                Align::Left,
            );
        }
    });
    let label = "Open System Settings";
    let width = button_width(label, Look::Bordered);
    let card = PERMISSION_CARD;
    let frame = rect(
        card.x + card.w - style::CARD_PAD - width,
        card.y + (card.h - style::SMALL_BUTTON_HEIGHT) / 2.0,
        width,
        style::SMALL_BUTTON_HEIGHT,
    );
    let send = Rc::clone(dispatch);
    page.addSubview(&button(
        mtm,
        frame,
        Look::Bordered,
        move || Face::new(label),
        move || {
            send(Event::OpenSettings);
        },
    ));
    if let Checker::App(_) = state.content.checker {
        page.addSubview(&finder_link(mtm, state, dispatch));
    }
    page
}

fn finder_link(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    let label = "Show in Finder";
    let x = style::INSET + text_size(&help_text(&state.content.checker), style::BODY).0 + 4.0;
    let width = button_width(label, Look::Link);
    let frame = rect(x, HELP_TOP - 4.0, width, 24.0);
    let state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    button(
        mtm,
        frame,
        Look::Link,
        move || Face {
            visible: !state.trusted.get(),
            ..Face::new(label)
        },
        move || send(Event::ShowInFinder),
    )
}

fn lock_art(p: &Painter) {
    let frame = rect(style::WIDTH / 2.0 - 68.0, 50.0, 136.0, 90.0);
    window_glyph(p, frame);
    let center = style::WIDTH / 2.0;
    let body = rect(center - 17.0, frame.y + 52.0, 34.0, 25.0);
    p.arc((center, body.y), 9.5, (180.0, 360.0), (4.0, Role::Label));
    p.line(
        &[(center - 9.5, body.y), (center - 9.5, body.y + 2.0)],
        4.0,
        Role::Label,
    );
    p.line(
        &[(center + 9.5, body.y), (center + 9.5, body.y + 2.0)],
        4.0,
        Role::Label,
    );
    p.fill(body, 5.0, Role::Label);
    cursor(p, (frame.x + frame.w - 18.0, frame.y + frame.h - 14.0));
}

fn cursor(p: &Painter, tip: (f64, f64)) {
    let (x, y) = tip;
    let arrow = [
        (x, y),
        (x, y + 19.0),
        (x + 4.8, y + 14.6),
        (x + 8.0, y + 21.5),
        (x + 11.2, y + 20.0),
        (x + 8.1, y + 13.4),
        (x + 14.0, y + 13.4),
    ];
    let outline: Vec<(f64, f64)> = arrow.iter().copied().chain([arrow[0]]).collect();
    p.line(&outline, 3.0, Role::OnLabel);
    p.polygon(&arrow, Role::Label);
}

fn permission_row(p: &Painter, state: &State) {
    let card = PERMISSION_CARD;
    self::card(p, card);
    let icon = (card.x + 30.0, card.y + card.h / 2.0);
    let (name, waiting) = checker_texts(&state.content.checker);
    let text_x = card.x + 58.0;
    p.text(
        &name,
        (text_x, card.y + 12.0),
        (style::STRONG, Role::Label),
        Align::Left,
    );
    let status_y = card.y + 31.0;
    if state.trusted.get() {
        check(p, icon, 11.0);
        p.text(
            "Allowed",
            (text_x, status_y),
            (style::BODY, Role::Green),
            Align::Left,
        );
    } else {
        spinner(p, icon, state.seconds());
        p.text(
            &waiting,
            (text_x, status_y),
            (style::BODY, Role::Secondary),
            Align::Left,
        );
    }
}

// --- Step 4 ---

const KEYS_TOP: f64 = 78.0;
const ROW_PAD: f64 = 16.0;

/// Where the keys start in every row: right-aligned to the widest row, but never over
/// the labels.
#[must_use]
pub fn keys_column(table_width: f64, label_max: f64, parts_max: f64) -> f64 {
    let after_labels = ROW_PAD + label_max + 24.0;
    let right_aligned = table_width - ROW_PAD - parts_max;
    after_labels.max(right_aligned)
}

/// The width of a row's parts, laid out with `gap` between them.
#[must_use]
pub fn parts_width(parts: &[KeyPart], measure: impl Fn(&KeyPart) -> f64, gap: f64) -> f64 {
    let widths: f64 = parts.iter().map(measure).sum();
    widths + gap * count(parts.len().saturating_sub(1))
}

fn part_width(part: &KeyPart) -> f64 {
    match part {
        KeyPart::Cap(text) => (text_size(text, style::CAP).0 + 12.0).max(style::CAP_MIN_WIDTH),
        KeyPart::Text(text) => text_size(text, style::BODY).0,
    }
}

fn keys(mtm: MainThreadMarker, rows: &[KeyRow], note: &str) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let width = style::WIDTH - 2.0 * style::INSET;
    let shown = rows.len().clamp(1, style::MAX_ROWS);
    let frame = rect(
        style::INSET,
        KEYS_TOP,
        width,
        count(shown) * style::ROW_HEIGHT,
    );
    let note = note.to_owned();
    page.on_draw(move |p| {
        p.text(
            "Your keys",
            (style::WIDTH / 2.0, 34.0),
            (style::TITLE, Role::Label),
            Align::Center,
        );
        card(p, frame);
        let y = frame.y + frame.h + 10.0;
        p.text(
            &note,
            (style::INSET, y),
            (style::CAPTION, Role::Secondary),
            Align::Left,
        );
    });
    let table_height = count(rows.len()) * style::ROW_HEIGHT;
    let table = key_table(mtm, rows, rect(0.0, 0.0, width, table_height));
    if rows.len() > style::MAX_ROWS {
        page.addSubview(&scroll_view(mtm, frame, &table));
    } else {
        table.place(frame);
        page.addSubview(&table);
    }
    page
}

fn key_table(mtm: MainThreadMarker, rows: &[KeyRow], frame: Box2) -> Retained<Canvas> {
    let table = Canvas::new(mtm, frame);
    let label_max = rows
        .iter()
        .map(|row| text_size(&row.label, style::BODY).0)
        .fold(0.0, f64::max);
    let parts_max = rows
        .iter()
        .map(|row| parts_width(&row.parts, part_width, style::PART_GAP))
        .fold(0.0, f64::max);
    let column = keys_column(frame.w, label_max, parts_max);
    let rows = rows.to_vec();
    table.on_draw(move |p| {
        for (i, row) in rows.iter().enumerate() {
            let top = count(i) * style::ROW_HEIGHT;
            if i > 0 {
                p.line(&[(1.0, top), (p.width() - 1.0, top)], 1.0, Role::Separator);
            }
            key_row(p, row, top, column);
        }
    });
    table
}

fn key_row(p: &Painter, row: &KeyRow, top: f64, column: f64) {
    let text_top = top + (style::ROW_HEIGHT - line_height(style::BODY)) / 2.0;
    p.text(
        &row.label,
        (ROW_PAD, text_top),
        (style::BODY, Role::Label),
        Align::Left,
    );
    let mut x = column;
    for part in &row.parts {
        let width = part_width(part);
        match part {
            KeyPart::Cap(text) => {
                let cap = rect(
                    x,
                    top + (style::ROW_HEIGHT - style::CAP_HEIGHT) / 2.0 - 1.0,
                    width,
                    style::CAP_HEIGHT,
                );
                keycap(p, cap, text);
            }
            KeyPart::Text(text) => {
                p.text(
                    text,
                    (x, text_top),
                    (style::BODY, Role::Secondary),
                    Align::Left,
                );
            }
        }
        x += width + style::PART_GAP;
    }
}

fn keycap(p: &Painter, cap: Box2, text: &str) {
    let edge = rect(cap.x, cap.y + 2.0, cap.w, cap.h);
    p.fill(edge, style::CAP_RADIUS, Role::Separator);
    p.fill(cap, style::CAP_RADIUS, Role::Raised);
    p.stroke(cap, style::CAP_RADIUS, Role::Separator, 1.0);
    let top = cap.y + (cap.h - line_height(style::CAP)) / 2.0;
    p.text(
        text,
        (cap.x + cap.w / 2.0, top),
        (style::CAP, Role::Label),
        Align::Center,
    );
}

// --- Step 5 ---

const CONFIG_TOP: f64 = 178.0;
const CONFIG_CARD_HEIGHT: f64 = 50.0;

fn config_card(index: u32) -> Box2 {
    let y = CONFIG_TOP + f64::from(index) * (CONFIG_CARD_HEIGHT + style::CARD_GAP);
    rect(
        style::INSET,
        y,
        style::WIDTH - 2.0 * style::INSET,
        CONFIG_CARD_HEIGHT,
    )
}

/// A button at the right of a config card.
fn card_button(card: Box2, width: f64) -> Box2 {
    rect(
        card.x + card.w - style::CARD_PAD - width,
        card.y + (card.h - style::SMALL_BUTTON_HEIGHT) / 2.0,
        width,
        style::SMALL_BUTTON_HEIGHT,
    )
}

fn two_lines(p: &Painter, card: Box2, x: f64, title: &str, line: (&str, Role)) {
    p.text(
        title,
        (x, card.y + 8.0),
        (style::STRONG, Role::Label),
        Align::Left,
    );
    p.text(
        line.0,
        (x, card.y + 27.0),
        (style::MONO, line.1),
        Align::Left,
    );
}

fn config(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let drawn = Rc::clone(state);
    page.on_draw(move |p| {
        editor_art(p);
        heading(p, 134.0, "Make it yours", None);
        config_cards(p, &drawn);
    });
    let label = match state.config.get() {
        ConfigFile::Present => "Reveal",
        ConfigFile::Missing => "Create from defaults",
    };
    let frame = card_button(config_card(0), button_width(label, Look::Bordered));
    let send = Rc::clone(dispatch);
    page.addSubview(&button(
        mtm,
        frame,
        Look::Bordered,
        move || Face::new(label),
        move || {
            send(Event::ConfigButton);
        },
    ));
    page.addSubview(&copy_button(
        mtm,
        config_card(1),
        state,
        dispatch,
        Copied::Reload,
    ));
    if state.content.autostart == Autostart::Missing {
        page.addSubview(&copy_button(
            mtm,
            config_card(2),
            state,
            dispatch,
            Copied::Install,
        ));
    }
    page
}

fn copy_button(
    mtm: MainThreadMarker,
    card: Box2,
    state: &Rc<State>,
    dispatch: &Dispatch,
    which: Copied,
) -> Retained<Canvas> {
    let width = button_width("Copied", Look::Bordered);
    let state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    button(
        mtm,
        card_button(card, width),
        Look::Bordered,
        move || {
            Face::new(if state.copied(which) {
                "Copied"
            } else {
                "Copy"
            })
        },
        move || send(Event::Copy(which)),
    )
}

fn config_cards(p: &Painter, state: &State) {
    let first = config_card(0);
    card(p, first);
    let error = state.config_error.borrow();
    let line = match error.as_deref() {
        Some(error) => (error, Role::Red),
        None => (state.content.config_display.as_str(), Role::Secondary),
    };
    let text_width = first.w - 2.0 * style::CARD_PAD - 160.0;
    Painter::clipped(
        rect(first.x, first.y, style::CARD_PAD + text_width, first.h),
        0.0,
        || {
            two_lines(p, first, first.x + style::CARD_PAD, "Config", line);
        },
    );
    let second = config_card(1);
    card(p, second);
    two_lines(
        p,
        second,
        second.x + style::CARD_PAD,
        "After editing",
        (RELOAD, Role::Secondary),
    );
    let third = config_card(2);
    card(p, third);
    match state.content.autostart {
        Autostart::Installed => {
            check(p, (third.x + 26.0, third.y + third.h / 2.0), 11.0);
            let line = ("LaunchAgent dev.micovi.micwm", Role::Secondary);
            two_lines(p, third, third.x + 48.0, "Starts at login", line);
        }
        Autostart::Missing => {
            let x = third.x + style::CARD_PAD;
            two_lines(p, third, x, "Starts at login", (INSTALL, Role::Secondary));
            let after = x + text_size("Starts at login", style::STRONG).0 + 8.0;
            p.text(
                "Not set up",
                (after, third.y + 8.0),
                (style::BODY, Role::Tertiary),
                Align::Left,
            );
        }
    }
}

fn editor_art(p: &Painter) {
    let frame = rect(style::WIDTH / 2.0 - 68.0, 42.0, 136.0, 78.0);
    window_glyph(p, frame);
    for (i, width) in [76.0, 34.0, 52.0].into_iter().enumerate() {
        let y = frame.y + 32.0 + count(i) * 13.0;
        p.fill(rect(frame.x + 14.0, y, width, 5.0), 2.5, Role::Tertiary);
    }
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn the_loop_stays_between_zero_and_one() {
        for step in 0..1000 {
            let phase = loop_phase(f64::from(step) * 0.013);
            assert!((0.0..=1.0).contains(&phase), "{step}: {phase}");
        }
    }

    #[test]
    fn keys_are_right_aligned_to_the_widest_row() {
        assert!((keys_column(500.0, 100.0, 200.0) - 284.0).abs() < 1e-9);
    }

    #[test]
    fn keys_never_cover_the_labels() {
        assert!((keys_column(500.0, 300.0, 400.0) - 340.0).abs() < 1e-9);
    }

    #[test]
    fn parts_are_measured_with_gaps_between() {
        let parts = [
            KeyPart::Cap("⌥".to_owned()),
            KeyPart::Text("+".to_owned()),
            KeyPart::Cap("F".to_owned()),
        ];
        let width = parts_width(&parts, |_| 10.0, 6.0);
        assert!((width - 42.0).abs() < 1e-9);
        assert!(parts_width(&[], |_| 10.0, 6.0).abs() < 1e-9);
    }

    #[test]
    fn chips_end_at_the_right_edge() {
        let slots = chip_slots(&[20.0, 30.0, 40.0], 200.0, 5.0, 6.0);
        assert_eq!(slots.len(), 3);
        assert!((slots[0].x - 98.0).abs() < 1e-9);
        assert!((slots[2].x + slots[2].w - 200.0).abs() < 1e-9);
        assert!((slots[1].x - (slots[0].x + 26.0)).abs() < 1e-9);
    }

    #[test]
    fn a_host_checker_says_the_check_is_about_the_host() {
        let (name, status) = checker_texts(&Checker::Host("Ghostty".to_owned()));
        assert_eq!(name, "Ghostty (this terminal)");
        assert_eq!(status, "Checking Ghostty, not micwm.app");
        let (name, _) = checker_texts(&Checker::App("/Applications/micwm.app".into()));
        assert_eq!(name, "micwm.app");
    }
}
