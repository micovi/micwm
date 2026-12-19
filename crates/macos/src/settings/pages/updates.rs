//! The Updates page: the version, the release-check policy and "Check now".
//!
//! For now only its title.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{frame, heading};
use crate::ffi::onboarding::Canvas;
use crate::settings::Page;
use crate::settings::state::State;

/// Builds the page from the state.
pub fn build(mtm: MainThreadMarker, _state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, frame());
    page.on_draw(|p| heading(p, Page::Updates));
    page
}
