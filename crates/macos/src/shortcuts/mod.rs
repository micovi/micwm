//! The key binding overlay: a tall panel at the right edge of the screen that lists
//! every binding, mode by mode, in the style of the setup window.

pub use crate::onboarding::{KeyPart, KeyRow};

/// What the overlay lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cheatsheet {
    /// The sections, top to bottom: the `default` mode first, then the other modes.
    pub sections: Vec<Section>,
}

/// The bindings of one mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The heading, for example `Keys` or `Resize mode`.
    pub title: String,
    /// Whether this is the mode that is active now.
    pub active: bool,
    /// The bindings as rows of keycaps.
    pub rows: Vec<KeyRow>,
}

mod panel;

use micwm_core::Rect;

use crate::error::Error;
use crate::ffi::appkit::main_thread;
use crate::ffi::border::primary_height;
use crate::ffi::onboarding::Canvas;
use crate::ffi::shortcuts::OverlayWindow;
use crate::geometry::{FloatRect, ax_to_cocoa};

/// The overlay. Lives on the main thread.
pub struct ShortcutsOverlay {
    window: OverlayWindow,
}

impl ShortcutsOverlay {
    /// Creates the overlay, hidden.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] off the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = main_thread().ok_or(Error::NotMainThread)?;
        Ok(Self {
            window: OverlayWindow::new(mtm),
        })
    }

    /// Shows `sheet` at the right edge of `area`, replacing what was shown. `area` is
    /// the usable area of a monitor in Accessibility coordinates. Shows nothing when
    /// there is no screen.
    pub fn show(&self, sheet: &Cheatsheet, area: Rect) {
        let Some(mtm) = main_thread() else {
            return;
        };
        let Some(primary_height) = primary_height(mtm) else {
            return;
        };
        let (blocks, height) = panel::layout(sheet, max_height(area));
        let canvas = Canvas::new(mtm, panel::frame(height));
        canvas.on_draw(move |p| panel::draw(p, &blocks));
        let frame = placement(area, (panel::WIDTH, height), primary_height);
        self.window.show(&canvas, frame);
    }

    /// Takes the overlay off the screen.
    pub fn hide(&self) {
        self.window.hide();
    }

    /// Renders `sheet` as PNG data, `max_height` tall at most, without showing it.
    #[must_use]
    pub fn render(&self, sheet: &Cheatsheet, max_height: f64, dark: bool) -> Option<Vec<u8>> {
        let mtm = main_thread()?;
        let (blocks, height) = panel::layout(sheet, max_height);
        let canvas = Canvas::new(mtm, panel::frame(height));
        canvas.on_draw(move |p| panel::draw(p, &blocks));
        self.window.render(&canvas, (panel::WIDTH, height), dark)
    }
}

/// The tallest panel that fits in `area` with a margin above and below.
fn max_height(area: Rect) -> f64 {
    f64::from(area.h) - 2.0 * panel::MARGIN
}

/// Where a panel of `size` goes for `area`, the usable area of a monitor in
/// Accessibility coordinates: at its right edge, [`panel::MARGIN`] from it, centered
/// vertically. The result is in Cocoa coordinates, whose origin is the bottom-left
/// corner of the primary screen, `primary_height` tall.
fn placement(area: Rect, size: (f64, f64), primary_height: f64) -> FloatRect {
    let (w, h) = size;
    let panel = FloatRect {
        x: f64::from(area.x) + f64::from(area.w) - w - panel::MARGIN,
        y: f64::from(area.y) + (f64::from(area.h) - h) / 2.0,
        w,
        h,
    };
    ax_to_cocoa(panel, primary_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> FloatRect {
        FloatRect { x, y, w, h }
    }

    #[test]
    fn the_panel_sits_at_the_right_edge_of_the_primary_screens_usable_area() {
        // A 1440x900 primary screen with a 25 pt menu bar and no Dock: its
        // `visibleFrame` starts at the Cocoa origin, where the panel was centered
        // when there was only this screen.
        let area = Rect::new(0, 25, 1440, 875);
        assert_eq!(
            placement(area, (440.0, 575.0), 900.0),
            rect(988.0, 150.0, 440.0, 575.0)
        );
    }

    #[test]
    fn the_panel_follows_a_monitor_right_of_and_above_the_primary_one() {
        let area = Rect::new(1440, -200, 800, 600);
        assert_eq!(
            placement(area, (440.0, 300.0), 900.0),
            rect(1788.0, 650.0, 440.0, 300.0)
        );
    }

    #[test]
    fn the_panel_follows_a_monitor_left_of_and_below_the_primary_one() {
        let area = Rect::new(-1920, 400, 1920, 1055);
        assert_eq!(
            placement(area, (440.0, 1031.0), 900.0),
            rect(-452.0, -543.0, 440.0, 1031.0)
        );
    }

    #[test]
    fn the_panel_is_no_taller_than_the_area_less_its_margins() {
        assert!((max_height(Rect::new(1440, -200, 800, 600)) - 576.0).abs() < f64::EPSILON);
    }
}
