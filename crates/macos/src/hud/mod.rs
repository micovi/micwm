//! The workspace strip: one pill per workspace at the bottom of the screen.

mod draw;
pub mod layout;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;

use micwm_core::{BorderColor, Rect};
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::error::Error;
use crate::ffi::appkit::main_thread;
use crate::ffi::border::primary_height;
use crate::ffi::glass::{Frame, Glass, Tinted};
use crate::ffi::onboarding::Canvas;
use crate::ffi::settings::app_face;
use crate::ffi::shortcuts::{Backdrop, Fade, Motion, OverlayWindow};
use crate::geometry::{FloatRect, ax_to_cocoa};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::rect;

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

/// How the strip appears: it rises into place as it fades in.
const APPEAR: Motion = Motion {
    seconds: 0.18,
    travel: 10.0,
};
/// How the strip goes: it sinks a little as it fades out.
const VANISH: Motion = Motion {
    seconds: 0.10,
    travel: 6.0,
};
/// The room around the glass in its window: the glass draws its own shadow, and a
/// window as large as the glass would cut it off. No more than [`layout::MARGIN`].
const BLEED: f64 = 20.0;

/// Where the bundle of each app is, by bundle ID; `None` for an app that is not
/// installed.
type IconPaths = BTreeMap<String, Option<PathBuf>>;

/// What a picture of the strip shows it on; see [`Hud::render`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Liquid Glass, as on macOS 26 and later. Glass cannot be rendered off screen,
    /// so a flat grey panel stands in for it; the ink and the sizes are the real ones.
    Glass,
    /// The paper over a blur that older systems get.
    Paper,
}

/// The size of the window of a strip of `size` on glass, and how far above the bottom
/// of its area it goes: `bleed` larger on every side, and that much nearer the edge,
/// so that the strip itself is where it is without glass.
fn glass_window(size: (f64, f64), bleed: f64) -> ((f64, f64), f64) {
    (
        (size.0 + 2.0 * bleed, size.1 + 2.0 * bleed),
        layout::MARGIN - bleed,
    )
}

/// Where a monitor is for the strip.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Screen {
    /// Its usable area, in Accessibility coordinates.
    area: Rect,
    /// The height of the primary screen, which Cocoa coordinates are measured from.
    primary_height: f64,
}

/// Where a window of `size` goes on `screen`: at the bottom of its usable area,
/// `margin` above the edge, centered. The result is in Cocoa coordinates.
fn placement(screen: Screen, size: (f64, f64), margin: f64) -> FloatRect {
    let (w, h) = size;
    let area = screen.area;
    let window = FloatRect {
        x: f64::from(area.x) + (f64::from(area.w) - w) / 2.0,
        y: f64::from(area.y) + f64::from(area.h) - h - margin,
        w,
        h,
    };
    ax_to_cocoa(window, screen.primary_height)
}

/// Where `rect`, given in a strip `height` high with the origin at its top left, is
/// in the window of that strip on glass: `AppKit` coordinates, `bleed` around the strip.
fn glass_frame(rect: Box2, height: f64, bleed: f64) -> Frame {
    (
        bleed + rect.x,
        bleed + height - rect.y - rect.h,
        rect.w,
        rect.h,
    )
}

/// A canvas that draws `placed`, the places of `strip`, on `surface`.
fn canvas(
    mtm: MainThreadMarker,
    (strip, placed): (&Strip, &layout::Placed),
    surface: draw::Surface,
    paths: IconPaths,
) -> Retained<Canvas> {
    let canvas = Canvas::new(mtm, rect(0.0, 0.0, placed.width, layout::HEIGHT));
    let (strip, placed) = (strip.clone(), placed.clone());
    canvas.on_draw(move |p| {
        let sheet = draw::Sheet {
            strip: &strip,
            placed: &placed,
            surface,
        };
        draw::draw(p, sheet, &|app_id| paths.get(app_id).cloned().flatten());
    });
    canvas
}

/// A canvas that draws what is on the visible pill of `strip` and nothing under it,
/// and where the pill is in the strip. `None` when no workspace drawn is visible.
fn visible_canvas(
    mtm: MainThreadMarker,
    (strip, placed): (&Strip, &layout::Placed),
    paths: IconPaths,
) -> Option<(Retained<Canvas>, Box2)> {
    let mut found = None;
    for placed_pill in &placed.pills {
        let pill = strip.pills.get(placed_pill.index);
        if let Some(pill) = pill.filter(|pill| pill.visible) {
            found = Some((pill.clone(), placed_pill));
        }
    }
    let (pill, placed_pill) = found?;
    let frame = placed_pill.rect;
    let alone = placed_pill.alone();
    let canvas = Canvas::new(mtm, rect(0.0, 0.0, frame.w, frame.h));
    let strip = strip.clone();
    canvas.on_draw(move |p| {
        draw::draw_visible(p, &strip, (&pill, &alone), &|app_id| {
            paths.get(app_id).cloned().flatten()
        });
    });
    Some((canvas, frame))
}

/// What the strip is on.
enum Backing {
    /// Liquid Glass, where the system has it.
    Glass(Glass),
    /// A blur with a wash of paper, everywhere else.
    Blur(Backdrop),
}

impl Backing {
    /// The glass when the system has it, the blur otherwise.
    fn new(mtm: MainThreadMarker) -> Self {
        match Glass::new(mtm, draw::RADIUS, draw::PILL_RADIUS) {
            Some(glass) => Self::Glass(glass),
            None => Self::Blur(Backdrop::new(mtm, draw::RADIUS)),
        }
    }
}

/// The strip's window. Lives on the main thread.
pub struct Hud {
    window: OverlayWindow,
    backing: Backing,
    icons: RefCell<IconPaths>,
    shown: Cell<bool>,
}

impl Hud {
    /// Creates the strip, hidden: on Liquid Glass where the system has it (macOS 26
    /// and later), on a blur with a wash of paper elsewhere.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] off the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = main_thread().ok_or(Error::NotMainThread)?;
        let window = OverlayWindow::new(mtm);
        window.float_above_everything();
        let backing = Backing::new(mtm);
        match backing {
            // The glass has a shadow of its own.
            Backing::Glass(_) => window.without_shadow(),
            Backing::Blur(_) => {}
        }
        Ok(Self {
            window,
            backing,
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

    /// Puts `placed`, the places of `strip`, in the window and the window on
    /// `screen`.
    fn stage(
        &self,
        mtm: MainThreadMarker,
        (strip, placed): (&Strip, &layout::Placed),
        screen: Screen,
    ) {
        let paths = self.paths(mtm, strip);
        let size = (placed.width, layout::HEIGHT);
        let pair = (strip, placed);
        match &self.backing {
            Backing::Blur(backdrop) => {
                let canvas = canvas(mtm, pair, draw::Surface::Paper, paths);
                backdrop.hold(&canvas, size);
                let frame = placement(screen, size, layout::MARGIN);
                self.window.show(backdrop.view(), frame);
                self.window.refresh_shadow();
            }
            Backing::Glass(glass) => {
                let (window, margin) = glass_window(size, BLEED);
                let whole = rect(0.0, 0.0, size.0, size.1);
                let sheet = canvas(mtm, pair, draw::Surface::Glass, paths.clone());
                glass.hold(&sheet, window, glass_frame(whole, size.1, BLEED));
                let pill = visible_canvas(mtm, pair, paths);
                let tinted = pill.as_ref().map(|(content, frame)| Tinted {
                    content,
                    frame: glass_frame(*frame, size.1, BLEED),
                    paint: draw::accent(strip),
                });
                glass.hold_tinted(tinted.as_ref());
                self.window
                    .show(glass.view(), placement(screen, window, margin));
            }
        }
    }

    /// Shows `strip` at the bottom of `area`, centered. `area` is the usable area of a
    /// monitor in Accessibility coordinates. A hidden strip fades in while it rises
    /// into place; one that is shown is drawn again at once.
    pub fn show(&self, strip: &Strip, area: Rect) {
        let Some(mtm) = main_thread() else {
            return;
        };
        let Some(primary_height) = primary_height(mtm) else {
            return;
        };
        let screen = Screen {
            area,
            primary_height,
        };
        let placed = layout::place(strip, f64::from(area.w) - 2.0 * layout::MARGIN);
        let appearing = !self.shown.replace(true);
        if appearing {
            self.window.clear_if_hidden();
        }
        self.stage(mtm, (strip, &placed), screen);
        if appearing {
            self.window.fade(Fade::In, APPEAR);
        } else {
            // A strip drawn again while it rises may have a new size.
            self.window.settle();
        }
    }

    /// Fades the strip out while it sinks a little, and takes it off the screen.
    pub fn hide(&self) {
        if self.shown.replace(false) {
            self.window.fade(Fade::Out, VANISH);
        }
    }

    /// Renders `strip` as PNG data, `max_width` wide at most, without showing it.
    /// Every app is drawn as a letter, so the picture is the same on every machine.
    #[must_use]
    pub fn render(
        &self,
        strip: &Strip,
        max_width: f64,
        (look, dark): (Look, bool),
    ) -> Option<Vec<u8>> {
        let mtm = main_thread()?;
        let placed = layout::place(strip, max_width);
        let surface = match look {
            Look::Glass => draw::Surface::StandIn,
            Look::Paper => draw::Surface::Paper,
        };
        let canvas = canvas(mtm, (strip, &placed), surface, BTreeMap::new());
        let size = (placed.width, layout::HEIGHT);
        self.window.render(&canvas, size, dark)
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

    #[test]
    fn the_window_of_a_strip_on_glass_has_room_for_the_shadow() {
        let (size, margin) = glass_window((500.0, 80.0), 20.0);
        assert_eq!(size, (540.0, 120.0));
        // The strip itself stays `MARGIN` above the edge.
        assert!((margin - (layout::MARGIN - 20.0)).abs() < f64::EPSILON);
        let (size, margin) = glass_window((500.0, 80.0), 0.0);
        assert_eq!(size, (500.0, 80.0));
        assert!((margin - layout::MARGIN).abs() < f64::EPSILON);
    }

    #[test]
    fn the_bleed_leaves_the_window_on_the_screen() {
        let (_, margin) = glass_window((500.0, 80.0), BLEED);
        assert!(margin >= 0.0);
    }

    #[test]
    fn the_strip_is_centered_above_the_bottom_of_the_primary_screen() {
        // A 1512x982 primary screen with a 32 pt menu bar and a 70 pt Dock.
        let screen = Screen {
            area: Rect::new(0, 32, 1512, 880),
            primary_height: 982.0,
        };
        let frame = placement(screen, (512.0, 64.0), 24.0);
        let expected = FloatRect {
            x: 500.0,
            y: 94.0,
            w: 512.0,
            h: 64.0,
        };
        assert_eq!(frame, expected);
    }

    #[test]
    fn the_strip_follows_a_monitor_beside_and_below_the_primary_one() {
        // A 1920x1080 monitor to the right of a 1512x982 primary one, its top 100 pt
        // lower: in Cocoa its bottom edge is 198 pt under the primary one's.
        let screen = Screen {
            area: Rect::new(1512, 100, 1920, 1080),
            primary_height: 982.0,
        };
        let frame = placement(screen, (520.0, 80.0), 24.0);
        let expected = FloatRect {
            x: 1512.0 + 700.0,
            y: -198.0 + 24.0,
            w: 520.0,
            h: 80.0,
        };
        assert_eq!(frame, expected);
    }

    #[test]
    fn a_frame_on_glass_is_measured_from_the_bottom_left() {
        // The whole strip sits `bleed` inside the window.
        let whole = Box2 {
            x: 0.0,
            y: 0.0,
            w: 500.0,
            h: 80.0,
        };
        assert_eq!(glass_frame(whole, 80.0, 20.0), (20.0, 20.0, 500.0, 80.0));
        // A pill 12 pt under the top of the strip is 12 pt above its bottom too.
        let pill = Box2 {
            x: 150.0,
            y: 12.0,
            w: 120.0,
            h: 56.0,
        };
        assert_eq!(glass_frame(pill, 80.0, 20.0), (170.0, 32.0, 120.0, 56.0));
        // One at the top of a taller strip is high in the window.
        let top = Box2 { y: 0.0, ..pill };
        assert_eq!(glass_frame(top, 100.0, 0.0), (150.0, 44.0, 120.0, 56.0));
    }
}
