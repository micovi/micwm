//! The single owner of state. A pure state machine: input in, effects out.

mod apply;
mod command;
mod focus;
mod monitors;
mod park;
mod query;
mod restore;
mod settle;
mod workspace;

use std::collections::BTreeMap;

pub use self::query::{WindowView, WorkspaceView};
use self::settle::Settling;
use self::workspace::Workspace;
use crate::config::{Config, DEFAULT_MODE};
use crate::error::Error;
use crate::event::{Effect, Event, EventKind, Input, LockState};
use crate::geometry::{Rect, Size};
use crate::ids::{Revision, WindowId, WorkspaceId};
use crate::monitor::{MonitorId, MonitorInfo};
use crate::window::{NativeState, WindowInfo, WindowKind, WindowState};

/// The name of the workspace that exists at start.
pub const FIRST_WORKSPACE: &str = "1";

/// A connected monitor and the workspace it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// What the platform reported.
    pub info: MonitorInfo,
    /// The workspace shown on it.
    pub visible: WorkspaceId,
}

impl AsRef<MonitorInfo> for Monitor {
    fn as_ref(&self) -> &MonitorInfo {
        &self.info
    }
}

/// A frame and the display it was chosen on, so that the place can be found again
/// when the display moves or changes size, or when another one takes its part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placed {
    frame: Rect,
    /// The frame of the display.
    display: Rect,
}

impl Placed {
    /// The frame on a monitor. On the display it was chosen on it is the frame as it
    /// is. On any other it keeps its distance from the display's top-left corner, and
    /// is then moved, and shrunk when it must be, to lie inside the usable area.
    fn on(self, host: &MonitorInfo) -> Rect {
        if host.frame == self.display {
            return self.frame;
        }
        let moved = Rect {
            x: self
                .frame
                .x
                .saturating_sub(self.display.x)
                .saturating_add(host.frame.x),
            y: self
                .frame
                .y
                .saturating_sub(self.display.y)
                .saturating_add(host.frame.y),
            ..self.frame
        };
        within(moved, host.usable)
    }
}

/// A rectangle moved into an area by the shortest way, and shrunk to it where it is
/// larger.
fn within(rect: Rect, area: Rect) -> Rect {
    let (w, h) = (rect.w.min(area.w), rect.h.min(area.h));
    let x = rect.x.min(area.right().saturating_sub(w)).max(area.x);
    let y = rect.y.min(area.bottom().saturating_sub(h)).max(area.y);
    Rect::new(x, y, w, h)
}

/// A window in the model.
#[derive(Debug, Clone)]
struct Window {
    /// The latest description from the platform; `info.frame` is the observed frame.
    info: WindowInfo,
    workspace: WorkspaceId,
    /// The effective classification: the platform's, changed by rules and `float`.
    kind: WindowKind,
    native: NativeState,
    /// The frame last requested for the window, or the observed one before any request.
    /// `None` after the window was out of the layout, when its real frame is unknown,
    /// and while an input is applied that has the frame requested again.
    requested: Option<Rect>,
    /// Where the window sits on screen while it floats.
    floating: Placed,
    /// The on-screen frame of a window that left the layout (minimized, or its app
    /// hidden) while it was parked. It still sits at its parking place and must be
    /// put back at quit like every parked window.
    home: Option<Placed>,
    /// The smallest size the layout gives the window, learned from frames it refused
    /// to shrink to. Zero on an axis without a known minimum.
    minimum: Size,
    /// The latest minimum learned. A larger one takes effect at once; a smaller one
    /// only at the next input that is no frame report, `WindowSettled` or
    /// `PointerReleased`, so that frame reports alone can never lead back and forth
    /// between two layouts.
    learned: Size,
    /// The frames written before the last one, oldest first, at most
    /// [`EARLIER_REQUESTS`]. A report of one of them is a late answer to an old
    /// request, not a refusal of the current one.
    earlier: Vec<Rect>,
    /// Where the window was parked: the positions of the frames requested for it
    /// while its workspace was hidden, oldest first, each once, at most
    /// [`PARKING_PLACES`]. A report from one of them is a late one from before the
    /// window came on screen, whatever the monitors are now and whatever size the
    /// window has by then.
    parks: Vec<(i32, i32)>,
    /// Whether the last frame report shows the window where nothing the model asked
    /// for put it: the user is moving it. Ends with the next frame request for the
    /// window and with every change of the monitors.
    moved: bool,
    /// Whether its app may still be placing the window by itself.
    settling: Settling,
}

/// How many earlier frame requests a window remembers.
const EARLIER_REQUESTS: usize = 4;

/// How many parking places a window remembers.
const PARKING_PLACES: usize = 4;

impl Window {
    const fn state(&self) -> WindowState {
        WindowState::of(self.kind, self.native)
    }
}

/// What one `apply` produced so far.
#[derive(Debug, Default)]
struct Out {
    changed: bool,
    frames: Vec<(WindowId, Rect)>,
    /// Whether the platform must focus the window that has focus at the end.
    focus: FocusRequest,
    close: Option<WindowId>,
    exec: Option<String>,
    shortcuts: bool,
    settings: bool,
    events: Vec<EventKind>,
}

impl Out {
    const fn touch(&mut self) {
        self.changed = true;
    }

    fn publish(&mut self, kind: EventKind) {
        self.changed = true;
        self.events.push(kind);
    }
}

/// The model: the monitors, their workspaces, and every known window.
///
/// A world changes only through [`World::apply`]. See the crate docs for the rules.
#[derive(Debug)]
pub struct World {
    config: Config,
    /// The connected monitors, in platform order. Never empty.
    monitors: Vec<Monitor>,
    /// The monitor that has the focus.
    focused: MonitorId,
    /// What each monitor that is gone was showing.
    last_visible: BTreeMap<MonitorId, WorkspaceId>,
    workspaces: BTreeMap<WorkspaceId, Workspace>,
    windows: BTreeMap<WindowId, Window>,
    next_workspace: u32,
    mode: String,
    revision: Revision,
    lock: LockState,
    /// The window the system last reported as focused, known to the model or not.
    native_focus: Option<WindowId>,
    /// What the next focus report is expected to be an answer to.
    echo: Echo,
    /// The workspace that had the focus before the current one, for `workspace back`.
    /// Never the current one.
    previous: Option<WorkspaceId>,
}

impl World {
    /// Builds a world with one monitor showing one empty workspace named
    /// [`FIRST_WORKSPACE`]. Send [`Input::MonitorsChanged`] for the full list.
    #[must_use]
    pub fn new(config: Config, primary: MonitorInfo) -> Self {
        let first = WorkspaceId(1);
        let workspace = Workspace::new(
            first,
            FIRST_WORKSPACE.to_owned(),
            config.settings.default_layout,
            primary.id.clone(),
        );
        Self {
            config,
            focused: primary.id.clone(),
            monitors: vec![Monitor {
                info: primary,
                visible: first,
            }],
            last_visible: BTreeMap::new(),
            workspaces: BTreeMap::from([(first, workspace)]),
            windows: BTreeMap::new(),
            next_workspace: 2,
            mode: DEFAULT_MODE.to_owned(),
            revision: Revision::default(),
            lock: LockState::Unlocked,
            native_focus: None,
            echo: Echo::Nothing,
            previous: None,
        }
    }

    /// Applies one input and returns what the daemon must do, in this order: `SetFrame`
    /// for windows coming on screen, `SetFrame` for windows being parked, at most one
    /// `Focus`, at most one `Close`, then `Publish` events. The revision grows by one
    /// when the input changed anything.
    ///
    /// # Errors
    ///
    /// Only commands fail: [`Error::UnknownTarget`], [`Error::AmbiguousTarget`],
    /// [`Error::UnknownMode`], [`Error::NoFocusedWindow`], [`Error::NotTiled`],
    /// [`Error::NotArranged`], [`Error::NotFocusable`], [`Error::UnsupportedLayout`]. A failed command leaves the
    /// world as it was. Inputs about unknown windows are dropped without error.
    pub fn apply(&mut self, input: Input) -> Result<Vec<Effect>, Error> {
        let mut out = Out::default();
        // Minimums that went down take effect with anything but a frame report, the
        // word that a window is settled, and the end of a drag: those two say no more
        // than the frame reports before them.
        let settle = match &input {
            Input::FrameObserved { .. } | Input::WindowSettled { .. } | Input::PointerReleased => {
                false
            }
            Input::WindowAppeared(_)
            | Input::WindowGone(_)
            | Input::WindowFocused(_)
            | Input::NativeStateChanged { .. }
            | Input::MonitorsChanged(_)
            | Input::Sweep(_)
            | Input::LockChanged(_)
            | Input::Command(_)
            | Input::ConfigLoaded(_) => true,
        };
        match input {
            Input::WindowAppeared(info) => self.new_window(info, &mut out),
            Input::WindowGone(id) => self.window_gone(id, &mut out),
            Input::WindowFocused(id) => self.window_focused(id, &mut out),
            Input::NativeStateChanged { id, state } => self.native_changed(id, state, &mut out),
            Input::FrameObserved { id, frame } => self.frame_observed(id, frame, &mut out),
            Input::WindowSettled { id, by } => self.window_settled(id, by),
            Input::PointerReleased => self.pointer_released(&mut out),
            Input::MonitorsChanged(list) => self.monitors_changed(list, &mut out),
            Input::Sweep(infos) => self.sweep(infos, &mut out),
            Input::LockChanged(lock) => self.lock_changed(lock, &mut out),
            Input::Command(command) => self.run(command, &mut out)?,
            Input::ConfigLoaded(config) => self.config_loaded(config, &mut out),
        }
        if settle {
            self.settle_minimums(&mut out);
        }
        self.sync_frames(&mut out);
        Ok(self.finish(out))
    }

    fn finish(&mut self, out: Out) -> Vec<Effect> {
        if out.changed {
            self.revision = self.revision.next();
        }
        let mut effects = Vec::new();
        for (window, frame) in out.frames {
            effects.push(Effect::SetFrame { window, frame });
        }
        match out.focus {
            FocusRequest::None => {}
            FocusRequest::Focused => {
                if let Some(window) = self.focused_window() {
                    // A window that has the native focus already sends no new report.
                    self.echo = if self.native_focus == Some(window) {
                        Echo::Nothing
                    } else {
                        Echo::Request(window)
                    };
                    effects.push(Effect::Focus(window));
                }
            }
        }
        effects.extend(out.close.map(Effect::Close));
        effects.extend(out.exec.map(Effect::Exec));
        effects.extend(out.shortcuts.then_some(Effect::ToggleShortcuts));
        effects.extend(out.settings.then_some(Effect::OpenSettings));
        for kind in out.events {
            effects.push(Effect::Publish(Event {
                revision: self.revision,
                kind,
            }));
        }
        effects
    }

    fn gaps(&self) -> u32 {
        self.config.settings.gaps
    }

    fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.get(&id)
    }

    /// The index of the focused monitor.
    fn focused_index(&self) -> usize {
        self.monitors
            .iter()
            .position(|m| m.info.id == self.focused)
            .unwrap_or(0)
    }

    /// The workspace shown on the focused monitor.
    fn current(&self) -> WorkspaceId {
        self.monitors
            .get(self.focused_index())
            .map_or(WorkspaceId(1), |m| m.visible)
    }

    /// Whether a workspace is visible on some monitor.
    fn is_shown(&self, workspace: WorkspaceId) -> bool {
        self.monitors.iter().any(|m| m.visible == workspace)
    }

    /// The index of the monitor a workspace is laid out and parked on: its home when
    /// connected, else the primary one.
    fn host(&self, workspace: WorkspaceId) -> usize {
        let home = self.workspace(workspace).map(|ws| &ws.home);
        home.and_then(|home| self.connected(home))
            .unwrap_or_else(|| crate::monitor::primary(&self.monitors))
    }

    /// The index of a monitor, `None` when it is not connected.
    fn connected(&self, id: &MonitorId) -> Option<usize> {
        self.monitors.iter().position(|m| m.info.id == *id)
    }

    /// The monitor a workspace is laid out and parked on.
    fn host_info(&self, workspace: WorkspaceId) -> Option<&MonitorInfo> {
        self.monitors.get(self.host(workspace)).map(|m| &m.info)
    }

    /// The usable area a workspace is laid out in.
    fn area_of(&self, workspace: WorkspaceId) -> Rect {
        self.host_info(workspace)
            .map_or(Rect::new(0, 0, 0, 0), |info| info.usable)
    }

    /// A frame chosen on the display that hosts a workspace.
    fn placed_on_host(&self, workspace: WorkspaceId, frame: Rect) -> Placed {
        let display = self.host_info(workspace).map_or(frame, |info| info.frame);
        Placed { frame, display }
    }

    /// A frame chosen on the display it is on.
    fn placed_where_it_is(&self, frame: Rect) -> Placed {
        let index = crate::monitor::containing(&self.monitors, frame);
        let display = self.monitors.get(index).map_or(frame, |m| m.info.frame);
        Placed { frame, display }
    }

    /// Where a window floats on the monitor that hosts its workspace now.
    fn floating_frame(&self, window: &Window) -> Rect {
        self.host_info(window.workspace)
            .map_or(window.floating.frame, |host| window.floating.on(host))
    }

    /// Whether a frame report for a window comes from a place it was parked at. A
    /// window that was never parked by this world may still sit where an earlier run
    /// left it: for that one the places the monitors park at now decide.
    fn is_from_parking(&self, id: WindowId, frame: Rect) -> bool {
        let Some(window) = self.windows.get(&id) else {
            return false;
        };
        if window.parks.is_empty() {
            return self.is_parking_place(frame);
        }
        window.parks.contains(&(frame.x, frame.y))
    }

    /// Whether a frame sits where some monitor parks a window of its size now.
    fn is_parking_place(&self, frame: Rect) -> bool {
        let size = Size::new(frame.w, frame.h);
        (0..self.monitors.len()).any(|index| {
            crate::monitor::park_frame(&self.monitors, index, size)
                .is_some_and(|parked| (parked.x, parked.y) == (frame.x, frame.y))
        })
    }

    /// The ID of the workspace with this name.
    fn workspace_named(&self, name: &str) -> Option<WorkspaceId> {
        for workspace in self.workspaces.values() {
            if workspace.name == name {
                return Some(workspace.id);
            }
        }
        None
    }

    /// The ID of the workspace with this name, created when missing.
    fn ensure_workspace(&mut self, name: &str, out: &mut Out) -> WorkspaceId {
        if let Some(id) = self.workspace_named(name) {
            return id;
        }
        let id = WorkspaceId(self.next_workspace);
        self.next_workspace = self.next_workspace.saturating_add(1);
        let layout = self.config.settings.default_layout;
        let home = self.focused.clone();
        self.workspaces
            .insert(id, Workspace::new(id, name.to_owned(), layout, home));
        out.touch();
        id
    }

    /// Puts an arranged window into the lists of its workspace and focuses it there.
    fn attach(&mut self, id: WindowId) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let (screen, gaps) = (self.area_of(window.workspace), self.config.settings.gaps);
        let Some(workspace) = self.workspaces.get_mut(&window.workspace) else {
            return;
        };
        match window.state() {
            WindowState::Tiled => workspace.add_tiled(id, screen, gaps),
            WindowState::Floating => workspace.add_floating(id),
            WindowState::Fullscreen | WindowState::Minimized | WindowState::Ignored => return,
        }
        workspace.set_focus(Some(id));
        if let Some(window) = self.windows.get_mut(&id) {
            // Back in the layout: its frame is requested like any other.
            window.home = None;
        }
    }

    /// Takes the model's focus as the native one while the system has not reported any.
    /// Called before the model takes a window off screen, so that a later report about
    /// that window is known to be old news.
    fn assume_native_focus(&mut self) {
        if self.native_focus.is_none() {
            self.native_focus = self.focused_window();
        }
    }

    /// Reports the focus of a workspace after it changed: an event, and with `request`
    /// a `Focus` effect. Nothing happens for a workspace other than the focused one,
    /// hidden or shown on another monitor.
    fn focus_moved(&mut self, workspace: WorkspaceId, request: Request, out: &mut Out) {
        if workspace != self.current() {
            return;
        }
        let Some(window) = self.workspace(workspace).and_then(|ws| ws.focused) else {
            return;
        };
        match request {
            Request::Native => {}
            Request::Ours => out.focus = FocusRequest::Focused,
        }
        out.publish(EventKind::WindowFocused { window, workspace });
    }

    /// Makes a workspace visible on its host monitor and focuses that monitor. The
    /// workspace that had the focus becomes the previous one.
    fn show(&mut self, id: WorkspaceId, out: &mut Out) {
        if self.current() == id {
            return;
        }
        let Some(workspace) = self.workspace(id) else {
            return;
        };
        let name = workspace.name.clone();
        let host = self.host(id);
        self.previous = Some(self.current());
        if let Some(monitor) = self.monitors.get_mut(host) {
            monitor.visible = id;
            self.focused = monitor.info.id.clone();
        }
        if self.echo == Echo::Emptied {
            // The emptied workspace is no longer on screen.
            self.echo = Echo::Nothing;
        }
        out.publish(EventKind::WorkspaceChanged {
            workspace: id,
            name,
        });
    }
}

/// Whether an `apply` ends with a `Focus` effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum FocusRequest {
    #[default]
    None,
    /// Focus whichever window is focused once the input is fully applied.
    Focused,
}

/// What the next focus report answers. It is taken by the first report that follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Echo {
    /// Nothing in particular: the report is the user's doing.
    #[default]
    Nothing,
    /// The `Focus` effect for this window, which did not have the native focus.
    Request(WindowId),
    /// The focused window of the focused workspace went away and left it empty. The
    /// system focuses a window of its own choosing.
    Emptied,
}

/// Who moved the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Request {
    /// The system did; the model follows.
    Native,
    /// The model did; the platform must follow.
    Ours,
}

#[cfg(test)]
mod tests;
