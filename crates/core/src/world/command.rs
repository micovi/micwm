//! Commands from key bindings, the CLI, and the socket.

use super::focus::nearest;
use super::{FocusRequest, Out, Request, World};
use crate::command::{Command, FocusTarget};
use crate::error::Error;
use crate::event::EventKind;
use crate::geometry::{Direction, Rect, Size};
use crate::ids::{WindowId, WorkspaceId};
use crate::layout::{LayoutCommand, LayoutKind};
use crate::target::Target;
use crate::window::{WindowKind, WindowState};

impl World {
    pub(super) fn run(&mut self, command: Command, out: &mut Out) -> Result<(), Error> {
        match command {
            Command::Focus(target) => self.focus(&target, out),
            Command::Move(direction) => self.layout(LayoutCommand::Move(direction), out),
            Command::Swap(target) => self.swap(&target, out),
            Command::Resize { direction, percent } => {
                self.layout(LayoutCommand::Resize { direction, percent }, out)
            }
            Command::Zoom => self.zoom(out),
            Command::Float => self.float(out),
            Command::Split(direction) => self.layout(LayoutCommand::Split(direction), out),
            Command::Workspace(name) => {
                let id = self.ensure_workspace(&name, out);
                self.switch_to(id, out);
                Ok(())
            }
            Command::WorkspaceBack => {
                if let Some(id) = self.previous {
                    self.switch_to(id, out);
                }
                Ok(())
            }
            Command::MoveToWorkspace(name) => self.move_to_workspace(&name, Follow::Stay, out),
            Command::MoveToWorkspaceFollow(name) => {
                self.move_to_workspace(&name, Follow::Follow, out)
            }
            Command::MoveApp { app, workspace } => {
                self.move_app(&app, &workspace, out);
                Ok(())
            }
            Command::Layout(kind) => self.set_layout(kind, out),
            Command::Close => {
                out.close = Some(self.focused_window().ok_or(Error::NoFocusedWindow)?);
                Ok(())
            }
            Command::Retile => {
                self.retile(out);
                Ok(())
            }
            Command::Mode(name) => self.set_mode(name, out),
            Command::Shortcuts => {
                out.shortcuts = true;
                Ok(())
            }
            Command::Exec(line) => {
                out.exec = Some(line);
                Ok(())
            }
        }
    }

    /// Shows a workspace at the user's request and focuses its window.
    fn switch_to(&mut self, id: WorkspaceId, out: &mut Out) {
        if id != self.monitor.visible && self.workspaces.contains_key(&id) {
            self.assume_native_focus();
            self.show(id, out);
            self.focus_moved(id, Request::Ours, out);
        }
    }

    fn state_of(&self, id: WindowId) -> Option<WindowState> {
        self.windows.get(&id).map(super::Window::state)
    }

    /// The focused window, which must be tiled.
    fn focused_tiled(&self) -> Result<WindowId, Error> {
        let id = self.focused_window().ok_or(Error::NoFocusedWindow)?;
        self.require_tiled(id)
    }

    fn require_tiled(&self, id: WindowId) -> Result<WindowId, Error> {
        if self.state_of(id) == Some(WindowState::Tiled) {
            Ok(id)
        } else {
            Err(Error::NotTiled(id))
        }
    }

    fn focus(&mut self, target: &FocusTarget, out: &mut Out) -> Result<(), Error> {
        let window = match target {
            FocusTarget::Direction(direction) => self.neighbor(*direction)?,
            FocusTarget::Next => self.cycle(Step::Next)?,
            FocusTarget::Prev => self.cycle(Step::Prev)?,
            FocusTarget::Target(target) => Some(self.focusable(target)?),
        };
        if let Some(window) = window {
            self.focus_window(window, out);
        }
        Ok(())
    }

    fn focusable(&self, target: &Target) -> Result<WindowId, Error> {
        let id = self.resolve_window(target).one(target)?;
        match self.state_of(id) {
            Some(WindowState::Tiled | WindowState::Floating | WindowState::Fullscreen) => Ok(id),
            Some(WindowState::Minimized | WindowState::Ignored) | None => {
                Err(Error::NotFocusable(id))
            }
        }
    }

    /// The nearest tiled window of the visible workspace in a direction. Zoom is
    /// ignored: the tiled frames underneath decide.
    ///
    /// Floating windows are never a target, because they overlap the tiling and would
    /// win by geometry over the tiled neighbor the user means. A focused floating
    /// window still counts as the origin, so a direction leads from it into the tiling;
    /// `focus next`, `focus prev`, and `focus <target>` reach floating windows.
    fn neighbor(&self, direction: Direction) -> Result<Option<WindowId>, Error> {
        let focused = self.focused_window().ok_or(Error::NoFocusedWindow)?;
        let Some(workspace) = self.workspace(self.monitor.visible) else {
            return Ok(None);
        };
        let minimums = self.minimums();
        let frames = workspace.tree_frames(self.monitor.screen, self.gaps(), &minimums);
        let own = self.windows.get(&focused).map(|window| {
            if workspace.floating.contains(&focused) {
                window.floating_frame
            } else {
                window.info.frame
            }
        });
        let Some(origin) = frames.get(&focused).copied().or(own) else {
            return Ok(None);
        };
        Ok(nearest(origin, direction, &frames, focused))
    }

    fn cycle(&self, step: Step) -> Result<Option<WindowId>, Error> {
        let order = self
            .workspace(self.monitor.visible)
            .map(super::Workspace::order);
        let order = order.unwrap_or_default();
        if order.is_empty() {
            return Err(Error::NoFocusedWindow);
        }
        let focused = self.focused_window();
        let Some(index) = order.iter().position(|id| Some(*id) == focused) else {
            return Ok(order.first().copied());
        };
        let next = match step {
            Step::Next => (index + 1) % order.len(),
            Step::Prev => (index + order.len() - 1) % order.len(),
        };
        Ok(order.get(next).copied())
    }

    /// Focuses a window, showing its workspace first when needed.
    fn focus_window(&mut self, id: WindowId, out: &mut Out) {
        let Some(workspace) = self.windows.get(&id).map(|window| window.workspace) else {
            return;
        };
        let Some(ws) = self.workspaces.get_mut(&workspace) else {
            return;
        };
        let moved = ws.focused != Some(id) || self.monitor.visible != workspace;
        ws.set_focus(Some(id));
        self.show(workspace, out);
        if moved {
            self.focus_moved(workspace, Request::Ours, out);
        } else {
            out.focus = FocusRequest::Focused;
        }
    }

    fn layout(&mut self, command: LayoutCommand, out: &mut Out) -> Result<(), Error> {
        let focused = self.focused_tiled()?;
        if let Some(workspace) = self.workspaces.get_mut(&self.monitor.visible)
            && workspace.engine.apply(focused, command)
        {
            out.touch();
        }
        Ok(())
    }

    fn swap(&mut self, target: &Target, out: &mut Out) -> Result<(), Error> {
        let focused = self.focused_tiled()?;
        let other = self.resolve_window(target).one(target)?;
        let other = self.require_tiled(other)?;
        let here = self.monitor.visible;
        let there = self
            .windows
            .get(&other)
            .map_or(here, |window| window.workspace);
        if there == here {
            return self.layout(LayoutCommand::Swap(other), out);
        }
        self.replace_in(here, focused, other);
        self.replace_in(there, other, focused);
        out.touch();
        self.focus_moved(here, Request::Ours, out);
        Ok(())
    }

    /// Gives the place and the focus of `old` in a workspace to `new`.
    fn replace_in(&mut self, workspace: WorkspaceId, old: WindowId, new: WindowId) {
        if let Some(ws) = self.workspaces.get_mut(&workspace) {
            ws.engine.replace(old, new);
            if ws.focused == Some(old) {
                ws.set_focus(Some(new));
            }
            if ws.zoomed == Some(old) {
                ws.zoomed = None;
            }
        }
        if let Some(window) = self.windows.get_mut(&new) {
            window.workspace = workspace;
        }
    }

    fn zoom(&mut self, out: &mut Out) -> Result<(), Error> {
        let focused = self.focused_tiled()?;
        if let Some(workspace) = self.workspaces.get_mut(&self.monitor.visible) {
            workspace.zoomed = if workspace.zoomed == Some(focused) {
                None
            } else {
                Some(focused)
            };
            out.touch();
        }
        Ok(())
    }

    fn float(&mut self, out: &mut Out) -> Result<(), Error> {
        let id = self.focused_window().ok_or(Error::NoFocusedWindow)?;
        let (screen, gaps) = (self.monitor.screen, self.gaps());
        let (Some(window), Some(workspace)) = (
            self.windows.get_mut(&id),
            self.workspaces.get_mut(&self.monitor.visible),
        ) else {
            return Err(Error::NoFocusedWindow);
        };
        match window.state() {
            WindowState::Tiled => {
                window.kind = WindowKind::Floating;
                let area = screen.inset(i32::try_from(gaps).unwrap_or(i32::MAX));
                window.floating_frame = centered(area, window.minimum);
                workspace.add_floating(id);
            }
            WindowState::Floating => {
                window.kind = WindowKind::Tiled;
                workspace.add_tiled(id, screen, gaps);
            }
            WindowState::Fullscreen | WindowState::Minimized | WindowState::Ignored => {
                return Err(Error::NotArranged(id));
            }
        }
        out.touch();
        Ok(())
    }

    fn move_to_workspace(
        &mut self,
        name: &str,
        follow: Follow,
        out: &mut Out,
    ) -> Result<(), Error> {
        let id = self.focused_window().ok_or(Error::NoFocusedWindow)?;
        let from = self.monitor.visible;
        let to = self.ensure_workspace(name, out);
        if to == from {
            return Ok(());
        }
        self.assume_native_focus();
        if let Some(workspace) = self.workspaces.get_mut(&from) {
            workspace.detach(id);
        }
        if let Some(window) = self.windows.get_mut(&id) {
            window.workspace = to;
        }
        self.attach(id);
        if let Some(workspace) = self.workspaces.get_mut(&to) {
            workspace.set_focus(Some(id));
        }
        out.touch();
        match follow {
            Follow::Stay => self.focus_moved(from, Request::Ours, out),
            Follow::Follow => {
                self.show(to, out);
                self.focus_moved(to, Request::Ours, out);
            }
        }
        Ok(())
    }

    /// The windows `move-app` has to move: those of the app that are tiled, floating or
    /// minimized and not on the workspace with this name, each with its workspace.
    fn app_windows_outside(&self, app: &str, name: &str) -> Vec<(WindowId, WorkspaceId, Arranged)> {
        let mut target = None;
        for workspace in self.workspaces.values() {
            if workspace.name == name {
                target = Some(workspace.id);
            }
        }
        let mut moving = Vec::new();
        for (id, window) in &self.windows {
            if !window.info.app_id.eq_ignore_ascii_case(app) || Some(window.workspace) == target {
                continue;
            }
            match window.state() {
                WindowState::Tiled | WindowState::Floating => {
                    moving.push((*id, window.workspace, Arranged::Yes));
                }
                WindowState::Minimized => moving.push((*id, window.workspace, Arranged::No)),
                WindowState::Fullscreen | WindowState::Ignored => {}
            }
        }
        moving
    }

    /// `move-app`: sends every tiled, floating and minimized window of an app to a
    /// workspace. Ignored windows and windows in native fullscreen stay. Nothing
    /// changes, and no workspace is created, when no window has to move.
    fn move_app(&mut self, app: &str, name: &str, out: &mut Out) {
        let moving = self.app_windows_outside(app, name);
        if moving.is_empty() {
            return;
        }
        let to = self.ensure_workspace(name, out);
        let visible = self.monitor.visible;
        self.assume_native_focus();
        let mut refocus = false;
        for (id, from, arranged) in moving {
            if let Some(workspace) = self.workspaces.get_mut(&from) {
                let had_focus = workspace.detach(id);
                refocus |= had_focus && from == visible;
            }
            if let Some(window) = self.windows.get_mut(&id) {
                window.workspace = to;
            }
            self.attach(id);
            refocus |= to == visible && arranged == Arranged::Yes;
        }
        out.touch();
        if refocus {
            self.focus_moved(visible, Request::Ours, out);
        }
    }

    fn set_layout(&mut self, kind: LayoutKind, out: &mut Out) -> Result<(), Error> {
        let (screen, gaps) = (self.monitor.screen, self.gaps());
        let Some(workspace) = self.workspaces.get_mut(&self.monitor.visible) else {
            return Ok(());
        };
        if workspace.engine.kind() == kind {
            return Ok(());
        }
        let mut engine = kind.engine()?;
        let mut anchor = None;
        for window in workspace.engine.windows() {
            engine.insert(window, anchor, screen, gaps);
            anchor = Some(window);
        }
        workspace.engine = engine;
        out.publish(EventKind::LayoutChanged {
            workspace: workspace.id,
            layout: kind,
        });
        Ok(())
    }

    fn set_mode(&mut self, name: String, out: &mut Out) -> Result<(), Error> {
        if !self.config.has_mode(&name) {
            return Err(Error::UnknownMode(name));
        }
        if self.mode != name {
            self.mode.clone_from(&name);
            out.publish(EventKind::ModeChanged { mode: name });
        }
        Ok(())
    }
}

/// Whether `move-to-workspace` also shows the workspace.
#[derive(Debug, Clone, Copy)]
enum Follow {
    Stay,
    Follow,
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Next,
    Prev,
}

/// Whether a window is in a workspace's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arranged {
    Yes,
    No,
}

/// Where a window that starts to float goes: centered in `area`, 60% as wide and 70% as
/// tall, at least its known minimum and at most the area.
fn centered(area: Rect, minimum: Size) -> Rect {
    let w = (area.w * 3 / 5).max(minimum.w).min(area.w);
    let h = (area.h * 7 / 10).max(minimum.h).min(area.h);
    Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h)
}
