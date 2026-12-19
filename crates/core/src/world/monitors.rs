//! Monitors connecting, disconnecting, and changing shape, and the commands that
//! name a monitor.

use super::workspace::Workspace;
use super::{Echo, Monitor, Out, Request, World};
use crate::command::MonitorTarget;
use crate::error::Error;
use crate::event::EventKind;
use crate::ids::{WindowId, WorkspaceId};
use crate::monitor::{MonitorId, MonitorInfo};

impl World {
    /// The platform reported the connected monitors. Each one keeps the workspace it
    /// shows; one that is new shows what it showed when it was last connected, else a
    /// fallback. A monitor listed twice counts as listed first. An empty list, or the
    /// list already known, changes nothing.
    ///
    /// The focus stays with the focused workspace wherever that is shown now, which
    /// takes it back to a monitor that returns. When the workspace is hidden now,
    /// because its monitor is gone or the primary one changed, the primary monitor
    /// has the focus.
    pub(super) fn monitors_changed(&mut self, list: Vec<MonitorInfo>, out: &mut Out) {
        let list = without_duplicates(list);
        if list.is_empty() || self.monitors.iter().map(|m| &m.info).eq(&list) {
            return;
        }
        let before = (self.current(), self.focused_window());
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
        // Where the windows were last seen says nothing under the new arrangement.
        for window in self.windows.values_mut() {
            window.moved = false;
        }
        self.assign_visible(&wanted, out);
        self.refocus(before, out);
        out.publish(EventKind::MonitorsChanged);
    }

    /// Gives the focus to the monitor that shows the workspace that had it `before`
    /// the monitors changed, else to the primary one. When that changes the focused
    /// workspace or window, the platform is asked to focus the new one, as after a
    /// switch by command.
    fn refocus(&mut self, before: (WorkspaceId, Option<WindowId>), out: &mut Out) {
        let follows = self.monitors.iter().position(|m| m.visible == before.0);
        let index = follows.unwrap_or_else(|| crate::monitor::primary(&self.monitors));
        if let Some(monitor) = self.monitors.get(index) {
            self.focused = monitor.info.id.clone();
        }
        let current = self.current();
        if (current, self.focused_window()) == before {
            return;
        }
        // The window that had the focus may be parked now: a later report about it is
        // old news.
        self.native_focus = self.native_focus.or(before.1);
        if current != before.0 {
            self.previous = Some(before.0);
            if self.echo == Echo::Emptied {
                self.echo = Echo::Nothing;
            }
            let name = self.workspace(current).map(|ws| ws.name.clone());
            out.publish(EventKind::WorkspaceChanged {
                workspace: current,
                name: name.unwrap_or_default(),
            });
        }
        self.focus_moved(current, Request::Ours, out);
    }

    /// Gives every monitor a workspace to show: the wanted one when it exists and is
    /// hosted there, else a fallback. A workspace has one host, so none is given to
    /// two monitors.
    pub(super) fn assign_visible(&mut self, wanted: &[Option<WorkspaceId>], out: &mut Out) {
        for index in 0..self.monitors.len() {
            let want = wanted
                .get(index)
                .copied()
                .flatten()
                .filter(|id| self.workspaces.contains_key(id) && self.host(*id) == index);
            let visible = match want {
                Some(id) => id,
                None => self.fallback_for(index, out),
            };
            if let Some(monitor) = self.monitors.get_mut(index) {
                monitor.visible = visible;
            }
        }
    }

    /// A workspace for a monitor that has none to show: the previous workspace when it
    /// is hosted there, else the oldest hosted there, else a new empty one named with
    /// the lowest unused number.
    pub(super) fn fallback_for(&mut self, index: usize, out: &mut Out) -> WorkspaceId {
        if let Some(previous) = self.previous.filter(|id| self.host(*id) == index) {
            return previous;
        }
        let oldest = self.workspaces.keys().find(|id| self.host(**id) == index);
        if let Some(id) = oldest {
            return *id;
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

    /// The index of the monitor a target names, seen from the focused one. `None`
    /// without a monitor on that side, and for `next` and `prev` with one monitor.
    fn monitor_toward(&self, target: MonitorTarget) -> Option<usize> {
        let from = self.focused_index();
        let found = match target {
            MonitorTarget::Direction(direction) => {
                crate::monitor::neighbor(&self.monitors, from, direction)
            }
            MonitorTarget::Next => step(&self.monitors, from, Step::Forward),
            MonitorTarget::Prev => step(&self.monitors, from, Step::Back),
        };
        found.filter(|index| *index != from)
    }

    /// The workspace shown on the monitor a target names.
    pub(super) fn visible_toward(&self, target: MonitorTarget) -> Option<WorkspaceId> {
        let index = self.monitor_toward(target)?;
        self.monitors.get(index).map(|monitor| monitor.visible)
    }

    /// `focus-monitor`: the monitor gets the focus, and so does the focused window of
    /// the workspace it shows.
    pub(super) fn focus_monitor(&mut self, target: MonitorTarget, out: &mut Out) {
        if let Some(visible) = self.visible_toward(target) {
            self.switch_to(visible, out);
        }
    }

    /// `move-to-monitor`: the focused window joins the workspace shown on the monitor
    /// and keeps the focus there. Without a monitor there nothing happens, with or
    /// without a focused window.
    pub(super) fn move_to_monitor(
        &mut self,
        target: MonitorTarget,
        out: &mut Out,
    ) -> Result<(), Error> {
        let Some(to) = self.visible_toward(target) else {
            return Ok(());
        };
        let id = self.focused_window().ok_or(Error::NoFocusedWindow)?;
        let from = self.current();
        self.assume_native_focus();
        self.send_window(id, from, to);
        out.touch();
        self.show(to, out);
        self.focus_moved(to, Request::Ours, out);
        Ok(())
    }

    /// `move-workspace-to-monitor`: the focused workspace is shown on the monitor,
    /// which becomes its home and takes the focus. The workspace that monitor showed
    /// is hidden there, and the monitor left behind shows a fallback.
    pub(super) fn move_workspace_to_monitor(&mut self, target: MonitorTarget, out: &mut Out) {
        let (from, moved) = (self.focused_index(), self.current());
        let Some(to) = self.monitor_toward(target) else {
            return;
        };
        let Some(home) = self.monitors.get(to).map(|m| m.info.id.clone()) else {
            return;
        };
        self.assume_native_focus();
        if let Some(workspace) = self.workspaces.get_mut(&moved) {
            workspace.home = home.clone();
        }
        if let Some(monitor) = self.monitors.get_mut(to) {
            monitor.visible = moved;
        }
        let fallback = self.fallback_for(from, out);
        if let Some(monitor) = self.monitors.get_mut(from) {
            monitor.visible = fallback;
        }
        self.focused = home;
        out.touch();
        self.focus_moved(moved, Request::Ours, out);
    }
}

/// The list without the monitors whose ID an earlier one has.
fn without_duplicates(list: Vec<MonitorInfo>) -> Vec<MonitorInfo> {
    let mut unique: Vec<MonitorInfo> = Vec::with_capacity(list.len());
    for info in list {
        if !unique.iter().any(|known| known.id == info.id) {
            unique.push(info);
        }
    }
    unique
}

/// Which way `next` and `prev` go through the monitors.
#[derive(Debug, Clone, Copy)]
enum Step {
    Forward,
    Back,
}

/// The monitor after or before `from`, going left to right, then top to bottom, and
/// wrapping around.
fn step(monitors: &[Monitor], from: usize, step: Step) -> Option<usize> {
    let order = crate::monitor::ordered(monitors);
    let at = order.iter().position(|index| *index == from)?;
    let ahead = match step {
        Step::Forward => 1,
        Step::Back => order.len().saturating_sub(1),
    };
    order.get((at + ahead) % order.len()).copied()
}
