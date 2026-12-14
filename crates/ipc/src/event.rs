//! Events streamed to clients after [`Request::Events`](crate::Request::Events).

use serde::{Deserialize, Serialize};

use crate::view::Layout;

/// A change in the daemon. Every event carries the revision after the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A window joined a workspace.
    WindowAdded {
        /// The revision after the change.
        revision: u64,
        /// The window ID.
        window: u32,
        /// The workspace ID.
        workspace: u32,
    },
    /// A window is gone.
    WindowRemoved {
        /// The revision after the change.
        revision: u64,
        /// The window ID.
        window: u32,
        /// The ID of the workspace it was on.
        workspace: u32,
    },
    /// The focused window changed.
    WindowFocused {
        /// The revision after the change.
        revision: u64,
        /// The window ID.
        window: u32,
        /// The workspace ID.
        workspace: u32,
    },
    /// Another workspace became visible.
    WorkspaceChanged {
        /// The revision after the change.
        revision: u64,
        /// The ID of the workspace now visible.
        workspace: u32,
        /// Its name.
        name: String,
    },
    /// The binding mode changed.
    ModeChanged {
        /// The revision after the change.
        revision: u64,
        /// The new mode.
        mode: String,
    },
    /// A workspace got another layout.
    LayoutChanged {
        /// The revision after the change.
        revision: u64,
        /// The workspace ID.
        workspace: u32,
        /// Its new layout.
        layout: Layout,
    },
}

impl Event {
    /// The revision after the change.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        match self {
            Self::WindowAdded { revision, .. }
            | Self::WindowRemoved { revision, .. }
            | Self::WindowFocused { revision, .. }
            | Self::WorkspaceChanged { revision, .. }
            | Self::ModeChanged { revision, .. }
            | Self::LayoutChanged { revision, .. } => *revision,
        }
    }
}
