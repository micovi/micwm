//! Drawing inside a canvas: shapes and text by role.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSGraphicsContext, NSLineCapStyle, NSLineJoinStyle, NSStringDrawing,
};
use objc2_foundation::NSString;

use super::{Align, Font, Role, Scene, attributes, ns_color, ns_rect, point, scene};
use crate::onboarding::art::Box2;

/// Draws inside a [`Canvas`]: top-left origin, colors by [`Role`].
pub struct Painter {
    width: f64,
    height: f64,
    dark: Cell<bool>,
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
        let color = ns_color(role, self.dark.get());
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
        let half = width / 2.0;
        let inner = Box2 {
            x: rect.x + half,
            y: rect.y + half,
            w: rect.w - width,
            h: rect.h - width,
        };
        self.color(role).setStroke();
        let radius = (radius - half).max(0.0);
        let path =
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(inner), radius, radius);
        path.setLineWidth(width);
        path.stroke();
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
