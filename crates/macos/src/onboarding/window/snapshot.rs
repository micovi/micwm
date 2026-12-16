//! Rendering every step to PNG files without showing the window.

use std::path::Path;

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;

use super::Onboarding;
use crate::error::Error;
use crate::ffi::onboarding as native;
use crate::onboarding::flow::{Share, Step};
use crate::onboarding::style;
use crate::onboarding::{Actions, Autostart, ConfigFile, Content};

/// A picture [`snapshot`] takes: the step, whether the permission is there, and the
/// file name's suffix.
type Shot = (Step, bool, &'static str);

/// The pictures of the content as given: each step, and step 3 also with the
/// permission.
const SHOTS: [Shot; 6] = [
    (Step::Tiling, false, ""),
    (Step::Workspaces, false, ""),
    (Step::Permission, false, ""),
    (Step::Permission, true, "-granted"),
    (Step::Keys, false, ""),
    (Step::Config, false, ""),
];

/// The pictures of the worst case: more keys than fit, no config file with a failed
/// create, no autostart with a failed "Turn on".
const WORST_SHOTS: [Shot; 2] = [
    (Step::Keys, false, "-scroll"),
    (Step::Config, false, "-missing"),
];

/// The picture of the config step before "Turn on".
const OFF_SHOTS: [Shot; 1] = [(Step::Config, false, "-off")];

/// What "Create from defaults" says in the worst-case picture.
const SAMPLE_ERROR: &str = "could not create /Users/someone/.config/micwm/init.lua: \
                            Permission denied (os error 13)";

/// What "Turn on" says in the worst-case picture.
const SAMPLE_SERVICE_ERROR: &str = "launchctl bootstrap gui/501 \
                                    /Users/someone/Library/LaunchAgents/dev.micovi.micwm.plist \
                                    failed: Bootstrap failed: 5: Input/output error";

/// What a failed telemetry checkbox says in the worst-case picture.
const SAMPLE_TELEMETRY_ERROR: &str = "cannot write /Users/someone/.local/state/micwm/telemetry.json: \
                                      Permission denied (os error 13)";

/// Renders every step in light and dark to
/// `dir/step<N>[-granted|-scroll|-off|-missing]-<light|dark>.png`, without showing the window
/// or asking for the permission.
///
/// # Errors
///
/// When not on the main thread, a step cannot be rendered, or a file cannot be written.
pub fn snapshot(content: Content, dir: &Path) -> std::io::Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| std::io::Error::other(Error::NotMainThread))?;
    let _app = NSApplication::sharedApplication(mtm);
    let worst = worst_case(&content);
    let mut off = content.clone();
    off.autostart = Autostart::Missing;
    render(mtm, content, None, &SHOTS, dir)?;
    render(mtm, off, None, &OFF_SHOTS, dir)?;
    render(mtm, worst, Some(SAMPLE_ERROR), &WORST_SHOTS, dir)
}

/// The content with more keys than fit, no config file, and no autostart.
fn worst_case(content: &Content) -> Content {
    let mut worst = content.clone();
    while !worst.keys.is_empty() && worst.keys.len() <= style::MAX_ROWS {
        worst.keys.extend(content.keys.iter().cloned());
    }
    worst.config = ConfigFile::Missing;
    worst.autostart = Autostart::Missing;
    worst
}

fn render(
    mtm: MainThreadMarker,
    content: Content,
    error: Option<&str>,
    shots: &[Shot],
    dir: &Path,
) -> std::io::Result<()> {
    let actions = Actions {
        create_config: Box::new(|| Ok(())),
        install_service: Box::new(|| Ok(())),
        set_telemetry: Box::new(|_| Ok(())),
        closed: Box::new(|| {}),
    };
    let this = Onboarding::new(mtm, content, actions, false);
    *this.state.config_error.borrow_mut() = error.map(str::to_owned);
    *this.state.autostart_error.borrow_mut() = error.map(|_| SAMPLE_SERVICE_ERROR.to_owned());
    *this.state.telemetry_error.borrow_mut() =
        error.map(|_| (Share::Crashes, SAMPLE_TELEMETRY_ERROR.to_owned()));
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        native::set_appearance(&this.window, dark);
        for (step, granted, suffix) in shots {
            this.state.trusted.set(*granted);
            this.state.step.set(*step);
            this.settle();
            native::redraw(&this.root);
            let png = native::window_png(&this.window)
                .ok_or_else(|| std::io::Error::other("the window could not be rendered"))?;
            let name = format!("step{}{suffix}-{mode}.png", step.index() + 1);
            std::fs::write(dir.join(name), png)?;
        }
    }
    Ok(())
}
