//! Inputs from the platform: windows appearing, leaving, and changing.

use super::{Echo, FocusRequest, Out, Placed, Request, Settling, Window, World};
use crate::config::{Config, DEFAULT_MODE};
use crate::event::{EventKind, LockState};
use crate::geometry::{Rect, Size};
use crate::ids::{WindowId, WorkspaceId};
use crate::window::{NativeState, WindowInfo, WindowKind, WindowState};

impl World {
    /// A window reported on its own, outside a sweep.
    ///
    /// When it joins a hidden workspace (a rule sent it there) the system has still
    /// given it the focus: the focus goes back to the focused workspace, and the
    /// report about the new window is expected. Before the first focus report nothing
    /// is requested: those are the windows that existed before the daemon, and listing
    /// them must not move the focus.
    ///
    /// When it joins a workspace shown on another monitor than the focused one and the
    /// system reported it as focused before describing it, that report was dropped as
    /// one about an unknown window and its repeats will be too: the focus goes to the
    /// window now.
    ///
    /// Its app may still place it: the window is new until it is settled.
    pub(super) fn new_window(&mut self, info: WindowInfo, out: &mut Out) {
        let id = info.id;
        let arranged = |world: &Self| {
            let window = world.windows.get(&id);
            window.is_some_and(|window| window.state().is_arranged())
        };
        let (before, parked) = (arranged(self), self.parked_in_layout(id));
        self.window_appeared(info, out);
        if before || !arranged(self) {
            return;
        }
        self.start_settling(id);
        if self.parked_in_layout(id) {
            if !parked && self.native_focus.is_some() {
                self.native_focus = Some(id);
                out.focus = FocusRequest::Focused;
            }
            return;
        }
        let Some(workspace) = self.windows.get(&id).map(|window| window.workspace) else {
            return;
        };
        if self.native_focus == Some(id) && workspace != self.current() {
            self.show(workspace, out);
            self.focus_moved(workspace, Request::Native, out);
        }
    }

    /// Whether a window is arranged on a workspace that is not visible.
    fn parked_in_layout(&self, id: WindowId) -> bool {
        self.windows
            .get(&id)
            .is_some_and(|window| window.state().is_arranged() && !self.is_shown(window.workspace))
    }

    /// Where a new window floats: where it is, on the display it is on. One found
    /// exactly at a parking place was left there by a run that could not put it back;
    /// it is centered on the monitor that holds its one visible point.
    fn floating_place_for(&self, frame: Rect) -> Placed {
        self.placed_where_it_is(self.off_the_parking_place(frame))
    }

    fn off_the_parking_place(&self, frame: Rect) -> Rect {
        if !self.is_parking_place(frame) {
            return frame;
        }
        let screen = self
            .monitors
            .get(crate::monitor::containing(&self.monitors, frame))
            .map_or(frame, |m| m.info.usable);
        Rect {
            x: screen
                .x
                .saturating_add(screen.w.saturating_sub(frame.w).max(0) / 2),
            y: screen
                .y
                .saturating_add(screen.h.saturating_sub(frame.h).max(0) / 2),
            ..frame
        }
    }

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
            floating: self.floating_place_for(frame),
            home: None,
            minimum: Size::default(),
            learned: Size::default(),
            earlier: Vec::new(),
            parks: Vec::new(),
            moved: false,
            settling: Settling::Settled,
        };
        self.windows.insert(id, window);
        out.touch();
        self.joined(id, out);
    }

    /// The workspace shown on the monitor a frame is on.
    fn shown_at(&self, frame: Rect) -> Option<WorkspaceId> {
        let index = crate::monitor::containing(&self.monitors, frame);
        self.monitors.get(index).map(|monitor| monitor.visible)
    }

    /// Applies the rules to a new window: its effective kind and its workspace, which
    /// without a rule is the one shown on the monitor the window opened on. A window
    /// found at a parking place has one point on a monitor and counts as on that one.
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
            None => self.shown_at(info.frame).unwrap_or_else(|| self.current()),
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
        let floating = self.floating_place_for(info.frame);
        if let Some(window) = self.windows.get_mut(&id) {
            window.kind = kind;
            window.workspace = workspace;
            window.requested = Some(info.frame);
            window.floating = floating;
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
        if self.native_focus == Some(id) {
            self.native_focus = None;
        }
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
            self.focus_lost(workspace, out);
        }
    }

    /// The focused window of a workspace left it, and the workspace picked the next one.
    /// On the focused workspace that window is focused; when none is left the system
    /// focuses a window of its own choosing, and that report must not show another
    /// workspace or move the focus to another monitor.
    fn focus_lost(&mut self, workspace: WorkspaceId, out: &mut Out) {
        let empty = self
            .workspace(workspace)
            .is_some_and(|ws| ws.focused.is_none());
        if empty && workspace == self.current() {
            self.echo = Echo::Emptied;
        }
        self.focus_moved(workspace, Request::Ours, out);
    }

    /// The system reports the focused window. The model follows: it shows the window's
    /// workspace, or focuses the monitor that shows it already. There are three
    /// exceptions for a window that is not on the focused workspace. They hold whether
    /// its workspace is hidden or shown on another monitor: if repeats were followed
    /// for a window that is on screen, a monitor that was focused while empty, or
    /// whose last window went away, would lose the focus with the next sweep. The
    /// price is that a click on such a window, which the system does not report as a
    /// change, brings the focus back only once another report or a command did.
    ///
    /// - The same window as in the last report. After a switch to an empty workspace
    ///   the system keeps the focus on a window that is now parked and reports it
    ///   again on every sweep and whenever its app comes back to the front.
    /// - Another window than the one the model just asked the system to focus. That
    ///   report was on its way before the request; the answer to the request follows.
    ///   Only the first such report is dropped, in case the request never took effect.
    /// - The first report after the focused window of the focused workspace went away
    ///   and left it empty. The system picked that window itself (often another window
    ///   of the same app). It is recorded, so its repeats are dropped as well.
    pub(super) fn window_focused(&mut self, id: WindowId, out: &mut Out) {
        let echo = std::mem::take(&mut self.echo);
        let repeated = self.native_focus.replace(id) == Some(id);
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let workspace = window.workspace;
        match window.state() {
            WindowState::Ignored | WindowState::Minimized => return,
            WindowState::Tiled | WindowState::Floating | WindowState::Fullscreen => {}
        }
        let current = self.current();
        if workspace != current {
            if repeated {
                return;
            }
            match echo {
                Echo::Request(awaited) if awaited != id => {
                    // Not recorded, so that the same report is followed when it comes
                    // again.
                    self.native_focus = None;
                    return;
                }
                Echo::Emptied => return,
                Echo::Nothing | Echo::Request(_) => {}
            }
        }
        let Some(ws) = self.workspaces.get_mut(&workspace) else {
            return;
        };
        if ws.focused == Some(id) && current == workspace {
            return;
        }
        ws.set_focus(Some(id));
        self.show(workspace, out);
        self.focus_moved(workspace, Request::Native, out);
    }

    pub(super) fn native_changed(&mut self, id: WindowId, state: NativeState, out: &mut Out) {
        let parked_at = self.parked_frame_home(id);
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
            if before.is_arranged() {
                window.home = parked_at;
            }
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

    /// The on-screen frame of a window that is parked now, `None` for any other.
    fn parked_frame_home(&self, id: WindowId) -> Option<Placed> {
        let window = self.windows.get(&id)?;
        if self.is_shown(window.workspace) {
            return None;
        }
        let workspace = self.workspace(window.workspace)?;
        let frame = self.on_screen_frames(workspace).get(&id).copied()?;
        Some(self.placed_on_host(window.workspace, frame))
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
            WindowState::Minimized => self.focus_lost(workspace, out),
            WindowState::Tiled | WindowState::Floating | WindowState::Ignored => {}
        }
    }

    /// A frame report. The frame of a new window that its app put elsewhere is requested
    /// again, and such a report teaches nothing. Any other tiled window on screen that is
    /// larger than requested has that size as its minimum. Where the window is now is
    /// remembered; whether it changes workspace is decided when the pointer is released.
    pub(super) fn frame_observed(&mut self, id: WindowId, frame: Rect, out: &mut Out) {
        let moved = self.is_moved_to(id, frame);
        if !self.repeat_request(id, frame) {
            self.learn_minimum(id, frame, out);
        }
        self.record_frame(id, frame, out);
        self.note_answer(id, frame);
        if let Some(window) = self.windows.get_mut(&id) {
            window.moved = moved;
        }
    }

    /// Whether a frame report shows a window where the user put it. These reports
    /// are not a move by the user:
    ///
    /// - One from a parking place: a late report from before the window came on screen.
    /// - One with the position of the frame last requested or of an earlier request:
    ///   the answer to that request. A window that only refused its size may reach
    ///   across the edge of its monitor, and the answer to a request made before the
    ///   window changed monitors must not send it back.
    fn is_moved_to(&self, id: WindowId, frame: Rect) -> bool {
        let Some(window) = self.windows.get(&id) else {
            return false;
        };
        let mut ours = window.requested.iter().chain(&window.earlier);
        !self.is_from_parking(id, frame)
            && !ours.any(|request| (request.x, request.y) == (frame.x, frame.y))
    }

    /// The pointer was released: a window the user moved is where it stays. Each
    /// arranged window of a shown workspace that was last seen, moved by the user,
    /// with its center on another monitor joins the workspace shown there. Hidden
    /// windows are never re-assigned from their frame.
    pub(super) fn pointer_released(&mut self, out: &mut Out) {
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in ids {
            if let Some((from, to)) = self.dropped_on(id) {
                self.follow_drag(id, from, to, out);
            }
        }
    }

    /// The workspace a window was dragged from and the one it was dropped on.
    fn dropped_on(&self, id: WindowId) -> Option<(WorkspaceId, WorkspaceId)> {
        let window = self.windows.get(&id)?;
        let from = window.workspace;
        if !window.moved || !window.state().is_arranged() || !self.is_shown(from) {
            return None;
        }
        let index = crate::monitor::holding_center(&self.monitors, window.info.frame)?;
        let to = self.monitors.get(index)?.visible;
        (to != from).then_some((from, to))
    }

    /// Moves a dragged window to the workspace shown where the user dropped it. When
    /// it had the focus, the focus goes with it to that monitor; else it joins without
    /// taking the focus, or a zoom, from a window there.
    fn follow_drag(&mut self, id: WindowId, from: WorkspaceId, to: WorkspaceId, out: &mut Out) {
        let had_focus = self.focused_window() == Some(id);
        let there = self.workspace(to).map(|ws| (ws.focused, ws.zoomed));
        self.send_window(id, from, to);
        self.dropped(id, to);
        out.touch();
        if had_focus {
            self.show(to, out);
            self.focus_moved(to, Request::Native, out);
            return;
        }
        match there {
            Some((Some(focused), zoomed)) => {
                if let Some(workspace) = self.workspaces.get_mut(&to) {
                    workspace.set_focus(Some(focused));
                    workspace.zoomed = zoomed;
                }
            }
            // It is the only window there: on the current workspace it has the focus.
            Some((None, _)) | None => self.focus_moved(to, Request::Ours, out),
        }
    }

    /// The drag of a window is over. A floating one stays where the user dropped it:
    /// that is its place on the monitor of its new workspace.
    fn dropped(&mut self, id: WindowId, workspace: WorkspaceId) {
        let Some(frame) = self.windows.get(&id).map(|window| window.info.frame) else {
            return;
        };
        let place = self.placed_on_host(workspace, frame);
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        window.moved = false;
        if window.state() == WindowState::Floating {
            window.floating = place;
            window.requested = Some(frame);
        }
    }

    /// Moves a window between workspaces and focuses it on the new one.
    pub(super) fn send_window(&mut self, id: WindowId, from: WorkspaceId, to: WorkspaceId) {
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
    }

    /// Learns the minimum size of a tiled window of a shown workspace from its
    /// answer to the last frame requested for it, one axis at a time. Larger than
    /// requested: that length is its minimum. At most the requested length and less
    /// than the minimum: the minimum is gone. A length that an earlier request asked
    /// for is a late answer to that request and teaches nothing: frame reports for a
    /// batch of requests arrive after the model has made the next batch.
    fn learn_minimum(&mut self, id: WindowId, frame: Rect, out: &mut Out) {
        let parked = self.is_from_parking(id, frame);
        let workspace = self.windows.get(&id).map(|window| window.workspace);
        let shown = workspace.is_some_and(|workspace| self.is_shown(workspace));
        let zoomed = workspace
            .and_then(|workspace| self.workspace(workspace))
            .and_then(|ws| ws.zoomed);
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        let on_screen =
            window.state() == WindowState::Tiled && shown && zoomed != Some(id) && !parked;
        let Some(requested) = window.requested.filter(|_| on_screen) else {
            return;
        };
        let mut late = (false, false);
        for earlier in &window.earlier {
            late.0 = late.0 || (earlier.w == frame.w && frame.w != requested.w);
            late.1 = late.1 || (earlier.h == frame.h && frame.h != requested.h);
        }
        let learned = Size::new(
            learn(frame.w, requested.w, window.learned.w, late.0),
            learn(frame.h, requested.h, window.learned.h, late.1),
        );
        let minimum = Size::new(
            window.minimum.w.max(learned.w),
            window.minimum.h.max(learned.h),
        );
        if learned != window.learned || minimum != window.minimum {
            window.learned = learned;
            window.minimum = minimum;
            out.touch();
        }
    }

    /// Lets minimums that went down take effect.
    pub(super) fn settle_minimums(&mut self, out: &mut Out) {
        for window in self.windows.values_mut() {
            if window.minimum != window.learned {
                window.minimum = window.learned;
                out.touch();
            }
        }
    }

    /// Records the frame a window was seen at. A floating window on screen keeps the
    /// frame the user gave it as its place, with these exceptions:
    ///
    /// - A frame at a parking place: a late report from before the window came back
    ///   on screen.
    /// - The frame last requested: the answer to that request. The place stays as it
    ///   is, which for a window on another display than the one it was put on is
    ///   where it goes back to.
    /// - A frame on another monitor than the one that hosts its workspace: the window
    ///   is on its way there, or the system moved it while displays changed.
    fn record_frame(&mut self, id: WindowId, frame: Rect, out: &mut Out) {
        let parked = self.is_from_parking(id, frame);
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let shown = self.is_shown(window.workspace);
        let host = self.host(window.workspace);
        let at_home = crate::monitor::containing(&self.monitors, frame) == host;
        let place = self.placed_on_host(window.workspace, frame);
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        if window.info.frame != frame {
            window.info.frame = frame;
            out.touch();
        }
        let floating = window.state() == WindowState::Floating && shown;
        if floating && !parked && at_home && window.requested != Some(frame) {
            window.floating = place;
            window.requested = Some(frame);
        }
    }

    pub(super) fn sweep(&mut self, infos: Vec<WindowInfo>, out: &mut Out) {
        let mut present = Vec::new();
        for info in infos {
            let (id, frame) = (info.id, info.frame);
            present.push(id);
            self.window_appeared(info, out);
            self.record_frame(id, frame, out);
            // The swept frame is the truth; a window found elsewhere is put back.
            if let Some(window) = self.windows.get_mut(&id) {
                window.requested = Some(frame);
                window.moved = false;
            }
            self.note_answer(id, frame);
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

/// The minimum length on one axis after a frame report: `observed` against the
/// `asked` length and the `known` minimum.
const fn learn(observed: i32, asked: i32, known: i32, late: bool) -> i32 {
    if late {
        known
    } else if observed > asked {
        observed
    } else if observed < known {
        0
    } else {
        known
    }
}
