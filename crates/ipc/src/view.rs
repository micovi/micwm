//! How windows, workspaces, monitors, and the daemon look to clients.

use serde::{Deserialize, Serialize};

/// A rectangle in screen points with a top-left origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

/// The lifecycle state of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowState {
    /// In the tiled layout.
    Tiled,
    /// Floating over the layout.
    Floating,
    /// Native fullscreen.
    Fullscreen,
    /// Minimized.
    Minimized,
    /// Tracked and never touched.
    Ignored,
}

/// A layout engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Binary split tree.
    Bsp,
    /// Scrolling columns.
    Niri,
}

/// One window. Clients print the ID as `window:<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowView {
    /// The window ID.
    pub id: u32,
    /// The owning process.
    pub pid: i32,
    /// The bundle ID of the owning app.
    pub app: String,
    /// The title.
    pub title: String,
    /// The frame last observed on screen.
    pub frame: Frame,
    /// The ID of the workspace the window belongs to.
    pub workspace: u32,
    /// The lifecycle state.
    pub state: WindowState,
    /// Whether the window has focus.
    pub focused: bool,
}

/// One workspace. Clients print the ID as `workspace:<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceView {
    /// The workspace ID.
    pub id: u32,
    /// The name.
    pub name: String,
    /// The layout in use.
    pub layout: Layout,
    /// Whether the workspace is on screen.
    pub visible: bool,
    /// The name of the monitor the workspace is on now.
    pub monitor: String,
    /// The window that has focus when the workspace is visible.
    pub focused: Option<u32>,
    /// The tiled windows in layout order.
    pub tiled: Vec<u32>,
    /// The floating windows.
    pub floating: Vec<u32>,
    /// The zoomed window, if any.
    pub zoomed: Option<u32>,
}

/// One connected monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorView {
    /// The display UUID.
    pub id: String,
    /// The name macOS shows for it.
    pub name: String,
    /// The area layouts fill.
    pub usable: Frame,
    /// The name of the workspace shown on it.
    pub workspace: String,
    /// Whether it has the focus.
    pub focused: bool,
}

/// The state of the daemon, for `server status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusView {
    /// Update transaction under which this daemon booted, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_boot: Option<u64>,
    /// The process ID of the daemon.
    pub pid: u32,
    /// The version of the daemon.
    pub version: String,
    /// The current binding mode.
    pub mode: String,
    /// Whether the Accessibility permission is granted.
    pub accessibility: bool,
    /// Whether the screen is locked.
    pub locked: bool,
    /// The error of the last config load, when the active config is not the file's.
    pub config_error: Option<String>,
    /// Why some or all key bindings of the active mode are not live, if so.
    pub hotkey_error: Option<String>,
    /// Whether the daemon only logs frame writes, focus changes, and closes.
    pub dry_run: bool,
    /// Accessibility calls that timed out since the daemon started.
    pub ax_timeouts: u64,
    /// Accessibility calls that were answered with an error since the daemon started.
    pub ax_failures: u64,
    /// The most recent distinct calls that failed or timed out, the most recent last,
    /// one line each: app, call, attribute, error, and ` xN` when repeated. Missing
    /// from the answer of a daemon that does not report them.
    #[serde(default)]
    pub ax_recent_failures: Vec<String>,
}
