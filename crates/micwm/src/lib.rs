//! The micwm daemon and its command line client.
//!
//! Module map: [`daemon`] owns the model, [`server`] puts it behind the Unix socket,
//! [`cli`] is the client, [`seams`] names what the daemon needs from outside, and
//! [`wiring`] provides it: the macOS backend, `init.lua`, and Carbon hotkeys.
//! [`dry_run`] is the window system of `server run --dry-run`.
//! `settings` builds the settings window's content and carries out its changes.

#![deny(unsafe_code)]

pub mod cli;
pub mod daemon;
pub mod dry_run;
mod exec;
pub mod finder;
pub mod hud;
pub mod layout_file;
mod log;
pub mod onboarding;
pub mod queue;
pub mod seams;
pub mod server;
pub mod service;
mod settings;
pub mod signals;
pub mod state_file;
mod sys;
mod telemetry;
#[cfg(test)]
mod testing;
mod update;
pub mod whoami;
pub mod wiring;
