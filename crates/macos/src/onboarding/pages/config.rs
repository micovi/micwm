//! Step 5: the config file, reloading, autostart, and what telemetry may send.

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
use crate::onboarding::flow::{Event, Share, State};
use crate::onboarding::style;

const STARTS_AT_LOGIN: &str = "Starts at login";
const TURN_ON: &str = "Turn on";
const AGENT: &str = "LaunchAgent dev.micovi.micwm";

/// The telemetry checkboxes: title, and what is sent.
pub(crate) const USAGE: (&str, &str) = ("Share anonymous usage", "Version, macOS, language; daily");
pub(crate) const CRASHES: (&str, &str) = ("Send crash reports", "Where it crashed; failed updates");

/// Between a checkbox and its texts.
const CHECKBOX_GAP: f64 = 10.0;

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
        scene(p, Scene::Dusk, style::SETUP_SCENE);
        editor_art(p, drawn.seconds());
        heading(p, style::SETUP_TITLE_TOP, "Make it *yours*", None);
        cards(p, &drawn, &frames);
        privacy_card(p);
    });
    for (share, frame) in share_frames() {
        page.addSubview(&share_toggle(mtm, share, frame, state, dispatch));
    }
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

/// The two halves of the privacy card, left then right.
fn share_frames() -> [(Share, Box2); 2] {
    let card = card_frame(3);
    let half = card.w / 2.0;
    [
        (Share::Usage, rect(card.x, card.y, half, card.h)),
        (Share::Crashes, rect(card.x + half, card.y, half, card.h)),
    ]
}

/// The fourth card, with a line between its two checkboxes.
fn privacy_card(p: &Painter) {
    let frame = card_frame(3);
    card(p, frame);
    let middle = frame.x + frame.w / 2.0;
    let inset = 10.0;
    let ends = [
        (middle, frame.y + inset),
        (middle, frame.y + frame.h - inset),
    ];
    p.line(&ends, 1.0, Role::Separator);
}

/// A telemetry checkbox with its title and what it sends; a click flips it.
fn share_toggle(
    mtm: MainThreadMarker,
    share: Share,
    frame: Box2,
    state: &Rc<State>,
    dispatch: &Dispatch,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, frame);
    let drawn = Rc::clone(state);
    canvas.on_draw(move |p| draw_toggle(p, share, &drawn));
    let send = Rc::clone(dispatch);
    canvas.on_click(move || send(Event::Share(share)));
    canvas
}

fn draw_toggle(p: &Painter, share: Share, state: &State) {
    if p.pressed() {
        p.set_alpha(0.6);
    }
    let side = style::CHECKBOX;
    let mark = rect(style::CARD_PAD, (p.height() - side) / 2.0, side, side);
    checkbox(p, mark, share.of(state.telemetry.get()));
    let (title, sends) = match share {
        Share::Usage => USAGE,
        Share::Crashes => CRASHES,
    };
    let error = state.telemetry_error.borrow();
    let line = match error.as_ref() {
        Some((failed, reason)) if *failed == share => (reason.as_str(), Role::Red),
        Some(_) | None => (sends, Role::Secondary),
    };
    let x = mark.x + side + CHECKBOX_GAP;
    let at = (x, style::CARD_TITLE_Y);
    p.text(title, at, (style::STRONG, Role::Label), Align::Left);
    let room = p.width() - style::CARD_PAD - x;
    let fitted = ellipsize(line.0, room, |text| text_size(text, style::CAPTION).0);
    let at = (x, style::CARD_LINE_Y);
    p.text(&fitted, at, (style::CAPTION, line.1), Align::Left);
}

/// A checkbox: filled with a check mark when on, outlined when off.
fn checkbox(p: &Painter, frame: Box2, on: bool) {
    let radius = style::CHECKBOX_RADIUS;
    if !on {
        p.fill(frame, radius, Role::Raised);
        p.stroke(frame, radius, Role::Tertiary, 1.0);
        return;
    }
    p.fill(frame, radius, Role::Accent);
    let (x, y, s) = (frame.x, frame.y, frame.w / 16.0);
    let mark = [
        (x + 4.0 * s, y + 8.5 * s),
        (x + 7.0 * s, y + 11.5 * s),
        (x + 12.0 * s, y + 5.0 * s),
    ];
    p.line(&mark, 2.0 * s, Role::White);
}

/// An editor window on the dusk scene, with Lua lines and a blinking cursor.
fn editor_art(p: &Painter, seconds: f64) {
    let frame = style::EDITOR;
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
