//! The micwm daemon and its command line client.

#![deny(unsafe_code)]

pub mod daemon;
mod log;
pub mod queue;
pub mod seams;
pub mod signals;
pub mod state_file;
mod sys;
#[cfg(test)]
mod testing;
pub mod whoami;
