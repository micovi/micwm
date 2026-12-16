//! Sizes and fonts of the onboarding window, in points.

use crate::ffi::onboarding::{Family, Font, Weight};
use crate::onboarding::art::Box2;

/// The window's content width.
pub const WIDTH: f64 = 600.0;
/// The window's content height, title bar included.
pub const HEIGHT: f64 = 470.0;
/// The left and right margin of the content.
pub const INSET: f64 = 28.0;
/// The width body text wraps at.
pub const BODY_WIDTH: f64 = WIDTH - 2.0 * INSET;
/// The width two-line body text wraps at.
pub const BODY_NARROW: f64 = 460.0;
/// Between a title and its body.
pub const TITLE_GAP: f64 = 8.0;
/// The corner radius of a card.
pub const CARD_RADIUS: f64 = 12.0;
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
/// The ledge under a raised button.
pub const LEDGE: f64 = 4.0;
/// An inactive step dot.
pub const DOT: f64 = 6.0;
/// The active step's pill width.
pub const DOT_ACTIVE: f64 = 18.0;
/// Between step dots.
pub const DOT_GAP: f64 = 5.0;
/// The primary button's smallest size.
pub const BUTTON: (f64, f64) = (104.0, 36.0);
/// The primary button's corner radius.
pub const BUTTON_RADIUS: f64 = 10.0;
/// A card button's height.
pub const SMALL_BUTTON_HEIGHT: f64 = 31.0;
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
        family: Family::Sans,
        tracking: 0.0,
    }
}

/// A step's title.
pub const TITLE: Font = Font {
    tracking: -0.7,
    ..font(25.0, Weight::Semibold)
};
/// The emphasized word of a title, in the serif italic and the accent color.
pub const TITLE_EM: Font = Font {
    family: Family::Serif,
    tracking: -0.3,
    ..font(27.0, Weight::Regular)
};
/// The title written on a scene.
pub const TITLE_ON_SCENE: Font = Font {
    tracking: -0.9,
    ..font(30.0, Weight::Bold)
};
/// Secondary text under a title.
pub const BODY: Font = font(13.5, Weight::Regular);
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
    family: Family::Mono,
    ..font(12.0, Weight::Regular)
};

/// A workspace name in the menu bar picture.
pub const CHIP_FONT: Font = font(13.0, Weight::Medium);

// --- Layout of the pages, top to bottom ---

/// Step 1: the scene's height.
pub const TILING_SCENE: f64 = 284.0;
/// Step 1: the desktop picture on the scene.
pub const DESKTOP: Box2 = Box2 {
    x: 160.0,
    y: 50.0,
    w: 280.0,
    h: 176.0,
};
/// Step 1: the title's top.
pub const TILING_TITLE_TOP: f64 = 314.0;

/// Step 2: the scene's height.
pub const WORKSPACES_SCENE: f64 = 284.0;
/// Step 2: the menu bar picture, bar and desktop below it.
pub const BAR: Box2 = Box2 {
    x: 120.0,
    y: 56.0,
    w: 360.0,
    h: 74.0,
};
/// Step 2: the bar's height.
pub const BAR_HEIGHT: f64 = 46.0;
/// Step 2: room at the bar's right for the status icons.
pub const BAR_ICONS: f64 = 110.0;
/// Step 2: a workspace name's chip.
pub const CHIP_HEIGHT: f64 = 24.0;
/// Step 2: a chip's narrowest width.
pub const CHIP_MIN_WIDTH: f64 = 32.0;
/// Step 2: a chip's width beyond its name.
pub const CHIP_PAD: f64 = 18.0;
/// Step 2: between chips.
pub const CHIP_GAP: f64 = 6.0;
/// Step 2: between the picture and its caption.
pub const CAPTION_GAP: f64 = 12.0;
/// Step 2: the title's top.
pub const WORKSPACES_TITLE_TOP: f64 = 314.0;

/// Step 3: the scene's height.
pub const PERMISSION_SCENE: f64 = 190.0;
/// Step 3: the lock picture's top.
pub const LOCK_TOP: f64 = 46.0;
/// Step 3: the title's top.
pub const PERMISSION_TITLE_TOP: f64 = 212.0;
/// Step 3: the permission row's top.
pub const PERMISSION_CARD_TOP: f64 = 290.0;
/// Step 3: the permission row's height.
pub const PERMISSION_CARD_HEIGHT: f64 = 60.0;
/// Step 3: the help line's top.
pub const HELP_TOP: f64 = 362.0;
/// Step 3: from the help line to the hint under it.
pub const HINT_GAP: f64 = 20.0;
/// A row's status icon center, from the card's left.
pub const ROW_ICON_X: f64 = 30.0;
/// A row's texts, from the card's left.
pub const ROW_TEXT_X: f64 = 58.0;
/// The permission row's name, from the card's top.
pub const ROW_NAME_Y: f64 = 12.0;
/// The permission row's status, from the card's top.
pub const ROW_STATUS_Y: f64 = 31.0;

/// Step 4: the scene's height.
pub const KEYS_SCENE: f64 = 90.0;
/// Step 4: the title's top, on the scene.
pub const KEYS_TITLE_TOP: f64 = 36.0;
/// Step 4: the keys list's top.
pub const KEYS_TOP: f64 = 108.0;
/// Step 4: inside a key row, left and right.
pub const ROW_PAD: f64 = 16.0;
/// Step 4: the least room between the widest label and the keys.
pub const LABEL_GAP: f64 = 24.0;
/// Step 4: between the list and the note under it.
pub const NOTE_GAP: f64 = 10.0;

/// The update window: the banner's height, as step 5's scene was before it got a
/// fourth card.
pub const CONFIG_SCENE: f64 = 150.0;
/// The update window: the title's top under that banner.
pub const CONFIG_TITLE_TOP: f64 = 168.0;
/// Step 5: the scene's height.
pub const SETUP_SCENE: f64 = 116.0;
/// Step 5: the editor picture.
pub const EDITOR: Box2 = Box2 {
    x: 64.0,
    y: 30.0,
    w: 150.0,
    h: 70.0,
};
/// Step 5: the title's top.
pub const SETUP_TITLE_TOP: f64 = 134.0;
/// Step 5: the first card's top.
pub const CONFIG_TOP: f64 = 180.0;
/// Step 5: a card's height.
pub const CONFIG_CARD_HEIGHT: f64 = 48.0;
/// A card's title, from the card's top.
pub const CARD_TITLE_Y: f64 = 7.0;
/// A card's second line, from the card's top.
pub const CARD_LINE_Y: f64 = 25.0;
/// A telemetry checkbox's side.
pub const CHECKBOX: f64 = 16.0;
/// A telemetry checkbox's corner radius.
pub const CHECKBOX_RADIUS: f64 = 4.0;
/// The autostart check's center, from the card's left.
pub const CHECK_X: f64 = 26.0;
/// The autostart texts after the check, from the card's left.
pub const CHECK_TEXT_X: f64 = 48.0;
/// The least room between a card's texts and its button.
pub const TEXT_GAP: f64 = 12.0;
/// A button's width beyond its label.
pub const BUTTON_PAD: f64 = 32.0;
/// Between "Later" and the primary button.
pub const LATER_GAP: f64 = 8.0;
