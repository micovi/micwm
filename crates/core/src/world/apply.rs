//! Inputs from the platform: windows appearing, leaving, and changing.

use super::{Out, Request, Window, World};
use crate::config::{Config, DEFAULT_MODE};
use crate::event::{EventKind, LockState};
use crate::geometry::Rect;
use crate::ids::{WindowId, WorkspaceId};
use crate::window::{NativeState, WindowInfo, WindowKind, WindowState};

impl World {
    pub(super) fn window_appeared(&mut self, info: WindowInfo, out: &mut Out) {
        if self.windows.contains_key(&info.id) {
            self.window_updated(&info, out);
            return;
        }
        let id = info.id;
        let (kind, workspace) = self.classify(&info, out);
        let frame = info.frame;
        let native = NativeState::Normal;
        let window = Window {
            info,
            workspace,
            kind,
            native,
            requested: Some(frame),
            floating_frame: frame,
        };
        self.windows.insert(id, window);
        out.touch();
        self.joined(id, out);
    }

    /// Applies the rules to a new window: its effective kind and its workspace.
    fn classify(&mut self, info: &WindowInfo, out: &mut Out) -> (WindowKind, WorkspaceId) {
        let mut kind = info.kind;
        let mut workspace = None;
        for rule in &self.config.rules {
            if !rule.app.eq_ignore_ascii_case(&info.app_id) {
                continue;
            }
            kind = match (kind, rule.float) {
                (WindowKind::Ignored, Some(true | false) | None) => WindowKind::Ignored,
                (WindowKind::Tiled | WindowKind::Floating, Some(true)) => WindowKind::Floating,
                (WindowKind::Tiled | WindowKind::Floating, Some(false)) => WindowKind::Tiled,
                (WindowKind::Tiled | WindowKind::Floating, None) => kind,
            };
            workspace = rule.workspace.clone().or(workspace);
        }
        let workspace = match workspace {
            Some(name) => self.ensure_workspace(&name, out),
            None => self.monitor.visible,
        };
        (kind, workspace)
    }

    /// A window that is new, or no longer ignored, joins its workspace.
    fn joined(&mut self, id: WindowId, out: &mut Out) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let workspace = window.workspace;
        match window.kind {
            WindowKind::Ignored => return,
            WindowKind::Tiled | WindowKind::Floating => {}
        }
        self.attach(id);
        out.publish(EventKind::WindowAdded {
            window: id,
            workspace,
        });
        self.focus_moved(workspace, Request::Native, out);
    }

    fn window_updated(&mut self, info: &WindowInfo, out: &mut Out) {
        let id = info.id;
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        if window.info == *info {
            return;
        }
        let promoted = window.kind == WindowKind::Ignored && info.kind != WindowKind::Ignored;
        window.info = info.clone();
        out.touch();
        if !promoted {
            return;
        }
        let (kind, workspace) = self.classify(info, out);
        if let Some(window) = self.windows.get_mut(&id) {
            window.kind = kind;
            window.workspace = workspace;
            window.requested = Some(info.frame);
            window.floating_frame = info.frame;
        }
        self.joined(id, out);
    }

    pub(super) fn window_gone(&mut self, id: WindowId, out: &mut Out) {
        match self.lock {
            LockState::Locked => {}
            LockState::Unlocked => self.remove_window(id, out),
        }
    }

    fn remove_window(&mut self, id: WindowId, out: &mut Out) {
        let Some(window) = self.windows.remove(&id) else {
            return;
        };
        out.touch();
        let workspace = window.workspace;
        let had_focus = self
            .workspaces
            .get_mut(&workspace)
            .is_some_and(|ws| ws.detach(id));
        match window.kind {
            WindowKind::Ignored => return,
            WindowKind::Tiled | WindowKind::Floating => {}
        }
        out.publish(EventKind::WindowRemoved {
            window: id,
            workspace,
        });
        if had_focus {
            self.focus_moved(workspace, Request::Ours, out);
        }
    }

    pub(super) fn window_focused(&mut self, id: WindowId, out: &mut Out) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let workspace = window.workspace;
        match window.state() {
            WindowState::Ignored | WindowState::Minimized => return,
            WindowState::Tiled | WindowState::Floating | WindowState::Fullscreen => {}
        }
        let Some(ws) = self.workspaces.get_mut(&workspace) else {
            return;
        };
        if ws.focused == Some(id) && self.monitor.visible == workspace {
            return;
        }
        ws.set_focus(Some(id));
        self.show(workspace, out);
        self.focus_moved(workspace, Request::Native, out);
    }

    pub(super) fn native_changed(&mut self, id: WindowId, state: NativeState, out: &mut Out) {
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        if window.native == state {
            return;
        }
        let before = window.state();
        window.native = state;
        let after = window.state();
        let workspace = window.workspace;
        if !after.is_arranged() {
            window.requested = None;
        }
        out.touch();
        if before.is_arranged() || after == WindowState::Minimized {
            self.left_layout(id, workspace, after, out);
        }
        if after.is_arranged() {
            let focused = self.workspace(workspace).and_then(|ws| ws.focused);
            self.attach(id);
            if focused != Some(id) {
                self.focus_moved(workspace, Request::Native, out);
            }
        }
    }

    /// A window went fullscreen or was minimized. A fullscreen window keeps its focus; a
    /// minimized one hands it on.
    fn left_layout(
        &mut self,
        id: WindowId,
        workspace: WorkspaceId,
        after: WindowState,
        out: &mut Out,
    ) {
        let Some(ws) = self.workspaces.get_mut(&workspace) else {
            return;
        };
        if !ws.detach(id) {
            return;
        }
        match after {
            WindowState::Fullscreen => ws.set_focus(Some(id)),
            WindowState::Minimized => self.focus_moved(workspace, Request::Ours, out),
            WindowState::Tiled | WindowState::Floating | WindowState::Ignored => {}
        }
    }

    pub(super) fn frame_observed(&mut self, id: WindowId, frame: Rect, out: &mut Out) {
        let corner = self.park_corner();
        let visible = self.monitor.visible;
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        if window.info.frame != frame {
            window.info.frame = frame;
            out.touch();
        }
        // A floating window keeps the frame the user gave it. A frame at the parking
        // corner is a late report from before the window came back on screen.
        let floating = window.state() == WindowState::Floating && window.workspace == visible;
        if floating && (frame.x, frame.y) != corner {
            window.floating_frame = frame;
            window.requested = Some(frame);
        }
    }

    pub(super) fn screen_changed(&mut self, screen: Rect, out: &mut Out) {
        if self.monitor.screen != screen {
            self.monitor.screen = screen;
            out.touch();
        }
    }

    pub(super) fn sweep(&mut self, infos: Vec<WindowInfo>, out: &mut Out) {
        let mut present = Vec::new();
        for info in infos {
            let (id, frame) = (info.id, info.frame);
            present.push(id);
            self.window_appeared(info, out);
            self.frame_observed(id, frame, out);
            // The swept frame is the truth; a window found elsewhere is put back.
            if let Some(window) = self.windows.get_mut(&id) {
                window.requested = Some(frame);
            }
        }
        match self.lock {
            LockState::Locked => return,
            LockState::Unlocked => {}
        }
        let known: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in known {
            if !present.contains(&id) {
                self.remove_window(id, out);
            }
        }
    }

    pub(super) fn lock_changed(&mut self, lock: LockState, out: &mut Out) {
        if self.lock != lock {
            self.lock = lock;
            out.touch();
        }
    }

    pub(super) fn config_loaded(&mut self, config: Config, out: &mut Out) {
        self.config = config;
        out.touch();
        if !self.config.has_mode(&self.mode) {
            DEFAULT_MODE.clone_into(&mut self.mode);
            out.publish(EventKind::ModeChanged {
                mode: self.mode.clone(),
            });
        }
    }
}
