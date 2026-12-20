//! The pages of the settings window, one module each.
//!
//! The seam between the window and a page:
//!
//! - A page is `pub fn build(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas>`
//!   in its module. The canvas has the frame [`frame`]: the whole window, so the
//!   coordinates of `settings::layout` are the canvas's own. The sidebar covers its left
//!   [`layout::SIDEBAR`] points and, while there is an error, the banner covers
//!   [`banner_frame`]; keep content between [`layout::CONTENT_X`] and
//!   `CONTENT_X + CONTENT_W`, and above the banner.
//! - A page draws [`heading`] first, then its content, and adds its controls
//!   (`settings::controls`, the setup window's `button`) as subviews.
//! - Everything a page shows comes from [`State`]; a setting is changed only with
//!   [`State::apply`]. The window builds every page again after each `apply` and
//!   `reset`, and after a [`State::load`] that found something changed (the window
//!   reads everything again each time it comes to the front), so `build` may lay out
//!   from `state.snapshot()` (rows that exist only while the border is on), and
//!   whatever must outlive a rebuild (a scroll offset, a drag, the page a crowded
//!   card shows) belongs in `State`.
//!   For anything else that changes what is drawn, call [`State::redraw`].
//! - A control's `enabled` is `!locked && !state.frozen()`.

pub mod general;
pub mod keys;
mod row;
pub mod updates;
pub mod workspaces;

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use crate::ffi::onboarding::{Canvas, Painter};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::draw::title_left;
use crate::onboarding::pages::rect;
use crate::settings::Page;
use crate::settings::layout;
use crate::settings::state::State;

/// The banner's height.
const BANNER_HEIGHT: f64 = 44.0;
/// The banner's top, from the window's bottom.
const BANNER_FROM_BOTTOM: f64 = 58.0;

/// The frame of every page: the whole window.
#[must_use]
pub const fn frame() -> Box2 {
    rect(0.0, 0.0, layout::WIDTH, layout::HEIGHT)
}

/// Where the error banner is while there is an error, in a page's coordinates.
#[must_use]
pub const fn banner_frame() -> Box2 {
    rect(
        layout::CONTENT_X,
        layout::HEIGHT - BANNER_FROM_BOTTOM,
        layout::CONTENT_W,
        BANNER_HEIGHT,
    )
}

/// A page's title; the word between `*` marks is emphasized.
#[must_use]
pub const fn title(page: Page) -> &'static str {
    match page {
        Page::General => "Make it *yours*",
        Page::Workspaces => "Apps that know their *place*",
        Page::Keys => "Every key, one *list*",
        Page::Updates => "Stay *current*",
    }
}

/// Draws a page's title at the top left of its content.
pub fn heading(p: &Painter, page: Page) {
    title_left(p, layout::TITLE_TOP, layout::CONTENT_X, title(page));
}

/// Builds a page from the state.
#[must_use]
pub fn build(mtm: MainThreadMarker, page: Page, state: &Rc<State>) -> Retained<Canvas> {
    match page {
        Page::General => general::build(mtm, state),
        Page::Workspaces => workspaces::build(mtm, state),
        Page::Keys => keys::build(mtm, state),
        Page::Updates => updates::build(mtm, state),
    }
}
