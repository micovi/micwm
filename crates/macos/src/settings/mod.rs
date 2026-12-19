//! The settings window: what it shows, what it reports, and how it is opened.

pub mod board;
pub mod drag;
pub mod layout;

use std::collections::BTreeMap;

use micwm_core::{BorderStyle, LayoutKind, UpdateCheck};

pub use crate::onboarding::{KeyRow, Telemetry};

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

/// Everything the window shows when it opens.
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
    /// Turns starting at login on or off.
    pub set_login: Box<dyn Fn(bool) -> Result<(), String>>,
    /// Writes the telemetry choices.
    pub set_telemetry: Box<dyn Fn(Telemetry) -> Result<(), String>>,
    /// Opens `init.lua` in the editor.
    pub open_config: Box<dyn Fn()>,
    /// Starts a release check.
    pub check_updates: Box<dyn Fn()>,
}
