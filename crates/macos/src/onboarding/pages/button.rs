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
    text_size(label, font).0 + style::BUTTON_PAD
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

fn draw(p: &Painter, look: Look, face: &Face) {
    if !face.visible {
        return;
    }
    if p.pressed() {
        p.set_alpha(0.7);
    }
    let full = rect(0.0, 0.0, p.width(), p.height());
    let (font, ink) = match look {
        Look::Filled => {
            let (fill, ink) = filled_roles(face);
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
    let center = p.width() / 2.0;
    let width = p.text(&face.label, (center, top), (font, ink), Align::Center);
    if look == Look::Link {
        let y = top + height - 1.5;
        let x = (p.width() - width) / 2.0;
        p.line(&[(x, y), (x + width, y)], 1.0, ink);
    }
}
