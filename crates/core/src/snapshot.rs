//! The arrangement of a [`World`](crate::World) as plain data, so the daemon can keep
//! it across a restart. See [`World::snapshot`](crate::World::snapshot) and
//! [`World::restore`](crate::World::restore).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::geometry::{Rect, Size};
use crate::ids::{Pid, WindowId};
use crate::layout::{LayoutKind, LayoutTree};
use crate::target::is_name;
use crate::window::WindowKind;

/// The snapshot format this crate writes and reads.
pub const SNAPSHOT_VERSION: u32 = 1;

/// Workspaces, their layouts, the windows on them, and what each monitor shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The format; [`SNAPSHOT_VERSION`] when written by this crate.
    pub version: u32,
    /// Every workspace, in creation order.
    pub workspaces: Vec<WorkspaceSnapshot>,
    /// The name of the focused workspace: the one shown on the focused monitor.
    pub visible: String,
    /// The name of the workspace that had the focus before it, for `workspace back`.
    pub previous: Option<String>,
    /// Every window that is not ignored, by ID.
    pub windows: Vec<WindowSnapshot>,
    /// What each monitor shows: the connected ones first, then those that are gone
    /// with what they showed last. No monitor and no workspace is listed twice. Empty
    /// in files written before monitors were saved.
    #[serde(default)]
    pub monitors: Vec<MonitorSnapshot>,
}

/// What one monitor of a [`Snapshot`] shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorSnapshot {
    /// The monitor's ID.
    pub id: String,
    /// The name of the workspace shown on it.
    pub visible: String,
}

/// One workspace of a [`Snapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    /// The name.
    pub name: String,
    /// The layout engine.
    pub layout: LayoutKind,
    /// The tiled windows; `None` without any.
    pub tree: Option<LayoutTree>,
    /// The floating windows, in order.
    pub floating: Vec<WindowId>,
    /// The window that has the focus while the workspace is visible.
    pub focused: Option<WindowId>,
    /// The zoomed window; always the focused one.
    pub zoomed: Option<WindowId>,
    /// The ID of its home monitor, connected or not. `None`, as in files written
    /// before homes were saved, means the primary monitor.
    #[serde(default)]
    pub home: Option<String>,
}

/// One window of a [`Snapshot`]. A window that was minimized or fullscreen is in no
/// tree and no floating list; it comes back into its workspace's layout on restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    /// The window. Restored only when a present window has this ID, `pid`, and
    /// `app_id`, since IDs are reused after an app restarts.
    pub id: WindowId,
    /// The owning process.
    pub pid: Pid,
    /// The bundle ID of the owning app.
    pub app_id: String,
    /// The name of its workspace.
    pub workspace: String,
    /// The effective kind, after rules and `float`: `tiled` or `floating`.
    pub kind: WindowKind,
    /// Where the window sits while it floats, on the display it was put there.
    pub floating_frame: Rect,
    /// The frame of that display. On another display, or once this one moved or
    /// changed size, the window keeps its distance from the display's top-left corner
    /// and is moved inside the usable area. `None`, as in files written before this
    /// was saved, means the display that hosts the window's workspace at the restore.
    #[serde(default)]
    pub floating_display: Option<Rect>,
    /// The minimum size learned for it; zero on an axis without one.
    pub minimum: Size,
}

/// Why [`World::restore`](crate::World::restore) rejected a snapshot. The world is
/// unchanged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    /// Written in a format this crate does not read.
    #[error("unsupported snapshot version {0} (expected {SNAPSHOT_VERSION})")]
    UnsupportedVersion(u32),
    /// The parts of the snapshot do not fit together.
    #[error("malformed snapshot: {0}")]
    Malformed(String),
}

fn malformed(text: String) -> SnapshotError {
    SnapshotError::Malformed(text)
}

impl Snapshot {
    /// Checks that the snapshot describes a world this crate can build: a known
    /// version, unique valid workspace names with an engine, every window once, on a
    /// known workspace, in the list that matches its kind, and every monitor once,
    /// showing a known workspace that no other monitor shows.
    ///
    /// # Errors
    ///
    /// [`SnapshotError::UnsupportedVersion`] or [`SnapshotError::Malformed`].
    pub fn validate(&self) -> Result<(), SnapshotError> {
        if self.version != SNAPSHOT_VERSION {
            return Err(SnapshotError::UnsupportedVersion(self.version));
        }
        let names = self.workspace_names()?;
        for name in [Some(&self.visible), self.previous.as_ref()]
            .into_iter()
            .flatten()
        {
            if !names.contains(name.as_str()) {
                return Err(malformed(format!("no workspace `{name}`")));
            }
        }
        self.check_monitors(&names)?;
        let windows = self.window_index(&names)?;
        let mut placed = BTreeSet::new();
        for workspace in &self.workspaces {
            check_workspace(workspace, &windows, &mut placed)?;
        }
        Ok(())
    }

    fn workspace_names(&self) -> Result<BTreeSet<&str>, SnapshotError> {
        if self.workspaces.is_empty() {
            return Err(malformed("no workspace".to_owned()));
        }
        let mut names = BTreeSet::new();
        for workspace in &self.workspaces {
            let name = workspace.name.as_str();
            if !is_name(name) {
                return Err(malformed(format!("invalid workspace name `{name}`")));
            }
            if !names.insert(name) {
                return Err(malformed(format!("workspace `{name}` appears twice")));
            }
            if workspace.layout.engine().is_err() {
                return Err(malformed(format!(
                    "workspace `{name}` has layout `{}`",
                    workspace.layout
                )));
            }
        }
        Ok(names)
    }

    fn check_monitors(&self, names: &BTreeSet<&str>) -> Result<(), SnapshotError> {
        let mut ids = BTreeSet::new();
        let mut shown = BTreeSet::new();
        for monitor in &self.monitors {
            let (id, name) = (monitor.id.as_str(), monitor.visible.as_str());
            if !ids.insert(id) {
                return Err(malformed(format!("monitor `{id}` is listed twice")));
            }
            if !names.contains(name) {
                return Err(malformed(format!("no workspace `{name}`")));
            }
            if !shown.insert(name) {
                return Err(malformed(format!(
                    "workspace `{name}` is shown on two monitors"
                )));
            }
        }
        Ok(())
    }

    fn window_index(
        &self,
        names: &BTreeSet<&str>,
    ) -> Result<BTreeMap<WindowId, &WindowSnapshot>, SnapshotError> {
        let mut windows = BTreeMap::new();
        for window in &self.windows {
            let id = window.id;
            if windows.insert(id, window).is_some() {
                return Err(malformed(format!("{id} appears twice")));
            }
            if !names.contains(window.workspace.as_str()) {
                return Err(malformed(format!("{id} is on an unknown workspace")));
            }
            match window.kind {
                WindowKind::Tiled | WindowKind::Floating => {}
                WindowKind::Ignored => return Err(malformed(format!("{id} is ignored"))),
            }
        }
        Ok(windows)
    }
}

/// Checks the windows a workspace lists against the window list.
fn check_workspace(
    workspace: &WorkspaceSnapshot,
    windows: &BTreeMap<WindowId, &WindowSnapshot>,
    placed: &mut BTreeSet<WindowId>,
) -> Result<(), SnapshotError> {
    let tiled = workspace
        .tree
        .as_ref()
        .map(LayoutTree::windows)
        .unwrap_or_default();
    let lists = [
        (&tiled, WindowKind::Tiled),
        (&workspace.floating, WindowKind::Floating),
    ];
    for (list, kind) in lists {
        for id in list {
            let fits = windows
                .get(id)
                .is_some_and(|window| window.kind == kind && window.workspace == workspace.name);
            if !fits || !placed.insert(*id) {
                return Err(malformed(format!(
                    "{id} does not belong where workspace `{}` puts it",
                    workspace.name
                )));
            }
        }
    }
    let member = |id: &WindowId| {
        windows
            .get(id)
            .is_some_and(|w| w.workspace == workspace.name)
    };
    if workspace.focused.as_ref().is_some_and(|id| !member(id)) {
        return Err(malformed(format!(
            "workspace `{}` focuses a window of another workspace",
            workspace.name
        )));
    }
    if workspace
        .zoomed
        .is_some_and(|id| workspace.focused != Some(id) || !tiled.contains(&id))
    {
        return Err(malformed(format!(
            "workspace `{}` zooms a window that is not its focused tiled one",
            workspace.name
        )));
    }
    Ok(())
}
