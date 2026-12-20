//! The first-run window: content from the config and the files, and the three ways
//! to open it. The window itself is [`micwm_macos::onboarding`].

pub(crate) mod files;
pub mod keys;
pub(crate) mod launch;

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::process::ExitStatus;

use micwm_core::Config;
use micwm_macos::MainLoop;
use micwm_macos::onboarding::{
    self as window, Actions, Autostart, ConfigFile, Content, KeyRow, Telemetry,
};

use crate::cli::args::{Place, Writes};
use crate::log;
use crate::server::ServerPaths;
use crate::service::host::{self as service_host, System};
use crate::service::{self, When};
use crate::telemetry::settings;
use crate::wiring::config::FileConfig;

/// What the process knows about where it runs, read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Env {
    /// The home directory (`HOME`).
    pub home: Option<PathBuf>,
    /// This executable.
    pub exe: PathBuf,
    /// The bundle identifier Launch Services or the terminal set
    /// (`__CFBundleIdentifier`).
    pub launched: Option<OsString>,
}

impl Env {
    /// The environment of this process.
    pub(crate) fn current() -> Self {
        Self {
            home: std::env::var_os("HOME").map(PathBuf::from),
            exe: std::env::current_exe().unwrap_or_default(),
            launched: std::env::var_os("__CFBundleIdentifier"),
        }
    }
}

/// The key rows and the line under them, from what loading the config gave.
pub(crate) fn keys_from(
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

/// The telemetry choices in `telemetry.json` beside the state file; the defaults
/// without one.
fn telemetry(state: Option<&Path>) -> Telemetry {
    let saved = state.map(|state| settings::read(&settings::path(state)));
    let saved = saved.unwrap_or_default();
    Telemetry {
        usage: saved.usage,
        crashes: saved.crashes,
    }
}

/// A telemetry checkbox in the window: writes both choices to `telemetry.json`.
fn set_telemetry(state: Option<&Path>, wanted: Telemetry) -> Result<(), String> {
    let state = state.ok_or("cannot find the state directory")?;
    write_telemetry(&settings::path(state), wanted)
}

/// Writes both telemetry choices to the `telemetry.json` at `path`.
pub(crate) fn write_telemetry(path: &Path, wanted: Telemetry) -> Result<(), String> {
    settings::update(path, |saved| {
        saved.usage = wanted.usage;
        saved.crashes = wanted.crashes;
    })
    .map(drop)
    .map_err(|error| format!("cannot write {}: {error:#}", path.display()))
}

/// Builds the window's content from the config file, the environment and the
/// state directory.
pub(crate) fn content(env: &Env, config_path: &Path, state: Option<&Path>) -> Content {
    let shown = files::display_path(config_path, env.home.as_deref());
    let loaded = micwm_config::load(config_path);
    let config = match &loaded {
        Err(error) if error.is_not_found() => ConfigFile::Missing,
        Err(_) | Ok(_) => ConfigFile::Present,
    };
    let names_from = loaded
        .clone()
        .unwrap_or_else(|_| micwm_config::default_config());
    let (keys, keys_note) = keys_from(loaded, &shown);
    Content {
        checker: launch::checker(&env.exe, env.launched.as_deref()),
        workspaces: keys::menu_bar_names(&names_from),
        keys,
        keys_note,
        config_path: config_path.to_owned(),
        config_display: shown,
        config,
        autostart: env
            .home
            .as_deref()
            .map_or(Autostart::Missing, files::autostart),
        telemetry: telemetry(state),
    }
}

/// "Turn on" in the window: installs the launch agent for the current user.
fn install_service(when: When) -> Result<(), String> {
    let setup = service_host::current_setup()?;
    let system = System::new(&ServerPaths::socket_for_current_user());
    service::install(&system, &setup, when).map(drop)
}

/// What the window calls back: create the config, install the launch agent, write
/// the telemetry choices, and write the marker on close. Both files go beside the
/// state file.
fn actions(
    config_path: PathBuf,
    state: Option<PathBuf>,
    install: Box<dyn Fn() -> Result<(), String>>,
    after: Box<dyn Fn()>,
) -> Actions {
    let marker = state.as_deref().map(files::marker_path);
    Actions {
        create_config: Box::new(move || files::create_config(&config_path)),
        install_service: install,
        set_telemetry: Box::new(move |wanted| set_telemetry(state.as_deref(), wanted)),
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

/// The current user's state file, beside which the marker and the telemetry choices
/// go. When its directory cannot be found the window still works; it shows again at
/// the next start.
fn current_state() -> Option<PathBuf> {
    match ServerPaths::for_current_user() {
        Ok(paths) => Some(paths.state),
        Err(error) => {
            log::warn(&format!(
                "cannot find the state directory: {error:#}; \
                 the setup window shows again at the next start"
            ));
            None
        }
    }
}

/// Opens the window; `after` runs when it closes. "Turn on" installs the agent
/// `when` says: at login inside the daemon, now in a process of its own.
fn show(
    env: &Env,
    config_path: &Path,
    state: Option<PathBuf>,
    when: When,
    after: Box<dyn Fn()>,
) -> Result<(), String> {
    let install = Box::new(move || install_service(when));
    let shown = content(env, config_path, state.as_deref());
    let called = actions(config_path.to_owned(), state, install, after);
    window::show(shown, called).map_err(|error| error.to_string())
}

/// Opens the window in this process (the menu's "Setup..."). Call on the main thread
/// while the app's run loop runs.
pub fn open() {
    let config = FileConfig::from_env();
    let shown = show(
        &Env::current(),
        config.path(),
        current_state(),
        When::AtLogin,
        Box::new(|| {}),
    );
    if let Err(error) = shown {
        log::warn(&format!("cannot open the setup window: {error}"));
    }
}

/// At daemon start: opens the window once, when the permission or the config is
/// missing and the run is not a dry run. Returns whether it did, so the caller skips
/// the system prompt.
#[must_use]
pub fn first_run(paths: &ServerPaths, config_path: &Path, writes: Writes, trusted: bool) -> bool {
    match writes {
        Writes::DryRun => return false,
        Writes::Real => {}
    }
    let marker = files::marker_path(&paths.state);
    let config = if config_path.exists() {
        ConfigFile::Present
    } else {
        ConfigFile::Missing
    };
    if !files::should_show(marker.exists(), trusted, config) {
        return false;
    }
    match show(
        &Env::current(),
        config_path,
        Some(paths.state.clone()),
        When::AtLogin,
        Box::new(|| {}),
    ) {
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
    let env = Env::current();
    let launch = match place {
        Place::Auto => launch::plan(&env, Path::exists),
        Place::Here => launch::Launch::Here,
    };
    if let launch::Launch::Open(app) = launch {
        match open_app(&app, run_open) {
            Ok(done) => return Ok(done),
            Err(reason) => log::warn(&reason),
        }
    }
    run_here(&env)?;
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
fn run_here(env: &Env) -> Result<(), String> {
    let main_loop = MainLoop::new().map_err(|error| error.to_string())?;
    let waker = main_loop.waker();
    let config = FileConfig::from_env();
    let stop: Box<dyn Fn()> = Box::new(move || waker.stop());
    show(env, config.path(), current_state(), When::Now, stop)?;
    main_loop.run(|| {});
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::rc::Rc;

    use super::*;
    use crate::testing::TempDir;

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
        use std::os::unix::process::ExitStatusExt as _;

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

    fn env_at(home: &Path) -> Env {
        Env {
            home: Some(home.to_owned()),
            exe: PathBuf::from("/r/target/release/micwm"),
            launched: None,
        }
    }

    #[test]
    fn content_reflects_the_config_file_and_the_agent() {
        let temp = TempDir::new();
        let home = temp.path();
        let env = env_at(home);
        let config = home.join(".config/micwm/init.lua");

        let before = content(&env, &config, None);
        assert_eq!(before.config, ConfigFile::Missing);
        assert_eq!(before.autostart, Autostart::Missing);
        assert_eq!(before.config_display, "~/.config/micwm/init.lua");
        assert_eq!(before.keys_note, "Built-in defaults; no init.lua yet");

        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(&config, micwm_config::DEFAULT_INIT_LUA).unwrap();
        fs::create_dir_all(home.join("Library/LaunchAgents")).unwrap();
        fs::write(home.join("Library/LaunchAgents/dev.micovi.micwm.plist"), "").unwrap();

        let after = content(&env, &config, None);
        assert_eq!(after.config, ConfigFile::Present);
        assert_eq!(after.autostart, Autostart::Installed);
        assert_eq!(after.keys_note, "Read from ~/.config/micwm/init.lua");
    }

    #[test]
    fn a_broken_config_file_is_present() {
        let temp = TempDir::new();
        let config = temp.path().join("init.lua");
        fs::write(&config, "this is not lua").unwrap();
        assert_eq!(
            content(&env_at(temp.path()), &config, None).config,
            ConfigFile::Present
        );
    }

    #[test]
    fn closing_runs_the_callback_also_when_the_marker_cannot_be_written() {
        let temp = TempDir::new();
        fs::write(temp.path().join("state"), "a file").unwrap();
        let marker = temp.path().join("state/onboarded");
        let ran = Rc::new(Cell::new(false));
        let flag = Rc::clone(&ran);
        let called = actions(
            temp.path().join("init.lua"),
            Some(temp.path().join("state/state.json")),
            Box::new(|| Ok(())),
            Box::new(move || flag.set(true)),
        );
        (called.closed)();
        assert!(ran.get());
        assert!(!marker.exists());
    }

    #[test]
    fn closing_writes_the_marker() {
        let temp = TempDir::new();
        let marker = temp.path().join("state/onboarded");
        let called = actions(
            temp.path().join("init.lua"),
            Some(temp.path().join("state/state.json")),
            Box::new(|| Err("no launchd here".to_owned())),
            Box::new(|| {}),
        );
        assert_eq!(
            (called.install_service)(),
            Err("no launchd here".to_owned())
        );
        (called.closed)();
        assert!(marker.exists());
    }

    #[test]
    fn the_checkboxes_read_and_write_telemetry_json() {
        let temp = TempDir::new();
        let state = temp.path().join("state/state.json");
        let config = temp.path().join("init.lua");
        let shown = content(&env_at(temp.path()), &config, Some(&state));
        let defaults = Telemetry {
            usage: true,
            crashes: false,
        };
        assert_eq!(shown.telemetry, defaults);
        assert_eq!(
            content(&env_at(temp.path()), &config, None).telemetry,
            defaults
        );
        let called = actions(
            config.clone(),
            Some(state.clone()),
            Box::new(|| Ok(())),
            Box::new(|| {}),
        );
        let wanted = Telemetry {
            usage: false,
            crashes: true,
        };
        (called.set_telemetry)(wanted).unwrap();
        assert_eq!(
            content(&env_at(temp.path()), &config, Some(&state)).telemetry,
            wanted
        );
    }

    #[test]
    fn a_checkbox_that_cannot_write_says_why() {
        let temp = TempDir::new();
        let wanted = Telemetry {
            usage: false,
            crashes: false,
        };
        let nowhere = actions(
            temp.path().join("init.lua"),
            None,
            Box::new(|| Ok(())),
            Box::new(|| {}),
        );
        assert_eq!(
            (nowhere.set_telemetry)(wanted),
            Err("cannot find the state directory".to_owned())
        );
        fs::write(temp.path().join("state"), "a file").unwrap();
        let blocked = actions(
            temp.path().join("init.lua"),
            Some(temp.path().join("state/state.json")),
            Box::new(|| Ok(())),
            Box::new(|| {}),
        );
        let error = (blocked.set_telemetry)(wanted).unwrap_err();
        assert!(error.starts_with("cannot write"), "{error}");
    }
}
