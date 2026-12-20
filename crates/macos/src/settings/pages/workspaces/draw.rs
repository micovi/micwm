//! Drawing the Workspaces page: the line under the title, the grid of cards, the
//! tray, the line under the tray, and last the icon that is being dragged.

use objc2::MainThreadMarker;

use std::borrow::Cow;

use super::{Hint, Mode, hint_of, mode_of, ringed, scroll_of, thumb};
use crate::ffi::onboarding::{Align, Family, Font, Painter, Role, Weight, text_size};
use crate::ffi::settings::AppFace;
use crate::onboarding::art::Box2;
use crate::onboarding::pages::draw::{card, ellipsize, line_height};
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::board::{Board, Column};
use crate::settings::controls;
use crate::settings::drag::Drag;
use crate::settings::layout::Pages;
use crate::settings::pages::heading;
use crate::settings::state::State;
use crate::settings::{Page, layout};

/// Between the grid and its scroll indicator.
pub const THUMB_GAP: f64 = 6.0;
/// The scroll indicator's width.
pub const THUMB_WIDTH: f64 = 3.0;

/// What the feature does, under the title. How to use it is the line under the tray.
const SUBTITLE: &str = "An app’s windows always open on the workspace it sits on.";
/// The top of that line.
const SUBTITLE_TOP: f64 = 64.0;
/// The tray's label.
const RUNNING: &str = "Running";
/// What the tray says, after the add button, when it has no apps.
const NO_APPS: &str = "No other apps running";
/// Between the add button and that text.
const NO_APPS_GAP: f64 = 8.0;
/// The opacity of the board while it does not react.
const DIMMED: f64 = 0.4;
/// The opacity of the fill of the card a drop would go to.
const TARGET_FILL: f64 = 0.08;
/// The width of the dashed outline of that card, and of the selected icon's ring.
const OUTLINE: f64 = 2.0;
/// A workspace name's distance from its card's top.
const NAME_TOP: f64 = 9.0;
/// A workspace name on its card.
const NAME: Font = Font {
    size: 11.5,
    weight: Weight::Medium,
    family: Family::Mono,
    tracking: 0.0,
};
/// The count on the chip of a crowded card.
const MORE: Font = Font {
    size: 11.5,
    weight: Weight::Medium,
    family: Family::Sans,
    tracking: 0.0,
};
/// How much of an icon's side is clear around the app's shape. The squares drawn
/// here in place of an icon are made smaller by it, to match their neighbours.
const ICON_MARGIN: f64 = 0.07;
/// The corner radius of an app's shape, as a part of its side.
const ICON_ROUNDING: f64 = 0.225;
/// How far the selected icon's ring is outside the icon.
const RING_OUTSET: f64 = 2.0;
/// The lock's disc on a locked icon: its radius, and the rim that parts it from the
/// icon.
const LOCK: (f64, f64) = (6.0, 1.5);
/// The side of the lifted icon: larger than in its seat, as if nearer.
const LIFTED: f64 = 40.0;
/// The opacity of the lifted icon.
const LIFTED_ALPHA: f64 = 0.9;
/// The lifted icon's shadow: how far right and down of the icon, and its opacity.
/// The setup window's block shadow, at the size of an icon.
const SHADOW: ((f64, f64), f64) = ((2.0, 4.0), 0.24);
/// Between the lifted icon and the app's name under it.
const CAPTION_GAP: f64 = 3.0;
/// Around the name, inside its pill: left and right, top and bottom.
const CAPTION_PAD: (f64, f64) = (7.0, 2.0);
/// The pill's distance from the window's edges.
const CAPTION_EDGE: f64 = 6.0;
/// The widest app name in the pill and in the line under the tray.
const NAME_ROOM: f64 = 170.0;
/// Between the tray and the line under it.
const HINT_GAP: f64 = 9.0;
/// The app's name in the line under the tray.
const HINT_NAME: Font = Font {
    size: 12.0,
    weight: Weight::Medium,
    family: Family::Sans,
    tracking: 0.0,
};

/// Under the plus of the card that adds a workspace.
const NEW: &str = "New workspace";
/// The arm of that plus, and between the plus and the text under it.
const NEW_PLUS: (f64, f64) = (6.0, 7.0);

/// What the line under the tray says, after the app's name when it is about an app.
/// `kept` is the added workspace that has no app yet.
fn hint_text(hint: Hint, kept: Option<&str>) -> Cow<'static, str> {
    let text = match hint {
        Hint::Keep => {
            let name = kept.unwrap_or_default();
            let name = ellipsize(name, NAME_ROOM, |text| text_size(text, style::CAPTION).0);
            return Cow::Owned(format!("Drop an app on {name} to keep it."));
        }
        Hint::Idle => "Drag an app onto a workspace, or click it and press 1–9.",
        Hint::Seated => "  —  press 1–9 to assign, ⌫ to remove, esc to cancel",
        Hint::Waiting => "  —  press 1–9 to assign, esc to cancel",
        Hint::Moving => "  —  drop it on a workspace to move it, anywhere else to remove it",
        Hint::Placing => "  —  drop it on a workspace to assign it",
        Hint::Off => "Turned off: apps open where you are. Your assignments are kept.",
    };
    Cow::Borrowed(text)
}

/// Everything a drawing of the page is made from.
struct Scene<'a> {
    state: &'a State,
    mtm: MainThreadMarker,
    board: Board,
    /// Which page of its apps each crowded card shows.
    pages: Pages,
    drag: Drag,
    scroll: f64,
    mode: Mode,
    /// The added workspace that has no app yet.
    unkept: Option<String>,
}

impl Scene<'_> {
    fn face(&self, app: &str) -> AppFace {
        self.state.faces.face(self.mtm, app)
    }
}

/// `frame` made smaller by `by` on every side.
const fn inset(frame: Box2, by: f64) -> Box2 {
    rect(
        frame.x + by,
        frame.y + by,
        frame.w - 2.0 * by,
        frame.h - 2.0 * by,
    )
}

/// The top of a line of `font` centered on `frame`.
fn centered(frame: Box2, font: Font) -> f64 {
    (frame.y + (frame.h - line_height(font)) / 2.0).round()
}

/// Where the switch is: at the right, level with the line under the title.
pub fn toggle_frame() -> Box2 {
    let (width, height) = controls::TOGGLE;
    let line = rect(0.0, SUBTITLE_TOP, 0.0, line_height(style::BODY));
    rect(
        layout::CONTENT_X + layout::CONTENT_W - width,
        (line.y + (line.h - height) / 2.0).round(),
        width,
        height,
    )
}

/// Draws the page from the state.
pub fn page(p: &Painter, state: &State, mtm: MainThreadMarker) {
    heading(p, Page::Workspaces);
    let ink = (style::BODY, Role::Secondary);
    let at = (layout::CONTENT_X, SUBTITLE_TOP);
    p.text(SUBTITLE, at, ink, Align::Left);
    let snapshot = state.snapshot();
    let board = state.board();
    let scene = Scene {
        state,
        mtm,
        scroll: scroll_of(state, &board),
        board,
        pages: state.pages.borrow().clone(),
        drag: state.drag.borrow().clone(),
        mode: mode_of(&snapshot),
        unkept: state.unkept(),
    };
    match scene.mode {
        Mode::Live => {}
        Mode::Off | Mode::Frozen => p.set_alpha(DIMMED),
    }
    grid(p, &scene);
    tray(p, &scene);
    p.set_alpha(1.0);
    hint(p, &scene);
    lifted(p, &scene);
}

/// The cards that show in the grid's viewport, the card that adds a workspace after
/// them, and the scroll indicator beside the grid.
fn grid(p: &Painter, scene: &Scene) {
    let view = layout::grid();
    let shows = |frame: Box2| frame.y < view.y + view.h && frame.y + frame.h > view.y;
    p.clipped(view, 0.0, || {
        for (index, column) in scene.board.columns.iter().enumerate() {
            let frame = layout::card(index, scene.scroll);
            if shows(frame) {
                workspace(p, scene, frame, column);
            }
        }
        let add = layout::add_card(&scene.board, scene.scroll);
        if shows(add) {
            new_workspace(p, add);
        }
    });
    if let Some(thumb) = thumb(layout::cards(&scene.board), scene.scroll) {
        p.fill(thumb, thumb.w / 2.0, Role::Quaternary);
    }
}

/// The card that adds a workspace: a dashed outline in place of a card, a plus and
/// what it does under it, centered.
fn new_workspace(p: &Painter, frame: Box2) {
    p.dashed(frame, style::CARD_RADIUS, Role::Tertiary, 1.0);
    let (arm, gap) = NEW_PLUS;
    let text = line_height(style::CAPTION);
    let x = frame.x + frame.w / 2.0;
    let top = (frame.y + (frame.h - 2.0 * arm - gap - text) / 2.0).round();
    let y = top + arm;
    p.line(&[(x - arm, y), (x + arm, y)], 1.6, Role::Secondary);
    p.line(&[(x, y - arm), (x, y + arm)], 1.6, Role::Secondary);
    let ink = (style::CAPTION, Role::Secondary);
    p.text(NEW, (x, y + arm + gap), ink, Align::Center);
}

/// A workspace's card: its name at the top right, its apps along the bottom.
fn workspace(p: &Painter, scene: &Scene, frame: Box2, column: &Column) {
    card(p, frame);
    if scene.drag.target() == Some(column.name.as_str()) {
        p.set_alpha(TARGET_FILL);
        p.fill(frame, style::CARD_RADIUS, Role::Accent);
        p.set_alpha(1.0);
        p.dashed(frame, style::CARD_RADIUS, Role::Accent, OUTLINE);
    }
    let room = frame.w - 2.0 * style::CARD_PAD;
    let name = ellipsize(&column.name, room, |text| text_size(text, NAME).0);
    let left = frame.x + frame.w - style::CARD_PAD - text_size(&name, NAME).0;
    let ink = (NAME, Role::Secondary);
    p.text(&name, (left, frame.y + NAME_TOP), ink, Align::Left);
    let (seats, rest) = layout::seats(column, &scene.pages);
    for (slot, seat) in seats.iter().enumerate() {
        let at = layout::card_icon(frame, slot);
        icon_in_seat(p, scene, at, &seat.app);
        if seat.locked {
            lock(p, at);
        }
    }
    if rest > 0 {
        more(p, layout::more_chip(frame), rest);
    }
}

/// The chip of a crowded card: how many of its apps are not shown, on a tile like
/// the add button's, because a click on it shows the next ones.
fn more(p: &Painter, at: Box2, rest: usize) {
    let tile = inset(at, (at.w * ICON_MARGIN).round());
    p.fill(tile, tile.w * ICON_ROUNDING, Role::Quaternary);
    let center = (at.x + at.w / 2.0, centered(at, MORE));
    p.text(
        &format!("+{rest}"),
        center,
        (MORE, Role::Secondary),
        Align::Center,
    );
}

/// An app's icon, or a square with its initial when it is not installed.
fn icon(p: &Painter, face: &AppFace, at: Box2) {
    let at = match face.path {
        Some(_) => at,
        None => inset(at, (at.w * ICON_MARGIN).round()),
    };
    p.app_icon(face.path.as_deref(), at, &face.name);
}

/// An app's icon in its seat on a card or in the tray, with a ring while it is
/// pressed or selected. The seat of the lifted icon is an empty outline.
fn icon_in_seat(p: &Painter, scene: &Scene, at: Box2, app: &str) {
    if scene.drag.lifted() == Some(app) {
        let hole = inset(at, (at.w * ICON_MARGIN).round());
        p.dashed(hole, hole.w * ICON_ROUNDING, Role::Tertiary, 1.0);
        return;
    }
    icon(p, &scene.face(app), at);
    if ringed(&scene.drag) == Some(app) {
        let ring = inset(at, -RING_OUTSET);
        let radius = ring.w * ICON_ROUNDING + RING_OUTSET;
        p.stroke(ring, radius, Role::Accent, OUTLINE);
    }
}

/// A small padlock on a disc at the bottom right of a locked app's icon.
fn lock(p: &Painter, icon: Box2) {
    let (radius, rim) = LOCK;
    let center = (
        icon.x + icon.w - radius + 1.0,
        icon.y + icon.h - radius + 1.0,
    );
    p.circle(center, radius + rim, Role::Card);
    p.circle(center, radius, Role::Label);
    let body = rect(center.0 - 3.0, center.1 - 0.5, 6.0, 4.0);
    p.fill(body, 1.0, Role::OnLabel);
    let shackle = (center.0, center.1 - 0.5);
    p.arc(shackle, 1.8, (180.0, 360.0), (1.2, Role::OnLabel));
}

/// The tray: its label, the apps that wait, and the add button after them.
fn tray(p: &Painter, scene: &Scene) {
    let frame = layout::tray();
    card(p, frame);
    let ink = (style::CAPTION, Role::Tertiary);
    let at = (frame.x + style::CARD_PAD, centered(frame, style::CAPTION));
    p.text(RUNNING, at, ink, Align::Left);
    let apps = &scene.board.tray;
    for (slot, app) in apps.iter().enumerate() {
        icon_in_seat(p, scene, layout::tray_icon(slot), app);
    }
    let add = layout::tray_icon(apps.len());
    plus(p, add);
    if apps.is_empty() {
        let at = (add.x + add.w + NO_APPS_GAP, at.1);
        p.text(NO_APPS, at, ink, Align::Left);
    }
}

/// The add button: a plus on a square the size of an app's shape.
fn plus(p: &Painter, at: Box2) {
    let tile = inset(at, (at.w * ICON_MARGIN).round());
    p.fill(tile, tile.w * ICON_ROUNDING, Role::Quaternary);
    let (x, y) = (tile.x + tile.w / 2.0, tile.y + tile.h / 2.0);
    let arm = (tile.w / 4.0).round();
    p.line(&[(x - arm, y), (x + arm, y)], 1.6, Role::Secondary);
    p.line(&[(x, y - arm), (x, y + arm)], 1.6, Role::Secondary);
}

/// The line under the tray: how to assign an app, or what can be done with the one
/// that is selected or held.
fn hint(p: &Painter, scene: &Scene) {
    let unkept = scene.unkept.is_some();
    let Some((app, hint)) = hint_of(&scene.drag, scene.mode, unkept) else {
        return;
    };
    let top = layout::TRAY_TOP + layout::TRAY_H + HINT_GAP;
    let mut left = layout::CONTENT_X + style::CARD_PAD;
    let role = match app {
        Some(app) => {
            let name = scene.face(app).name;
            let name = ellipsize(&name, NAME_ROOM, |text| text_size(text, HINT_NAME).0);
            left += p.text(&name, (left, top), (HINT_NAME, Role::Label), Align::Left);
            Role::Secondary
        }
        None => Role::Tertiary,
    };
    let ink = (style::CAPTION, role);
    let text = hint_text(hint, scene.unkept.as_deref());
    p.text(&text, (left, top), ink, Align::Left);
}

/// The icon that is being dragged, on top of everything: under the pointer, larger
/// than in its seat, with a shadow and the app's name.
fn lifted(p: &Painter, scene: &Scene) {
    let Drag::Dragging { app, pointer, .. } = &scene.drag else {
        return;
    };
    let face = scene.face(app);
    let at = rect(
        (pointer.0 - LIFTED / 2.0).round(),
        (pointer.1 - LIFTED / 2.0).round(),
        LIFTED,
        LIFTED,
    );
    let shape = inset(at, (LIFTED * ICON_MARGIN).round());
    let ((right, down), opacity) = SHADOW;
    let shadow = rect(shape.x + right, shape.y + down, shape.w, shape.h);
    p.set_alpha(opacity);
    p.fill(shadow, shape.w * ICON_ROUNDING, Role::Night);
    p.set_alpha(LIFTED_ALPHA);
    icon(p, &face, at);
    p.set_alpha(1.0);
    caption(p, &face.name, (pointer.0, at.y + at.h + CAPTION_GAP));
}

/// An app's name on a dark pill, its top centered at `at`, kept inside the page.
fn caption(p: &Painter, name: &str, at: (f64, f64)) {
    let name = ellipsize(name, NAME_ROOM, |text| text_size(text, style::NOTE).0);
    let (width, height) = text_size(&name, style::NOTE);
    let pill = (width + 2.0 * CAPTION_PAD.0, height + 2.0 * CAPTION_PAD.1);
    let least = layout::SIDEBAR + CAPTION_EDGE;
    let most = (layout::WIDTH - CAPTION_EDGE - pill.0).max(least);
    let left = (at.0 - pill.0 / 2.0).round().clamp(least, most);
    let frame = rect(left, at.1, pill.0, pill.1);
    p.fill(frame, pill.1 / 2.0, Role::Label);
    let text = (left + pill.0 / 2.0, at.1 + CAPTION_PAD.1);
    p.text(&name, text, (style::NOTE, Role::OnLabel), Align::Center);
}
