//! The footer under every page: step dots, "Later", and the primary button.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::button::{Face, Look, button, button_width};
use super::{Dispatch, rect};
use crate::ffi::onboarding::{Canvas, Painter, Role};
use crate::onboarding::flow::{Event, State, Step, footer};
use crate::onboarding::style;

/// The footer view, at the bottom of the window.
pub fn footer_bar(
    mtm: MainThreadMarker,
    state: &Rc<State>,
    dispatch: &Dispatch,
) -> Retained<Canvas> {
    let top = style::HEIGHT - style::FOOTER_HEIGHT;
    let view = Canvas::new(mtm, rect(0.0, top, style::WIDTH, style::FOOTER_HEIGHT));
    let drawn = Rc::clone(state);
    view.on_draw(move |p| dots(p, drawn.step.get()));
    let (width, height) = style::BUTTON;
    let width = ["Continue", "Done"]
        .iter()
        .map(|label| button_width(label, Look::Filled) + 8.0)
        .fold(width, f64::max);
    let button_top = style::FOOTER_HEIGHT - style::FOOTER_INSET - height;
    let x = style::WIDTH - style::FOOTER_INSET - width;
    let face_state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    let primary_face = move || {
        let footer = footer(face_state.step.get(), face_state.trusted.get());
        Face {
            enabled: footer.enabled,
            accent: footer.accent,
            ..Face::new(footer.primary)
        }
    };
    let frame = rect(x, button_top, width, height);
    view.addSubview(&button(mtm, frame, Look::Filled, primary_face, move || {
        send(Event::Primary);
    }));
    let later = button_width("Later", Look::Plain);
    let face_state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    let later_face = move || Face {
        visible: footer(face_state.step.get(), face_state.trusted.get()).later,
        ..Face::new("Later")
    };
    let frame = rect(x - later - style::LATER_GAP, button_top, later, height);
    view.addSubview(&button(mtm, frame, Look::Plain, later_face, move || {
        send(Event::Later);
    }));
    view
}

fn dots(p: &Painter, step: Step) {
    let center = p.height() - style::FOOTER_INSET - f64::midpoint(style::BUTTON.1, style::LEDGE);
    let mut x = style::INSET;
    for each in Step::ALL {
        let active = each == step;
        let width = if active {
            style::DOT_ACTIVE
        } else {
            style::DOT
        };
        let role = if active {
            Role::Accent
        } else {
            Role::Quaternary
        };
        p.fill(
            rect(x, (center - style::DOT / 2.0).round(), width, style::DOT),
            0.0,
            role,
        );
        x += width + style::DOT_GAP;
    }
}
