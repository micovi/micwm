//! The error type of config loading.

use std::io;

use micwm_core::ParseError;

/// Why a config could not be loaded, and where.
///
/// Prints as `<chunk>:<line>: <message>`, or `<chunk>: <message>` without a line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{chunk}{}: {kind}", line_suffix(*.line))]
pub struct ConfigError {
    /// The file path or chunk name the config was loaded from.
    pub chunk: String,
    /// The Lua line the error belongs to, counted from 1, when known.
    pub line: Option<u32>,
    /// What went wrong.
    pub kind: ErrorKind,
}

impl ConfigError {
    /// Whether the config file does not exist.
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        if let ErrorKind::Read { kind, .. } = &self.kind {
            *kind == io::ErrorKind::NotFound
        } else {
            false
        }
    }
}

fn line_suffix(line: Option<u32>) -> String {
    let Some(line) = line else {
        return String::new();
    };
    format!(":{line}")
}

fn first_line_note(line: Option<u32>) -> String {
    let Some(line) = line else {
        return String::new();
    };
    format!(" (first bound on line {line})")
}

/// What went wrong while loading a config.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorKind {
    /// The file could not be read.
    #[error("cannot read the file: {message}")]
    Read {
        /// The kind of I/O error.
        kind: io::ErrorKind,
        /// The message of the I/O error.
        message: String,
    },
    /// Lua could not parse the source.
    #[error("syntax error: {0}")]
    Syntax(String),
    /// Lua raised an error while running the config.
    #[error("{0}")]
    Runtime(String),
    /// The first argument of `bind` is not a key chord.
    #[error("{0}")]
    InvalidKey(ParseError),
    /// The second argument of `bind` is not a command.
    #[error("invalid command `{command}`: {error}")]
    InvalidCommand {
        /// The command text as written.
        command: String,
        /// Why it does not parse.
        error: ParseError,
    },
    /// A table passed to `set` or `rule` has a field that does not exist.
    #[error("unknown field `{field}` in `{function}` (fields: {})", .expected.join(", "))]
    UnknownField {
        /// `set` or `rule`.
        function: &'static str,
        /// The field as written.
        field: String,
        /// The fields the function accepts.
        expected: &'static [&'static str],
    },
    /// A required field is absent.
    #[error("`{function}` needs the field `{field}`")]
    MissingField {
        /// The function that was called.
        function: &'static str,
        /// The field it needs.
        field: &'static str,
    },
    /// A value has the wrong Lua type.
    #[error("{what} must be {expected}, got {found}")]
    WrongType {
        /// The argument or field, in words.
        what: String,
        /// The type that is accepted, in words.
        expected: &'static str,
        /// The Lua type that was given.
        found: &'static str,
    },
    /// A value has the right type and is not acceptable.
    #[error("{what} is `{value}`, expected {expected}")]
    InvalidValue {
        /// The argument or field, in words.
        what: String,
        /// The value as text.
        value: String,
        /// What is accepted, in words.
        expected: &'static str,
    },
    /// A key is bound twice in one mode.
    #[error("key `{key}` is already bound in mode `{mode}`{}", first_line_note(*.first_line))]
    DuplicateBinding {
        /// The mode of both bindings.
        mode: String,
        /// The key chord in canonical form.
        key: String,
        /// The line of the earlier binding, when known.
        first_line: Option<u32>,
    },
    /// A `mode <name>` command names a mode the config does not define.
    #[error("`mode {0}` refers to a mode that the config does not define")]
    UnknownMode(String),
    /// `mode` was called inside the callback of another `mode` call.
    #[error("`mode` cannot be called inside a `mode` callback")]
    NestedMode,
    /// The config ran for too long.
    #[error("the config ran for more than {limit} Lua instructions; is there an endless loop?")]
    InstructionLimit {
        /// The number of instructions allowed.
        limit: u64,
    },
    /// The config used too much memory.
    #[error("the config used more than {limit_mib} MiB of memory")]
    MemoryLimit {
        /// The number of mebibytes allowed.
        limit_mib: usize,
    },
}
