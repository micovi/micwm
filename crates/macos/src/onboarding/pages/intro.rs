//! Steps 1 and 2: what micwm does, and workspaces in the menu bar.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::draw::{heading, line_height, loop_phase};
use super::{count, page_frame, rect};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, text_size};
use crate::onboarding::art::{self, Box2};
use crate::onboarding::flow::State;
use crate::onboarding::style::{self, BAR};

/// Step 1: the tiling monitor.
pub fn tiling(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let state = Rc::clone(state);
    page.on_draw(move |p| {
        monitor(p, loop_phase(state.seconds()));
        let body = "Every new window splits the space of the focused one. No dragging, no overlap.";
        heading(
            p,
            style::TILING_TITLE_TOP,
            "Windows that arrange themselves",
            Some((body, style::BODY_WIDTH)),
        );
    });
    page
}

fn monitor(p: &Painter, phase: f64) {
    const RADIUS: f64 = 12.0;
    const BEZEL: f64 = 10.0;
    let center = style::WIDTH / 2.0;
    let screen = rect(center - 118.0, style::MONITOR_TOP, 236.0, 132.0);
    p.fill(screen, RADIUS, Role::Card);
    let inner = rect(
        screen.x + BEZEL,
        screen.y + BEZEL,
        screen.w - 2.0 * BEZEL,
        screen.h - 2.0 * BEZEL,
    );
    for tile in art::tiles(inner, phase, 6.0) {
        if tile.rect.w < 1.0 {
            continue;
        }
        if tile.focused {
            p.fill(tile.rect, 5.0, Role::Label);
        } else {
            p.fill(tile.rect, 5.0, Role::Raised);
            p.stroke(tile.rect, 5.0, Role::Tertiary, 1.5);
        }
    }
    p.stroke(screen, RADIUS, Role::Tertiary, 3.0);
    let bottom = screen.y + screen.h;
    p.fill(
        rect(center - 22.0, bottom, 44.0, 9.0),
        0.0,
        Role::Quaternary,
    );
    p.fill(
        rect(center - 40.0, bottom + 9.0, 80.0, 6.0),
        3.0,
        Role::Tertiary,
    );
}

/// Lays chips of the widths out left to right so the last ends at `right`.
#[must_use]
pub fn chip_slots(widths: &[f64], right: f64, y: f64, gap: f64) -> Vec<Box2> {
    let total: f64 = widths.iter().sum::<f64>() + gap * count(widths.len().saturating_sub(1));
    let mut x = right - total;
    let mut slots = Vec::with_capacity(widths.len());
    for width in widths {
        slots.push(rect(x, y, *width, style::CHIP_HEIGHT));
        x += width + gap;
    }
    slots
}

/// Step 2: the menu bar with the workspace names.
pub fn workspaces(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let names: Vec<String> = state.content.workspaces.iter().take(3).cloned().collect();
    let widths: Vec<f64> = names
        .iter()
        .map(|name| {
            (text_size(name, style::CHIP_FONT).0 + style::CHIP_PAD).max(style::CHIP_MIN_WIDTH)
        })
        .collect();
    let chip_y = BAR.y + (style::BAR_HEIGHT - style::CHIP_HEIGHT) / 2.0;
    let right = BAR.x + BAR.w - style::BAR_ICONS;
    let slots = chip_slots(&widths, right, chip_y, style::CHIP_GAP);
    let state = Rc::clone(state);
    page.on_draw(move |p| {
        menu_bar(p, &names, &slots, loop_phase(state.seconds()));
        let caption = (style::WIDTH / 2.0, BAR.y + BAR.h + style::CAPTION_GAP);
        let ink = (style::CAPTION, Role::Secondary);
        p.text("your menu bar", caption, ink, Align::Center);
        let body = "Each workspace is its own set of windows. The menu bar shows them; \
                    the filled one is on screen. Click one to switch.";
        heading(
            p,
            style::WORKSPACES_TITLE_TOP,
            "Workspaces, without Spaces",
            Some((body, style::BODY_NARROW)),
        );
    });
    page
}

fn chip_names(p: &Painter, names: &[String], slots: &[Box2], role: Role) {
    let top = (style::CHIP_HEIGHT - line_height(style::CHIP_FONT)) / 2.0;
    for (name, slot) in names.iter().zip(slots) {
        let at = (slot.x + slot.w / 2.0, slot.y + top);
        p.text(name, at, (style::CHIP_FONT, role), Align::Center);
    }
}

fn menu_bar(p: &Painter, names: &[String], slots: &[Box2], phase: f64) {
    const RADIUS: f64 = 12.0;
    const CHIP_RADIUS: f64 = 6.0;
    p.clipped(BAR, RADIUS, || {
        p.fill(BAR, 0.0, Role::Card);
        p.fill(
            rect(BAR.x, BAR.y, BAR.w, style::BAR_HEIGHT),
            0.0,
            Role::Quaternary,
        );
    });
    let divider = BAR.y + style::BAR_HEIGHT;
    p.line(
        &[(BAR.x, divider), (BAR.x + BAR.w, divider)],
        1.0,
        Role::Separator,
    );
    p.stroke(BAR, RADIUS, Role::Separator, 1.0);
    for slot in slots {
        p.fill(*slot, CHIP_RADIUS, Role::Raised);
        p.stroke(*slot, CHIP_RADIUS, Role::Separator, 1.0);
    }
    chip_names(p, names, slots, Role::Secondary);
    let pill = art::pill(slots, phase);
    p.fill(pill, CHIP_RADIUS, Role::Label);
    p.clipped(pill, CHIP_RADIUS, || {
        chip_names(p, names, slots, Role::OnLabel);
    });
    let icons_y = BAR.y + style::BAR_HEIGHT / 2.0;
    wifi(p, (BAR.x + BAR.w - 76.0, icons_y + 6.0));
    search(p, (BAR.x + BAR.w - 38.0, icons_y - 1.5));
}

fn wifi(p: &Painter, base: (f64, f64)) {
    for radius in [4.5, 8.5, 12.5] {
        p.arc(base, radius, (228.0, 312.0), (2.0, Role::Label));
    }
    p.circle(base, 1.6, Role::Label);
}

fn search(p: &Painter, center: (f64, f64)) {
    p.arc(center, 6.0, (0.0, 360.0), (2.0, Role::Label));
    let (x, y) = center;
    p.line(&[(x + 4.5, y + 4.5), (x + 9.5, y + 9.5)], 2.2, Role::Label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_end_at_the_right_edge() {
        let slots = chip_slots(&[20.0, 30.0, 40.0], 200.0, 5.0, 6.0);
        assert_eq!(slots.len(), 3);
        assert!((slots[0].x - 98.0).abs() < 1e-9);
        assert!((slots[2].x + slots[2].w - 200.0).abs() < 1e-9);
        assert!((slots[1].x - (slots[0].x + 26.0)).abs() < 1e-9);
    }
}
