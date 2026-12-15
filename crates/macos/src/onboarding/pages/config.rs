//! Step 5: the config file, reloading, and autostart.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::button::{Face, Look, button, button_width, card_button};
use super::draw::{
    TITLE_BAR, card, check, drop_shadow, ellipsize, heading, scene, sparkle, window_glyph,
};
use super::{Dispatch, RELOAD, count, page_frame, rect};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, Scene, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::content::{Autostart, ConfigFile};
use crate::onboarding::flow::{Event, State};
use crate::onboarding::style;

const STARTS_AT_LOGIN: &str = "Starts at login";
const TURN_ON: &str = "Turn on";
const AGENT: &str = "LaunchAgent dev.micovi.micwm";

fn card_frame(index: u32) -> Box2 {
    let y = style::CONFIG_TOP + f64::from(index) * (style::CONFIG_CARD_HEIGHT + style::CARD_GAP);
    let width = style::WIDTH - 2.0 * style::INSET;
    rect(style::INSET, y, width, style::CONFIG_CARD_HEIGHT)
}

fn config_label(config: ConfigFile) -> &'static str {
    match config {
        ConfigFile::Present => "Reveal",
        ConfigFile::Missing => "Create from defaults",
    }
}

/// The frames of the buttons of the three cards; the third only without autostart.
fn button_frames(state: &State) -> [Option<Box2>; 3] {
    let config = button_width(config_label(state.config.get()), Look::Bordered);
    let copy = button_width("Copied", Look::Bordered);
    let install = match state.autostart.get() {
        Autostart::Installed => None,
        Autostart::Missing => Some(card_button(
            card_frame(2),
            button_width(TURN_ON, Look::Bordered),
        )),
    };
    [
        Some(card_button(card_frame(0), config)),
        Some(card_button(card_frame(1), copy)),
        install,
    ]
}

/// Step 5's page.
pub fn page(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let frames = button_frames(state);
    let drawn = Rc::clone(state);
    page.on_draw(move |p| {
        scene(p, Scene::Dusk, style::CONFIG_SCENE);
        editor_art(p, drawn.seconds());
        heading(p, style::CONFIG_TITLE_TOP, "Make it *yours*", None);
        cards(p, &drawn, &frames);
    });
    let [config, reload, install] = frames;
    if let Some(frame) = config {
        let label = config_label(state.config.get());
        let send = Rc::clone(dispatch);
        let reveal = button(
            mtm,
            frame,
            Look::Bordered,
            move || Face::new(label),
            move || {
                send(Event::ConfigButton);
            },
        );
        page.addSubview(&reveal);
    }
    if let Some(frame) = reload {
        page.addSubview(&copy_button(mtm, frame, state, dispatch));
    }
    if let Some(frame) = install {
        let send = Rc::clone(dispatch);
        let turn_on = button(
            mtm,
            frame,
            Look::Bordered,
            || Face::new(TURN_ON),
            move || send(Event::TurnOn),
        );
        page.addSubview(&turn_on);
    }
    page
}

fn copy_button(
    mtm: MainThreadMarker,
    frame: Box2,
    state: &Rc<State>,
    dispatch: &Dispatch,
) -> Retained<Canvas> {
    let state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    let face = move || Face::new(if state.copied() { "Copied" } else { "Copy" });
    button(mtm, frame, Look::Bordered, face, move || send(Event::Copy))
}

/// A card's title and its second line in the mono font, cut to end before `right`.
fn two_lines(p: &Painter, top: f64, (x, right): (f64, f64), title: &str, line: (&str, Role)) {
    p.text(
        title,
        (x, top + style::CARD_TITLE_Y),
        (style::STRONG, Role::Label),
        Align::Left,
    );
    let fitted = ellipsize(line.0, right - x, |text| text_size(text, style::MONO).0);
    let at = (x, top + style::CARD_LINE_Y);
    p.text(&fitted, at, (style::MONO, line.1), Align::Left);
}

/// Where a card's texts must end: before its button, or at its padding.
fn text_right(card: Box2, button: Option<Box2>) -> f64 {
    button.map_or(card.x + card.w - style::CARD_PAD, |frame| {
        frame.x - style::TEXT_GAP
    })
}

fn cards(p: &Painter, state: &State, frames: &[Option<Box2>; 3]) {
    let x = style::INSET + style::CARD_PAD;
    let [config, reload, install] = *frames;
    let first = card_frame(0);
    card(p, first);
    let error = state.config_error.borrow();
    let line = match error.as_deref() {
        Some(error) => (error, Role::Red),
        None => (state.content.config_display.as_str(), Role::Secondary),
    };
    two_lines(p, first.y, (x, text_right(first, config)), "Config", line);
    let second = card_frame(1);
    card(p, second);
    let line = (RELOAD, Role::Secondary);
    two_lines(
        p,
        second.y,
        (x, text_right(second, reload)),
        "After editing",
        line,
    );
    let third = card_frame(2);
    card(p, third);
    let right = text_right(third, install);
    match state.autostart.get() {
        Autostart::Installed => {
            check(p, (third.x + style::CHECK_X, third.y + third.h / 2.0), 11.0);
            let line = (AGENT, Role::Secondary);
            two_lines(
                p,
                third.y,
                (third.x + style::CHECK_TEXT_X, right),
                STARTS_AT_LOGIN,
                line,
            );
        }
        Autostart::Missing => {
            let error = state.autostart_error.borrow();
            let line = match error.as_deref() {
                Some(error) => (error, Role::Red),
                None => (AGENT, Role::Tertiary),
            };
            two_lines(p, third.y, (x, right), STARTS_AT_LOGIN, line);
            let after = x + text_size(STARTS_AT_LOGIN, style::STRONG).0 + 8.0;
            let at = (after, third.y + style::CARD_TITLE_Y);
            p.text("Not set up", at, (style::BODY, Role::Tertiary), Align::Left);
        }
    }
}

/// An editor window on the dusk scene, with Lua lines and a blinking cursor.
fn editor_art(p: &Painter, seconds: f64) {
    let frame = rect(64.0, style::EDITOR_TOP, 150.0, 84.0);
    drop_shadow(p, frame, 9.0);
    window_glyph(p, frame, Role::Night);
    let lines = [
        (0.0, 40.0, Role::Accent),
        (12.0, 62.0, Role::Mint),
        (12.0, 44.0, Role::Mint),
    ];
    let mut end = (0.0, 0.0);
    for (i, (indent, width, role)) in lines.into_iter().enumerate() {
        let y = frame.y + TITLE_BAR + 12.0 + count(i) * 12.0;
        let x = frame.x + 14.0 + indent;
        p.fill(rect(x, y, width, 4.0), 0.0, role);
        end = (x + width + 4.0, y);
    }
    if seconds.rem_euclid(1.0) < 0.55 {
        p.fill(rect(end.0, end.1 - 3.0, 3.0, 10.0), 0.0, Role::Mint);
    }
    sparkle(
        p,
        (frame.x + frame.w + 24.0, frame.y + 10.0),
        10.0,
        Role::Sun,
    );
}
