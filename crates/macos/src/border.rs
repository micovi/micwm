//! The ring around the focused window.
//!
//! One transparent, click-through window outside the focused window's frame, in the
//! gap, ordered directly above it so windows in front of it cover the ring too.

use micwm_core::{BorderColor, BorderStyle, Rect, WindowId};

use crate::error::Error;
use crate::ffi::appkit::main_thread;
use crate::ffi::border::{Paint, RingWindow, Stroke, primary_height};
use crate::geometry::{FloatRect, ax_to_cocoa};

/// The focus border. Lives on the main thread.
pub struct FocusBorder {
    ring: RingWindow,
}

impl FocusBorder {
    /// Creates the border, hidden.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] off the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = main_thread().ok_or(Error::NotMainThread)?;
        Ok(Self {
            ring: RingWindow::new(mtm),
        })
    }

    /// Draws the ring around `window`, whose frame is `frame` in Accessibility
    /// coordinates. Hides it when there is no screen.
    pub fn show(&self, window: WindowId, frame: Rect, style: BorderStyle) {
        let Some(height) = main_thread().and_then(primary_height) else {
            self.hide();
            return;
        };
        let ring = ax_to_cocoa(grown(frame, style.width), height);
        self.ring.show(ring, window.0, stroke(style));
    }

    /// Takes the ring off the screen.
    pub fn hide(&self) {
        self.ring.hide();
    }
}

/// `frame` grown by `width` on every side.
fn grown(frame: Rect, width: u32) -> FloatRect {
    let width = f64::from(width);
    FloatRect {
        x: f64::from(frame.x) - width,
        y: f64::from(frame.y) - width,
        w: f64::from(frame.w) + 2.0 * width,
        h: f64::from(frame.h) + 2.0 * width,
    }
}

/// A border colour as the views draw it.
pub(crate) fn paint(color: BorderColor) -> Paint {
    match color {
        BorderColor::Accent => Paint::Accent,
        BorderColor::Rgb { red, green, blue } => Paint::Srgb(
            f64::from(red) / 255.0,
            f64::from(green) / 255.0,
            f64::from(blue) / 255.0,
        ),
    }
}

fn stroke(style: BorderStyle) -> Stroke {
    Stroke {
        width: f64::from(style.width),
        radius: f64::from(style.radius),
        paint: paint(style.color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_surrounds_the_frame_by_its_width() {
        let ring = grown(Rect::new(10, 20, 300, 200), 3);
        assert_eq!(
            ring,
            FloatRect {
                x: 7.0,
                y: 17.0,
                w: 306.0,
                h: 206.0
            }
        );
    }

    #[test]
    fn cocoa_flips_y_around_the_primary_screen() {
        let rect = FloatRect {
            x: 7.0,
            y: 17.0,
            w: 306.0,
            h: 206.0,
        };
        assert_eq!(
            ax_to_cocoa(rect, 1000.0),
            FloatRect {
                x: 7.0,
                y: 777.0,
                w: 306.0,
                h: 206.0
            }
        );
    }

    #[test]
    fn the_ring_of_a_window_on_a_display_left_of_and_above_the_primary_one_stays_there() {
        // A 1920x1080 display left of a 1440x900 primary one, its top 180 pt higher.
        let ring = grown(Rect::new(-1900, -160, 800, 600), 2);
        assert_eq!(
            ax_to_cocoa(ring, 900.0),
            FloatRect {
                x: -1902.0,
                y: 458.0,
                w: 804.0,
                h: 604.0
            }
        );
    }

    #[test]
    fn colors_become_unit_channels() {
        let style = BorderStyle {
            width: 2,
            radius: 12,
            color: BorderColor::Rgb {
                red: 255,
                green: 0,
                blue: 51,
            },
        };
        assert_eq!(
            stroke(style),
            Stroke {
                width: 2.0,
                radius: 12.0,
                paint: Paint::Srgb(1.0, 0.0, 0.2)
            }
        );
        let accent = BorderStyle::default();
        assert_eq!(stroke(accent).paint, Paint::Accent);
    }
}
