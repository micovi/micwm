//! The Keys page: the key list of the setup window, where it was read from, and the
//! way to the file that changes it.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{frame, heading, row};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::button::{Face, Look, button, button_width};
use crate::onboarding::pages::draw::{card, ellipsize};
use crate::onboarding::pages::keys::{list, list_height};
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::state::State;
use crate::settings::{Page, layout};

/// Rows shown before the list scrolls: what fits above the button and the banner.
const MAX_ROWS: usize = 9;
/// The button under the list.
const OPEN: &str = "Open init.lua";
/// The ledge under that button, which its label is not centered on.
const LEDGE: f64 = 3.0;

/// The list's card.
fn list_frame(rows: usize) -> Box2 {
    row::card(row::TOP, list_height(rows, MAX_ROWS))
}

/// The button under the list `list`, at the right.
fn open_frame(list: Box2) -> Box2 {
    let width = button_width(OPEN, Look::Bordered);
    rect(
        list.x + list.w - width,
        list.y + list.h + style::NOTE_GAP,
        width,
        style::SMALL_BUTTON_HEIGHT,
    )
}

/// Builds the page from the state.
pub fn build(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, frame());
    let keys = state.keys();
    let list_at = list_frame(keys.len());
    let open = open_frame(list_at);
    let drawn = Rc::clone(state);
    page.on_draw(move |p| {
        heading(p, Page::Keys);
        card(p, list_at);
        note(p, &drawn.keys_note(), open);
    });
    page.addSubview(&list(mtm, &keys, list_at, MAX_ROWS));
    let pressed = Rc::clone(state);
    let face = || Face::new(OPEN);
    page.addSubview(&button(mtm, open, Look::Bordered, face, move || {
        (pressed.actions.open_config)();
    }));
    page
}

/// Where the keys were read from, left of the button `open` and level with its label.
fn note(p: &Painter, note: &str, open: Box2) {
    // Under the list's labels.
    let left = layout::CONTENT_X + style::ROW_PAD;
    let room = open.x - style::TEXT_GAP - left;
    let fitted = ellipsize(note, room, |text| text_size(text, style::CAPTION).0);
    let height = text_size(&fitted, style::CAPTION).1;
    let top = (open.y + (open.h - LEDGE - height) / 2.0).round();
    let ink = (style::CAPTION, Role::Secondary);
    p.text(&fitted, (left, top), ink, Align::Left);
}
