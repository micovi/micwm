//! Steps 1 and 2: what micwm does, and workspaces in the menu bar.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::draw::{
    TITLE_BAR, drop_shadow, heading, line_height, loop_phase, scene, scene_text, sparkle,
    window_glyph,
};
use super::{count, page_frame, rect};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, Scene, text_size};
use crate::onboarding::art::{self, Box2};
use crate::onboarding::flow::State;
use crate::onboarding::style::{self, BAR};

/// Step 1: the tiling desktop on the meadow.
pub fn tiling(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let state = Rc::clone(state);
    page.on_draw(move |p| {
        let seconds = state.seconds();
        scene(p, Scene::Meadow, style::TILING_SCENE);
        p.daylight(|| {
            desktop(p, loop_phase(seconds));
            sparkles(p, seconds);
        });
        let body = "Every new window splits the space of the focused one. No dragging, no overlap.";
        heading(
            p,
            style::TILING_TITLE_TOP,
            "Windows that *arrange* themselves",
            Some((body, style::BODY_WIDTH)),
        );
    });
    page
}

/// The landing page's sparkles around the desktop, pulsing in steps.
fn sparkles(p: &Painter, seconds: f64) {
    let d = style::DESKTOP;
    let spots = [
        ((d.x - 26.0, d.y + 30.0), 15.0, Role::Sun, 0.0),
        ((d.x + d.w + 22.0, d.y + 6.0), 18.0, Role::Sun, 0.66),
        ((d.x + d.w + 34.0, d.y + 52.0), 10.0, Role::White, 0.33),
    ];
    for (center, size, role, offset) in spots {
        // Four steps per 3 s turn, as the landing page's `shine`.
        let step = ((seconds / 0.75 + offset * 4.0).floor()).rem_euclid(4.0);
        let scale = if step < 2.0 { 1.0 } else { 0.6 };
        sparkle(p, center, size * scale, role);
    }
}

fn desktop(p: &Painter, phase: f64) {
    const FRAME: f64 = 7.0;
    const RADIUS: f64 = 15.0;
    let d = style::DESKTOP;
    drop_shadow(p, d, RADIUS);
    p.fill(d, RADIUS, Role::Sky);
    let inner = rect(
        d.x + FRAME,
        d.y + FRAME,
        d.w - 2.0 * FRAME,
        d.h - 2.0 * FRAME,
    );
    let tiles = art::tiles(inner, phase, 6.0);
    let last = tiles.len().saturating_sub(1);
    for (i, tile) in tiles.into_iter().enumerate() {
        if tile.rect.w < 1.0 {
            continue;
        }
        let body = if i == 2 { Role::Night } else { Role::Raised };
        window_glyph(p, tile.rect, body);
        if i == 2 && tile.rect.w > 40.0 {
            terminal(p, tile.rect);
        }
        if i == last && i > 2 {
            lines(p, tile.rect);
        }
        if tile.focused {
            p.stroke(tile.rect, 9.0, Role::Accent, 2.5);
        }
    }
}

/// A prompt in a terminal window.
fn terminal(p: &Painter, frame: Box2) {
    let x = frame.x + 9.0;
    let y = frame.y + TITLE_BAR + 9.0;
    p.fill(rect(x, y, 6.0, 3.0), 0.0, Role::Mint);
    p.fill(
        rect(x + 9.0, y, (frame.w - 36.0).min(34.0), 3.0),
        0.0,
        Role::Mint,
    );
    p.fill(rect(x, y + 9.0, 7.0, 9.0), 0.0, Role::Mint);
}

/// Lines of text in a new window.
fn lines(p: &Painter, frame: Box2) {
    let x = frame.x + 9.0;
    for (i, width) in [0.6, 0.35].into_iter().enumerate() {
        let y = frame.y + TITLE_BAR + 9.0 + count(i) * 9.0;
        let w = ((frame.w - 18.0) * width).max(0.0);
        p.fill(rect(x, y, w, 3.0), 0.0, Role::Quaternary);
    }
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
        scene(p, Scene::Hill, style::WORKSPACES_SCENE);
        p.daylight(|| menu_bar(p, &names, &slots, loop_phase(state.seconds())));
        let caption = (style::WIDTH / 2.0, BAR.y + BAR.h + style::CAPTION_GAP);
        scene_text(p, "your menu bar", caption, style::STRONG, Align::Center);
        let body = "Each workspace is its own set of windows. The menu bar shows them; \
                    the filled one is on screen. Click one to switch.";
        heading(
            p,
            style::WORKSPACES_TITLE_TOP,
            "Workspaces, *without* Spaces",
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
    const RADIUS: f64 = 14.0;
    const CHIP_RADIUS: f64 = 7.0;
    drop_shadow(p, BAR, RADIUS);
    p.clipped(BAR, RADIUS, || {
        p.fill(BAR, 0.0, Role::Sky);
        p.fill(
            rect(BAR.x, BAR.y, BAR.w, style::BAR_HEIGHT),
            0.0,
            Role::Paper,
        );
    });
    let divider = BAR.y + style::BAR_HEIGHT;
    p.line(
        &[(BAR.x, divider), (BAR.x + BAR.w, divider)],
        2.0,
        Role::Label,
    );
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
