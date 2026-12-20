//! The sidebar: the meadow scene from top to bottom, one button per page, and the
//! version at the bottom.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::ffi::onboarding::{Align, Canvas, Painter, Role, Scene, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::button::raised;
use crate::onboarding::pages::draw::scene_text;
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::Page;
use crate::settings::layout;
use crate::settings::state::State;

/// The first button's top; the title bar's buttons are above it.
const BUTTONS_TOP: f64 = 52.0;
/// A button's height, ledge included.
const BUTTON_HEIGHT: f64 = 32.0;
/// Between buttons.
const BUTTON_GAP: f64 = 4.0;
/// A button's distance from the sidebar's sides.
const BUTTON_INSET: f64 = 10.0;
/// A label's distance from its button's left.
const LABEL_INSET: f64 = 12.0;
/// The version's distance from the sidebar's left and bottom.
const VERSION_INSET: f64 = 12.0;
/// Around the version, inside its pill: left and right, top and bottom.
const BADGE_PAD: (f64, f64) = (9.0, 3.0);
/// How much of the scene the version's pill hides.
const BADGE_ALPHA: f64 = 0.55;
/// The scene's width for its height.
const SCENE_ASPECT: f64 = 1200.0 / 568.0;
/// How far the scene, as tall as the sidebar, is moved left: the part with open sky
/// above the path is the part that shows.
const SCENE_SHIFT: f64 = 470.0;
/// The line between the sidebar and the page, as under the setup window's scenes.
const EDGE: f64 = 2.0;

/// A count as a float; counts here are small.
fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn button_frame(index: usize) -> Box2 {
    rect(
        BUTTON_INSET,
        BUTTONS_TOP + count(index) * (BUTTON_HEIGHT + BUTTON_GAP),
        layout::SIDEBAR - 2.0 * BUTTON_INSET - EDGE,
        BUTTON_HEIGHT,
    )
}

/// The sidebar, with a button per page that shows the page.
pub fn build(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let sidebar = Canvas::new(mtm, rect(0.0, 0.0, layout::SIDEBAR, layout::HEIGHT));
    let drawn = Rc::clone(state);
    sidebar.on_draw(move |p| draw(p, &drawn.version()));
    for (index, page) in Page::ALL.into_iter().enumerate() {
        let button = Canvas::new(mtm, button_frame(index));
        let drawn = Rc::clone(state);
        button.on_draw(move |p| draw_button(p, page, drawn.page() == page));
        let state = Rc::clone(state);
        button.on_click(move || state.show(page));
        sidebar.addSubview(&button);
    }
    sidebar
}

fn draw(p: &Painter, version: &str) {
    let (width, height) = (p.width(), p.height());
    let whole = rect(0.0, 0.0, width, height);
    p.daylight(|| {
        // The scene is much wider than the sidebar: drawn at the sidebar's height and
        // cut at its sides, it keeps its proportions.
        let scene = rect(-SCENE_SHIFT, 0.0, height * SCENE_ASPECT, height);
        p.clipped(whole, 0.0, || p.scene(Scene::Meadow, scene));
        version_badge(p, &format!("micwm {version}"), height);
    });
    p.fill(rect(width - EDGE, 0.0, EDGE, height), 0.0, Role::Label);
}

/// The version at the bottom left, on a dark pill: the meadow under it is too busy for
/// bare text.
fn version_badge(p: &Painter, label: &str, bottom: f64) {
    let (width, height) = text_size(label, style::CAPTION);
    let pill = rect(
        VERSION_INSET,
        bottom - VERSION_INSET - height - 2.0 * BADGE_PAD.1,
        width + 2.0 * BADGE_PAD.0,
        height + 2.0 * BADGE_PAD.1,
    );
    p.set_alpha(BADGE_ALPHA);
    p.fill(pill, pill.h / 2.0, Role::Night);
    p.set_alpha(1.0);
    let at = (pill.x + BADGE_PAD.0, pill.y + BADGE_PAD.1);
    p.text(label, at, (style::CAPTION, Role::White), Align::Left);
}

/// A page's button: the shown page's is a raised face on its ledge, the others are
/// their label on the scene.
fn draw_button(p: &Painter, page: Page, shown: bool) {
    p.daylight(|| {
        let (face, under) = raised(p, style::LEDGE);
        let label = page.label();
        let height = text_size(label, style::BUTTON_FONT).1;
        let at = (
            face.x + LABEL_INSET,
            (face.y + (face.h - height) / 2.0).round(),
        );
        if shown {
            if let Some(under) = under {
                p.fill(under, style::BUTTON_RADIUS, Role::Ledge);
            }
            p.fill(face, style::BUTTON_RADIUS, Role::Raised);
            p.text(label, at, (style::BUTTON_FONT, Role::Label), Align::Left);
        } else {
            scene_text(p, label, at, style::BUTTON_FONT, Align::Left);
        }
    });
}
