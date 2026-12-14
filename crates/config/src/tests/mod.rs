//! Tests of the crate, by topic.

mod defaults;
mod errors;
mod example;
mod sandbox;

use micwm_core::Config;

use crate::{ConfigError, ErrorKind, load_str};

/// The chunk name used by the tests.
const CHUNK: &str = "test.lua";

/// Loads `source`, which must be valid.
fn ok(source: &str) -> Config {
    load_str(source, CHUNK).unwrap()
}

/// Loads `source`, which must be invalid.
fn err(source: &str) -> ConfigError {
    load_str(source, CHUNK).unwrap_err()
}

/// Loads `source` after a `local m = require("micwm")` line, so line 2 is the first
/// line of `source`.
fn err_m(source: &str) -> ConfigError {
    err(&format!("local m = require(\"micwm\")\n{source}"))
}

/// Asserts the kind and line of an error.
#[track_caller]
fn assert_error(error: &ConfigError, line: Option<u32>, kind: &ErrorKind) {
    assert_eq!(error.chunk, CHUNK);
    assert_eq!(&error.kind, kind);
    assert_eq!(error.line, line, "line of `{error}`");
}
