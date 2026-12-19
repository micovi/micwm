//! The single owner of state. A pure state machine: input in, effects out.

mod apply;
mod command;
mod focus;
mod park;
mod query;
mod restore;
mod workspace;

use std::collections::BTreeMap;

pub use self::query::{WindowView, WorkspaceView};
use self::workspace::Workspace;
use crate::config::{Config, DEFAULT_MODE};
use crate::error::Error;
use crate::event::{Effect, Event, EventKind, Input, LockState};
use crate::geometry::{Rect, Size};
use crate::ids::{Revision, WindowId, WorkspaceId};
use crate::window::{NativeState, WindowInfo, WindowKind, WindowState};

/// The name of the workspace that exists at start.
pub const FIRST_WORKSPACE: &str = "1";

/// The one monitor of v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    /// The usable area, in screen points.
    pub screen: Rect,
    /// The workspace shown on it. This is also the focused workspace.
    pub visible: WorkspaceId,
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
    /// `None` after the window was out of the layout: its real frame is unknown.
    requested: Option<Rect>,
    /// Where the window sits on screen while it floats.
    floating_frame: Rect,
    /// The on-screen frame of a window that left the layout (minimized, or its app
    /// hidden) while it was parked. It still sits at the parking corner and must be
    /// put back at quit like every parked window.
    home: Option<Rect>,
    /// The smallest size the layout gives the window, learned from frames it refused
    /// to shrink to. Zero on an axis without a known minimum.
    minimum: Size,
    /// The latest minimum learned. A larger one takes effect at once; a smaller one
    /// only at the next input that is not a frame report, so that frame reports alone
    /// can never lead back and forth between two layouts.
    learned: Size,
    /// The frames written before the last one, oldest first, at most
    /// [`EARLIER_REQUESTS`]. A report of one of them is a late answer to an old
    /// request, not a refusal of the current one.
    earlier: Vec<Rect>,
}

/// How many earlier frame requests a window remembers.
const EARLIER_REQUESTS: usize = 4;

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

/// The model: one monitor, its workspaces, and every known window.
///
/// A world changes only through [`World::apply`]. See the crate docs for the rules.
#[derive(Debug)]
pub struct World {
    config: Config,
    monitor: Monitor,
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
    /// The workspace that was visible before the current one, for `workspace back`.
    previous: Option<WorkspaceId>,
}

impl World {
    /// Builds a world with one empty workspace named [`FIRST_WORKSPACE`], visible on a
    /// monitor whose usable area is `screen`.
    #[must_use]
    pub fn new(config: Config, screen: Rect) -> Self {
        let first = WorkspaceId(1);
        let workspace = Workspace::new(
            first,
            FIRST_WORKSPACE.to_owned(),
            config.settings.default_layout,
        );
        Self {
            config,
            monitor: Monitor {
                screen,
                visible: first,
            },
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
        // Minimums that went down take effect with anything but a frame report.
        let settle = match &input {
            Input::FrameObserved { .. } => false,
            Input::WindowAppeared(_)
            | Input::WindowGone(_)
            | Input::WindowFocused(_)
            | Input::NativeStateChanged { .. }
            | Input::ScreenChanged(_)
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
            Input::ScreenChanged(screen) => self.screen_changed(screen, &mut out),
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
        self.workspaces
            .insert(id, Workspace::new(id, name.to_owned(), layout));
        out.touch();
        id
    }

    /// Puts an arranged window into the lists of its workspace and focuses it there.
    fn attach(&mut self, id: WindowId) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let (screen, gaps) = (self.monitor.screen, self.config.settings.gaps);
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
    /// a `Focus` effect. Nothing happens for a workspace that is not visible.
    fn focus_moved(&mut self, workspace: WorkspaceId, request: Request, out: &mut Out) {
        if workspace != self.monitor.visible {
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

    /// Makes a workspace visible.
    fn show(&mut self, id: WorkspaceId, out: &mut Out) {
        if self.monitor.visible == id {
            return;
        }
        let Some(workspace) = self.workspace(id) else {
            return;
        };
        let name = workspace.name.clone();
        self.previous = Some(self.monitor.visible);
        self.monitor.visible = id;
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
    /// The focused window of the visible workspace went away and left it empty. The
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
