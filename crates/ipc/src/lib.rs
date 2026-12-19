//! The wire protocol between the micwm daemon and its clients.
//!
//! A client connects to the Unix socket at [`socket_path_in`], in the directory
//! [`runtime_dir`] picks, writes one [`Request`] as a line of JSON, and reads one
//! [`Response`] line. After [`Request::Events`] the daemon keeps the connection open
//! and writes one [`Event`] per line.
//!
//! ```
//! use micwm_ipc::{Outcome, Reply, Request, Response, decode, encode};
//!
//! let line = encode(&Request::Command { text: "focus left".to_owned() })?;
//! assert_eq!(line, "{\"type\":\"command\",\"text\":\"focus left\"}\n");
//!
//! let response: Response = decode("{\"revision\":7,\"result\":{\"ok\":{\"type\":\"done\"}}}")?;
//! assert_eq!(response, Response { revision: 7, result: Outcome::Ok(Reply::Done) });
//! # Ok::<(), micwm_ipc::CodecError>(())
//! ```
//!
//! This crate knows nothing about `micwm-core`: IDs are plain numbers here, and the
//! daemon converts its model into the view types of this crate.

#![forbid(unsafe_code)]

mod codec;
mod event;
mod message;
mod socket;
#[cfg(test)]
mod tests;
mod update;
mod view;
pub use update::{Distribution, UpdateAction, UpdateOutcome, UpdateView};

pub use crate::codec::{
    CodecError, MAX_MESSAGE_BYTES, decode, encode, read_message, write_message,
};
pub use crate::event::{Event, EventKind};
pub use crate::message::{ErrorKind, ErrorReply, Listing, Outcome, Reply, Request, Response};
pub use crate::socket::{runtime_dir, socket_path_in};
pub use crate::view::{
    Frame, Layout, MonitorView, StatusView, WindowState, WindowView, WorkspaceView,
};
