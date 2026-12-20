//! The read API: views of windows and workspaces, and target resolution.

use super::workspace::Workspace;
use super::{Monitor, Window, World};
use crate::command::Command;
use crate::config::Config;
use crate::event::LockState;
use crate::geometry::Rect;
use crate::ids::{Pid, Revision, WindowId, WorkspaceId};
use crate::key::KeyChord;
use crate::layout::LayoutKind;
use crate::monitor::MonitorId;
use crate::target::{ObjectId, Resolved, Target, window_has_name};
use crate::window::{WindowKind, WindowState};

/// A window as queries see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowView {
    /// The window ID.
    pub id: WindowId,
    /// The owning process.
    pub pid: Pid,
    /// The bundle ID of the owning app.
    pub app_id: String,
    /// The title.
    pub title: String,
    /// The frame last observed on screen. For a parked window this is its parked frame.
    pub frame: Rect,
    /// The workspace the window belongs to.
    pub workspace: WorkspaceId,
    /// The lifecycle state.
    pub state: WindowState,
    /// Whether this is the focused window: the one that has the focus on the
    /// workspace shown on the focused monitor.
    pub focused: bool,
}

/// A workspace as queries see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceView {
    /// The workspace ID.
    pub id: WorkspaceId,
    /// The name.
    pub name: String,
    /// The ID of the monitor the workspace is on now: its home when that is
    /// connected, else the primary one.
    pub monitor: MonitorId,
    /// The layout engine in use.
    pub layout: LayoutKind,
    /// Whether the workspace is shown on its monitor.
    pub visible: bool,
    /// The window that has the focus of the workspace. It is the focused window
    /// while the workspace is shown on the focused monitor.
    pub focused: Option<WindowId>,
    /// The tiled windows in layout order.
    pub tiled: Vec<WindowId>,
    /// The floating windows.
    pub floating: Vec<WindowId>,
    /// The zoomed window, if any.
    pub zoomed: Option<WindowId>,
}

impl World {
    /// Every known window, ignored ones included, ordered by ID.
    #[must_use]
    pub fn windows(&self) -> Vec<WindowView> {
        self.windows
            .values()
            .map(|window| self.view(window))
            .collect()
    }

    /// One window.
    #[must_use]
    pub fn window(&self, id: WindowId) -> Option<WindowView> {
        self.windows.get(&id).map(|window| self.view(window))
    }

    fn view(&self, window: &Window) -> WindowView {
        WindowView {
            id: window.info.id,
            pid: window.info.pid,
            app_id: window.info.app_id.clone(),
            title: window.info.title.clone(),
            frame: window.info.frame,
            workspace: window.workspace,
            state: window.state(),
            focused: self.focused_window() == Some(window.info.id),
        }
    }

    /// Every workspace in creation order.
    #[must_use]
    pub fn workspaces(&self) -> Vec<WorkspaceView> {
        self.workspaces
            .values()
            .map(|workspace| self.workspace_view(workspace))
            .collect()
    }

    /// One workspace.
    #[must_use]
    pub fn workspace_by_id(&self, id: WorkspaceId) -> Option<WorkspaceView> {
        self.workspaces
            .get(&id)
            .map(|workspace| self.workspace_view(workspace))
    }

    fn workspace_view(&self, workspace: &Workspace) -> WorkspaceView {
        WorkspaceView {
            id: workspace.id,
            name: workspace.name.clone(),
            monitor: self
                .monitors
                .get(self.host(workspace.id))
                .map_or_else(|| self.focused.clone(), |m| m.info.id.clone()),
            layout: workspace.engine.kind(),
            visible: self.is_shown(workspace.id),
            focused: workspace.focused,
            tiled: workspace.engine.windows(),
            floating: workspace.floating.clone(),
            zoomed: workspace.zoomed,
        }
    }

    /// The focused window: the focus of the workspace shown on the focused monitor.
    #[must_use]
    pub fn focused_window(&self) -> Option<WindowId> {
        self.workspace(self.current())?.focused
    }

    /// The focused window and the frame it was last seen at, for a focus border: only
    /// for a tiled or floating window on screen while the session is unlocked. `None`
    /// while its last report is from a place it was parked at.
    #[must_use]
    pub fn focus_frame(&self) -> Option<(WindowId, Rect)> {
        if self.lock == LockState::Locked {
            return None;
        }
        let id = self.focused_window()?;
        let window = self.windows.get(&id)?;
        match window.state() {
            WindowState::Tiled | WindowState::Floating => {}
            WindowState::Fullscreen | WindowState::Minimized | WindowState::Ignored => {
                return None;
            }
        }
        let frame = window.info.frame;
        let on_screen = self.is_shown(window.workspace) && !self.is_from_parking(id, frame);
        on_screen.then_some((id, frame))
    }

    /// The connected monitors, in platform order, with the workspace each shows.
    #[must_use]
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    /// The monitor that has the focus.
    ///
    /// # Panics
    ///
    /// Never: a world always has a monitor.
    #[must_use]
    pub fn focused_monitor(&self) -> &Monitor {
        &self.monitors[self.focused_index()]
    }

    /// The current binding mode.
    #[must_use]
    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// The revision: how many inputs changed the world so far.
    #[must_use]
    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// The active configuration.
    #[must_use]
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// Whether the screen is locked.
    #[must_use]
    pub const fn lock(&self) -> LockState {
        self.lock
    }

    /// The command bound to a chord in the current mode.
    #[must_use]
    pub fn binding(&self, chord: &KeyChord) -> Option<&Command> {
        self.config.binding(&self.mode, chord)
    }

    /// A window of a process, for `whoami`: its focused window if it has one, else its
    /// lowest-numbered window that is not ignored.
    #[must_use]
    pub fn window_of_pid(&self, pid: Pid) -> Option<WindowId> {
        let mut found = None;
        for window in self.windows.values() {
            if window.info.pid != pid || window.kind == WindowKind::Ignored {
                continue;
            }
            if self.focused_window() == Some(window.info.id) {
                return Some(window.info.id);
            }
            found = found.or(Some(window.info.id));
        }
        found
    }

    /// The frame each arranged window of a workspace has when the workspace is visible.
    #[must_use]
    pub fn layout_frames(&self, workspace: WorkspaceId) -> Vec<(WindowId, Rect)> {
        let Some(workspace) = self.workspace(workspace) else {
            return Vec::new();
        };
        self.on_screen_frames(workspace).into_iter().collect()
    }

    /// Resolves a target to windows. Ignored windows match only by `window:<id>`.
    #[must_use]
    pub fn resolve_window(&self, target: &Target) -> Resolved<WindowId> {
        let matches = match target {
            Target::Focused => self.focused_window().into_iter().collect(),
            Target::Window(id) => self
                .windows
                .keys()
                .filter(|known| *known == id)
                .copied()
                .collect(),
            Target::Workspace(_) => Vec::new(),
            Target::Position(position) => self.window_at(*position).into_iter().collect(),
            Target::Name(name) => self.windows_named(name),
        };
        Resolved::from_matches(matches)
    }

    fn window_at(&self, position: usize) -> Option<WindowId> {
        let order = self.workspace(self.current())?.order();
        order.get(position.checked_sub(1)?).copied()
    }

    fn windows_named(&self, name: &str) -> Vec<WindowId> {
        let mut matches = Vec::new();
        for window in self.windows.values() {
            let named = window_has_name(name, &window.info.app_id, &window.info.title);
            if named && window.kind != WindowKind::Ignored {
                matches.push(window.info.id);
            }
        }
        matches
    }

    /// Resolves a target to workspaces.
    #[must_use]
    pub fn resolve_workspace(&self, target: &Target) -> Resolved<WorkspaceId> {
        let mut matches = Vec::new();
        for (index, workspace) in self.workspaces.values().enumerate() {
            let hit = match target {
                Target::Focused => workspace.id == self.current(),
                Target::Window(_) => false,
                Target::Workspace(id) => workspace.id == *id,
                Target::Position(position) => index + 1 == *position,
                Target::Name(name) => workspace.name == *name,
            };
            if hit {
                matches.push(workspace.id);
            }
        }
        Resolved::from_matches(matches)
    }

    /// Resolves a target to anything, for `inspect`. `focused` and positions mean
    /// windows; a name can match windows and workspaces at once.
    #[must_use]
    pub fn resolve(&self, target: &Target) -> Resolved<ObjectId> {
        let workspaces = match target {
            Target::Workspace(_) | Target::Name(_) => self.resolve_workspace(target),
            Target::Focused | Target::Window(_) | Target::Position(_) => Resolved::None,
        };
        let mut matches = Vec::new();
        collect(self.resolve_window(target), ObjectId::Window, &mut matches);
        collect(workspaces, ObjectId::Workspace, &mut matches);
        Resolved::from_matches(matches)
    }
}

fn collect<T>(resolved: Resolved<T>, wrap: fn(T) -> ObjectId, out: &mut Vec<ObjectId>) {
    match resolved {
        Resolved::One(id) => out.push(wrap(id)),
        Resolved::None => {}
        Resolved::Several(ids) => out.extend(ids.into_iter().map(wrap)),
    }
}
