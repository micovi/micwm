//! Liquid Glass for the workspace strip: `NSGlassEffectView`, which `AppKit` has from
//! macOS 26 on. The classes are looked up when the strip is made, so the program still
//! starts where they do not exist.

use std::ffi::CStr;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2_app_kit::{NSColor, NSGlassEffectContainerView, NSGlassEffectView, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::border::Paint;

/// The two classes a [`Glass`] is made of.
const CLASSES: [&CStr; 2] = [c"NSGlassEffectView", c"NSGlassEffectContainerView"];

/// Whether the running system has a class called `name`.
fn has_class(name: &CStr) -> bool {
    AnyClass::get(name).is_some()
}

/// Whether the running system has Liquid Glass.
#[must_use]
pub fn available() -> bool {
    CLASSES.iter().all(|name| has_class(name))
}

/// A rectangle in `AppKit` coordinates: `(x, y, width, height)`, origin at the bottom
/// left.
pub type Frame = (f64, f64, f64, f64);

fn ns_rect((x, y, width, height): Frame) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn ns_color(paint: Paint) -> Retained<NSColor> {
    match paint {
        Paint::Accent => NSColor::controlAccentColor(),
        Paint::Srgb(red, green, blue) => {
            NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
        }
    }
}

/// A smaller glass on a [`Glass`], tinted: what is on it, where it is and its colour.
pub struct Tinted<'a> {
    /// What is drawn on the glass.
    pub content: &'a NSView,
    /// Where the glass is in the view of the [`Glass`].
    pub frame: Frame,
    /// The colour the glass is tinted with.
    pub paint: Paint,
}

/// A sheet of glass to put the strip on, and a smaller tinted one above it for the
/// visible workspace. Both are in one `NSGlassEffectContainerView`, which is what
/// `AppKit` asks for when glass views are close to each other: it draws them in one
/// pass, above everything else it contains.
pub struct Glass {
    root: Retained<NSGlassEffectContainerView>,
    stage: Retained<NSView>,
    sheet: Retained<NSGlassEffectView>,
    pill: Retained<NSGlassEffectView>,
}

impl Glass {
    /// A glass whose corners have `radius`, with a tinted glass whose corners have
    /// `pill_radius`; nothing is on either. `None` where the system has no glass.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, radius: f64, pill_radius: f64) -> Option<Self> {
        if !available() {
            return None;
        }
        // Only reached when both classes exist: the bindings look a class up by name
        // the first time it is used and panic when it is missing.
        let root = NSGlassEffectContainerView::new(mtm);
        let stage = NSView::new(mtm);
        let sheet = NSGlassEffectView::new(mtm);
        let pill = NSGlassEffectView::new(mtm);
        sheet.setCornerRadius(radius);
        pill.setCornerRadius(pill_radius);
        pill.setHidden(true);
        // The sheet first, so that the tinted glass is above it.
        stage.addSubview(&sheet);
        stage.addSubview(&pill);
        root.setContentView(Some(&stage));
        Some(Self {
            root,
            stage,
            sheet,
            pill,
        })
    }

    /// Makes `content` what is on the sheet. The view is `size` points large and the
    /// sheet is at `frame` in it; the room around the sheet is for the glass's shadow.
    pub fn hold(&self, content: &NSView, size: (f64, f64), frame: Frame) {
        let whole = ns_rect((0.0, 0.0, size.0, size.1));
        self.root.setFrame(whole);
        self.stage.setFrame(whole);
        self.sheet.setFrame(ns_rect(frame));
        content.setFrame(ns_rect((0.0, 0.0, frame.2, frame.3)));
        self.sheet.setContentView(Some(content));
    }

    /// Puts the tinted glass on the sheet, or takes it away with `None`.
    pub fn hold_tinted(&self, tinted: Option<&Tinted<'_>>) {
        let Some(tinted) = tinted else {
            self.pill.setContentView(None);
            self.pill.setHidden(true);
            return;
        };
        let (_, _, width, height) = tinted.frame;
        self.pill.setFrame(ns_rect(tinted.frame));
        self.pill.setTintColor(Some(&ns_color(tinted.paint)));
        tinted.content.setFrame(ns_rect((0.0, 0.0, width, height)));
        self.pill.setContentView(Some(tinted.content));
        self.pill.setHidden(false);
    }

    /// The view to show.
    #[must_use]
    pub fn view(&self) -> &NSView {
        &self.root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_is_found_by_its_name() {
        assert!(has_class(c"NSView"));
        assert!(!has_class(c"MicwmNoSuchView"));
    }

    #[test]
    fn glass_needs_both_of_its_classes() {
        let both = CLASSES.iter().all(|name| has_class(name));
        assert_eq!(available(), both);
    }
}
