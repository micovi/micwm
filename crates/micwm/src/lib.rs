//! The micwm daemon and its command line client.
//!
//! Module map: [`daemon`] owns the model, [`server`] puts it behind the Unix socket,
//! [`cli`] is the client, and [`seams`] with [`wiring`] is where the window system, the
//! config loader, and the hotkeys are plugged in.

#![deny(unsafe_code)]

pub mod cli;
pub mod daemon;
mod log;
pub mod queue;
pub mod seams;
pub mod server;
pub mod signals;
pub mod state_file;
mod sys;
#[cfg(test)]
mod testing;
pub mod whoami;
pub mod wiring;
