//! `init.lua` loading for micwm.
//!
//! [`load`] and [`load_str`] evaluate a Lua 5.4 config once and return a plain
//! [`Config`]. Nothing from Lua is kept afterwards: the daemon never calls into Lua
//! while running.
//!
//! # The `micwm` module
//!
//! ```lua
//! local m = require("micwm")
//!
//! m.set { gaps = 8, default_layout = "bsp" }
//! m.bind("alt-h", "focus left")
//! m.mode("resize", function()
//!   m.bind("h", "resize left 5")
//!   m.bind("escape", "mode default")
//! end)
//! m.rule { app = "com.apple.finder", float = true }
//! ```
//!
//! | Function | Meaning |
//! |---|---|
//! | `set { gaps, default_layout, update_check, border, hud }` | Changes settings. `gaps` is a whole number from 0; `default_layout` is `"bsp"` or `"niri"`; `update_check` is `"daily"` or `"manual"`; `border` is `true`, `false`, or `{ width = 1..20, radius = 0..40, color = "accent" or "#rrggbb" }`; `hud` is `true` or `false`. |
//! | `bind(key, command)` | Binds a key chord (`alt-shift-h`) to the exact text of a command. Outside a `mode` callback the binding belongs to the `default` mode. |
//! | `mode(name, fn)` | Defines a mode. `bind` calls made while `fn` runs belong to it. |
//! | `rule { app, float, workspace }` | Adds a per-app rule. `app` is the bundle ID and is required. |
//!
//! # `settings.json`
//!
//! [`load_pair`] reads a [`SettingsFile`] next to `init.lua` first. Its settings
//! replace the built-in defaults and `m.set` replaces them in turn; its app
//! assignments become rules that come before those of `m.rule`. [`Loaded::locked`]
//! says what `init.lua` set, for a user interface that edits the file.
//!
//! # Validation
//!
//! Everything is checked while loading: keys with [`KeyChord`](micwm_core::KeyChord)
//! parsing, commands with [`Command`](micwm_core::Command) parsing, field names and
//! value types of `set` and `rule`, a key bound twice in one mode, and `mode <name>`
//! commands naming a mode the file does not define by its end. A [`ConfigError`] carries
//! the chunk name and, where Lua knows it, the line.
//!
//! # Sandbox
//!
//! The Lua state has the base library without `dofile` and `loadfile`, a `load` that
//! takes source text only, a `setmetatable` that refuses `__gc`, and the `table`,
//! `string`, `math`, and `utf8` libraries. There is no `os`, `io`, `debug`, `package`,
//! or `coroutine`, no way to load a C module, and `require` knows only `"micwm"`.
//!
//! A config that runs for more than [`INSTRUCTION_LIMIT`] Lua instructions or uses more
//! than [`MEMORY_LIMIT_MIB`] MiB is stopped with an error that `pcall` cannot swallow.
//! The limits catch mistakes such as `while true do end`. Time spent inside a single
//! library call is not counted, so a call that is slow by itself (a pattern with heavy
//! backtracking, `table.move` over a huge range) can still stall a load.

mod context;
mod convert;
mod error;
mod locked;
mod module;
mod sandbox;
mod settings_file;
mod value;

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use micwm_core::Config;
use mlua::chunk::ChunkMode;

use crate::context::Context;
pub use crate::error::{ConfigError, ErrorKind};
pub use crate::locked::{Loaded, Locked, SettingKey};
pub use crate::settings_file::{
    AppWorkspaces, SETTINGS_FILE_NAME, SETTINGS_VERSION, SettingsError, SettingsErrorKind,
    SettingsFile,
};

/// The built-in config as Lua source. It doubles as the example `init.lua`.
pub const DEFAULT_INIT_LUA: &str = include_str!("../default_init.lua");

/// How many Lua instructions a config may run.
pub const INSTRUCTION_LIMIT: u64 = 50_000_000;

/// How many mebibytes of memory a config may use.
pub const MEMORY_LIMIT_MIB: usize = 64;

/// Loads the config file at `path`, without a `settings.json`.
///
/// It does not read `settings.json`, whether or not one is next to `path`: use
/// [`load_pair`] for the configuration the daemon runs with.
///
/// # Errors
///
/// [`ErrorKind::Read`] when the file cannot be read (see
/// [`ConfigError::is_not_found`]), otherwise as [`load_str`].
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let chunk_name = path.display().to_string();
    match fs::read_to_string(path) {
        Ok(source) => load_str(&source, &chunk_name),
        Err(error) => Err(read_error(chunk_name, &error)),
    }
}

fn read_error(chunk: String, error: &io::Error) -> ConfigError {
    ConfigError {
        chunk,
        line: None,
        kind: ErrorKind::Read {
            kind: error.kind(),
            message: error.to_string(),
        },
    }
}

/// Evaluates `source` as a config. `chunk_name` names it in errors.
///
/// # Errors
///
/// A [`ConfigError`] for Lua syntax and runtime errors, for anything the `micwm`
/// module rejects, and for a config that exceeds the instruction or memory limit.
pub fn load_str(source: &str, chunk_name: &str) -> Result<Config, ConfigError> {
    load_over(&SettingsFile::default(), source, chunk_name).map(|loaded| loaded.config)
}

/// Evaluates `source` over the settings and rules of `file`: `m.set` replaces the
/// file's settings, and the file's rules come before those of `m.rule`, which win.
///
/// # Errors
///
/// As [`load_str`].
pub fn load_over(
    file: &SettingsFile,
    source: &str,
    chunk_name: &str,
) -> Result<Loaded, ConfigError> {
    let ctx = Rc::new(Context::new(chunk_name, file.over(Config::default())));
    evaluate(source, &ctx).map_err(|error| convert::from_lua(chunk_name, &error))?;
    ctx.finish()
}

/// Why [`load_pair`] failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// `init.lua` has an error.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// `settings.json` has an error.
    #[error(transparent)]
    Settings(#[from] SettingsError),
}

/// Loads `settings.json` and `init.lua` together: the built-in defaults, then the
/// settings file, then `init.lua`. Either file may be missing. Without `init.lua` the
/// built-in keys are used and nothing is locked.
///
/// # Errors
///
/// [`LoadError::Settings`] for a settings file that exists and cannot be used,
/// [`LoadError::Config`] for an `init.lua` that exists and cannot be used.
pub fn load_pair(init_lua: &Path, settings: &Path) -> Result<Loaded, LoadError> {
    let file = match SettingsFile::load(settings) {
        Ok(file) => file,
        Err(error) if error.is_not_found() => SettingsFile::default(),
        Err(error) => return Err(error.into()),
    };
    let chunk_name = init_lua.display().to_string();
    match fs::read_to_string(init_lua) {
        Ok(source) => Ok(load_over(&file, &source, &chunk_name)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Loaded {
            config: file.over(default_config()),
            locked: Locked::default(),
        }),
        Err(error) => Err(read_error(chunk_name, &error).into()),
    }
}

/// The `settings.json` that belongs to an `init.lua`: the file next to it.
#[must_use]
pub fn settings_path(init_lua: &Path) -> PathBuf {
    init_lua.with_file_name(SETTINGS_FILE_NAME)
}

/// Runs `source` in a fresh Lua state, which is dropped before returning.
fn evaluate(source: &str, ctx: &Rc<Context>) -> mlua::Result<()> {
    let lua = sandbox::new_state(ctx)?;
    module::install(&lua, ctx)?;
    lua.load(source)
        .set_name(convert::LUA_CHUNK_NAME)
        .set_mode(ChunkMode::Text)
        .exec()
}

/// The built-in defaults, used when the config file is missing or invalid: the result
/// of evaluating [`DEFAULT_INIT_LUA`].
#[must_use]
pub fn default_config() -> Config {
    // A test checks that the embedded file loads, so the fallback is never taken.
    load_str(DEFAULT_INIT_LUA, "default_init.lua").unwrap_or_default()
}

/// Where the config file is looked for: `$XDG_CONFIG_HOME/micwm/init.lua` when the
/// variable holds an absolute path, otherwise `~/.config/micwm/init.lua`. Without a
/// home directory the path is relative.
#[must_use]
pub fn default_path() -> PathBuf {
    resolve_path(env::var_os("XDG_CONFIG_HOME"), env::home_dir())
}

fn resolve_path(xdg_config_home: Option<OsString>, home: Option<PathBuf>) -> PathBuf {
    let xdg_config_home = xdg_config_home.map(PathBuf::from);
    let base = match xdg_config_home {
        Some(path) if path.is_absolute() => path,
        Some(_) | None => home.unwrap_or_default().join(".config"),
    };
    base.join("micwm").join("init.lua")
}

#[cfg(test)]
mod tests;
