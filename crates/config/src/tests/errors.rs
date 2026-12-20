//! Each kind of error, with its line.

use std::io;

use micwm_core::ParseError;

use super::{CHUNK, assert_error, err, err_m};
use crate::{ErrorKind, load};

#[test]
fn syntax_error_has_the_line() {
    let error = err("local m = require('micwm')\n\nm.bind('alt-h' 'zoom')\n");
    assert_eq!(error.chunk, CHUNK);
    assert_eq!(error.line, Some(3));
    let ErrorKind::Syntax(message) = &error.kind else {
        panic!("not a syntax error: {error}");
    };
    assert!(message.contains("expected near"), "{message}");
    assert!(!message.contains("init.lua"), "{message}");
    assert!(error.to_string().starts_with("test.lua:3: syntax error: "));
}

#[test]
fn runtime_error_has_the_line() {
    let error = err("local x = 1\nlocal y = x.z.w\n");
    assert_eq!(error.line, Some(2));
    let ErrorKind::Runtime(message) = &error.kind else {
        panic!("not a runtime error: {error}");
    };
    assert_eq!(message, "attempt to index a number value (local 'x')");
}

#[test]
fn error_raised_by_a_library_function_has_the_line() {
    let error = err("local s = 'x'\n\nlocal t = s:rep({})");
    assert_eq!(error.line, Some(3));
    let ErrorKind::Runtime(message) = &error.kind else {
        panic!("not a runtime error: {error}");
    };
    assert!(message.starts_with("bad argument #1 to 'rep'"), "{message}");
    assert!(!message.contains("traceback"), "{message}");
}

#[test]
fn error_call_is_a_runtime_error() {
    let error = err("\n\nerror('nope')");
    assert_error(&error, Some(3), &ErrorKind::Runtime("nope".to_owned()));
    assert_eq!(error.to_string(), "test.lua:3: nope");
    let error = err("error('no position', 0)");
    assert_error(
        &error,
        Some(1),
        &ErrorKind::Runtime("no position".to_owned()),
    );
}

#[test]
fn error_call_with_a_table_is_a_runtime_error() {
    let error = err("\nerror({ code = 1 })");
    let ErrorKind::Runtime(message) = &error.kind else {
        panic!("not a runtime error: {error}");
    };
    assert!(message.starts_with("table: "), "{message}");
    assert_eq!(error.line, Some(2));
}

#[test]
fn runtime_error_inside_a_mode_callback_has_the_line() {
    let error = err_m("m.mode('resize', function()\n  error('inside')\nend)");
    assert_error(&error, Some(3), &ErrorKind::Runtime("inside".to_owned()));
}

#[test]
fn unknown_command_text() {
    let error = err_m("m.bind('alt-h', 'focus left')\nm.bind('alt-j', 'fcous down')");
    let kind = ErrorKind::InvalidCommand {
        command: "fcous down".to_owned(),
        error: ParseError::UnknownCommand("fcous".to_owned()),
    };
    assert_error(&error, Some(3), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:3: invalid command `fcous down`: unknown command `fcous`"
    );
}

#[test]
fn command_with_a_bad_argument() {
    let error = err_m("m.bind('alt-h', 'resize left 0')");
    let kind = ErrorKind::InvalidCommand {
        command: "resize left 0".to_owned(),
        error: ParseError::InvalidPercent("0".to_owned()),
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn bad_key_chord() {
    let error = err_m("m.bind('hyper-h', 'zoom')");
    let kind = ErrorKind::InvalidKey(ParseError::InvalidKeyChord("hyper-h".to_owned()));
    assert_error(&error, Some(2), &kind);
    assert_eq!(error.to_string(), "test.lua:2: invalid key chord `hyper-h`");
}

#[test]
fn bad_key_chord_inside_a_helper_function_points_at_the_bind_call() {
    let error = err_m("local function b(k)\n  m.bind(k, 'zoom')\nend\nb('alt-h')\nb('nope')");
    assert_eq!(error.line, Some(3));
}

#[test]
fn bind_arguments_must_be_strings() {
    let error = err_m("m.bind(1, 'zoom')");
    let kind = ErrorKind::WrongType {
        what: "argument 1 of `bind` (the key)".to_owned(),
        expected: "a string",
        found: "integer",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.bind('alt-h')");
    let kind = ErrorKind::WrongType {
        what: "argument 2 of `bind` (the command)".to_owned(),
        expected: "a string",
        found: "nil",
    };
    assert_error(&error, Some(2), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:2: argument 2 of `bind` (the command) must be a string, got nil"
    );
}

#[test]
fn unknown_set_field() {
    let error = err_m("\nm.set { gap = 8 }");
    let kind = ErrorKind::UnknownField {
        function: "set",
        field: "gap".to_owned(),
        expected: &["gaps", "default_layout", "update_check", "border", "hud"],
    };
    assert_error(&error, Some(3), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:3: unknown field `gap` in `set` (fields: gaps, default_layout, update_check, border, hud)"
    );
}

#[test]
fn positional_set_value_is_an_unknown_field() {
    let error = err_m("m.set { 8 }");
    let kind = ErrorKind::UnknownField {
        function: "set",
        field: "1".to_owned(),
        expected: &["gaps", "default_layout", "update_check", "border", "hud"],
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn set_wrong_types() {
    let error = err_m("m.set { gaps = '8' }");
    let kind = ErrorKind::WrongType {
        what: "`gaps` in `set`".to_owned(),
        expected: "a whole number",
        found: "string",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.set { gaps = 8.5 }");
    let kind = ErrorKind::WrongType {
        what: "`gaps` in `set`".to_owned(),
        expected: "a whole number",
        found: "float",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.set { default_layout = true }");
    let kind = ErrorKind::WrongType {
        what: "`default_layout` in `set`".to_owned(),
        expected: "a string",
        found: "boolean",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.set { hud = 'no' }");
    let kind = ErrorKind::WrongType {
        what: "`hud` in `set`".to_owned(),
        expected: "a boolean",
        found: "string",
    };
    assert_error(&error, Some(2), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:2: `hud` in `set` must be a boolean, got string"
    );
    let error = err_m("m.set(8)");
    let kind = ErrorKind::WrongType {
        what: "the argument of `set`".to_owned(),
        expected: "a table",
        found: "integer",
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn set_invalid_values() {
    for gaps in ["-1", "4294967296"] {
        let error = err_m(&format!("m.set {{ gaps = {gaps} }}"));
        let kind = ErrorKind::InvalidValue {
            what: "`gaps` in `set`".to_owned(),
            value: gaps.to_owned(),
            expected: "a whole number from 0 to 4294967295",
        };
        assert_error(&error, Some(2), &kind);
    }
    let error = err_m("m.set { default_layout = 'grid' }");
    let kind = ErrorKind::InvalidValue {
        what: "`default_layout` in `set`".to_owned(),
        value: "grid".to_owned(),
        expected: "\"bsp\" or \"niri\"",
    };
    assert_error(&error, Some(2), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:2: `default_layout` in `set` is `grid`, expected \"bsp\" or \"niri\""
    );
}

#[test]
fn bad_rule_fields() {
    let error = err_m("m.rule { app = 'a.b', floating = true }");
    let kind = ErrorKind::UnknownField {
        function: "rule",
        field: "floating".to_owned(),
        expected: &["app", "float", "workspace"],
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.rule { app = 'a.b', float = 'yes' }");
    let kind = ErrorKind::WrongType {
        what: "`float` in `rule`".to_owned(),
        expected: "a boolean",
        found: "string",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.rule { app = 'a.b', workspace = 2 }");
    let kind = ErrorKind::WrongType {
        what: "`workspace` in `rule`".to_owned(),
        expected: "a string",
        found: "integer",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.rule { app = {} }");
    let kind = ErrorKind::WrongType {
        what: "`app` in `rule`".to_owned(),
        expected: "a string",
        found: "table",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.rule('a.b')");
    let kind = ErrorKind::WrongType {
        what: "the argument of `rule`".to_owned(),
        expected: "a table",
        found: "string",
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn rule_needs_an_app() {
    let error = err_m("m.rule { float = true }");
    let kind = ErrorKind::MissingField {
        function: "rule",
        field: "app",
    };
    assert_error(&error, Some(2), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:2: `rule` needs the field `app`"
    );
    let error = err_m("m.rule { app = '' }");
    let kind = ErrorKind::InvalidValue {
        what: "`app` in `rule`".to_owned(),
        value: String::new(),
        expected: "a bundle ID",
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn rule_workspace_must_be_a_name() {
    let error = err_m("m.rule { app = 'a.b', workspace = 'two words' }");
    let kind = ErrorKind::InvalidValue {
        what: "`workspace` in `rule`".to_owned(),
        value: "two words".to_owned(),
        expected: "a workspace name (one word without `:`, not `focused`, no leading `#`)",
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn duplicate_binding_in_one_mode() {
    let error = err_m("m.bind('alt-shift-h', 'zoom')\n\nm.bind('shift-alt-h', 'float')");
    let kind = ErrorKind::DuplicateBinding {
        mode: "default".to_owned(),
        key: "alt-shift-h".to_owned(),
        first_line: Some(2),
    };
    assert_error(&error, Some(4), &kind);
    assert_eq!(
        error.to_string(),
        "test.lua:4: key `alt-shift-h` is already bound in mode `default` \
         (first bound on line 2)"
    );
    let error = err_m(
        "m.mode('r', function() m.bind('h', 'zoom') end)\n\
         m.mode('r', function() m.bind('h', 'zoom') end)",
    );
    let kind = ErrorKind::DuplicateBinding {
        mode: "r".to_owned(),
        key: "h".to_owned(),
        first_line: Some(2),
    };
    assert_error(&error, Some(3), &kind);
}

#[test]
fn mode_command_pointing_at_a_missing_mode() {
    let error =
        err_m("m.bind('alt-h', 'zoom')\nm.bind('alt-r', 'mode resize')\nm.bind('a', 'float')");
    assert_error(
        &error,
        Some(3),
        &ErrorKind::UnknownMode("resize".to_owned()),
    );
    assert_eq!(
        error.to_string(),
        "test.lua:3: `mode resize` refers to a mode that the config does not define"
    );
}

#[test]
fn mode_arguments() {
    let error = err_m("m.mode(1, function() end)");
    let kind = ErrorKind::WrongType {
        what: "argument 1 of `mode` (the name)".to_owned(),
        expected: "a string",
        found: "integer",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.mode('resize', 'h')");
    let kind = ErrorKind::WrongType {
        what: "argument 2 of `mode` (the callback)".to_owned(),
        expected: "a function",
        found: "string",
    };
    assert_error(&error, Some(2), &kind);
    let error = err_m("m.mode('a:b', function() end)");
    let kind = ErrorKind::InvalidValue {
        what: "argument 1 of `mode` (the name)".to_owned(),
        value: "a:b".to_owned(),
        expected: "a mode name (one word without `:`, not `focused`, no leading `#`)",
    };
    assert_error(&error, Some(2), &kind);
}

#[test]
fn nested_mode_is_an_error() {
    let error = err_m("m.mode('a', function()\n  m.mode('b', function() end)\nend)");
    assert_error(&error, Some(3), &ErrorKind::NestedMode);
}

#[test]
fn a_failed_mode_callback_does_not_leave_the_mode_active() {
    let config = super::ok(
        "local m = require('micwm')\n\
         pcall(m.mode, 'a', function() error('x') end)\n\
         m.bind('alt-h', 'zoom')",
    );
    assert_eq!(config.bindings["default"].len(), 1);
    assert!(config.bindings["a"].is_empty());
}

#[test]
fn missing_file_is_a_read_error() {
    let path = std::env::temp_dir().join("micwm-config-test-missing/init.lua");
    let error = load(&path).unwrap_err();
    assert!(error.is_not_found());
    assert_eq!(error.chunk, path.display().to_string());
    assert_eq!(error.line, None);
    let ErrorKind::Read { kind, .. } = &error.kind else {
        panic!("not a read error: {error}");
    };
    assert_eq!(*kind, io::ErrorKind::NotFound);
    let prefix = format!("{}: cannot read the file: ", path.display());
    assert!(error.to_string().starts_with(&prefix), "{error}");
    assert!(!err("error('x')").is_not_found());
}

#[test]
fn load_reads_a_file_and_names_it_in_errors() {
    let dir = std::env::temp_dir().join(format!("micwm-config-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("init.lua");
    std::fs::write(&path, "require('micwm').bind('alt-h', 'zoom')").unwrap();
    let config = load(&path).unwrap();
    assert_eq!(config.bindings["default"].len(), 1);
    std::fs::write(&path, "\nrequire('micwm').bind('alt-h', 'zom')").unwrap();
    let error = load(&path).unwrap_err();
    assert_eq!(error.chunk, path.display().to_string());
    assert_eq!(error.line, Some(2));
    std::fs::write(&path, [0xff, 0xfe]).unwrap();
    let error = load(&path).unwrap_err();
    let ErrorKind::Read { kind, .. } = &error.kind else {
        panic!("not a read error: {error}");
    };
    assert_eq!(*kind, io::ErrorKind::InvalidData);
    std::fs::remove_dir_all(&dir).unwrap();
}
