//! The first-run window: content from the config and the files, and the three ways
//! to open it. The window itself is [`micwm_macos::onboarding`].

pub mod files;
pub mod keys;
pub mod launch;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::process::ExitStatus;

use micwm_core::Config;
use micwm_macos::MainLoop;
use micwm_macos::onboarding::{self as window, Actions, Autostart, ConfigFile, Content, KeyRow};

use crate::cli::args::{Place, Writes};
use crate::log;
use crate::server::ServerPaths;
use crate::wiring::config::FileConfig;

/// The key rows and the line under them, from what loading the config gave.
fn keys_from(
    loaded: Result<Config, micwm_config::ConfigError>,
    shown: &str,
) -> (Vec<KeyRow>, String) {
    let error = match loaded {
        Ok(config) => return (keys::key_rows(&config), format!("Read from {shown}")),
        Err(error) => error,
    };
    let defaults = keys::key_rows(&micwm_config::default_config());
    if error.is_not_found() {
        return (defaults, "Built-in defaults; no init.lua yet".to_owned());
    }
    let place = error
        .line
        .map_or_else(String::new, |line| format!(" on line {line}"));
    (
        defaults,
        format!("init.lua has an error{place}; showing the defaults"),
    )
}

/// Builds the window's content from the config file and the environment.
#[must_use]
pub fn content(config_path: &Path) -> Content {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let exe = std::env::current_exe().unwrap_or_default();
    let launched = std::env::var_os("__CFBundleIdentifier");
    let shown = files::display_path(config_path, home.as_deref());
    let loaded = micwm_config::load(config_path);
    let names_from = loaded
        .clone()
        .unwrap_or_else(|_| micwm_config::default_config());
    let (keys, keys_note) = keys_from(loaded, &shown);
    let config = if config_path.exists() {
        ConfigFile::Present
    } else {
        ConfigFile::Missing
    };
    Content {
        checker: launch::checker(&exe, launched.as_deref()),
        workspaces: keys::menu_bar_names(&names_from),
        keys,
        keys_note,
        config_path: config_path.to_owned(),
        config_display: shown,
        config,
        autostart: home.as_deref().map_or(Autostart::Missing, files::autostart),
    }
}

/// What the window calls back: create the config, and write the marker on close.
fn actions(config_path: PathBuf, marker: Option<PathBuf>, after: Box<dyn Fn()>) -> Actions {
    Actions {
        create_config: Box::new(move || files::create_config(&config_path)),
        closed: Box::new(move || {
            if let Some(marker) = &marker
                && let Err(error) = files::write_marker(marker)
            {
                log::warn(&format!(
                    "cannot write {}: {error}; the setup window shows again at the next start",
                    marker.display()
                ));
            }
            after();
        }),
    }
}

/// The marker of the current user's state directory, when it can be found.
fn current_marker() -> Option<PathBuf> {
    ServerPaths::for_current_user()
        .ok()
        .map(|paths| files::marker_path(&paths.state))
}

/// Opens the window in this process (the menu's "Setup..."). Call on the main thread
/// while the app's run loop runs.
pub fn open() {
    let config = FileConfig::from_env();
    let path = config.path();
    let shown = window::show(
        content(path),
        actions(path.to_owned(), current_marker(), Box::new(|| {})),
    );
    if let Err(error) = shown {
        log::warn(&format!("cannot open the setup window: {error}"));
    }
}

/// At daemon start: opens the window when [`files::should_show`] says so. Returns
/// whether it did, so the caller skips the system prompt.
#[must_use]
pub fn first_run(paths: &ServerPaths, config_path: &Path, writes: Writes, trusted: bool) -> bool {
    let marker = files::marker_path(&paths.state);
    let state = files::FirstRun {
        marker: marker.exists(),
        trusted,
        config: config_path.exists(),
        writes,
    };
    if !files::should_show(state) {
        return false;
    }
    let called = actions(config_path.to_owned(), Some(marker), Box::new(|| {}));
    match window::show(content(config_path), called) {
        Ok(()) => {
            log::info("first start: showing the setup window");
            true
        }
        Err(error) => {
            log::warn(&format!("cannot open the setup window: {error}"));
            false
        }
    }
}

/// `micwm onboarding`: in `micwm.app` when possible (unless `place` says here), else
/// here. Returns what to print.
///
/// # Errors
///
/// When the window cannot be shown here either.
pub fn run_command(place: Place) -> Result<String, String> {
    let exe = std::env::current_exe().unwrap_or_default();
    let launched = std::env::var_os("__CFBundleIdentifier");
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let launch = match place {
        Place::Auto => launch::plan(&exe, launched.as_deref(), home.as_deref(), Path::exists),
        Place::Here => launch::Launch::Here,
    };
    if let launch::Launch::Open(app) = launch {
        match open_app(&app, run_open) {
            Ok(done) => return Ok(done),
            Err(reason) => log::warn(&reason),
        }
    }
    run_here()?;
    Ok(String::new())
}

/// Runs `/usr/bin/open` with the arguments.
fn run_open(args: &[OsString]) -> io::Result<ExitStatus> {
    Process::new("/usr/bin/open").args(args).status()
}

/// Opens a new instance of the app with the window: what to print when it worked, or
/// the reason it did not, after which the window is shown here instead.
fn open_app(
    app: &Path,
    run: impl Fn(&[OsString]) -> io::Result<ExitStatus>,
) -> Result<String, String> {
    match run(&launch::open_args(app)) {
        Ok(status) if status.success() => {
            Ok(format!("opened the setup window in {}", app.display()))
        }
        Ok(status) => Err(format!(
            "`open {}` failed ({status}); showing it here",
            app.display()
        )),
        Err(error) => Err(format!("cannot run open: {error}; showing it here")),
    }
}

/// Shows the window in this process and runs the app until it closes.
fn run_here() -> Result<(), String> {
    let main_loop = MainLoop::new().map_err(|error| error.to_string())?;
    let waker = main_loop.waker();
    let config = FileConfig::from_env();
    let path = config.path();
    let stop: Box<dyn Fn()> = Box::new(move || waker.stop());
    window::show(
        content(path),
        actions(path.to_owned(), current_marker(), stop),
    )
    .map_err(|error| error.to_string())?;
    main_loop.run(|| {});
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_config_error_falls_back_to_the_defaults_and_says_where() {
        let error = micwm_config::load_str("this is not lua", "init.lua").unwrap_err();
        let (rows, note) = keys_from(Err(error), "~/.config/micwm/init.lua");
        assert_eq!(rows, keys::key_rows(&micwm_config::default_config()));
        assert!(
            note.starts_with("init.lua has an error on line 1"),
            "{note}"
        );
    }

    #[test]
    fn a_missing_file_says_defaults() {
        let missing = micwm_config::load(Path::new("/nonexistent/micwm/init.lua")).unwrap_err();
        let (_, note) = keys_from(Err(missing), "~/x");
        assert_eq!(note, "Built-in defaults; no init.lua yet");
    }

    #[test]
    fn open_reports_success_a_bad_status_and_a_spawn_error() {
        use std::os::unix::process::ExitStatusExt;

        let app = Path::new("/A/micwm.app");
        let ok = open_app(app, |_| Ok(ExitStatus::from_raw(0)));
        assert_eq!(ok.unwrap(), "opened the setup window in /A/micwm.app");
        let bad = open_app(app, |_| Ok(ExitStatus::from_raw(256))).unwrap_err();
        assert!(bad.starts_with("`open /A/micwm.app` failed"), "{bad}");
        assert!(bad.ends_with("showing it here"), "{bad}");
        let spawn = open_app(app, |_| Err(io::Error::other("nope"))).unwrap_err();
        assert_eq!(spawn, "cannot run open: nope; showing it here");
    }

    #[test]
    fn a_good_file_names_where_it_was_read() {
        let (_, note) = keys_from(Ok(micwm_config::default_config()), "~/x/init.lua");
        assert_eq!(note, "Read from ~/x/init.lua");
    }
}
