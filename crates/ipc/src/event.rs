//! Events streamed to clients after [`Request::Events`](crate::Request::Events).

use serde::{Deserialize, Serialize};

use crate::view::Layout;

/// A change in the daemon. In JSON the fields of the kind sit next to `revision`:
/// `{"revision":3,"event":"window_focused","window":43,"workspace":2}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// The revision after the change.
    pub revision: u64,
    /// What changed.
    #[serde(flatten)]
    pub kind: EventKind,
}

/// The kinds of [`Event`], told apart by the `event` field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EventKind {
    /// A window joined a workspace.
    WindowAdded {
        /// The window ID.
        window: u32,
        /// The workspace ID.
        workspace: u32,
    },
    /// A window is gone.
    WindowRemoved {
        /// The window ID.
        window: u32,
        /// The ID of the workspace it was on.
        workspace: u32,
    },
    /// The focused window changed.
    WindowFocused {
        /// The window ID.
        window: u32,
        /// The workspace ID.
        workspace: u32,
    },
    /// Another workspace became visible.
    WorkspaceChanged {
        /// The ID of the workspace now visible.
        workspace: u32,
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
        /// The workspace ID.
        workspace: u32,
        /// Its new layout.
        layout: Layout,
    },
    /// Monitors were connected, disconnected, or changed shape. `ls` has the new
    /// list.
    MonitorsChanged,
}
