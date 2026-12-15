//! Step 3: the Accessibility permission, checked live.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::button::{Face, Look, button, button_width, card_button};
use super::draw::{
    TITLE_BAR, card, check, drop_shadow, heading, scene, sparkle, spinner, window_glyph,
};
use super::{Dispatch, page_frame, rect};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, Scene, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::content::Checker;
use crate::onboarding::flow::{Event, State};
use crate::onboarding::style;

const CARD: Box2 = rect(
    style::INSET,
    style::PERMISSION_CARD_TOP,
    style::WIDTH - 2.0 * style::INSET,
    style::PERMISSION_CARD_HEIGHT,
);

/// Where to find the list, under both of its names.
const HINT: &str = "Privacy & Security › Accessibility \
                    (on macOS 27: Device Control and Data Access)";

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

/// Step 3's page.
pub fn page(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let drawn = Rc::clone(state);
    page.on_draw(move |p| {
        scene(p, Scene::Lake, style::PERMISSION_SCENE);
        p.daylight(|| lock_art(p, drawn.trusted.get()));
        let body = "macOS asks once. micwm needs nothing else.";
        heading(
            p,
            style::PERMISSION_TITLE_TOP,
            "Allow micwm to *move* windows",
            Some((body, style::BODY_NARROW)),
        );
        row(p, &drawn);
        if !drawn.trusted.get() {
            help(p, &drawn.content.checker);
        }
    });
    let label = "Open System Settings";
    let frame = card_button(CARD, button_width(label, Look::Bordered));
    let send = Rc::clone(dispatch);
    let open = button(
        mtm,
        frame,
        Look::Bordered,
        move || Face::new(label),
        move || {
            send(Event::OpenSettings);
        },
    );
    page.addSubview(&open);
    if let Checker::App(_) = state.content.checker {
        page.addSubview(&finder_link(mtm, state, dispatch));
    }
    page
}

fn help(p: &Painter, checker: &Checker) {
    let at = (style::INSET, style::HELP_TOP);
    p.text(
        &help_text(checker),
        at,
        (style::BODY, Role::Secondary),
        Align::Left,
    );
    let at = (style::INSET, style::HELP_TOP + style::HINT_GAP);
    p.text(HINT, at, (style::NOTE, Role::Tertiary), Align::Left);
}

fn finder_link(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    const HEIGHT: f64 = 24.0;
    let label = "Show in Finder";
    let x = style::INSET + text_size(&help_text(&state.content.checker), style::BODY).0 + 4.0;
    let width = button_width(label, Look::Link);
    let frame = rect(x, style::HELP_TOP - 4.0, width, HEIGHT);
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

/// A pixel padlock on a window; it opens once the permission is granted.
fn lock_art(p: &Painter, open: bool) {
    const SHUT: [&str; 11] = [
        "...####...",
        "..#....#..",
        ".#......#.",
        ".#......#.",
        ".#......#.",
        "##########",
        "#SSSSSSSS#",
        "#SSS..SSS#",
        "#SSS..SSS#",
        "#SSSSSSSS#",
        "##########",
    ];
    const OPEN: [&str; 11] = [
        "......####",
        ".....#....",
        "....#.....",
        "....#.....",
        "....#.....",
        "##########",
        "#SSSSSSSS#",
        "#SSSSSSSS#",
        "#SSSSSSSS#",
        "#SSSSSSSS#",
        "##########",
    ];
    const CELL: f64 = 5.0;
    let center = style::WIDTH / 2.0;
    let frame = rect(center - 76.0, style::LOCK_TOP, 152.0, 104.0);
    drop_shadow(p, frame, 9.0);
    window_glyph(p, frame, Role::Paper);
    let origin = (center - 25.0, frame.y + TITLE_BAR + 12.0);
    let rows = if open { &OPEN } else { &SHUT };
    let fill = if open { Role::Green } else { Role::Sun };
    p.pixels(origin, CELL, rows, |c| match c {
        '#' => Some(Role::Label),
        'S' => Some(fill),
        _ => None,
    });
    if open {
        sparkle(
            p,
            (frame.x + frame.w + 18.0, frame.y + 14.0),
            15.0,
            Role::Sun,
        );
    } else {
        cursor(p, (frame.x + frame.w - 22.0, frame.y + frame.h - 18.0));
    }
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
    p.line(&outline, 3.0, Role::White);
    p.polygon(&arrow, Role::Night);
}

fn row(p: &Painter, state: &State) {
    card(p, CARD);
    let icon = (CARD.x + style::ROW_ICON_X, CARD.y + CARD.h / 2.0);
    let (name, waiting) = checker_texts(&state.content.checker);
    let x = CARD.x + style::ROW_TEXT_X;
    let name_at = (x, CARD.y + style::ROW_NAME_Y);
    p.text(&name, name_at, (style::STRONG, Role::Label), Align::Left);
    let status_at = (x, CARD.y + style::ROW_STATUS_Y);
    if state.trusted.get() {
        check(p, icon, 11.0);
        p.text(
            "Allowed",
            status_at,
            (style::BODY, Role::Green),
            Align::Left,
        );
    } else {
        spinner(p, icon, state.seconds());
        p.text(
            &waiting,
            status_at,
            (style::BODY, Role::Secondary),
            Align::Left,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_checker_says_the_check_is_about_the_host() {
        let (name, status) = checker_texts(&Checker::Host("Ghostty".to_owned()));
        assert_eq!(name, "Ghostty (this terminal)");
        assert_eq!(status, "Checking Ghostty, not micwm.app");
        let (name, _) = checker_texts(&Checker::App("/Applications/micwm.app".into()));
        assert_eq!(name, "micwm.app");
    }
}
