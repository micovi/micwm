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

use crate::error::Error;
use crate::ffi::appkit::main_thread;
use crate::ffi::onboarding::Canvas;
use crate::ffi::shortcuts::{OverlayWindow, Place};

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

    /// Shows `sheet` at the right edge of the screen, replacing what was shown.
    pub fn show(&self, sheet: &Cheatsheet) {
        let Some(mtm) = main_thread() else {
            return;
        };
        let Some(usable) = OverlayWindow::usable_height(mtm) else {
            return;
        };
        let (blocks, height) = panel::layout(sheet, usable - 2.0 * panel::MARGIN);
        let canvas = Canvas::new(mtm, panel::frame(height));
        canvas.on_draw(move |p| panel::draw(p, &blocks));
        self.window.show(
            mtm,
            &canvas,
            (panel::WIDTH, height),
            Place::Right(panel::MARGIN),
        );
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
