//! Sizes and fonts of the onboarding window, in points.

use crate::ffi::onboarding::{Font, Weight};

/// The window's content width.
pub const WIDTH: f64 = 560.0;
/// The window's content height, title bar included.
pub const HEIGHT: f64 = 420.0;
/// The left and right margin of the content.
pub const INSET: f64 = 28.0;
/// The width body text wraps at.
pub const BODY_WIDTH: f64 = 480.0;
/// The width two-line body text wraps at.
pub const BODY_NARROW: f64 = 440.0;
/// Between a title and its body.
pub const TITLE_GAP: f64 = 8.0;
/// The corner radius of a card.
pub const CARD_RADIUS: f64 = 10.0;
/// Between stacked cards.
pub const CARD_GAP: f64 = 8.0;
/// Inside a card, left and right.
pub const CARD_PAD: f64 = 14.0;
/// A row of the keys list.
pub const ROW_HEIGHT: f64 = 30.0;
/// Rows shown before the keys list scrolls.
pub const MAX_ROWS: usize = 8;
/// A keycap's height.
pub const CAP_HEIGHT: f64 = 20.0;
/// A keycap's narrowest width.
pub const CAP_MIN_WIDTH: f64 = 24.0;
/// A keycap's corner radius.
pub const CAP_RADIUS: f64 = 5.0;
/// Between the parts of a key row.
pub const PART_GAP: f64 = 6.0;
/// The footer's distance from the window's sides and bottom.
pub const FOOTER_INSET: f64 = 20.0;
/// The footer's height.
pub const FOOTER_HEIGHT: f64 = 70.0;
/// An inactive step dot.
pub const DOT: f64 = 5.0;
/// The active step's pill width.
pub const DOT_ACTIVE: f64 = 16.0;
/// Between step dots.
pub const DOT_GAP: f64 = 6.0;
/// The primary button's smallest size.
pub const BUTTON: (f64, f64) = (84.0, 30.0);
/// The primary button's corner radius.
pub const BUTTON_RADIUS: f64 = 7.0;
/// A card button's height.
pub const SMALL_BUTTON_HEIGHT: f64 = 26.0;
/// Seconds between ticks of the animation timer.
pub const TICK: f64 = 1.0 / 30.0;
/// Ticks between two permission checks (0.5 s).
pub const POLL_EVERY_TICKS: u64 = 15;
/// Ticks "Copied" stays (1.5 s).
pub const COPIED_TICKS: u32 = 45;
/// Seconds of a page cross-fade.
pub const FADE: f64 = 0.2;

const fn font(size: f64, weight: Weight) -> Font {
    Font {
        size,
        weight,
        mono: false,
    }
}

/// A step's title.
pub const TITLE: Font = font(22.0, Weight::Semibold);
/// Secondary text under a title.
pub const BODY: Font = font(13.0, Weight::Regular);
/// A card's title.
pub const STRONG: Font = font(13.0, Weight::Semibold);
/// A button label.
pub const BUTTON_FONT: Font = font(13.0, Weight::Medium);
/// A keycap label.
pub const CAP: Font = font(12.0, Weight::Medium);
/// Small notes.
pub const NOTE: Font = font(11.0, Weight::Regular);
/// Captions and the line under the keys.
pub const CAPTION: Font = font(12.0, Weight::Regular);
/// Paths and commands.
pub const MONO: Font = Font {
    size: 12.0,
    weight: Weight::Regular,
    mono: true,
};
