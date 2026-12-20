//! Tests of the crate, by topic.

mod defaults;
mod errors;
mod example;
mod sandbox;
mod settings;

use micwm_core::Config;

use crate::{ConfigError, ErrorKind, load_str};

/// The chunk name used by the tests.
const CHUNK: &str = "test.lua";

#[test]
fn background_check_policy() {
    use micwm_core::UpdateCheck;
    for (name, policy) in [
        ("daily", UpdateCheck::Daily),
        ("manual", UpdateCheck::Manual),
    ] {
        let config = ok(&format!(
            "require('micwm').set {{ update_check = '{name}' }}"
        ));
        assert_eq!(config.settings.update_check, policy);
    }
    assert_eq!(ok("").settings.update_check, UpdateCheck::Daily);
    for value in ["true", "'hourly'"] {
        let error = err_m(&format!("m.set {{ update_check = {value} }}"));
        assert!(error.to_string().contains("update_check"));
    }
}

#[test]
fn focus_border_accepts() {
    use micwm_core::{BorderColor, BorderStyle};
    let border = |source: &str| {
        ok(&format!("require('micwm').set {{ border = {source} }}"))
            .settings
            .border
    };
    assert_eq!(ok("").settings.border, None);
    assert_eq!(border("false"), None);
    assert_eq!(border("true"), Some(BorderStyle::default()));
    assert_eq!(border("{}"), Some(BorderStyle::default()));
    assert_eq!(
        border("{ width = 1, radius = 0, color = '#FF8800' }"),
        Some(BorderStyle {
            width: 1,
            radius: 0,
            color: BorderColor::Rgb {
                red: 255,
                green: 136,
                blue: 0
            },
        })
    );
    assert_eq!(
        border("{ width = 20, radius = 40, color = 'accent' }"),
        Some(BorderStyle {
            width: 20,
            radius: 40,
            color: BorderColor::Accent
        })
    );
}

#[test]
fn focus_border_rejects() {
    let cases = [
        ("'yes'", "`border` in `set`", "a boolean or a table"),
        ("{ width = 0 }", "`width` in `border`", "1"),
        ("{ width = 21 }", "`width` in `border`", "21"),
        ("{ width = 2.5 }", "`width` in `border`", "whole number"),
        ("{ radius = -1 }", "`radius` in `border`", "-1"),
        ("{ radius = 41 }", "`radius` in `border`", "41"),
        ("{ color = 'red' }", "`color` in `border`", "red"),
        ("{ color = '#12345' }", "`color` in `border`", "#12345"),
        ("{ color = '#12345g' }", "`color` in `border`", "#12345g"),
        ("{ color = 3 }", "`color` in `border`", "string"),
        ("{ colour = 'accent' }", "colour", "color"),
    ];
    for (value, what, detail) in cases {
        let message = err_m(&format!("m.set {{ border = {value} }}")).to_string();
        assert!(message.contains(what), "{value}: {message}");
        assert!(message.contains(detail), "{value}: {message}");
    }
}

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
