//! The settings window: what it shows, what it reports, and how it is opened.

pub mod board;
mod controls;
pub mod drag;
mod faces;
pub mod layout;
mod pages;
mod sidebar;
mod state;
mod window;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use micwm_core::{BorderStyle, LayoutKind, UpdateCheck};

use crate::error::Error;
pub use crate::onboarding::{KeyRow, Telemetry};

/// The pages of the window, in sidebar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Gaps, layout, the focus border, login and telemetry.
    General,
    /// Which app opens on which workspace.
    Workspaces,
    /// The key list.
    Keys,
    /// The version and the release check.
    Updates,
}

impl Page {
    /// Every page, in sidebar order.
    pub const ALL: [Self; 4] = [Self::General, Self::Workspaces, Self::Keys, Self::Updates];

    /// The page's name in the sidebar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Workspaces => "Workspaces",
            Self::Keys => "Keys",
            Self::Updates => "Updates",
        }
    }
}

/// The settings in effect and the app assignments of `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Values {
    /// Points around the screen edge and between tiled windows.
    pub gaps: u32,
    /// The layout of new workspaces.
    pub default_layout: LayoutKind,
    /// The background release-check policy.
    pub update_check: UpdateCheck,
    /// The ring around the focused window.
    pub border: Option<BorderStyle>,
    /// Whether the workspaces show while the workspace modifier is held.
    pub hud: bool,
    /// Whether the assignments apply.
    pub assignments_enabled: bool,
    /// The workspace of each assigned app, by lower-cased bundle ID.
    pub assignments: BTreeMap<String, String>,
}

/// What `init.lua` set, which the window shows and cannot change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one independent flag per setting of `m.set`"
)]
pub struct Locks {
    /// `gaps` is set by `m.set`.
    pub gaps: bool,
    /// `default_layout` is set by `m.set`.
    pub default_layout: bool,
    /// `update_check` is set by `m.set`.
    pub update_check: bool,
    /// `border` is set by `m.set`.
    pub border: bool,
    /// `hud` is set by `m.set`.
    pub hud: bool,
    /// The workspace an `m.rule` sends each app to, by lower-cased bundle ID.
    pub apps: BTreeMap<String, String>,
}

/// The state of the two files after a load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The values in effect.
    pub values: Values,
    /// What `init.lua` locks.
    pub locks: Locks,
    /// The workspaces the key bindings of the loaded config name, in any mode: each
    /// has a card on the Workspaces page, with or without apps.
    pub workspaces: Vec<String>,
    /// Why `settings.json` could not be read; the window then offers a reset and
    /// changes nothing else.
    pub file_error: Option<String>,
}

/// One thing the user changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The gaps, in points.
    Gaps(u32),
    /// The layout of new workspaces.
    DefaultLayout(LayoutKind),
    /// The release-check policy.
    UpdateCheck(UpdateCheck),
    /// The focus border, or none.
    Border(Option<BorderStyle>),
    /// Whether the workspaces show while the workspace modifier is held.
    Hud(bool),
    /// Whether app assignments apply.
    AssignmentsEnabled(bool),
    /// Send an app to a workspace, now and from now on.
    Assign {
        /// The bundle ID.
        app: String,
        /// The workspace name.
        workspace: String,
    },
    /// Forget an app's workspace.
    Unassign {
        /// The bundle ID.
        app: String,
    },
}

/// Everything the window shows: what it opens with, and what [`Actions::reload`]
/// reads again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// The two files.
    pub snapshot: Snapshot,
    /// The key list of the Keys page.
    pub keys: Vec<KeyRow>,
    /// Where the keys were read from, shown under the list.
    pub keys_note: String,
    /// The version, shown in the sidebar and on the Updates page.
    pub version: String,
    /// Whether micwm starts at login.
    pub login: bool,
    /// The telemetry choices.
    pub telemetry: Telemetry,
    /// Whether the environment allows telemetry at all.
    pub telemetry_allowed: bool,
}

/// What the window calls. Every call runs on the main thread.
pub struct Actions {
    /// Writes a change to `settings.json`, reloads, and returns the new state; or says
    /// why it could not, in which case nothing changed.
    pub change: Box<dyn Fn(Change) -> Result<Snapshot, String>>,
    /// Replaces a `settings.json` that cannot be read with an empty one.
    pub reset: Box<dyn Fn() -> Result<Snapshot, String>>,
    /// Reads everything again: the files, the keys, the login item and the telemetry
    /// choices, as when the window was opened. The window asks each time it comes to
    /// the front, because all of these can change while it is open.
    pub reload: Box<dyn Fn() -> Content>,
    /// Turns starting at login on or off.
    pub set_login: Box<dyn Fn(bool) -> Result<(), String>>,
    /// Writes the telemetry choices.
    pub set_telemetry: Box<dyn Fn(Telemetry) -> Result<(), String>>,
    /// Opens `init.lua` in the editor.
    pub open_config: Box<dyn Fn()>,
    /// Starts a release check.
    pub check_updates: Box<dyn Fn()>,
}

/// Opens the window on the General page, or brings the open one to the front and
/// shows `content` in it. Returns at once; the window lives while the app's run loop
/// runs.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn show(content: Content, actions: Actions) -> Result<(), Error> {
    window::show(content, actions)
}

/// Renders every page in light and dark to `<dir>/<page>-<light|dark>.png` without
/// showing the window. `running` are the app bundles shown as the running apps,
/// whatever runs; those the content assigns no workspace wait in the tray. The
/// variants:
///
/// - `workspaces-dragging-*.png`: the first app of the tray lifted over card 3.
/// - `workspaces-selected-*.png`: the first assigned app selected.
/// - `workspaces-off-*.png`: assignments disabled.
/// - `workspaces-scrolled-*.png`: the grid scrolled to its end.
/// - `workspaces-crowded-*.png`: six apps on workspace 5.
/// - `workspaces-paged-*.png`: the same after a click on the card's "+3".
/// - `workspaces-empty-*.png`: no assignments, no rules, nothing running.
/// - `workspaces-named-*.png`: the key bindings name `C` and `web`, `C` has an app;
///   scrolled to the end.
/// - `workspaces-added-*.png`: the workspace `music` was just added and has no app.
/// - `general-locked-*.png`: all four settings locked.
/// - `general-custom-*.png`: values written by hand: gaps beyond the slider, a colour
///   that is no swatch; telemetry refused by the environment.
/// - `general-plain-*.png`: no border, nothing locked.
/// - `general-error-*.png`: a file error with the reset button under the fullest
///   page: all four settings locked.
/// - `keys-scroll-*.png`: more keys than fit.
/// - `updates-manual-*.png`: the policy unlocked and manual.
/// - `controls-*.png`: the controls on, off and locked.
///
/// # Errors
///
/// When not on the main thread, a page cannot be rendered, or a file cannot be written.
#[doc(hidden)]
pub fn snapshot(content: Content, running: &[PathBuf], dir: &Path) -> std::io::Result<()> {
    window::snapshot(content, running, dir)
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    fn content() -> Content {
        Content {
            snapshot: Snapshot {
                values: Values {
                    gaps: 8,
                    default_layout: LayoutKind::Bsp,
                    update_check: UpdateCheck::Daily,
                    border: None,
                    hud: true,
                    assignments_enabled: false,
                    assignments: BTreeMap::new(),
                },
                locks: Locks::default(),
                workspaces: Vec::new(),
                file_error: None,
            },
            keys: Vec::new(),
            keys_note: String::new(),
            version: String::new(),
            login: false,
            telemetry: Telemetry {
                usage: false,
                crashes: false,
            },
            telemetry_allowed: true,
        }
    }

    fn actions() -> Actions {
        Actions {
            change: Box::new(|_| Err(String::new())),
            reset: Box::new(|| Err(String::new())),
            reload: Box::new(content),
            set_login: Box::new(|_| Ok(())),
            set_telemetry: Box::new(|_| Ok(())),
            open_config: Box::new(|| {}),
            check_updates: Box::new(|| {}),
        }
    }

    #[test]
    fn the_window_is_not_opened_off_the_main_thread() {
        // A thread of its own, whatever thread the test runs on.
        let shown = thread::spawn(|| show(content(), actions())).join();
        assert_eq!(shown.unwrap(), Err(Error::NotMainThread));
    }

    #[test]
    fn the_pictures_are_not_taken_off_the_main_thread() {
        let taken = thread::spawn(|| snapshot(content(), &[], Path::new("/nowhere"))).join();
        let error = taken.unwrap().unwrap_err();
        assert_eq!(error.to_string(), Error::NotMainThread.to_string());
    }
}
