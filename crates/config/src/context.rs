//! What the `micwm` Lua functions write to while a config runs.

use std::cell::RefCell;
use std::collections::BTreeMap;

use micwm_core::{Config, KeyChord};
use mlua::Lua;
use mlua::debug::Debug;

use crate::error::{ConfigError, ErrorKind};
use crate::locked::{Loaded, Locked};

/// The config under construction.
#[derive(Default)]
pub(crate) struct Builder {
    /// What has been declared so far.
    pub(crate) config: Config,
    /// The mode whose callback is running.
    pub(crate) mode: Option<String>,
    /// The line of every binding, by mode and chord.
    pub(crate) binding_lines: BTreeMap<(String, KeyChord), Option<u32>>,
    /// The mode named by every `mode <name>` command, with the line of its binding.
    pub(crate) mode_targets: Vec<(String, Option<u32>)>,
    /// What the config set by itself so far.
    pub(crate) locked: Locked,
}

/// Shared by the Lua functions of one load.
pub(crate) struct Context {
    chunk: String,
    pub(crate) builder: RefCell<Builder>,
}

impl Context {
    /// A load that starts from `base`.
    pub(crate) fn new(chunk: &str, base: Config) -> Self {
        let builder = Builder {
            config: base,
            ..Builder::default()
        };
        Self {
            chunk: chunk.to_owned(),
            builder: RefCell::new(builder),
        }
    }

    /// An error at the line of the Lua code that called the running Rust function.
    pub(crate) fn error(&self, lua: &Lua, kind: ErrorKind) -> mlua::Error {
        self.error_at(caller_line(lua), kind)
    }

    /// An error at `line`, as a Lua error that [`crate::convert`] turns back.
    pub(crate) fn error_at(&self, line: Option<u32>, kind: ErrorKind) -> mlua::Error {
        mlua::Error::external(self.config_error(line, kind))
    }

    fn config_error(&self, line: Option<u32>, kind: ErrorKind) -> ConfigError {
        ConfigError {
            chunk: self.chunk.clone(),
            line,
            kind,
        }
    }

    /// Ends the load: checks what can only be known at the end of the file and hands
    /// out the config with what the file locked.
    pub(crate) fn finish(&self) -> Result<Loaded, ConfigError> {
        let builder = self.builder.take();
        for (mode, line) in builder.mode_targets {
            if !builder.config.has_mode(&mode) {
                return Err(self.config_error(line, ErrorKind::UnknownMode(mode)));
            }
        }
        Ok(Loaded {
            config: builder.config,
            locked: builder.locked,
        })
    }
}

/// The line of the nearest Lua code on the call stack, skipping native functions such
/// as the running one and `pcall`.
pub(crate) fn caller_line(lua: &Lua) -> Option<u32> {
    let mut level = 1;
    loop {
        let line = lua.inspect_stack(level, current_line)?;
        if let Some(line) = line {
            return u32::try_from(line).ok();
        }
        level += 1;
    }
}

/// `Debug::current_line` as a function that accepts any lifetime of the frame.
fn current_line(frame: &Debug<'_>) -> Option<usize> {
    frame.current_line()
}
