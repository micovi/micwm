//! One builder per step. A page is a canvas that draws its illustration and texts, with
//! its buttons as subviews. Pages are laid out with fixed frames from `style`.

mod button;
mod config;
mod draw;
mod footer;
mod intro;
mod keys;
mod permission;
pub mod update;

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

pub use self::footer::footer_bar;
use crate::ffi::onboarding::Canvas;
use crate::onboarding::art::Box2;
use crate::onboarding::flow::{Event, State, Step};
use crate::onboarding::style;

/// Sends what the user did to the window.
pub type Dispatch = Rc<dyn Fn(Event)>;

/// The command shown on the config step.
pub const RELOAD: &str = "micwm reload";
/// The command that installs the launch agent.
pub const INSTALL: &str = "scripts/install.sh --yes";

/// A rectangle.
#[must_use]
pub const fn rect(x: f64, y: f64, w: f64, h: f64) -> Box2 {
    Box2 { x, y, w, h }
}

/// A count as a float; counts here are small.
fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The frame of every page: the window above the footer.
#[must_use]
pub const fn page_frame() -> Box2 {
    rect(0.0, 0.0, style::WIDTH, style::HEIGHT - style::FOOTER_HEIGHT)
}

/// Builds the page of a step.
#[must_use]
pub fn build(
    mtm: MainThreadMarker,
    step: Step,
    state: &Rc<State>,
    dispatch: &Dispatch,
) -> Retained<Canvas> {
    match step {
        Step::Tiling => intro::tiling(mtm, state),
        Step::Workspaces => intro::workspaces(mtm, state),
        Step::Permission => permission::page(mtm, state, dispatch),
        Step::Keys => keys::page(mtm, &state.content.keys, &state.content.keys_note),
        Step::Config => config::page(mtm, state, dispatch),
    }
}
