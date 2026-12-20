//! Commands from key bindings, the CLI, and the socket.

use std::collections::BTreeMap;

use super::focus::nearest;
use super::{FocusRequest, Out, Request, World};
use crate::command::{Command, FocusTarget, MonitorTarget};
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
            Command::FocusMonitor(target) => {
                self.focus_monitor(target, out);
                Ok(())
            }
            Command::MoveToMonitor(target) => self.move_to_monitor(target, out),
            Command::MoveWorkspaceToMonitor(target) => {
                self.move_workspace_to_monitor(target, out);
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
            Command::Settings => {
                out.settings = true;
                Ok(())
            }
            Command::Exec(line) => {
                out.exec = Some(line);
                Ok(())
            }
        }
    }

    /// Shows a workspace at the user's request and focuses its window. One that is
    /// shown on another monitor stays there, and that monitor gets the focus.
    pub(super) fn switch_to(&mut self, id: WorkspaceId, out: &mut Out) {
        if id != self.current() && self.workspaces.contains_key(&id) {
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
        let reach = match target {
            FocusTarget::Direction(direction) => self.neighbor(*direction)?,
            FocusTarget::Next => Reach::from(self.cycle(Step::Next)?),
            FocusTarget::Prev => Reach::from(self.cycle(Step::Prev)?),
            FocusTarget::Target(target) => Reach::Window(self.focusable(target)?),
        };
        match reach {
            Reach::Window(window) => self.focus_window(window, out),
            Reach::Workspace(workspace) => self.switch_to(workspace, out),
            Reach::Nothing => {}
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

    /// What lies in a direction: the nearest tiled window of the focused workspace,
    /// else the monitor on that side. Zoom is ignored: the tiled frames underneath
    /// decide.
    ///
    /// Floating windows are never a target by geometry, because they overlap the
    /// tiling and would win over the tiled neighbor the user means. A focused floating
    /// window still counts as the origin, so a direction leads from it into the tiling;
    /// `focus next`, `focus prev`, and `focus <target>` reach floating windows.
    ///
    /// On the monitor on that side the nearest tiled window of its workspace is
    /// found the same way; when none lines up with the origin, the focused window of
    /// that workspace; when it has none, the workspace itself. Without a monitor there
    /// nothing is found, which is an error only when no window has the focus.
    fn neighbor(&self, direction: Direction) -> Result<Reach, Error> {
        let focused = self.focused_window();
        let origin = focused.and_then(|id| self.focus_origin(id));
        if let (Some(origin), Some(focused)) = (origin, focused) {
            let frames = self.tree_frames_of(self.current());
            if let Some(found) = nearest(origin, direction, &frames, Some(focused)) {
                return Ok(Reach::Window(found));
            }
        }
        let Some(there) = self.visible_toward(MonitorTarget::Direction(direction)) else {
            return focused
                .map(|_| Reach::Nothing)
                .ok_or(Error::NoFocusedWindow);
        };
        let frames = self.tree_frames_of(there);
        let across = origin.and_then(|origin| nearest(origin, direction, &frames, None));
        let window = across.or_else(|| self.workspace(there).and_then(|ws| ws.focused));
        Ok(window.map_or(Reach::Workspace(there), Reach::Window))
    }

    /// Where `focus <direction>` starts from: the tiled frame of the focused window,
    /// the floating frame of one that floats, else the frame it was last seen at.
    fn focus_origin(&self, focused: WindowId) -> Option<Rect> {
        let here = self.current();
        if let Some(frame) = self.tree_frames_of(here).get(&focused) {
            return Some(*frame);
        }
        let window = self.windows.get(&focused)?;
        let floats = self.workspace(here)?.floating.contains(&focused);
        Some(if floats {
            self.floating_frame(window)
        } else {
            window.info.frame
        })
    }

    /// The frames of the tiled windows of a workspace on its monitor, without zoom.
    fn tree_frames_of(&self, workspace: WorkspaceId) -> BTreeMap<WindowId, Rect> {
        let minimums = self.minimums();
        self.workspace(workspace).map_or_else(BTreeMap::new, |ws| {
            ws.tree_frames(self.area_of(workspace), self.gaps(), &minimums)
        })
    }

    fn cycle(&self, step: Step) -> Result<Option<WindowId>, Error> {
        let order = self.workspace(self.current()).map(super::Workspace::order);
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
        let current = self.current();
        let Some(ws) = self.workspaces.get_mut(&workspace) else {
            return;
        };
        let moved = ws.focused != Some(id) || current != workspace;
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
        let current = self.current();
        if let Some(workspace) = self.workspaces.get_mut(&current)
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
        let here = self.current();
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
        let current = self.current();
        if let Some(workspace) = self.workspaces.get_mut(&current) {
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
        let current = self.current();
        let (screen, gaps) = (self.area_of(current), self.gaps());
        let area = screen.inset(i32::try_from(gaps).unwrap_or(i32::MAX));
        let minimum = self.windows.get(&id).map(|window| window.minimum);
        let place = self.placed_on_host(current, centered(area, minimum.unwrap_or_default()));
        let (Some(window), Some(workspace)) =
            (self.windows.get_mut(&id), self.workspaces.get_mut(&current))
        else {
            return Err(Error::NoFocusedWindow);
        };
        match window.state() {
            WindowState::Tiled => {
                window.kind = WindowKind::Floating;
                window.floating = place;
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
        let from = self.current();
        let to = self.ensure_workspace(name, out);
        if to == from {
            return Ok(());
        }
        self.assume_native_focus();
        self.send_window(id, from, to);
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
        let target = self.workspace_named(name);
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
        let visible = self.current();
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
        let current = self.current();
        let (screen, gaps) = (self.area_of(current), self.gaps());
        let Some(workspace) = self.workspaces.get_mut(&current) else {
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

/// What `focus` found.
#[derive(Debug, Clone, Copy)]
enum Reach {
    Window(WindowId),
    /// A workspace without a window to focus, shown on another monitor.
    Workspace(WorkspaceId),
    Nothing,
}

impl From<Option<WindowId>> for Reach {
    fn from(window: Option<WindowId>) -> Self {
        window.map_or(Self::Nothing, Self::Window)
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
