//! The workspace strip: one pill per workspace at the bottom of the screen.

pub mod layout;

/// What the strip shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Strip {
    /// The workspaces, left to right.
    pub pills: Vec<Pill>,
}

/// One workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pill {
    /// The workspace name.
    pub name: String,
    /// Whether it is the workspace on screen.
    pub visible: bool,
    /// Its apps, each once.
    pub apps: Vec<PillApp>,
}

/// One app on a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillApp {
    /// The bundle ID.
    pub app_id: String,
    /// How many windows it has on this workspace.
    pub windows: usize,
    /// Whether the workspace's focused window is one of them.
    pub focused: bool,
}
