//! `AppKit` pieces of the onboarding window: a drawing view that also serves as a
//! button, timers, the window itself, and small helpers for URLs, Finder, the
//! pasteboard, and rendering a view to PNG.
//!
//! This module holds the colors, fonts, and text measuring the others share.

mod canvas;
mod paint;
mod shell;
mod timer;
mod window;

pub use self::canvas::{Canvas, redraw, scroll_view};
pub use self::paint::Painter;
pub use self::shell::{copy, open_url, reveal};
pub use self::timer::{Ticker, soon};
pub use self::window::{
    CloseWatch, bring_forward, cross_fade, new_window, set_appearance, window_png,
};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSForegroundColorAttributeName, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSStringDrawing, NSStringDrawingOptions,
    NSStringNSExtendedStringDrawing, NSTextAlignment,
};
use objc2_foundation::{NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize, NSString};

use crate::onboarding::art::Box2;

/// The colors the window draws with. Each resolves in the view's appearance, so a
/// drawing follows light and dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Primary text and the strongest shapes.
    Label,
    /// Secondary text.
    Secondary,
    /// Dimmed text and outlines.
    Tertiary,
    /// Inactive dots and the faintest shapes.
    Quaternary,
    /// Borders and dividers.
    Separator,
    /// The surface of a card.
    Card,
    /// A raised surface on a card: keycaps, the menu bar strip.
    Raised,
    /// The granted state.
    Green,
    /// An error.
    Red,
    /// Text on a `Label`-filled shape.
    OnLabel,
    /// White, for marks on green.
    White,
}

/// The weight of a font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// Body text.
    Regular,
    /// Keycaps.
    Medium,
    /// Titles.
    Semibold,
}

/// A system font: size, weight, and whether it is the monospaced one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    /// Size in points.
    pub size: f64,
    /// Weight.
    pub weight: Weight,
    /// The monospaced system font instead of the proportional one.
    pub mono: bool,
}

/// How a line of text sits on its anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// The anchor is the left edge.
    Left,
    /// The anchor is the center.
    Center,
}

fn weight_value(weight: Weight) -> f64 {
    // SAFETY: the weights are immutable AppKit constants.
    unsafe {
        match weight {
            Weight::Regular => NSFontWeightRegular,
            Weight::Medium => NSFontWeightMedium,
            Weight::Semibold => NSFontWeightSemibold,
        }
    }
}

fn ns_font(font: Font) -> Retained<NSFont> {
    let weight = weight_value(font.weight);
    if font.mono {
        NSFont::monospacedSystemFontOfSize_weight(font.size, weight)
    } else {
        NSFont::systemFontOfSize_weight(font.size, weight)
    }
}

fn ns_color(role: Role, dark: bool) -> Retained<NSColor> {
    match role {
        Role::Label => NSColor::labelColor(),
        Role::Secondary => NSColor::secondaryLabelColor(),
        Role::Tertiary => NSColor::tertiaryLabelColor(),
        Role::Quaternary => NSColor::quaternaryLabelColor(),
        Role::Separator => NSColor::separatorColor(),
        Role::Card if dark => NSColor::colorWithWhite_alpha(1.0, 0.05),
        Role::Card => NSColor::colorWithWhite_alpha(1.0, 0.55),
        Role::Raised if dark => NSColor::colorWithWhite_alpha(1.0, 0.09),
        Role::Raised => NSColor::colorWithWhite_alpha(1.0, 0.9),
        Role::Green => NSColor::systemGreenColor(),
        Role::Red => NSColor::systemRedColor(),
        Role::OnLabel => NSColor::textBackgroundColor(),
        Role::White => NSColor::whiteColor(),
    }
}

type TextAttributes = NSDictionary<NSAttributedStringKey, AnyObject>;

fn attributes(font: Font, color: &NSColor, centered: bool) -> Retained<TextAttributes> {
    let font = ns_font(font);
    let style = NSMutableParagraphStyle::new();
    if centered {
        style.setAlignment(NSTextAlignment::Center);
    }
    let font: &AnyObject = font.as_ref();
    let color: &AnyObject = color.as_ref();
    let style: &AnyObject = style.as_ref();
    // SAFETY: the keys are immutable AppKit constants.
    let keys = unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
        ]
    };
    NSDictionary::from_slices(&keys, &[font, color, style])
}

/// The width and height of one line of text, in points.
#[must_use]
pub fn text_size(text: &str, font: Font) -> (f64, f64) {
    let attributes = attributes(font, &NSColor::labelColor(), false);
    // SAFETY: the dictionary maps attribute names to values of the types they require.
    let size = unsafe { NSString::from_str(text).sizeWithAttributes(Some(&attributes)) };
    (size.width.ceil(), size.height.ceil())
}

/// The height of a text wrapped to `width`, in points.
#[must_use]
pub fn wrapped_height(text: &str, width: f64, font: Font) -> f64 {
    let attributes = attributes(font, &NSColor::labelColor(), true);
    let size = NSSize {
        width,
        height: f64::MAX,
    };
    // SAFETY: as in `text_size`; no string drawing context is passed.
    let rect = unsafe {
        NSString::from_str(text).boundingRectWithSize_options_attributes_context(
            size,
            NSStringDrawingOptions::UsesLineFragmentOrigin,
            Some(&attributes),
            None,
        )
    };
    rect.size.height.ceil()
}

fn ns_rect(rect: Box2) -> NSRect {
    NSRect::new(
        NSPoint {
            x: rect.x,
            y: rect.y,
        },
        NSSize {
            width: rect.w,
            height: rect.h,
        },
    )
}

fn point((x, y): (f64, f64)) -> NSPoint {
    NSPoint { x, y }
}
