//! Snapshots: the arrangement as plain data, and a world rebuilt from one.

use std::collections::{BTreeMap, BTreeSet};

use super::workspace::Workspace;
use super::{Echo, Out, Placed, Settling, Window, World};
use crate::event::Effect;
use crate::geometry::Rect;
use crate::ids::{WindowId, WorkspaceId};
use crate::monitor::MonitorId;
use crate::snapshot::{
    MonitorSnapshot, SNAPSHOT_VERSION, Snapshot, SnapshotError, WindowSnapshot, WorkspaceSnapshot,
};
use crate::window::{NativeState, WindowInfo, WindowKind};

impl World {
    /// The arrangement as plain data: workspaces with their home monitor, layout
    /// trees, floating windows, focus, and zoom; which workspace has the focus and
    /// which had it before; what each monitor shows; and for every window that is not
    /// ignored its workspace, kind, floating frame, and learned minimum size. The
    /// daemon saves it after each change (serde, any format) and hands it to
    /// [`World::restore`] after a restart.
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
                home: Some(workspace.home.0.clone()),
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
                floating_frame: window.floating.frame,
                floating_display: Some(window.floating.display),
                minimum: window.minimum,
            });
        }
        Snapshot {
            version: SNAPSHOT_VERSION,
            workspaces,
            visible: self.name_of(self.current()),
            previous: self.previous.map(|id| self.name_of(id)),
            windows,
            monitors: self.monitor_snapshots(),
        }
    }

    /// What each monitor shows: the connected ones in platform order, then the ones
    /// that are gone with what they showed last. A snapshot lists a workspace once, so
    /// a monitor that is gone is left out when its workspace is listed already: shown
    /// on a connected monitor now, or remembered for its home monitor.
    fn monitor_snapshots(&self) -> Vec<MonitorSnapshot> {
        let at_home = |id: &MonitorId, workspace: WorkspaceId| {
            self.workspace(workspace)
                .is_some_and(|workspace| workspace.home == *id)
        };
        let mut entries = Vec::new();
        for monitor in &self.monitors {
            entries.push((&monitor.info.id, monitor.visible));
        }
        for home in [true, false] {
            for (id, workspace) in &self.last_visible {
                if at_home(id, *workspace) == home {
                    entries.push((id, *workspace));
                }
            }
        }
        let mut listed = BTreeSet::new();
        let mut monitors = Vec::new();
        for (id, workspace) in entries {
            if self.workspaces.contains_key(&workspace) && listed.insert(workspace) {
                monitors.push(MonitorSnapshot {
                    id: id.0.clone(),
                    visible: self.name_of(workspace),
                });
            }
        }
        monitors
    }

    fn name_of(&self, id: WorkspaceId) -> String {
        self.workspace(id)
            .map(|workspace| workspace.name.clone())
            .unwrap_or_default()
    }

    /// Replaces all workspaces and windows with the arrangement of `snapshot`, for the
    /// windows in `present` (what [`Platform::sweep`](crate::Platform::sweep) lists
    /// now) and the monitors connected now. Meant for a fresh world at start, after
    /// [`Input::MonitorsChanged`](crate::Input::MonitorsChanged) and in place of the
    /// first [`Input::Sweep`](crate::Input::Sweep); config, monitors, mode, and lock
    /// stay.
    ///
    /// - A window of the snapshot comes back on its workspace, in its place, only when
    ///   a present window has the same ID, pid, and app ID (IDs are reused once an app
    ///   restarts). One that was minimized or fullscreen joins its workspace's layout;
    ///   the platform reports it again if it still is.
    /// - A window of the snapshot that is not present is dropped and its split
    ///   collapses. A workspace may end up empty; it is kept.
    /// - A present window that is not restored joins as a new window would, with rules.
    /// - A floating window is on screen on the monitor that hosts its workspace: at
    ///   its saved frame on the display it was put on, else at the same distance from
    ///   the top-left corner of the host, moved inside its usable area.
    /// - A workspace keeps its home monitor, connected or not; one without a home in
    ///   the snapshot is at home on the primary monitor. It is laid out in the area
    ///   of its host: its home when connected, else the primary monitor.
    /// - A connected monitor shows the workspace the snapshot lists for it. One the
    ///   snapshot does not list shows the snapshot's focused workspace when it hosts
    ///   it. Without either, or when the workspace is hosted on another monitor now,
    ///   it shows another workspace it hosts, else a new empty one, as a monitor that
    ///   connects does.
    /// - What the snapshot lists for a monitor that is not connected is remembered for
    ///   when it connects.
    /// - The monitor that shows the snapshot's focused workspace has the focus; when
    ///   that workspace is hidden, because its home is not connected, the primary one.
    ///   The previous workspace is forgotten when it is the focused one then.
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
        self.workspaces = self.restored_workspaces(snapshot, &kept);
        self.windows = BTreeMap::new();
        for (info, saved) in kept.values() {
            let workspace = ids.get(saved.workspace.as_str()).copied();
            let window = self.restored_window(info, saved, workspace.unwrap_or(WorkspaceId(1)));
            self.windows.insert(info.id, window);
        }
        self.next_workspace = u32::try_from(snapshot.workspaces.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        self.previous = snapshot
            .previous
            .as_ref()
            .and_then(|name| ids.get(name.as_str()).copied());
        self.native_focus = None;
        self.echo = Echo::Nothing;
        let mut out = Out::default();
        out.touch();
        self.restore_monitors(snapshot, &ids, &mut out);
        self.place_out_of_layout(&kept);
        for info in present {
            if !kept.contains_key(&info.id) {
                self.window_appeared(info.clone(), &mut out);
            }
        }
        self.sync_frames(&mut out);
        Ok(self.finish(out))
    }

    /// The workspaces of a snapshot, numbered in its order, each with its home and
    /// its tree laid out in the area of its host.
    fn restored_workspaces(
        &self,
        snapshot: &Snapshot,
        kept: &BTreeMap<WindowId, (&WindowInfo, &WindowSnapshot)>,
    ) -> BTreeMap<WorkspaceId, Workspace> {
        let primary = crate::monitor::primary(&self.monitors);
        let primary_id = self
            .monitors
            .get(primary)
            .map_or_else(|| self.focused.clone(), |m| m.info.id.clone());
        let gaps = self.gaps();
        let mut workspaces = BTreeMap::new();
        for (index, saved) in (1u32..).zip(&snapshot.workspaces) {
            let id = WorkspaceId(index);
            let home = saved
                .home
                .clone()
                .map_or_else(|| primary_id.clone(), MonitorId);
            let host = self.connected(&home).unwrap_or(primary);
            let area = self
                .monitors
                .get(host)
                .map_or(Rect::new(0, 0, 0, 0), |m| m.info.usable);
            let workspace = Workspace::new(id, saved.name.clone(), saved.layout, home);
            workspaces.insert(id, restored_workspace(workspace, saved, kept, area, gaps));
        }
        workspaces
    }

    /// Gives every connected monitor a workspace to show and one of them the focus,
    /// and remembers what the monitors that are not connected showed. The restored
    /// workspaces are in place.
    fn restore_monitors(
        &mut self,
        snapshot: &Snapshot,
        ids: &BTreeMap<&str, WorkspaceId>,
        out: &mut Out,
    ) {
        self.last_visible.clear();
        let mut wanted = vec![None; self.monitors.len()];
        for saved in &snapshot.monitors {
            let Some(workspace) = ids.get(saved.visible.as_str()).copied() else {
                continue;
            };
            let monitor = MonitorId(saved.id.clone());
            match self.connected(&monitor) {
                Some(index) => {
                    if let Some(slot) = wanted.get_mut(index) {
                        *slot = Some(workspace);
                    }
                }
                None => {
                    self.last_visible.insert(monitor, workspace);
                }
            }
        }
        let focused = ids.get(snapshot.visible.as_str()).copied();
        let focused = focused.unwrap_or(WorkspaceId(1));
        if let Some(slot) = wanted.get_mut(self.host(focused))
            && slot.is_none()
        {
            *slot = Some(focused);
        }
        self.assign_visible(&wanted, out);
        let shows = self.monitors.iter().position(|m| m.visible == focused);
        let index = shows.unwrap_or_else(|| crate::monitor::primary(&self.monitors));
        if let Some(monitor) = self.monitors.get(index) {
            self.focused = monitor.info.id.clone();
        }
        // The snapshot's focused workspace may be hidden now.
        self.previous = self.previous.filter(|id| *id != self.current());
    }

    /// A window of the snapshot as it is now. Its floating place counts as chosen on
    /// the display the snapshot names, else on the one that hosts its workspace.
    fn restored_window(
        &self,
        info: &WindowInfo,
        saved: &WindowSnapshot,
        workspace: WorkspaceId,
    ) -> Window {
        let here = self.placed_on_host(workspace, saved.floating_frame);
        Window {
            info: info.clone(),
            workspace,
            kind: saved.kind,
            native: NativeState::Normal,
            requested: Some(info.frame),
            floating: Placed {
                display: saved.floating_display.unwrap_or(here.display),
                ..here
            },
            home: None,
            minimum: saved.minimum,
            learned: saved.minimum,
            earlier: Vec::new(),
            parks: Vec::new(),
            moved: false,
            settling: Settling::Settled,
        }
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
