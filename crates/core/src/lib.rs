//! The model of micwm: types, key chords, targets, the command parser, and layout engines.

#![forbid(unsafe_code)]

pub mod command;
pub mod config;
pub mod error;
pub mod geometry;
pub mod ids;
pub mod key;
pub mod layout;
pub mod target;
#[cfg(test)]
mod testing;
pub mod window;
