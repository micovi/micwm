//! The workspace strip: one pill per workspace at the bottom of the screen.

pub mod layout;

/// What the strip shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Strip {
    /// The workspaces, left to right.
    pub pills: Vec<Pill>,
    /// The colour of the visible workspace's pill: the one the focus border has.
    pub accent: BorderColor,
}

/// One workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pill {
    /// The workspace name.
    pub name: String,
    /// Whether it is the workspace on screen.
    pub visible: bool,
    /// Its apps, each once.
    pub apps: Vec<PillApp>,
}

/// One app on a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillApp {
    /// The bundle ID.
    pub app_id: String,
    /// How many windows it has on this workspace.
    pub windows: usize,
    /// Whether the workspace's focused window is one of them.
    pub focused: bool,
}

mod draw;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;

use micwm_core::BorderColor;
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::error::Error;
use crate::ffi::appkit::main_thread;
use crate::ffi::onboarding::Canvas;
use crate::ffi::settings::app_face;
use crate::ffi::shortcuts::{Backdrop, Fade, OverlayWindow, Place};
use crate::onboarding::pages::rect;

/// Seconds the strip takes to appear.
const FADE_IN: f64 = 0.12;
/// Seconds the strip takes to go.
const FADE_OUT: f64 = 0.08;

/// Where the bundle of each app is, by bundle ID; `None` for an app that is not
/// installed.
type IconPaths = BTreeMap<String, Option<PathBuf>>;

/// A canvas that draws `strip` in at most `max_width` points, and its size.
fn canvas(
    mtm: MainThreadMarker,
    strip: &Strip,
    max_width: f64,
    paths: IconPaths,
) -> (Retained<Canvas>, (f64, f64)) {
    let placed = layout::place(strip, max_width);
    let size = (placed.width, layout::HEIGHT);
    let canvas = Canvas::new(mtm, rect(0.0, 0.0, size.0, size.1));
    let strip = strip.clone();
    canvas.on_draw(move |p| {
        draw::draw(p, &strip, &placed, &|app_id| {
            paths.get(app_id).cloned().flatten()
        });
    });
    (canvas, size)
}

/// The strip's window. Lives on the main thread.
pub struct Hud {
    window: OverlayWindow,
    backdrop: Backdrop,
    icons: RefCell<IconPaths>,
    shown: Cell<bool>,
}

impl Hud {
    /// Creates the strip, hidden.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] off the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = main_thread().ok_or(Error::NotMainThread)?;
        let window = OverlayWindow::new(mtm);
        window.float_above_everything();
        Ok(Self {
            window,
            backdrop: Backdrop::new(mtm, draw::RADIUS),
            icons: RefCell::new(BTreeMap::new()),
            shown: Cell::new(false),
        })
    }

    /// Where the apps of `strip` are installed. Each app is looked up once.
    fn paths(&self, mtm: MainThreadMarker, strip: &Strip) -> IconPaths {
        let mut known = self.icons.borrow_mut();
        let mut paths = BTreeMap::new();
        for pill in &strip.pills {
            for app in &pill.apps {
                let path = known
                    .entry(app.app_id.clone())
                    .or_insert_with(|| app_face(mtm, &app.app_id).path);
                paths.insert(app.app_id.clone(), path.clone());
            }
        }
        paths
    }

    /// Shows `strip` at the bottom of the screen, centered. A hidden strip fades in;
    /// one that is shown is drawn again at once.
    pub fn show(&self, strip: &Strip) {
        let Some(mtm) = main_thread() else {
            return;
        };
        let Some(usable) = OverlayWindow::usable_width(mtm) else {
            return;
        };
        let paths = self.paths(mtm, strip);
        let (canvas, size) = canvas(mtm, strip, usable - 2.0 * layout::MARGIN, paths);
        self.backdrop.hold(&canvas, size);
        let appearing = !self.shown.replace(true);
        if appearing {
            self.window.clear_if_hidden();
        }
        let place = Place::Bottom(layout::MARGIN);
        self.window.show(mtm, self.backdrop.view(), size, place);
        self.window.refresh_shadow();
        if appearing {
            self.window.fade(Fade::In, FADE_IN);
        }
    }

    /// Fades the strip out and takes it off the screen.
    pub fn hide(&self) {
        if self.shown.replace(false) {
            self.window.fade(Fade::Out, FADE_OUT);
        }
    }

    /// Renders `strip` as PNG data, `max_width` wide at most, without showing it.
    /// Every app is drawn as a letter, so the picture is the same on every machine.
    #[must_use]
    pub fn render(&self, strip: &Strip, max_width: f64, dark: bool) -> Option<Vec<u8>> {
        let mtm = main_thread()?;
        let (canvas, size) = canvas(mtm, strip, max_width, BTreeMap::new());
        self.backdrop.hold(&canvas, size);
        self.window.render(self.backdrop.view(), size, dark)
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn the_strip_cannot_be_created_off_the_main_thread() {
        let error = thread::spawn(|| Hud::new().err()).join();
        assert_eq!(error.ok().flatten(), Some(Error::NotMainThread));
    }
}
