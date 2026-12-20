//! Requests and responses.

use serde::{Deserialize, Serialize};

use crate::view::{MonitorView, StatusView, WindowView, WorkspaceView};

/// What a client asks of the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Start a release check or a user-requested installation.
    Update {
        action: crate::UpdateAction,
        #[serde(skip)]
        caller: Option<u32>,
    },
    /// Run a command given as text, for example `focus left`. Answered with
    /// [`Reply::Done`].
    Command {
        /// The command text.
        text: String,
    },
    /// List windows, workspaces, and monitors. Answered with [`Reply::Listing`].
    Ls,
    /// Describe one window or workspace. Answered with [`Reply::Window`] or
    /// [`Reply::Workspace`].
    Inspect {
        /// The target text, for example `focused` or `workspace:2`.
        target: String,
    },
    /// Find the window of a process or of its nearest ancestor that has one. Answered
    /// with [`Reply::Window`].
    Whoami {
        /// The process ID of the caller.
        pid: i32,
    },
    /// Subscribe to events. Answered with [`Reply::Done`], then one
    /// [`Event`](crate::Event) per line until the client disconnects.
    Events,
    /// Reconcile the model with the windows that exist. Answered with [`Reply::Done`].
    Sync,
    /// Load `init.lua` again. Answered with [`Reply::Done`], or an error of kind
    /// [`ErrorKind::Config`] when the file is invalid and the old config stays.
    Reload,
    /// Report the state of the daemon. Answered with [`Reply::Status`].
    Status,
    /// Put parked windows back on screen and quit. Answered with [`Reply::Done`].
    Stop,
}

/// The answer to one [`Request`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    /// The revision of the daemon's model after the request.
    pub revision: u64,
    /// What came of the request.
    pub result: Outcome,
}

impl Response {
    /// A successful response.
    #[must_use]
    pub const fn ok(revision: u64, reply: Reply) -> Self {
        Self {
            revision,
            result: Outcome::Ok(reply),
        }
    }

    /// A failed response.
    #[must_use]
    pub fn error(revision: u64, kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            revision,
            result: Outcome::Error(ErrorReply {
                kind,
                message: message.into(),
            }),
        }
    }

    /// The reply, or the error the daemon reported.
    ///
    /// # Errors
    ///
    /// The [`ErrorReply`] of a failed response.
    pub fn into_result(self) -> Result<Reply, ErrorReply> {
        match self.result {
            Outcome::Ok(reply) => Ok(reply),
            Outcome::Error(error) => Err(error),
        }
    }
}

/// Success or failure of a request. In JSON: `{"ok": …}` or `{"error": …}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The request succeeded.
    Ok(Reply),
    /// The request failed and changed nothing.
    Error(ErrorReply),
}

/// The payload of a successful response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    /// The caller can follow this operation across restart.
    UpdatePending { id: u64 },
    /// The terminal result of a successful operation.
    Update(crate::UpdateView),
    /// The request was carried out and has nothing to report.
    Done,
    /// Windows and workspaces.
    Listing(Listing),
    /// One window.
    Window(WindowView),
    /// One workspace.
    Workspace(WorkspaceView),
    /// The state of the daemon.
    Status(StatusView),
}

/// The answer to [`Request::Ls`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// Every window, ordered by ID.
    pub windows: Vec<WindowView>,
    /// Every workspace, in creation order.
    pub workspaces: Vec<WorkspaceView>,
    /// Every connected monitor, from left to right, then top to bottom.
    pub monitors: Vec<MonitorView>,
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
pub struct ErrorReply {
    /// The class of the failure, for scripts.
    pub kind: ErrorKind,
    /// The failure in words, for people.
    pub message: String,
}

/// The classes of failure a client can tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The request line is not a valid request.
    Protocol,
    /// The command or target text could not be parsed.
    Parse,
    /// The target matches nothing.
    UnknownTarget,
    /// The target matches more than one object.
    AmbiguousTarget,
    /// The mode does not exist.
    UnknownMode,
    /// The command does not apply to the current state, for example no focused window.
    InvalidState,
    /// The feature exists in the grammar and is not implemented.
    Unsupported,
    /// `init.lua` is invalid.
    Config,
    /// The window system refused or timed out.
    Platform,
    /// Anything else.
    Internal,
}
