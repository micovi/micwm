//! Drawing inside a canvas: shapes and text by role.

use std::cell::Cell;
use std::path::Path;

use objc2::rc::Retained;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSCompositingOperation, NSGraphicsContext, NSLineCapStyle,
    NSLineJoinStyle, NSStringDrawing, NSWorkspace,
};
use objc2_foundation::{NSRect, NSString};

use super::{
    Align, Family, Font, Role, Scene, Weight, attributes, ns_color, ns_rect, point, scene,
    text_size,
};
use crate::ffi::border::Paint;
use crate::onboarding::art::Box2;

/// The dash and the gap of a dashed line, in points.
const DASH: [f64; 2] = [4.0, 3.0];
/// The corner radius of the square drawn in place of a missing icon, as a part of its
/// side: close to the rounding of an app icon.
const TILE_ROUNDING: f64 = 0.225;
/// The size of the letter in that square, as a part of its height.
const TILE_LETTER: f64 = 0.5;
/// How much of the label colour the faintest shapes on glass have: letter tiles and
/// chips. Dark on light glass and light on dark glass, since the label colour is.
const GLASS_FILL: f64 = 0.14;

/// The colour `role` has on glass: the label colours `AppKit` keeps readable on a
/// translucent surface. `None` for a role that keeps its palette colour there.
fn glass_color(role: Role) -> Option<Retained<NSColor>> {
    match role {
        Role::Label => Some(NSColor::labelColor()),
        Role::Secondary => Some(NSColor::secondaryLabelColor()),
        Role::Tertiary => Some(NSColor::tertiaryLabelColor()),
        Role::Quaternary => Some(NSColor::labelColor().colorWithAlphaComponent(GLASS_FILL)),
        Role::Separator
        | Role::Card
        | Role::Raised
        | Role::Green
        | Role::Red
        | Role::OnLabel
        | Role::White
        | Role::Paper
        | Role::Accent
        | Role::Ledge
        | Role::Sky
        | Role::Sun
        | Role::Tomato
        | Role::Amber
        | Role::Leaf
        | Role::Night
        | Role::Mint => None,
    }
}

/// The path of a `width`-wide line just inside the edge of a rounded rectangle.
fn edge(rect: Box2, radius: f64, width: f64) -> Retained<NSBezierPath> {
    let half = width / 2.0;
    let inner = Box2 {
        x: rect.x + half,
        y: rect.y + half,
        w: rect.w - width,
        h: rect.h - width,
    };
    let radius = (radius - half).max(0.0);
    let path =
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(inner), radius, radius);
    path.setLineWidth(width);
    path
}

/// Draws inside a [`Canvas`]: top-left origin, colors by [`Role`].
pub struct Painter {
    width: f64,
    height: f64,
    dark: Cell<bool>,
    /// Whether what is drawn sits on glass; see [`Painter::on_glass`].
    glass: Cell<bool>,
    pressed: bool,
    alpha: Cell<f64>,
}

impl Painter {
    /// A painter for a canvas of `size`.
    pub(super) fn new(size: (f64, f64), dark: bool, pressed: bool) -> Self {
        Self {
            width: size.0,
            height: size.1,
            dark: Cell::new(dark),
            glass: Cell::new(false),
            pressed,
            alpha: Cell::new(1.0),
        }
    }

    /// Appearance of the view being drawn.
    pub fn is_dark(&self) -> bool {
        self.dark.get()
    }

    /// The canvas's width.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The canvas's height.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.height
    }

    /// Whether the mouse is down on the canvas.
    #[must_use]
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// Multiplies the opacity of everything drawn after it.
    pub fn set_alpha(&self, alpha: f64) {
        self.alpha.set(alpha);
    }

    fn color(&self, role: Role) -> Retained<NSColor> {
        let on_glass = self.glass.get().then_some(role);
        let color = on_glass
            .and_then(glass_color)
            .unwrap_or_else(|| ns_color(role, self.dark.get()));
        let alpha = self.alpha.get();
        if alpha < 1.0 {
            let base = color.alphaComponent();
            color.colorWithAlphaComponent(base * alpha)
        } else {
            color
        }
    }

    /// Fills a rounded rectangle.
    pub fn fill(&self, rect: Box2, radius: f64, role: Role) {
        self.color(role).setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius)
            .fill();
    }

    /// Strokes a rounded rectangle with the line inside its edge.
    pub fn stroke(&self, rect: Box2, radius: f64, role: Role, width: f64) {
        self.color(role).setStroke();
        edge(rect, radius, width).stroke();
    }

    /// Strokes a rounded rectangle with a dashed line inside its edge.
    pub fn dashed(&self, rect: Box2, radius: f64, role: Role, width: f64) {
        self.color(role).setStroke();
        let path = edge(rect, radius, width);
        // SAFETY: the pointer is to `DASH`, which holds as many lengths as the count
        // says; the path copies them.
        unsafe { path.setLineDash_count_phase(DASH.as_ptr(), DASH.len().cast_signed(), 0.0) };
        path.stroke();
    }

    /// Draws the icon of the app at `bundle_path` in `rect`, or a rounded grey square
    /// with `fallback`'s first letter when the path is `None` or has no icon.
    pub fn app_icon(&self, bundle_path: Option<&Path>, rect: Box2, fallback: &str) {
        // The workspace has a generic icon for every path, also for one that is gone.
        let path = bundle_path
            .filter(|path| path.exists())
            .and_then(Path::to_str);
        let Some(path) = path else {
            self.letter_tile(rect, fallback);
            return;
        };
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        // SAFETY: called while drawing, so a context is current; a zero source rectangle
        // means the whole image, and no hints are passed.
        unsafe {
            icon.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                ns_rect(rect),
                NSRect::ZERO,
                NSCompositingOperation::SourceOver,
                self.alpha.get(),
                true,
                None,
            );
        }
    }

    /// A rounded grey square with the first letter of `name`, where an icon would be.
    fn letter_tile(&self, rect: Box2, name: &str) {
        self.fill(rect, rect.w.min(rect.h) * TILE_ROUNDING, Role::Quaternary);
        let Some(first) = name.chars().find(|letter| letter.is_alphanumeric()) else {
            return;
        };
        let letter: String = first.to_uppercase().collect();
        let font = Font {
            size: (rect.h * TILE_LETTER).round(),
            weight: Weight::Semibold,
            family: Family::Sans,
            tracking: 0.0,
        };
        let (_, height) = text_size(&letter, font);
        let at = (rect.x + rect.w / 2.0, rect.y + (rect.h - height) / 2.0);
        self.text(&letter, at, (font, Role::Secondary), Align::Center);
    }

    /// Fills a circle.
    pub fn circle(&self, center: (f64, f64), radius: f64, role: Role) {
        self.color(role).setFill();
        let rect = Box2 {
            x: center.0 - radius,
            y: center.1 - radius,
            w: radius * 2.0,
            h: radius * 2.0,
        };
        NSBezierPath::bezierPathWithOvalInRect(ns_rect(rect)).fill();
    }

    /// Sets the fill to a colour that is not one of the palette's roles.
    fn set_fill(&self, paint: Paint) {
        let color = match paint {
            Paint::Accent => NSColor::controlAccentColor(),
            Paint::Srgb(red, green, blue) => {
                NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
            }
        };
        let alpha = self.alpha.get();
        if alpha < 1.0 {
            color.colorWithAlphaComponent(alpha).setFill();
        } else {
            color.setFill();
        }
    }

    /// Fills a circle with a colour that is not one of the palette's roles: a colour
    /// the focus border can have.
    pub fn disc(&self, center: (f64, f64), radius: f64, paint: Paint) {
        self.set_fill(paint);
        let rect = Box2 {
            x: center.0 - radius,
            y: center.1 - radius,
            w: radius * 2.0,
            h: radius * 2.0,
        };
        NSBezierPath::bezierPathWithOvalInRect(ns_rect(rect)).fill();
    }

    /// Fills a rounded rectangle with a colour the focus border can have.
    pub fn fill_paint(&self, rect: Box2, radius: f64, paint: Paint) {
        self.set_fill(paint);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius)
            .fill();
    }

    /// Strokes an arc, angles in degrees, clockwise on screen from `start` to `end`.
    pub fn arc(&self, center: (f64, f64), radius: f64, angles: (f64, f64), pen: (f64, Role)) {
        let (width, role) = pen;
        self.color(role).setStroke();
        let path = NSBezierPath::bezierPath();
        path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
            point(center),
            radius,
            angles.0,
            angles.1,
            false,
        );
        path.setLineWidth(width);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.stroke();
    }

    /// Strokes a line through the points.
    pub fn line(&self, points: &[(f64, f64)], width: f64, role: Role) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        self.color(role).setStroke();
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(point(*first));
        for next in rest {
            path.lineToPoint(point(*next));
        }
        path.setLineWidth(width);
        path.setLineCapStyle(NSLineCapStyle::Round);
        path.setLineJoinStyle(NSLineJoinStyle::Round);
        path.stroke();
    }

    /// Fills the polygon through the points.
    pub fn polygon(&self, points: &[(f64, f64)], role: Role) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        self.color(role).setFill();
        let path = NSBezierPath::bezierPath();
        path.moveToPoint(point(*first));
        for next in rest {
            path.lineToPoint(point(*next));
        }
        path.closePath();
        path.fill();
    }

    /// Draws one line of text with its top at `y`; returns its width.
    pub fn text(&self, text: &str, at: (f64, f64), ink: (Font, Role), align: Align) -> f64 {
        let (font, role) = ink;
        let attributes = attributes(font, &self.color(role), false);
        let string = NSString::from_str(text);
        // SAFETY: as in `text_size`.
        let size = unsafe { string.sizeWithAttributes(Some(&attributes)) };
        let x = match align {
            Align::Left => at.0,
            Align::Center => at.0 - size.width / 2.0,
        };
        // SAFETY: as in `text_size`; called while drawing, so a context is current.
        unsafe { string.drawAtPoint_withAttributes(point((x, at.1)), Some(&attributes)) };
        size.width
    }

    /// Draws text wrapped and centered in `rect`.
    pub fn text_in(&self, text: &str, rect: Box2, font: Font, role: Role) {
        self.paragraph(text, rect, (font, role), Align::Center);
    }

    /// Plain wrapped text. Its contents cannot create links or controls.
    pub fn paragraph(&self, text: &str, rect: Box2, ink: (Font, Role), align: Align) {
        let (font, role) = ink;
        let attributes = attributes(font, &self.color(role), align == Align::Center);
        // SAFETY: as in `text`.
        unsafe {
            NSString::from_str(text).drawInRect_withAttributes(ns_rect(rect), Some(&attributes));
        };
    }

    /// Runs `draw` in the light palette whatever the appearance: pictures that sit on
    /// a daylight scene stay in daylight.
    pub fn daylight(&self, draw: impl FnOnce()) {
        let dark = self.dark.replace(false);
        draw();
        self.dark.set(dark);
    }

    /// Runs `draw` in the dark palette whatever the appearance: what sits on the accent
    /// colour is drawn as it is at night, light on dark.
    pub fn night(&self, draw: impl FnOnce()) {
        let dark = self.dark.replace(true);
        draw();
        self.dark.set(dark);
    }

    /// Runs `draw` in the light palette whatever the appearance: what sits on a light
    /// colour is drawn as it is by day, dark on light.
    pub fn day(&self, draw: impl FnOnce()) {
        let dark = self.dark.replace(false);
        draw();
        self.dark.set(dark);
    }

    /// Runs `draw` with the ink of a glass surface: text roles are `AppKit`'s label
    /// colours and the faintest fill is a trace of the label colour, so both follow
    /// the appearance the view is drawn in. The other roles keep the palette's colours.
    pub fn on_glass(&self, draw: impl FnOnce()) {
        let glass = self.glass.replace(true);
        draw();
        self.glass.set(glass);
    }

    /// Draws a scene filling `rect`.
    pub fn scene(&self, which: Scene, rect: Box2) {
        scene::draw(which, rect, self.alpha.get());
    }

    /// Pixel art: each character of `rows` is one `size`-point square, colored by
    /// `ink`; characters `ink` maps to `None` stay clear.
    pub fn pixels(
        &self,
        origin: (f64, f64),
        size: f64,
        rows: &[&str],
        ink: impl Fn(char) -> Option<Role>,
    ) {
        let mut y = origin.1;
        for row in rows {
            let mut x = origin.0;
            for cell in row.chars() {
                if let Some(role) = ink(cell) {
                    self.color(role).setFill();
                    NSBezierPath::fillRect(ns_rect(Box2 {
                        x,
                        y,
                        w: size,
                        h: size,
                    }));
                }
                x += size;
            }
            y += size;
        }
    }

    /// Runs `draw` with drawing limited to a rounded rectangle. An opacity `draw` sets
    /// ends with it.
    pub fn clipped(&self, rect: Box2, radius: f64, draw: impl FnOnce()) {
        let alpha = self.alpha.get();
        NSGraphicsContext::saveGraphicsState_class();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(rect), radius, radius)
            .addClip();
        draw();
        NSGraphicsContext::restoreGraphicsState_class();
        self.alpha.set(alpha);
    }
}
