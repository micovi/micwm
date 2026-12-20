//! The settings window's content and what its changes do: write `settings.json`,
//! reload, and move an app's windows. The window itself is
//! [`micwm_macos::settings`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;

use micwm_config::{Loaded, Locked, SettingKey, SettingsFile};
use micwm_core::{Command, Config};
use micwm_ipc::Request;
use micwm_macos::settings::{Actions, Change, Content, Locks, Snapshot, Telemetry, Values};

use crate::log;
use crate::queue::{DaemonInput, DaemonSender};
use crate::telemetry::settings::Env;
use crate::wiring::config::FileConfig;
#[cfg(test)]
use crate::wiring::menu::MenuRefresh;
use crate::wiring::menu::{Login, MenuAction, MenuContext};

/// The two files the window reads and the one it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    /// `init.lua`.
    pub init_lua: PathBuf,
    /// `settings.json`.
    pub settings: PathBuf,
}

impl Files {
    /// The two files the daemon loads its configuration from.
    #[must_use]
    pub fn of(config: &FileConfig) -> Self {
        Self {
            init_lua: config.path().to_owned(),
            settings: config.settings_path(),
        }
    }
}

/// The values in effect and what `init.lua` locks.
///
/// A `settings.json` that cannot be read is reported in `file_error`, with the values
/// `init.lua` alone gives. An `init.lua` that cannot be used is not reported here (the
/// menu shows that error): the values are then those of `settings.json` over the
/// built-in defaults, and nothing is locked.
#[must_use]
pub fn snapshot(files: &Files) -> Snapshot {
    snapshot_of(files, read(files))
}

/// The snapshot for `settings.json` as it was `read`.
fn snapshot_of(files: &Files, read: Result<SettingsFile, String>) -> Snapshot {
    let (file, file_error) = match read {
        Ok(file) => (file, None),
        Err(message) => (SettingsFile::default(), Some(message)),
    };
    let loaded = over(files, &file);
    let settings = &loaded.config.settings;
    Snapshot {
        values: Values {
            gaps: settings.gaps,
            default_layout: settings.default_layout,
            update_check: settings.update_check,
            border: settings.border,
            hud: settings.hud,
            assignments_enabled: file.app_workspaces.enabled,
            assignments: file.app_workspaces.apps,
        },
        locks: Locks {
            gaps: loaded.locked.settings.contains(&SettingKey::Gaps),
            default_layout: loaded.locked.settings.contains(&SettingKey::DefaultLayout),
            update_check: loaded.locked.settings.contains(&SettingKey::UpdateCheck),
            border: loaded.locked.settings.contains(&SettingKey::Border),
            hud: loaded.locked.settings.contains(&SettingKey::Hud),
            apps: locked_apps(&loaded),
        },
        workspaces: bound_workspaces(&loaded.config),
        file_error,
    }
}

/// The file as it is; a missing file is an empty one.
fn read(files: &Files) -> Result<SettingsFile, String> {
    match SettingsFile::load(&files.settings) {
        Ok(file) => Ok(file),
        Err(error) if error.is_not_found() => Ok(SettingsFile::default()),
        Err(error) => Err(error.to_string()),
    }
}

/// `init.lua` evaluated over `file`, as the daemon loads the pair. Without an
/// `init.lua` that can be used: `file` over the built-in defaults, nothing locked.
fn over(files: &Files, file: &SettingsFile) -> Loaded {
    let chunk_name = files.init_lua.display().to_string();
    let loaded = fs::read_to_string(&files.init_lua)
        .ok()
        .and_then(|source| micwm_config::load_over(file, &source, &chunk_name).ok());
    loaded.unwrap_or_else(|| Loaded {
        config: file.over(micwm_config::default_config()),
        locked: Locked::default(),
    })
}

/// The workspace an `m.rule` of `init.lua` sends each locked app to.
fn locked_apps(loaded: &Loaded) -> BTreeMap<String, String> {
    let mut apps = BTreeMap::new();
    for rule in &loaded.config.rules {
        let app = rule.app.to_ascii_lowercase();
        if let Some(workspace) = &rule.workspace
            && loaded.locked.apps.contains(&app)
        {
            // The rules of `settings.json` come first and later rules win, so the
            // last one is the rule of `init.lua` that applies.
            apps.insert(app, workspace.clone());
        }
    }
    apps
}

/// The workspaces the key bindings of `config` name, in every mode, each once and
/// sorted: the ones a key shows, and the ones a key sends a window or an app to.
fn bound_workspaces(config: &Config) -> Vec<String> {
    let mut names = BTreeSet::new();
    for commands in config.bindings.values() {
        for command in commands.values() {
            if let Some(name) = workspace_of(command) {
                names.insert(name.to_owned());
            }
        }
    }
    names.into_iter().collect()
}

/// The workspace a command names.
fn workspace_of(command: &Command) -> Option<&str> {
    match command {
        Command::Workspace(name)
        | Command::MoveToWorkspace(name)
        | Command::MoveToWorkspaceFollow(name)
        | Command::MoveApp {
            workspace: name, ..
        } => Some(name),
        Command::Focus(_)
        | Command::Move(_)
        | Command::Swap(_)
        | Command::Resize { .. }
        | Command::Zoom
        | Command::Float
        | Command::Split(_)
        | Command::WorkspaceBack
        | Command::FocusMonitor(_)
        | Command::MoveToMonitor(_)
        | Command::MoveWorkspaceToMonitor(_)
        | Command::Layout(_)
        | Command::Close
        | Command::Retile
        | Command::Mode(_)
        | Command::Shortcuts
        | Command::Settings
        | Command::Exec(_) => None,
    }
}

/// Writes one change to `settings.json`, asks the daemon to reload, and for an
/// assignment sends the app's windows to the workspace.
///
/// When the file cannot be read it is left alone and nothing is sent: the snapshot
/// returned then says why in `file_error`, so the window offers its reset.
///
/// # Errors
///
/// When the change is not valid or the file cannot be written. Nothing was changed
/// and nothing was sent.
pub fn change(files: &Files, daemon: &DaemonSender, change: Change) -> Result<Snapshot, String> {
    let mut file = match read(files) {
        Ok(file) => file,
        Err(message) => return Ok(snapshot_of(files, Err(message))),
    };
    let moved = apply(&mut file, change)?;
    save(&file, files)?;
    reload(daemon);
    if let Some(command) = moved {
        // After the reload in the queue, so the windows a rule of `init.lua` wins
        // are judged by the new rules. A stopped daemon is the only failure.
        let _ = daemon.send(DaemonInput::Command(command));
    }
    Ok(snapshot(files))
}

/// Makes the change in `file`. Returns the command that carries out an assignment for
/// the windows that are open now.
fn apply(file: &mut SettingsFile, change: Change) -> Result<Option<Command>, String> {
    match change {
        Change::Gaps(gaps) => file.gaps = Some(gaps),
        Change::DefaultLayout(layout) => file.default_layout = Some(layout),
        Change::UpdateCheck(check) => file.update_check = Some(check),
        Change::Border(border) => file.border = border,
        Change::Hud(hud) => file.hud = Some(hud),
        Change::AssignmentsEnabled(enabled) => file.app_workspaces.enabled = enabled,
        Change::Assign { app, workspace } => {
            file.app_workspaces
                .assign(&app, &workspace)
                .map_err(|error| error.to_string())?;
            return Ok(Some(Command::MoveApp {
                app: app.to_ascii_lowercase(),
                workspace,
            }));
        }
        Change::Unassign { app } => {
            file.app_workspaces.unassign(&app);
        }
    }
    Ok(None)
}

fn save(file: &SettingsFile, files: &Files) -> Result<(), String> {
    file.save(&files.settings)
        .map_err(|error| error.to_string())
}

/// Replaces a `settings.json` that cannot be read with an empty one and reloads. A
/// file that can be read now (it was repaired since the window last looked) is left
/// alone: nothing is written or sent, and its snapshot is returned.
///
/// # Errors
///
/// When the file cannot be written. Nothing was sent.
pub fn reset(files: &Files, daemon: &DaemonSender) -> Result<Snapshot, String> {
    if let Ok(file) = read(files) {
        return Ok(snapshot_of(files, Ok(file)));
    }
    save(&SettingsFile::default(), files)?;
    reload(daemon);
    Ok(snapshot(files))
}

/// The daemon logs a failed reload and shows it in the menu; no one waits for it.
fn reload(daemon: &DaemonSender) {
    let (reply, _answer) = mpsc::channel();
    let request = Request::Reload;
    let _ = daemon.send(DaemonInput::Request { request, reply });
}

/// What [`open`] needs.
#[derive(Clone)]
pub struct Opener {
    /// The files.
    pub files: Files,
    /// Where changes are sent.
    pub daemon: DaemonSender,
    /// The menu's context, for the login item, telemetry and opening the config.
    pub menu: Rc<MenuContext>,
}

/// Opens the settings window, or brings the open one to the front. Main thread only;
/// a failure is logged.
pub fn open(opener: &Opener) {
    let shown = micwm_macos::settings::show(read_all(opener), actions(opener));
    if let Err(error) = shown {
        log::warn(&format!("cannot open the settings window: {error}"));
    }
}

/// What the window shows, read now, with the user's home directory written as `~`.
/// The window opens with it and asks for it again each time it comes to the front.
fn read_all(opener: &Opener) -> Content {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    content(opener, home.as_deref())
}

/// What the window shows: the two files, the keys of `init.lua` as the setup window
/// lists them, and the login item and telemetry choices as the menu checks them.
/// `home` is written as `~` in the note under the keys.
fn content(opener: &Opener, home: Option<&Path>) -> Content {
    let init_lua = &opener.files.init_lua;
    let shown = crate::onboarding::files::display_path(init_lua, home);
    let (keys, keys_note) = crate::onboarding::keys_from(micwm_config::load(init_lua), &shown);
    let state = opener.menu.files();
    Content {
        snapshot: snapshot(&opener.files),
        keys,
        keys_note,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        login: state.login == Login::On,
        telemetry: Telemetry {
            usage: state.telemetry.consent.usage,
            crashes: state.telemetry.consent.crashes,
        },
        telemetry_allowed: state.telemetry.env == Env::Allowed,
    }
}

/// What the window calls: the functions above, and for the rest what the menu's own
/// items do.
fn actions(opener: &Opener) -> Actions {
    let opener = Rc::new(opener.clone());
    let changing = Rc::clone(&opener);
    let resetting = Rc::clone(&opener);
    let reading = Rc::clone(&opener);
    let login = Rc::clone(&opener);
    let telemetry = Rc::clone(&opener);
    let config = Rc::clone(&opener);
    Actions {
        change: Box::new(move |wanted| change(&changing.files, &changing.daemon, wanted)),
        reset: Box::new(move || reset(&resetting.files, &resetting.daemon)),
        reload: Box::new(move || read_all(&reading)),
        set_login: Box::new(move |on| {
            let wanted = if on { Login::On } else { Login::Off };
            (login.menu.set_login)(wanted)?;
            // The menu's checkmark follows at once.
            login.menu.refresh_menu.call();
            Ok(())
        }),
        set_telemetry: Box::new(move |wanted| {
            crate::onboarding::write_telemetry(&telemetry.menu.telemetry, wanted)?;
            telemetry.menu.refresh_menu.call();
            Ok(())
        }),
        open_config: Box::new(move || config.menu.perform(MenuAction::OpenConfig)),
        check_updates: Box::new(move || opener.menu.perform(MenuAction::Check)),
    }
}

#[cfg(test)]
mod tests;
