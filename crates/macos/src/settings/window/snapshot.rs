//! Rendering every page, and the controls, to PNG files without showing a window.

use std::path::Path;

use micwm_core::{BorderColor, BorderStyle, UpdateCheck};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWindow};

use super::Settings;
use crate::error::Error;
use crate::ffi::onboarding::{self as native, Align, Canvas, Role};
use crate::onboarding::KeyPart;
use crate::onboarding::pages::draw::card;
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::controls::{self, SliderHandlers, Switch};
use crate::settings::drag::{Drag, Origin};
use crate::settings::{Actions, Content, KeyRow, Page, layout};

/// A picture [`snapshot`] takes.
struct Shot {
    /// The file name before `-<light|dark>.png`.
    name: &'static str,
    page: Page,
    content: Content,
    drag: Drag,
}

/// The app lifted in the dragging picture: it always runs, so it is in the tray unless
/// the content assigns it.
const LIFTED: &str = "com.apple.finder";
/// The card the lifted icon is over: the third, workspace `3`.
const TARGET: (usize, &str) = (2, "3");

/// What the file error says in its picture.
const SAMPLE_ERROR: &str = "/Users/someone/.config/micwm/settings.json: unknown key \
                            `gap` at line 3 column 8\nexpected one of `version`, `gaps`";

/// Gaps wider than the slider reaches, in the picture of values set by hand.
const BEYOND: u32 = 64;
/// A border colour that is none of the swatches, in that picture.
const CUSTOM: BorderColor = BorderColor::Rgb {
    red: 0x8e,
    green: 0x5c,
    blue: 0xf6,
};

/// Rows added to the key list in the picture of a list that scrolls.
const EXTRA_KEYS: u8 = 9;

/// Renders every page in light and dark to `dir/<page>-<light|dark>.png`, and the
/// variants [`crate::settings::snapshot`] lists.
///
/// # Errors
///
/// When not on the main thread, a page cannot be rendered, or a file cannot be written.
pub fn snapshot(content: Content, dir: &Path) -> std::io::Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| std::io::Error::other(Error::NotMainThread))?;
    let _app = NSApplication::sharedApplication(mtm);
    for shot in shots(content) {
        let name = shot.name;
        let this = Settings::new(mtm, shot.content, idle());
        this.state.show(shot.page);
        *this.state.drag.borrow_mut() = shot.drag;
        write(&this.window, name, dir, || this.rebuild())?;
    }
    let (window, root) = controls_sheet(mtm);
    write(&window, "controls", dir, || native::redraw(&root))
}

/// Writes `window` in light and dark to `dir/<name>-<light|dark>.png`; `prepare` runs
/// after each change of the appearance.
fn write(window: &NSWindow, name: &str, dir: &Path, prepare: impl Fn()) -> std::io::Result<()> {
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        native::set_appearance(window, dark);
        prepare();
        let png = native::window_png(window)
            .ok_or_else(|| std::io::Error::other("the window could not be rendered"))?;
        std::fs::write(dir.join(format!("{name}-{mode}.png")), png)?;
    }
    Ok(())
}

/// Actions that change nothing.
fn idle() -> Actions {
    Actions {
        change: Box::new(|_| Err(String::new())),
        reset: Box::new(|| Err(String::new())),
        set_login: Box::new(|_| Ok(())),
        set_telemetry: Box::new(|_| Ok(())),
        open_config: Box::new(|| {}),
        check_updates: Box::new(|| {}),
    }
}

const fn file_name(page: Page) -> &'static str {
    match page {
        Page::General => "general",
        Page::Workspaces => "workspaces",
        Page::Keys => "keys",
        Page::Updates => "updates",
    }
}

/// Each page of the content as given, then the variants.
fn shots(content: Content) -> Vec<Shot> {
    let shot = |name, page, content| Shot {
        name,
        page,
        content,
        drag: Drag::Idle,
    };
    let mut shots = Vec::new();
    for page in Page::ALL {
        shots.push(shot(file_name(page), page, content.clone()));
    }
    let target = layout::card(TARGET.0, 0.0);
    shots.push(Shot {
        drag: Drag::Dragging {
            app: LIFTED.to_owned(),
            from: Origin::Tray,
            pointer: (target.x + target.w / 2.0, target.y + target.h / 2.0),
            target: Some(TARGET.1.to_owned()),
        },
        ..shot("workspaces-dragging", Page::Workspaces, content.clone())
    });
    let mut off = content.clone();
    off.snapshot.values.assignments_enabled = false;
    shots.push(shot("workspaces-off", Page::Workspaces, off));
    let mut long = content.clone();
    for number in 1..=EXTRA_KEYS {
        long.keys.push(KeyRow {
            label: format!("Workspace {number}"),
            parts: vec![
                KeyPart::Cap("⌥".to_owned()),
                KeyPart::Cap(number.to_string()),
            ],
        });
    }
    shots.push(shot("keys-scroll", Page::Keys, long));
    let mut manual = content.clone();
    manual.snapshot.values.update_check = UpdateCheck::Manual;
    manual.snapshot.locks.update_check = false;
    shots.push(shot("updates-manual", Page::Updates, manual));
    for (name, content) in general_variants(content) {
        shots.push(shot(name, Page::General, content));
    }
    shots
}

/// The General page with every setting locked, with values written by hand, without
/// a border, and with a file error.
fn general_variants(content: Content) -> [(&'static str, Content); 4] {
    let mut locked = content.clone();
    locked.snapshot.locks.gaps = true;
    locked.snapshot.locks.default_layout = true;
    locked.snapshot.locks.update_check = true;
    locked.snapshot.locks.border = true;
    let mut custom = content.clone();
    custom.snapshot.values.gaps = BEYOND;
    custom.snapshot.values.border = Some(BorderStyle {
        width: 1,
        radius: 40,
        color: CUSTOM,
    });
    custom.telemetry_allowed = false;
    let mut plain = content;
    plain.snapshot.values.border = None;
    plain.snapshot.locks.update_check = false;
    // The fullest page: nothing of it may be under the banner.
    let mut broken = locked.clone();
    broken.snapshot.file_error = Some(SAMPLE_ERROR.to_owned());
    [
        ("general-locked", locked),
        ("general-custom", custom),
        ("general-plain", plain),
        ("general-error", broken),
    ]
}

/// The sheet's size.
const SHEET: (f64, f64) = (470.0, 250.0);
/// The sheet's rows start here, under the title bar.
const SHEET_TOP: f64 = 52.0;
/// From one row of the sheet to the next.
const SHEET_ROW: f64 = 44.0;
/// Where a row's controls start, after its name.
const SHEET_LEFT: f64 = 104.0;
/// The choices of the sheet's segments.
const LAYOUTS: [&str; 2] = ["bsp", "niri"];

/// A window with one of each control on, off and locked: switches, sliders at the
/// start, inside, at the end and beyond it, and choices.
fn controls_sheet(
    mtm: MainThreadMarker,
) -> (objc2::rc::Retained<NSWindow>, objc2::rc::Retained<Canvas>) {
    let (window, background) = native::new_window(mtm, SHEET);
    let root = Canvas::new(mtm, rect(0.0, 0.0, SHEET.0, SHEET.1));
    background.addSubview(&root);
    let row = |index: u8| SHEET_TOP + f64::from(index) * SHEET_ROW;
    root.on_draw(move |p| {
        p.fill(rect(0.0, 0.0, p.width(), p.height()), 0.0, Role::Paper);
        let inset = style::CARD_PAD;
        card(
            p,
            rect(
                inset,
                row(0) - 12.0,
                p.width() - 2.0 * inset,
                4.0 * SHEET_ROW,
            ),
        );
        for (index, name) in (0..).zip(["Switch", "Slider", "Slider", "Choice"]) {
            let at = (2.0 * inset, row(index));
            p.text(name, at, (style::BODY, Role::Label), Align::Left);
        }
    });
    let (toggle_w, toggle_h) = controls::TOGGLE;
    let switches = [(true, true), (false, true), (true, false), (false, false)];
    for (slot, (on, enabled)) in (0..).zip(switches) {
        let frame = rect(
            SHEET_LEFT + f64::from(slot) * 52.0,
            row(0),
            toggle_w,
            toggle_h,
        );
        root.addSubview(&controls::toggle(
            mtm,
            frame,
            move || Switch { on, enabled },
            || {},
        ));
    }
    let (slider_w, slider_h) = controls::SLIDER;
    let sliders = [(8, true), (30, false), (0, true), (120, true)];
    for (slot, (value, enabled)) in (0u8..).zip(sliders) {
        let x = SHEET_LEFT + f64::from(slot % 2) * (slider_w + 20.0);
        let frame = rect(x, row(1 + slot / 2), slider_w, slider_h);
        let on = SliderHandlers {
            preview: Box::new(|_| {}),
            commit: Box::new(|_| {}),
        };
        root.addSubview(&controls::slider(
            mtm,
            frame,
            0..=48,
            move || (value, enabled),
            on,
        ));
    }
    for (slot, (chosen, enabled)) in (0..).zip([(0, true), (1, true), (0, false)]) {
        let x = SHEET_LEFT + f64::from(slot) * 118.0;
        let frame = rect(x, row(3) - 4.0, 104.0, controls::SEGMENTS_HEIGHT);
        let face = move || (chosen, enabled);
        root.addSubview(&controls::segments(mtm, frame, &LAYOUTS, face, |_| {}));
    }
    (window, root)
}
