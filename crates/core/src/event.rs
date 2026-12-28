//! What a [`World`](crate::World) takes in and what it gives back.

use crate::command::Command;
use crate::config::Config;
use crate::geometry::Rect;
use crate::ids::{Revision, WindowId, WorkspaceId};
use crate::layout::LayoutKind;
use crate::monitor::MonitorInfo;
use crate::window::{NativeState, WindowInfo};

/// Whether the screen is locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LockState {
    /// The session is in use.
    #[default]
    Unlocked,
    /// The lock screen is up. Nothing is removed from the model.
    Locked,
}

/// Why a new window counts as settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettledBy {
    /// It has been open long enough for its app to be done placing it.
    Time,
    /// The user moved or resized it with the mouse.
    User,
}

/// Something that happened. The only way to change a world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// A window exists. For a known window this updates its description, and an
    /// ignored window whose kind changed joins the layout.
    WindowAppeared(WindowInfo),
    /// A window is gone for certain. Dropped while locked.
    WindowGone(WindowId),
    /// The system moved focus to a window.
    WindowFocused(WindowId),
    /// A window entered or left native fullscreen or the Dock.
    NativeStateChanged {
        /// The window.
        id: WindowId,
        /// Its new native state.
        state: NativeState,
    },
    /// The real frame of a window, read back after a write or after the user or its app
    /// moved it.
    FrameObserved {
        /// The window.
        id: WindowId,
        /// Its frame on screen.
        frame: Rect,
    },
    /// A window that appeared a moment ago is settled: from now on a frame it reports is
    /// left alone. Sent once for each window that appeared outside a sweep, after its
    /// current frame when the reason is time, and before the frame the user gave it
    /// when the reason is the user.
    WindowSettled {
        /// The window.
        id: WindowId,
        /// Why it is settled.
        by: SettledBy,
    },
    /// The left mouse button was released somewhere: a drag, if there was one, is
    /// over. A window on screen that the user left with its center on another monitor
    /// joins the workspace shown there. Frame reports alone never do that, since the
    /// system also moves windows while displays change.
    PointerReleased,
    /// The connected monitors, all of them. Sent at start and whenever displays, the
    /// Dock, or the menu bar change. An empty list is dropped: macOS reports none for
    /// a moment while displays reconfigure.
    MonitorsChanged(Vec<MonitorInfo>),
    /// The full list of windows that exist. Known windows missing from the list are
    /// removed unless locked, so the list must still contain windows of apps that did
    /// not answer. Frames in the list are taken as real and corrected where needed.
    Sweep(Vec<WindowInfo>),
    /// The screen was locked or unlocked.
    LockChanged(LockState),
    /// A command from a key binding, the CLI, or the socket.
    Command(Command),
    /// A new configuration replaces the current one.
    ConfigLoaded(Config),
}

/// Something the daemon must do after an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Write the frame of a window.
    SetFrame {
        /// The window.
        window: WindowId,
        /// The frame to write.
        frame: Rect,
    },
    /// Raise a window and give it keyboard focus.
    Focus(WindowId),
    /// Ask a window to close. The model drops it when `WindowGone` arrives.
    Close(WindowId),
    /// Run a shell command line with `/bin/sh -c` without waiting for it.
    Exec(String),
    /// Show the key binding overlay, or hide it when it is shown.
    ToggleShortcuts,
    /// Open the settings window, or bring it to the front.
    OpenSettings,
    /// Send an event to subscribers.
    Publish(Event),
}

/// A change subscribers can follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The revision of the world after the change.
    pub revision: Revision,
    /// What changed.
    pub kind: EventKind,
}

/// The kinds of [`Event`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    /// A window joined a workspace.
    WindowAdded {
        /// The window.
        window: WindowId,
        /// Its workspace.
        workspace: WorkspaceId,
    },
    /// A window left the model.
    WindowRemoved {
        /// The window.
        window: WindowId,
        /// The workspace it was on.
        workspace: WorkspaceId,
    },
    /// The focused window changed.
    WindowFocused {
        /// The window.
        window: WindowId,
        /// Its workspace.
        workspace: WorkspaceId,
    },
    /// Another workspace became visible.
    WorkspaceChanged {
        /// The workspace now visible.
        workspace: WorkspaceId,
        /// Its name.
        name: String,
    },
    /// The binding mode changed.
    ModeChanged {
        /// The new mode.
        mode: String,
    },
    /// A workspace got another layout.
    LayoutChanged {
        /// The workspace.
        workspace: WorkspaceId,
        /// Its new layout.
        layout: LayoutKind,
    },
    /// Monitors were connected, disconnected, or changed shape.
    MonitorsChanged,
}
