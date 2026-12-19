//! Monitors connecting, disconnecting, and changing shape.

use std::collections::BTreeSet;

use super::workspace::Workspace;
use super::{Monitor, Out, World};
use crate::event::EventKind;
use crate::ids::WorkspaceId;
use crate::monitor::{MonitorId, MonitorInfo};

impl World {
    /// The platform reported the connected monitors. Each one keeps the workspace it
    /// shows; one that is new shows what it showed when it was last connected, else a
    /// fallback. An empty list, or the list already known, changes nothing.
    pub(super) fn monitors_changed(&mut self, list: Vec<MonitorInfo>, out: &mut Out) {
        if list.is_empty() || list == self.infos() {
            return;
        }
        let mut wanted = Vec::new();
        for info in &list {
            let kept = self.monitors.iter().find(|m| m.info.id == info.id);
            let kept = kept.map(|m| m.visible);
            wanted.push(kept.or_else(|| self.last_visible.remove(&info.id)));
        }
        for monitor in &self.monitors {
            if !list.iter().any(|info| info.id == monitor.info.id) {
                self.last_visible
                    .insert(monitor.info.id.clone(), monitor.visible);
            }
        }
        // The new list is in place before workspaces are assigned: which monitor hosts
        // a workspace is read from it.
        let placeholder = self.current();
        self.monitors = list
            .into_iter()
            .map(|info| Monitor {
                info,
                visible: placeholder,
            })
            .collect();
        if !self.monitors.iter().any(|m| m.info.id == self.focused) {
            let primary = crate::monitor::primary(&self.infos());
            if let Some(monitor) = self.monitors.get(primary) {
                self.focused = monitor.info.id.clone();
            }
        }
        self.assign_visible(&wanted, out);
        out.publish(EventKind::MonitorsChanged);
    }

    /// Gives every monitor a workspace to show: the wanted one when it exists, is
    /// hosted there, and no earlier monitor took it; else a fallback.
    pub(super) fn assign_visible(&mut self, wanted: &[Option<WorkspaceId>], out: &mut Out) {
        let mut taken = BTreeSet::new();
        for index in 0..self.monitors.len() {
            let want = wanted.get(index).copied().flatten().filter(|id| {
                self.workspaces.contains_key(id) && self.host(*id) == index && !taken.contains(id)
            });
            let visible = match want {
                Some(id) => id,
                None => self.fallback_for(index, &taken, out),
            };
            taken.insert(visible);
            if let Some(monitor) = self.monitors.get_mut(index) {
                monitor.visible = visible;
            }
        }
    }

    /// A workspace for a monitor that has none to show: the previous workspace when it
    /// is hosted there, else the oldest hosted there, else a new empty one named with
    /// the lowest unused number.
    pub(super) fn fallback_for(
        &mut self,
        index: usize,
        taken: &BTreeSet<WorkspaceId>,
        out: &mut Out,
    ) -> WorkspaceId {
        let fits = |world: &Self, id: WorkspaceId| world.host(id) == index && !taken.contains(&id);
        if let Some(previous) = self.previous.filter(|id| fits(self, *id)) {
            return previous;
        }
        let ids: Vec<WorkspaceId> = self.workspaces.keys().copied().collect();
        for id in ids {
            if fits(self, id) {
                return id;
            }
        }
        let home = self
            .monitors
            .get(index)
            .map_or_else(|| self.focused.clone(), |m| m.info.id.clone());
        self.new_numbered_workspace(home, out)
    }

    /// Adds an empty workspace named with the lowest unused number, at home on `home`.
    pub(super) fn new_numbered_workspace(&mut self, home: MonitorId, out: &mut Out) -> WorkspaceId {
        let mut number = 1u32;
        while self
            .workspaces
            .values()
            .any(|ws| ws.name == number.to_string())
        {
            number = number.saturating_add(1);
        }
        let id = WorkspaceId(self.next_workspace);
        self.next_workspace = self.next_workspace.saturating_add(1);
        let layout = self.config.settings.default_layout;
        self.workspaces
            .insert(id, Workspace::new(id, number.to_string(), layout, home));
        out.touch();
        id
    }
}
