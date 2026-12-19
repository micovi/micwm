//! The Updates page: the version that runs, looking for a newer one now, and whether
//! micwm looks by itself.

use std::rc::Rc;

use micwm_core::UpdateCheck;
use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::{frame, heading, row};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::button::{Face, Look, button, button_width, card_button};
use crate::onboarding::pages::draw::card;
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::controls;
use crate::settings::state::State;
use crate::settings::{Change, Page};

/// The height of the version's row: a title and a line, as a card of the setup window.
const VERSION_ROW: f64 = style::CONFIG_CARD_HEIGHT;
/// The height of the policy's row.
const POLICY_ROW: f64 = 40.0;
/// The line under the version.
const RUNNING: &str = "The version that is running";
/// The button that looks for a release now.
const CHECK: &str = "Check now";
/// The policy's name.
const POLICY: &str = "Check for updates";
/// The policies, in the order of their segments.
const POLICIES: [&str; 2] = ["daily", "manual"];
/// The width of the policies' segments.
const POLICIES_WIDTH: f64 = 132.0;

/// What a policy means, after its name.
const fn meaning(check: UpdateCheck) -> &'static str {
    match check {
        UpdateCheck::Daily => "At most once a day",
        UpdateCheck::Manual => "Only when you ask",
    }
}

/// The version's row.
const fn version_row() -> Box2 {
    row::card(row::TOP, VERSION_ROW)
}

/// The policy's row, under the version's.
const fn policy_row() -> Box2 {
    row::card(row::TOP + VERSION_ROW, POLICY_ROW)
}

/// Where the policy's segments are.
fn policy_frame() -> Box2 {
    let size = (POLICIES_WIDTH, controls::SEGMENTS_HEIGHT);
    row::control(policy_row(), size)
}

/// Builds the page from the state.
pub fn build(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, frame());
    let drawn = Rc::clone(state);
    page.on_draw(move |p| draw(p, &drawn));
    let check = card_button(version_row(), button_width(CHECK, Look::Bordered));
    let pressed = Rc::clone(state);
    let face = || Face::new(CHECK);
    page.addSubview(&button(mtm, check, Look::Bordered, face, move || {
        (pressed.actions.check_updates)();
    }));
    let (shown, picked) = (Rc::clone(state), Rc::clone(state));
    let face = move || {
        let snapshot = shown.snapshot();
        let chosen = match snapshot.values.update_check {
            UpdateCheck::Daily => 0,
            UpdateCheck::Manual => 1,
        };
        (chosen, !snapshot.locks.update_check && !shown.frozen())
    };
    let pick = move |index| {
        let check = if index == 0 {
            UpdateCheck::Daily
        } else {
            UpdateCheck::Manual
        };
        picked.apply(Change::UpdateCheck(check));
    };
    let segments = controls::segments(mtm, policy_frame(), &POLICIES, face, pick);
    page.addSubview(&segments);
    page
}

fn draw(p: &Painter, state: &State) {
    heading(p, Page::Updates);
    let (version, policy) = (version_row(), policy_row());
    let whole = rect(version.x, version.y, version.w, version.h + policy.h);
    card(p, whole);
    let x = version.x + style::CARD_PAD;
    let title = format!("micwm {}", state.version());
    let at = (x, version.y + style::CARD_TITLE_Y);
    p.text(&title, at, (style::STRONG, Role::Label), Align::Left);
    let at = (x, version.y + style::CARD_LINE_Y);
    p.text(RUNNING, at, (style::CAPTION, Role::Secondary), Align::Left);
    row::separator(p, policy);
    let snapshot = state.snapshot();
    let locked = snapshot.locks.update_check;
    let text = row::Text {
        label: POLICY,
        // The note takes the hint's room.
        hint: (!locked).then_some(meaning(snapshot.values.update_check)),
        note: locked.then_some(row::LOCKED),
        dimmed: locked,
    };
    row::draw(p, policy, &text, policy_frame().x);
    if locked {
        row::why_locked(p, whole.y + whole.h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_one_card() {
        let (version, policy) = (version_row(), policy_row());
        assert!((version.y + version.h - policy.y).abs() < 1e-9);
        assert!((version.x - policy.x).abs() < 1e-9);
        assert!((version.w - policy.w).abs() < 1e-9);
    }

    #[test]
    fn each_policy_says_what_it_means() {
        assert_ne!(meaning(UpdateCheck::Daily), meaning(UpdateCheck::Manual));
    }
}
