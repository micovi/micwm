//! Turning `mlua` errors into [`ConfigError`]s.

use crate::MEMORY_LIMIT_MIB;
use crate::error::{ConfigError, ErrorKind};

/// The name the config chunk has inside Lua. Lua shortens long chunk names in its
/// messages, so the real name is put back by [`from_lua`] instead.
pub(crate) const LUA_CHUNK_NAME: &str = "=init.lua";

/// What Lua puts in front of a message that has a position.
const POSITION_PREFIX: &str = "init.lua:";

/// What `mlua` puts between a runtime error message and its stack traceback.
const TRACEBACK_HEADER: &str = "\nstack traceback:\n";

/// Converts an error of a load of the chunk called `chunk`.
pub(crate) fn from_lua(chunk: &str, error: &mlua::Error) -> ConfigError {
    if let Some(error) = error.downcast_ref::<ConfigError>() {
        return error.clone();
    }
    let (line, kind) = match root_cause(error) {
        mlua::Error::SyntaxError { message, .. } => {
            let (line, message) = split_position(message);
            (line, ErrorKind::Syntax(message.to_owned()))
        }
        mlua::Error::RuntimeError(message) => {
            let (message, traceback) = split_traceback(message);
            let (line, message) = split_position(message);
            let line = line.or_else(|| traceback_line(traceback));
            (line, ErrorKind::Runtime(message.to_owned()))
        }
        mlua::Error::MemoryError(_) => {
            let limit_mib = MEMORY_LIMIT_MIB;
            (None, ErrorKind::MemoryLimit { limit_mib })
        }
        // `mlua::Error` is non-exhaustive; every other variant is reported as it prints.
        other => (None, ErrorKind::Runtime(other.to_string())),
    };
    ConfigError {
        chunk: chunk.to_owned(),
        line,
        kind,
    }
}

/// The error under the layers `mlua` adds when an error crosses a Rust function.
fn root_cause(error: &mlua::Error) -> &mlua::Error {
    let mut root = error;
    loop {
        if let mlua::Error::CallbackError { cause, .. } = root {
            root = cause;
        } else if let mlua::Error::WithContext { cause, .. } = root {
            root = cause;
        } else {
            return root;
        }
    }
}

/// Splits `init.lua:<line>: <message>` into the line and the message.
fn split_position(message: &str) -> (Option<u32>, &str) {
    let Some(rest) = message.strip_prefix(POSITION_PREFIX) else {
        return (None, message);
    };
    let Some((digits, text)) = rest.split_once(": ") else {
        return (None, message);
    };
    let Ok(line) = digits.parse() else {
        return (None, message);
    };
    (Some(line), text)
}

/// Splits a runtime error into its message and the stack traceback `mlua` appends.
fn split_traceback(message: &str) -> (&str, &str) {
    message
        .rsplit_once(TRACEBACK_HEADER)
        .unwrap_or((message, ""))
}

/// The line of the innermost frame of the config chunk in a traceback. It locates
/// errors raised by library functions, whose messages have no position.
fn traceback_line(traceback: &str) -> Option<u32> {
    for frame in traceback.lines() {
        let Some(rest) = frame.trim_start().strip_prefix(POSITION_PREFIX) else {
            continue;
        };
        let Some((digits, _)) = rest.split_once(':') else {
            continue;
        };
        if let Ok(line) = digits.parse() {
            return Some(line);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{split_position, split_traceback, traceback_line};

    #[test]
    fn traceback_is_split_off() {
        let traceback = "\t[C]: in function 'error'\n\tinit.lua:3: in main chunk";
        let message = format!("boom\nmore\nstack traceback:\n{traceback}");
        assert_eq!(split_traceback(&message), ("boom\nmore", traceback));
        assert_eq!(split_traceback("boom"), ("boom", ""));
    }

    #[test]
    fn traceback_gives_the_innermost_config_line() {
        let traceback = "\t[C]: in ?\n\tinit.lua:7: in function <init.lua:6>\n\tinit.lua:9: in x";
        assert_eq!(traceback_line(traceback), Some(7));
        assert_eq!(traceback_line("\t[C]: in ?\n\tinit.lua:x: in y"), None);
        assert_eq!(traceback_line(""), None);
    }

    #[test]
    fn position_is_split_off() {
        assert_eq!(split_position("init.lua:12: boom"), (Some(12), "boom"));
        assert_eq!(split_position("init.lua:3: a: b"), (Some(3), "a: b"));
    }

    #[test]
    fn message_without_a_position_is_kept() {
        for message in [
            "boom",
            "init.lua:x: boom",
            "init.lua:12 boom",
            "other.lua:1: x",
        ] {
            assert_eq!(split_position(message), (None, message));
        }
    }
}
