//! Buttons: canvases that draw a face and act on a click.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::rect;
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::style;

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
    canvas.on_draw(move |p| draw(p, look, &drawn()));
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
    let arrow = if has_arrow(label) {
        8.0 * ARROW_CELL + 8.0
    } else {
        0.0
    };
    text_size(label, font).0 + style::BUTTON_PAD + arrow
}

/// Where a button of `width` sits in a card: at the right, centered vertically.
#[must_use]
pub fn card_button(card: Box2, width: f64) -> Box2 {
    rect(
        card.x + card.w - style::CARD_PAD - width,
        card.y + (card.h - style::SMALL_BUTTON_HEIGHT) / 2.0,
        width,
        style::SMALL_BUTTON_HEIGHT,
    )
}

/// The fill and the label color of a filled button.
fn filled_roles(face: &Face) -> (Role, Role) {
    if !face.enabled {
        (Role::Quaternary, Role::Tertiary)
    } else if face.accent {
        (Role::Green, Role::White)
    } else {
        (Role::Label, Role::OnLabel)
    }
}

/// The landing page's pixel arrow, after "Continue".
const ARROW: [&str; 7] = [
    "....#...", ".....#..", "......#.", "########", "......#.", ".....#..", "....#...",
];
const ARROW_CELL: f64 = 1.5;

/// Whether a label gets the pixel arrow after it.
fn has_arrow(label: &str) -> bool {
    label == "Continue"
}

/// The face and the ledge under it: a raised button sits on a ledge and sinks onto it
/// while pressed.
pub fn raised(p: &Painter, ledge: f64) -> (Box2, Option<Box2>) {
    let face_h = p.height() - ledge;
    if p.pressed() {
        (rect(0.0, ledge, p.width(), face_h), None)
    } else {
        let under = rect(0.0, ledge, p.width(), face_h);
        (rect(0.0, 0.0, p.width(), face_h), Some(under))
    }
}

fn draw(p: &Painter, look: Look, face: &Face) {
    if !face.visible {
        return;
    }
    let (font, ink, frame) = match look {
        Look::Filled => {
            let (fill, ink) = filled_roles(face);
            let ledge = if face.enabled { style::LEDGE } else { 0.0 };
            let (top, under) = raised(p, ledge);
            if let Some(under) = under.filter(|_| face.enabled) {
                p.fill(under, style::BUTTON_RADIUS, Role::Ledge);
            }
            p.fill(top, style::BUTTON_RADIUS, fill);
            (style::STRONG, ink, top)
        }
        Look::Bordered => {
            let (top, under) = raised(p, 3.0);
            if let Some(under) = under {
                p.fill(under, style::BUTTON_RADIUS, Role::Ledge);
            }
            p.fill(top, style::BUTTON_RADIUS, Role::Raised);
            p.stroke(top, style::BUTTON_RADIUS, Role::Tertiary, 1.0);
            (style::BUTTON_FONT, Role::Label, top)
        }
        Look::Plain | Look::Link => {
            if p.pressed() {
                p.set_alpha(0.6);
            }
            (
                style::BUTTON_FONT,
                Role::Secondary,
                rect(0.0, 0.0, p.width(), p.height()),
            )
        }
    };
    label(p, look, face, (font, ink), frame);
}

fn label(
    p: &Painter,
    look: Look,
    face: &Face,
    ink: (crate::ffi::onboarding::Font, Role),
    frame: Box2,
) {
    let (font, role) = ink;
    let (width, height) = text_size(&face.label, font);
    let arrow = if has_arrow(&face.label) {
        8.0 * ARROW_CELL + 8.0
    } else {
        0.0
    };
    let top = (frame.y + (frame.h - height) / 2.0).round();
    let left = (frame.x + (frame.w - width - arrow) / 2.0).round();
    p.text(&face.label, (left, top), (font, role), Align::Left);
    if arrow > 0.0 {
        let y = (frame.y + (frame.h - 7.0 * ARROW_CELL) / 2.0).round();
        let origin = (left + width + 8.0, y);
        p.pixels(origin, ARROW_CELL, &ARROW, |c| (c == '#').then_some(role));
    }
    if look == Look::Link {
        let y = top + height - 1.5;
        p.line(&[(left, y), (left + width, y)], 1.0, role);
    }
}
