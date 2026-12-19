//! Snapshots: the arrangement as plain data, and a world rebuilt from one.

use std::collections::BTreeMap;

use super::workspace::Workspace;
use super::{Echo, Out, Window, World};
use crate::event::Effect;
use crate::geometry::Rect;
use crate::ids::{WindowId, WorkspaceId};
use crate::snapshot::{
    SNAPSHOT_VERSION, Snapshot, SnapshotError, WindowSnapshot, WorkspaceSnapshot,
};
use crate::window::{NativeState, WindowInfo, WindowKind};

impl World {
    /// The arrangement as plain data: workspaces with their layout trees, floating
    /// windows, focus, and zoom; which workspace is visible and which was before; and
    /// for every window that is not ignored its workspace, kind, floating frame, and
    /// learned minimum size. The daemon saves it after each change (serde, any
    /// format) and hands it to [`World::restore`] after a restart.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let mut workspaces = Vec::new();
        for workspace in self.workspaces.values() {
            workspaces.push(WorkspaceSnapshot {
                name: workspace.name.clone(),
                layout: workspace.engine.kind(),
                tree: workspace.engine.tree(),
                floating: workspace.floating.clone(),
                focused: workspace.focused,
                zoomed: workspace.zoomed,
            });
        }
        let mut windows = Vec::new();
        for (id, window) in &self.windows {
            match window.kind {
                WindowKind::Ignored => continue,
                WindowKind::Tiled | WindowKind::Floating => {}
            }
            windows.push(WindowSnapshot {
                id: *id,
                pid: window.info.pid,
                app_id: window.info.app_id.clone(),
                workspace: self.name_of(window.workspace),
                kind: window.kind,
                floating_frame: window.floating_frame,
                minimum: window.minimum,
            });
        }
        Snapshot {
            version: SNAPSHOT_VERSION,
            workspaces,
            visible: self.name_of(self.current()),
            previous: self.previous.map(|id| self.name_of(id)),
            windows,
        }
    }

    fn name_of(&self, id: WorkspaceId) -> String {
        self.workspace(id)
            .map(|workspace| workspace.name.clone())
            .unwrap_or_default()
    }

    /// Replaces all workspaces and windows with the arrangement of `snapshot`, for the
    /// windows in `present` (what [`Platform::sweep`](crate::Platform::sweep) lists
    /// now). Meant for a fresh world at start, in place of the first
    /// [`Input::Sweep`](crate::Input::Sweep); config, screen, mode, and lock stay.
    ///
    /// - A window of the snapshot comes back on its workspace, in its place, only when
    ///   a present window has the same ID, pid, and app ID (IDs are reused once an app
    ///   restarts). One that was minimized or fullscreen joins its workspace's layout;
    ///   the platform reports it again if it still is.
    /// - A window of the snapshot that is not present is dropped and its split
    ///   collapses. A workspace may end up empty; it is kept.
    /// - A present window that is not restored joins as a new window would, with rules.
    ///
    /// Returns `SetFrame` for every window whose present frame is not the one it
    /// should have (parked windows included), then `Publish` for the new windows. No
    /// `Focus`: the user's focus stays where it is.
    ///
    /// # Errors
    ///
    /// [`SnapshotError::UnsupportedVersion`] and [`SnapshotError::Malformed`]; the world
    /// is unchanged then.
    pub fn restore(
        &mut self,
        snapshot: &Snapshot,
        present: &[WindowInfo],
    ) -> Result<Vec<Effect>, SnapshotError> {
        snapshot.validate()?;
        let kept = kept_windows(snapshot, present);
        let ids = workspace_ids(snapshot);
        // Every restored workspace belongs to the primary monitor.
        let primary = crate::monitor::primary(&self.infos());
        let monitor = self.monitors.get(primary);
        let home = monitor.map_or_else(|| self.focused.clone(), |m| m.info.id.clone());
        let screen = monitor.map_or(Rect::new(0, 0, 0, 0), |m| m.info.usable);
        let gaps = self.gaps();
        let mut workspaces = BTreeMap::new();
        for (index, saved) in (1u32..).zip(&snapshot.workspaces) {
            let id = WorkspaceId(index);
            let workspace = Workspace::new(id, saved.name.clone(), saved.layout, home.clone());
            workspaces.insert(
                id,
                restored_workspace(workspace, saved, &kept, screen, gaps),
            );
        }
        let mut windows = BTreeMap::new();
        for (info, saved) in kept.values() {
            let workspace = ids.get(saved.workspace.as_str()).copied();
            windows.insert(
                info.id,
                restored_window(info, saved, workspace.unwrap_or(WorkspaceId(1))),
            );
        }
        self.workspaces = workspaces;
        self.windows = windows;
        self.next_workspace = u32::try_from(snapshot.workspaces.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        let shown = ids
            .get(snapshot.visible.as_str())
            .copied()
            .unwrap_or(WorkspaceId(1));
        if let Some(monitor) = self.monitors.get_mut(primary) {
            monitor.visible = shown;
            self.focused = monitor.info.id.clone();
        }
        self.previous = snapshot
            .previous
            .as_ref()
            .and_then(|name| ids.get(name.as_str()).copied());
        self.native_focus = None;
        self.echo = Echo::Nothing;
        let mut out = Out::default();
        out.touch();
        self.place_out_of_layout(&kept);
        for info in present {
            if !kept.contains_key(&info.id) {
                self.window_appeared(info.clone(), &mut out);
            }
        }
        self.sync_frames(&mut out);
        Ok(self.finish(out))
    }

    /// Puts restored windows that were in no list (minimized or fullscreen at the
    /// snapshot) into their workspace's layout, without taking its focus.
    fn place_out_of_layout(&mut self, kept: &BTreeMap<WindowId, (&WindowInfo, &WindowSnapshot)>) {
        let gaps = self.gaps();
        for id in kept.keys() {
            let Some(window) = self.windows.get(id) else {
                continue;
            };
            let screen = self.area_of(window.workspace);
            let Some(workspace) = self.workspaces.get_mut(&window.workspace) else {
                continue;
            };
            if workspace.order().contains(id) {
                continue;
            }
            match window.kind {
                WindowKind::Tiled => workspace.add_tiled(*id, screen, gaps),
                WindowKind::Floating => workspace.add_floating(*id),
                WindowKind::Ignored => {}
            }
            if workspace.focused.is_none() {
                workspace.set_focus(Some(*id));
            }
        }
    }
}

/// The windows of the snapshot that are present with the same pid and app ID. Like a
/// known window, one the platform now classifies as ignored keeps its arrangement.
fn kept_windows<'a>(
    snapshot: &'a Snapshot,
    present: &'a [WindowInfo],
) -> BTreeMap<WindowId, (&'a WindowInfo, &'a WindowSnapshot)> {
    let mut kept = BTreeMap::new();
    for saved in &snapshot.windows {
        for info in present {
            if info.id == saved.id && info.pid == saved.pid && info.app_id == saved.app_id {
                kept.insert(info.id, (info, saved));
            }
        }
    }
    kept
}

fn workspace_ids(snapshot: &Snapshot) -> BTreeMap<&str, WorkspaceId> {
    let mut ids = BTreeMap::new();
    for (index, workspace) in (1u32..).zip(&snapshot.workspaces) {
        ids.insert(workspace.name.as_str(), WorkspaceId(index));
    }
    ids
}

fn restored_workspace(
    mut workspace: Workspace,
    saved: &WorkspaceSnapshot,
    kept: &BTreeMap<WindowId, (&WindowInfo, &WindowSnapshot)>,
    screen: Rect,
    gaps: u32,
) -> Workspace {
    let present = |window: WindowId| kept.contains_key(&window);
    let tree = saved.tree.as_ref().and_then(|tree| tree.retain(&present));
    workspace.engine.set_tree(tree.as_ref(), screen, gaps);
    workspace.floating = saved
        .floating
        .iter()
        .copied()
        .filter(|window| present(*window))
        .collect();
    let focused = saved.focused.filter(|window| present(*window));
    workspace.set_focus(focused.or_else(|| workspace.order().first().copied()));
    workspace.zoomed = saved
        .zoomed
        .filter(|window| present(*window) && workspace.focused == Some(*window));
    workspace
}

fn restored_window(info: &WindowInfo, saved: &WindowSnapshot, workspace: WorkspaceId) -> Window {
    Window {
        info: info.clone(),
        workspace,
        kind: saved.kind,
        native: NativeState::Normal,
        requested: Some(info.frame),
        floating_frame: saved.floating_frame,
        home: None,
        minimum: saved.minimum,
        learned: saved.minimum,
        earlier: Vec::new(),
    }
}
