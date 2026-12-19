//! `AppKit` pieces of the onboarding window: a drawing view that also serves as a
//! button, timers, the window itself, and small helpers for URLs, Finder, the
//! pasteboard, and rendering a view to PNG.
//!
//! This module holds the colors, fonts, and text measuring the others share.

mod canvas;
mod paint;
mod scene;
mod shell;
mod timer;
mod window;

#[expect(unused_imports, reason = "used by the settings window, added next")]
pub use self::canvas::Pointer;
pub use self::canvas::{Canvas, redraw, scroll_view};
pub use self::paint::Painter;
pub use self::scene::Scene;
pub use self::shell::{copy, open_url, reveal};
pub use self::timer::{Ticker, soon};
pub use self::window::{
    CloseWatch, bring_forward, cross_fade, new_window, set_appearance, window_png,
};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSFontWeightBold, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSKernAttributeName,
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSStringDrawing,
    NSStringDrawingOptions, NSStringNSExtendedStringDrawing, NSTextAlignment,
};
use objc2_foundation::{
    NSAttributedStringKey, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};

use crate::onboarding::art::Box2;

/// The colors the window draws with: the landing page's palette, paper and ink by day,
/// night blue and paper by night. Each has a light and a dark value.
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
    /// The window's background: paper by day, night blue by night.
    Paper,
    /// Highlights: the emphasized title word, the active step, the focused window.
    Accent,
    /// The ledge under a raised button or window.
    Ledge,
    /// The frame around the desktop pictures: a pale sky.
    Sky,
    /// The sparkles: sun yellow.
    Sun,
    /// The first title bar dot.
    Tomato,
    /// The second title bar dot.
    Amber,
    /// The third title bar dot.
    Leaf,
    /// A terminal's background.
    Night,
    /// A terminal's text.
    Mint,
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
    /// The emphasized title word.
    Bold,
}

/// A font's family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// The system font.
    Sans,
    /// The monospaced system font.
    Mono,
    /// Georgia Italic, for the emphasized word of a title.
    Serif,
}

/// A font: size, weight, family, and the space between letters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    /// Size in points.
    pub size: f64,
    /// Weight.
    pub weight: Weight,
    /// Which family.
    pub family: Family,
    /// Added between letters, in points; negative tightens.
    pub tracking: f64,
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
            Weight::Bold => NSFontWeightBold,
        }
    }
}

fn ns_font(font: Font) -> Retained<NSFont> {
    let weight = weight_value(font.weight);
    match font.family {
        Family::Sans => NSFont::systemFontOfSize_weight(font.size, weight),
        Family::Mono => NSFont::monospacedSystemFontOfSize_weight(font.size, weight),
        Family::Serif => {
            NSFont::fontWithName_size(&NSString::from_str("Georgia-Italic"), font.size)
                .unwrap_or_else(|| NSFont::systemFontOfSize_weight(font.size, weight))
        }
    }
}

/// An sRGB color from `0xRRGGBB` and an alpha.
fn rgb(hex: u32, alpha: f64) -> Retained<NSColor> {
    let channel = |shift: u32| f64::from((hex >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(channel(16), channel(8), channel(0), alpha)
}

/// The landing page's ink and paper.
const INK: u32 = 0x10_29_46;
const PAPER: u32 = 0xff_fd_f1;
const NIGHT: u32 = 0x0b_16_40;

/// A role's color by day and by night, as `0xRRGGBB` and alpha.
const fn palette(role: Role) -> [(u32, f64); 2] {
    const WHITE: u32 = 0xff_ff_ff;
    match role {
        Role::Label => [(INK, 1.0), (PAPER, 1.0)],
        Role::Secondary => [(INK, 0.72), (PAPER, 0.72)],
        Role::Tertiary => [(INK, 0.45), (PAPER, 0.45)],
        Role::Quaternary => [(INK, 0.2), (PAPER, 0.2)],
        Role::Separator => [(INK, 0.14), (PAPER, 0.14)],
        Role::Card => [(WHITE, 0.75), (WHITE, 0.06)],
        Role::Raised => [(WHITE, 1.0), (WHITE, 0.12)],
        Role::Green => [(0x2f_ae_5b, 1.0), (0x4c_d2_7a, 1.0)],
        Role::Red => [(0xe0_45_2b, 1.0), (0xff_6a_50, 1.0)],
        Role::OnLabel => [(PAPER, 1.0), (INK, 1.0)],
        Role::White => [(WHITE, 1.0), (WHITE, 1.0)],
        Role::Paper => [(PAPER, 1.0), (NIGHT, 1.0)],
        Role::Accent => [(0x08_7e_e1, 1.0), (0xff_e4_9e, 1.0)],
        Role::Ledge => [(0x95_b0_c2, 1.0), (0x00_00_00, 0.45)],
        Role::Sky => [(0xa5_dc_ff, 1.0), (0x2a_3f_86, 1.0)],
        Role::Sun => [(0xff_df_58, 1.0), (0xff_df_58, 1.0)],
        Role::Tomato => [(0xff_63_47, 1.0), (0xff_63_47, 1.0)],
        Role::Amber => [(0xf6_ba_41, 1.0), (0xf6_ba_41, 1.0)],
        Role::Leaf => [(0x60_c9_70, 1.0), (0x60_c9_70, 1.0)],
        Role::Night => [(0x12_21_3a, 1.0), (0x12_21_3a, 1.0)],
        Role::Mint => [(0xce_ff_ea, 1.0), (0xce_ff_ea, 1.0)],
    }
}

fn ns_color(role: Role, dark: bool) -> Retained<NSColor> {
    let [day, night] = palette(role);
    let (hex, alpha) = if dark { night } else { day };
    rgb(hex, alpha)
}

type TextAttributes = NSDictionary<NSAttributedStringKey, AnyObject>;

fn attributes(font: Font, color: &NSColor, centered: bool) -> Retained<TextAttributes> {
    let tracking = font.tracking;
    let font = ns_font(font);
    let style = NSMutableParagraphStyle::new();
    if centered {
        style.setAlignment(NSTextAlignment::Center);
    }
    let kern = NSNumber::new_f64(tracking);
    let font: &AnyObject = font.as_ref();
    let color: &AnyObject = color.as_ref();
    let style: &AnyObject = style.as_ref();
    let kern: &AnyObject = kern.as_ref();
    // SAFETY: the keys are immutable AppKit constants.
    let keys = unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
            NSKernAttributeName,
        ]
    };
    NSDictionary::from_slices(&keys, &[font, color, style, kern])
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
