//! The landing page's day and dusk scenes with the Setup window glyph.
use super::super::draw::{check, drop_shadow, loop_phase, scene, sparkle, window_glyph};
use super::super::rect;
use super::Content;
use crate::ffi::onboarding::{Painter, Role, Scene};
use crate::onboarding::style;

const ARROW: [&str; 9] = [
    "....##....",
    "....##....",
    "....##....",
    "#...##...#",
    ".##.##.##.",
    "..######..",
    "...####...",
    "....##....",
    "..........",
];
const TRAY: [&str; 3] = ["##........##", "##........##", "############"];

fn background(p: &Painter, height: f64) {
    if height == style::TILING_SCENE {
        scene(p, Scene::Meadow, height);
    } else if p.is_dark() {
        scene(p, Scene::Dusk, height);
    } else {
        // Keep the original aspect ratio and crop to the house and hills.
        p.clipped(rect(0.0, 0.0, style::WIDTH, height), 0.0, || {
            p.scene(
                Scene::Meadow,
                rect(0.0, -104.0, style::WIDTH, style::TILING_SCENE),
            );
        });
        p.fill(rect(0.0, height - 2.0, style::WIDTH, 2.0), 0.0, Role::Label);
    }
}

pub(super) fn banner(p: &Painter, content: &Content, seconds: f64) {
    let tall = p.height() > style::CONFIG_SCENE;
    background(p, p.height());
    let center = if tall { (300.0, 137.0) } else { (139.0, 79.0) };
    let (x, y) = center;
    let frame = rect(x - 71.0, y - 45.0, 142.0, 90.0);
    drop_shadow(p, frame, 9.0);
    window_glyph(p, frame, Role::Night);
    let phase = loop_phase(seconds);
    sparkle(p, (x + 94.0, y - 32.0), 15.0, Role::Sun);
    sparkle(p, (x - 90.0, y + 24.0), 10.0, Role::Sun);
    match content {
        Content::Current(_) => check(p, (x, y + 10.0), 19.0),
        Content::Failed(_) | Content::InstallFailed(_) => {
            p.fill(rect(x - 3.0, y - 8.0, 6.0, 22.0), 0.0, Role::Sun);
            p.fill(rect(x - 3.0, y + 20.0, 6.0, 6.0), 0.0, Role::Sun);
        }
        Content::Checking | Content::Available(_) | Content::Installing(..) => {
            let arrow = (x - 15.0, y - 13.0 + (phase * 5.0).round());
            p.pixels(arrow, 3.0, &ARROW, |c| (c == '#').then_some(Role::Sun));
            p.pixels((x - 18.0, y + 21.0), 3.0, &TRAY, |c| {
                (c == '#').then_some(Role::Mint)
            });
        }
    }
}
