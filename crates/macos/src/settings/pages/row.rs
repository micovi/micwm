//! A row of a settings card: what it is called at the left, its control at the right,
//! and between them why the control does not react, when it does not.

use crate::ffi::onboarding::{Align, Font, Painter, Role, text_size, wrapped_height};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::draw::line_height;
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::layout;

/// The top of a page's first card.
pub const TOP: f64 = 84.0;
/// The note on a setting that `m.set` in `init.lua` assigned.
pub const LOCKED: &str = "set in init.lua";
/// What that note means, under the card.
const WHY_LOCKED: &str = "Settings marked “set in init.lua” come from m.set in your \
                          config and win over this window.";
/// Between a card and the line that explains its locked rows.
const WHY_GAP: f64 = 7.0;
/// Between a row's label and the hint after it.
const HINT_GAP: f64 = 10.0;
/// Between a row's control and what is written left of it.
pub const NOTE_GAP: f64 = 12.0;

/// What a row says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text<'a> {
    /// The setting's name.
    pub label: &'a str,
    /// More about the setting, small, after its name.
    pub hint: Option<&'a str>,
    /// Why the control does not react, left of the control.
    pub note: Option<&'a str>,
    /// Whether the name is dimmed, as for a control that is locked.
    pub dimmed: bool,
}

/// A card as wide as the page's content, `height` tall from `top`.
#[must_use]
pub const fn card(top: f64, height: f64) -> Box2 {
    rect(layout::CONTENT_X, top, layout::CONTENT_W, height)
}

/// Where a control of `size` sits in the row `row`: at the right, centered.
#[must_use]
pub fn control(row: Box2, size: (f64, f64)) -> Box2 {
    rect(
        row.x + row.w - style::CARD_PAD - size.0,
        (row.y + (row.h - size.1) / 2.0).round(),
        size.0,
        size.1,
    )
}

/// The top of a line of `font` centered in `row`.
#[must_use]
pub fn text_top(row: Box2, font: Font) -> f64 {
    (row.y + (row.h - line_height(font)) / 2.0).round()
}

/// Draws a line of text that ends at `right`; returns where it starts.
pub fn text_ending(p: &Painter, text: &str, right: f64, top: f64, ink: (Font, Role)) -> f64 {
    let left = right - text_size(text, ink.0).0;
    p.text(text, (left, top), ink, Align::Left);
    left
}

/// The line between a row and the one above it.
pub fn separator(p: &Painter, row: Box2) {
    let ends = [(row.x + 1.0, row.y), (row.x + row.w - 1.0, row.y)];
    p.line(&ends, 1.0, Role::Separator);
}

/// Draws what `row` says: its name and hint from the left, its note ending before
/// `right`, the left edge of whatever the row has at its right.
pub fn draw(p: &Painter, row: Box2, text: &Text, right: f64) {
    let ink = if text.dimmed {
        Role::Tertiary
    } else {
        Role::Label
    };
    let top = text_top(row, style::BODY);
    let at = (row.x + style::CARD_PAD, top);
    let width = p.text(text.label, at, (style::BODY, ink), Align::Left);
    if let Some(hint) = text.hint {
        // The smaller line sits on the label's baseline.
        let drop = (line_height(style::BODY) - line_height(style::CAPTION)) * 0.75;
        let at = (at.0 + width + HINT_GAP, top + drop.round());
        p.text(hint, at, (style::CAPTION, Role::Tertiary), Align::Left);
    }
    if let Some(note) = text.note {
        let ink = (style::BODY, Role::Tertiary);
        text_ending(p, note, right - NOTE_GAP, top, ink);
    }
}

/// Where the name and the hint of `text` end in `row`, drawn by [`draw`]: for the
/// tests that a row's words end before its control.
#[cfg(test)]
#[must_use]
pub fn text_end(row: Box2, text: &Text) -> f64 {
    let label = row.x + style::CARD_PAD + text_size(text.label, style::BODY).0;
    match text.hint {
        Some(hint) => label + HINT_GAP + text_size(hint, style::CAPTION).0,
        None => label,
    }
}

/// The height the explanation of the locked rows takes under a card, its gap to the
/// card included.
#[must_use]
pub fn why_locked_height() -> f64 {
    WHY_GAP + wrapped_height(WHY_LOCKED, why_width(), style::NOTE).ceil()
}

/// The width the explanation wraps at: the card's, inside its corners.
const fn why_width() -> f64 {
    layout::CONTENT_W - 2.0 * style::CARD_PAD
}

/// Explains the locked rows of the card that ends at `bottom`.
pub fn why_locked(p: &Painter, bottom: f64) {
    let width = why_width();
    let height = wrapped_height(WHY_LOCKED, width, style::NOTE).ceil();
    let frame = rect(
        layout::CONTENT_X + style::CARD_PAD,
        bottom + WHY_GAP,
        width,
        height,
    );
    let ink = (style::NOTE, Role::Secondary);
    p.paragraph(WHY_LOCKED, frame, ink, Align::Left);
}
