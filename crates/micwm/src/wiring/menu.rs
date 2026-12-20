//! The menu of the menu bar item: what it lists, and what choosing an item does.
//!
//! [`Menu::build`] turns an [`Indicator`] into the lines of the menu and keeps, for
//! each item, the [`MenuAction`] it stands for; the item's [`MenuId`] is the index of
//! that action. A new item is one more [`MenuAction`], one line in [`Menu::build`], and
//! one arm in [`MenuContext::perform`].

pub(super) mod updates;

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;

use micwm_ipc::Request;
use micwm_macos::{MenuEntry, MenuId, MenuItem};

use super::restart::AfterStop;
use crate::cli::args::Sharing;
use crate::log;
use crate::queue::{DaemonInput, DaemonSender};
use crate::seams::{Indicator, IndicatorApp};
use crate::telemetry::settings::{self, Consent, Env};

/// What a menu item does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// `workspace <name>`.
    Workspace(String),
    Check,
    Review(crate::seams::UpdateDisplay),
    /// Opens the settings window.
    Settings,
    /// Opens the config file in the default editor, after writing the default config
    /// to it when it does not exist.
    OpenConfig,
    /// `micwm reload`.
    ReloadConfig,
    /// Opens the log file in Console.
    ShowLogs,
    /// Installs the launch agent for the next login, or removes it.
    StartAtLogin,
    /// Turns a kind of telemetry on or off in `telemetry.json`.
    Share(Sharing),
    /// Stops the daemon and starts it again.
    Restart,
    /// `micwm server stop`.
    Quit,
}

impl MenuAction {
    /// Whether the action flips a checkmark the menu reads from a file, so the menu
    /// must be built again at once to show it.
    #[must_use]
    pub const fn changes_checkmark(&self) -> bool {
        match self {
            Self::StartAtLogin | Self::Share(_) => true,
            Self::Workspace(_)
            | Self::Check
            | Self::Review(_)
            | Self::Settings
            | Self::OpenConfig
            | Self::ReloadConfig
            | Self::ShowLogs
            | Self::Restart
            | Self::Quit => false,
        }
    }
}

/// Whether the log file exists, so "Show Logs" has something to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logs {
    /// It does.
    Present,
    /// It does not: the daemon logs to a terminal and never ran in the background.
    Missing,
}

/// Whether the launch agent is installed, so "Start at Login" is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// The plist is there.
    On,
    /// It is not.
    Off,
}

/// What `telemetry.json` and the environment allow, so the telemetry items are
/// checked, or disabled when the environment refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Telemetry {
    /// What may be sent.
    pub consent: Consent,
    /// Whether the environment refuses all of it.
    pub env: Env,
}

/// What the menu shows about files outside the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Files {
    /// Whether the log file exists.
    pub logs: Logs,
    /// Whether the launch agent is installed.
    pub login: Login,
    /// The telemetry choices.
    pub telemetry: Telemetry,
}

/// The longest config error shown in the menu, in characters. The rest is in
/// `micwm server status` and the log.
const ERROR_WIDTH: usize = 60;

/// The lines of the menu and the action behind each item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Menu {
    entries: Vec<MenuEntry>,
    actions: Vec<MenuAction>,
}

impl Menu {
    /// The menu for an indicator: the version; the workspaces in the indicator's
    /// order, the visible ones checked, with a separator between those of two
    /// monitors; the settings window; the config items, with the error of the last
    /// load below them; the logs; starting at login, the two telemetry choices,
    /// restart, and quit.
    #[must_use]
    pub fn build(
        indicator: &Indicator,
        files: Files,
        names: &dyn Fn(&IndicatorApp) -> String,
    ) -> Self {
        let mut menu = Self::default();
        menu.label(format!("micwm {}", env!("CARGO_PKG_VERSION")));
        menu.separator();
        menu.workspaces(indicator, names);
        menu.separator();
        menu.push("Settings…", MenuAction::Settings, false, true);
        menu.push("Open Config", MenuAction::OpenConfig, false, true);
        menu.push("Reload Config", MenuAction::ReloadConfig, false, true);
        if let Some(error) = &indicator.config_error {
            menu.label(error_label(error));
        }
        let logs = files.logs == Logs::Present;
        menu.push("Show Logs", MenuAction::ShowLogs, false, logs);
        menu.updates(&indicator.update);
        menu.separator();
        let login = files.login == Login::On;
        menu.push("Start at Login", MenuAction::StartAtLogin, login, true);
        let allowed = files.telemetry.env == Env::Allowed;
        let consent = files.telemetry.consent;
        let usage = MenuAction::Share(Sharing::Usage);
        menu.push("Share Anonymous Usage", usage, consent.usage, allowed);
        let crashes = MenuAction::Share(Sharing::Crashes);
        menu.push("Send Crash Reports", crashes, consent.crashes, allowed);
        menu.push("Restart micwm", MenuAction::Restart, false, true);
        menu.push("Quit micwm", MenuAction::Quit, false, true);
        menu
    }

    /// One item per workspace, and a separator wherever the next workspace is on
    /// another monitor.
    fn workspaces(&mut self, indicator: &Indicator, names: &dyn Fn(&IndicatorApp) -> String) {
        let mut monitor = None;
        for workspace in &indicator.workspaces {
            if monitor.is_some_and(|monitor| monitor != workspace.monitor) {
                self.separator();
            }
            monitor = Some(workspace.monitor);
            let action = MenuAction::Workspace(workspace.name.clone());
            let mut apps = Vec::with_capacity(workspace.apps.len());
            for app in &workspace.apps {
                apps.push(names(app));
            }
            let title = workspace_title(&workspace.name, &apps);
            self.push(&title, action, workspace.visible, true);
        }
    }

    fn updates(&mut self, display: &crate::seams::UpdateDisplay) {
        use crate::seams::UpdateDisplay;
        let review = || MenuAction::Review(display.clone());
        match display {
            UpdateDisplay::Busy(text) | UpdateDisplay::Installing(_, text) => {
                self.push(text, review(), false, true);
                return;
            }
            UpdateDisplay::Result(view) if display.available() => {
                let title = format!("Update to micwm {}…", view.latest);
                self.push(&title, review(), false, true);
            }
            UpdateDisplay::Result(_) | UpdateDisplay::Idle | UpdateDisplay::Failed(..) => {}
        }
        self.push("Check for Updates…", MenuAction::Check, false, true);
    }

    /// The lines, in order.
    #[must_use]
    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    /// The action of the item with this ID; `None` for an ID this menu did not give.
    #[must_use]
    pub fn action(&self, id: MenuId) -> Option<&MenuAction> {
        self.actions.get(usize::try_from(id.0).ok()?)
    }

    fn push(&mut self, title: &str, action: MenuAction, checked: bool, enabled: bool) {
        let Ok(id) = u32::try_from(self.actions.len()) else {
            return;
        };
        self.actions.push(action);
        self.entries.push(MenuEntry::Item(MenuItem {
            id: MenuId(id),
            title: title.to_owned(),
            checked,
            enabled,
        }));
    }

    fn label(&mut self, text: String) {
        self.entries.push(MenuEntry::Label(text));
    }

    /// A separator, unless it would follow another one.
    fn separator(&mut self) {
        if let Some(MenuEntry::Item(_) | MenuEntry::Label(_)) = self.entries.last() {
            self.entries.push(MenuEntry::Separator);
        }
    }
}

/// At most this many app names are listed after a workspace; the rest are counted.
const SHOWN_APPS: usize = 3;

/// The menu line for a workspace: its name, then the apps on it, for example
/// `2   Chrome, Slack +1`.
#[must_use]
pub fn workspace_title(name: &str, apps: &[String]) -> String {
    if apps.is_empty() {
        return name.to_owned();
    }
    let shown = apps.len().min(SHOWN_APPS);
    let mut title = format!("{name}   {}", apps[..shown].join(", "));
    if apps.len() > shown {
        title.push_str(" +");
        title.push_str(&(apps.len() - shown).to_string());
    }
    title
}

/// A readable name for an app whose real name is unknown: the last part of its
/// bundle ID (`com.google.Chrome` gives `Chrome`), or the whole ID.
#[must_use]
pub fn fallback_name(app_id: &str) -> String {
    let last = app_id.rsplit('.').next().unwrap_or(app_id);
    if last.is_empty() {
        app_id.to_owned()
    } else {
        last.to_owned()
    }
}

/// The menu line for a config error: its first line, shortened to [`ERROR_WIDTH`].
#[must_use]
pub fn error_label(error: &str) -> String {
    let first = error.lines().next().unwrap_or_default();
    let mut label = String::from("Config error: ");
    for (taken, character) in first.chars().enumerate() {
        if taken == ERROR_WIDTH {
            label.push('…');
            break;
        }
        label.push(character);
    }
    label
}

/// Installs the launch agent for the next login ([`Login::On`]) or removes it, or
/// says why it could not.
pub type SetLogin = Box<dyn Fn(Login) -> Result<(), String>>;

/// Builds the menu bar item's menu again from the files, so its checkmarks follow a
/// change made elsewhere: the settings window's login and telemetry switches. Empty
/// until the menu bar item sets it, and for good without one.
#[derive(Default)]
pub struct MenuRefresh(RefCell<Option<Rc<dyn Fn()>>>);

impl MenuRefresh {
    /// Sets what builds the menu again.
    pub fn set(&self, rebuild: Rc<dyn Fn()>) {
        *self.0.borrow_mut() = Some(rebuild);
    }

    /// Builds the menu again, when there is one.
    pub fn call(&self) {
        // The borrow ends before the call.
        let rebuild = self.0.borrow().clone();
        if let Some(rebuild) = rebuild {
            rebuild();
        }
    }
}

/// What the menu items act on.
pub struct MenuContext {
    /// Where workspace switches, reloads, and stops go.
    pub daemon: DaemonSender,
    /// The config file the daemon loads.
    pub config: PathBuf,
    /// The log file a daemon in the background writes.
    pub log: PathBuf,
    /// Set to [`AfterStop::Restart`] by "Restart micwm".
    pub after_stop: Rc<Cell<AfterStop>>,
    /// The launch agent's plist.
    pub plist: PathBuf,
    /// Changes whether micwm starts at login.
    pub set_login: SetLogin,
    /// `telemetry.json`.
    pub telemetry: PathBuf,
    /// Whether the daemon's environment refuses telemetry.
    pub telemetry_env: Env,
    /// Opens the settings window on the main thread.
    pub open_settings: Rc<dyn Fn()>,
    /// Builds the menu again after a checkmark's file changed.
    pub refresh_menu: MenuRefresh,
}

impl MenuContext {
    /// Whether the log file and the launch agent exist now.
    #[must_use]
    pub fn files(&self) -> Files {
        Files {
            logs: if self.log.is_file() {
                Logs::Present
            } else {
                Logs::Missing
            },
            login: if self.plist.is_file() {
                Login::On
            } else {
                Login::Off
            },
            telemetry: Telemetry {
                consent: settings::read(&self.telemetry).consent(self.telemetry_env),
                env: self.telemetry_env,
            },
        }
    }

    /// Carries out an action. Whatever changes the model goes to the daemon's queue;
    /// opening files happens on a helper thread, so the main thread never waits.
    pub fn perform(&self, action: MenuAction) {
        let sent = match action {
            MenuAction::Check => {
                updates::check(&self.daemon);
                Ok(())
            }
            MenuAction::Review(display) => {
                updates::review(&self.daemon, &display);
                Ok(())
            }
            MenuAction::Workspace(name) => self
                .daemon
                .send(DaemonInput::Command(micwm_core::Command::Workspace(name))),
            MenuAction::ReloadConfig => {
                // The daemon logs a failure and shows it in the menu; no one waits
                // for the answer.
                let (reply, _answer) = mpsc::channel();
                let request = Request::Reload;
                self.daemon.send(DaemonInput::Request { request, reply })
            }
            MenuAction::Restart => {
                self.after_stop.set(AfterStop::Restart);
                self.daemon.shutdown()
            }
            MenuAction::Quit => self.daemon.shutdown(),
            MenuAction::Settings => {
                (self.open_settings)();
                Ok(())
            }
            MenuAction::OpenConfig => {
                self.open_config();
                Ok(())
            }
            MenuAction::ShowLogs => {
                open_in_background(show_logs_args(&self.log));
                Ok(())
            }
            MenuAction::StartAtLogin => {
                self.toggle_login();
                Ok(())
            }
            MenuAction::Share(sharing) => {
                self.toggle_sharing(sharing);
                Ok(())
            }
        };
        if sent.is_err() {
            log::debug(|| "menu choice after the daemon stopped".to_owned());
        }
    }

    /// Turns starting at login on when it is off, and off when it is on. A failure is
    /// logged; the menu keeps showing the state of the plist.
    fn toggle_login(&self) {
        let wanted = match self.files().login {
            Login::On => Login::Off,
            Login::Off => Login::On,
        };
        if let Err(error) = (self.set_login)(wanted) {
            log::warn(&format!("cannot change starting at login: {error}"));
        }
    }

    /// Flips one kind of telemetry in the file; the daemon reads it before every
    /// send. A failure is logged and the menu keeps showing the file.
    fn toggle_sharing(&self, sharing: Sharing) {
        let flipped = settings::update(&self.telemetry, |settings| match sharing {
            Sharing::Usage => settings.usage = !settings.usage,
            Sharing::Crashes => settings.crashes = !settings.crashes,
        });
        if let Err(error) = flipped {
            log::warn(&format!(
                "cannot write {}: {error:#}",
                self.telemetry.display()
            ));
        }
    }

    fn open_config(&self) {
        match ensure_config(&self.config) {
            Ok(Created::Written) => log::info(&format!(
                "wrote the default config to {}",
                self.config.display()
            )),
            Ok(Created::Existing) => {}
            Err(error) => {
                log::warn(&format!("cannot create {}: {error}", self.config.display()));
                return;
            }
        }
        open_in_background(open_config_args(&self.config));
    }
}

/// Whether [`ensure_config`] had to write the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Created {
    /// It was there.
    Existing,
    /// It was missing and now holds the default config.
    Written,
}

/// Makes sure the config file exists: writes [`micwm_config::DEFAULT_INIT_LUA`] to it,
/// and creates its directory, when it does not. An existing file is never touched.
///
/// # Errors
///
/// When the directory or the file cannot be created or written.
pub fn ensure_config(path: &Path) -> io::Result<Created> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Ok(Created::Existing);
        }
        Err(error) => return Err(error),
    };
    file.write_all(micwm_config::DEFAULT_INIT_LUA.as_bytes())?;
    Ok(Created::Written)
}

/// The `open` calls that open the config file, tried in order: with the app chosen
/// for `.lua` files, then with the default text editor when no app is.
#[must_use]
pub fn open_config_args(config: &Path) -> Vec<Vec<OsString>> {
    vec![
        vec![config.as_os_str().to_owned()],
        vec![OsString::from("-t"), config.as_os_str().to_owned()],
    ]
}

/// The `open` call that shows the log file in Console.
#[must_use]
pub fn show_logs_args(log: &Path) -> Vec<Vec<OsString>> {
    vec![vec![
        OsString::from("-a"),
        OsString::from("Console"),
        log.as_os_str().to_owned(),
    ]]
}

/// Runs `/usr/bin/open` with each argument list in turn until one succeeds, on a
/// helper thread. Logs the last error when none does.
fn open_in_background(attempts: Vec<Vec<OsString>>) {
    let spawned = thread::Builder::new()
        .name("micwm-open".to_owned())
        .spawn(move || {
            let mut last = String::new();
            for args in &attempts {
                match run_open(args) {
                    Ok(()) => return,
                    Err(error) => last = error,
                }
            }
            log::warn(&last);
        });
    if let Err(error) = spawned {
        log::warn(&format!("cannot start a thread to run open: {error}"));
    }
}

fn run_open(args: &[OsString]) -> Result<(), String> {
    let shown = args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    let output = Command::new("/usr/bin/open")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("cannot run open {shown}: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!("open {shown} failed: {}", stderr.trim()))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::seams::IndicatorWorkspace;
    use crate::testing::TempDir;

    /// The telemetry defaults: usage on, crash reports off.
    const DEFAULTS: Telemetry = Telemetry {
        consent: Consent {
            usage: true,
            crashes: false,
        },
        env: Env::Allowed,
    };

    /// A log file and no launch agent.
    const PRESENT: Files = Files {
        logs: Logs::Present,
        login: Login::Off,
        telemetry: DEFAULTS,
    };

    fn by_id(app: &IndicatorApp) -> String {
        fallback_name(&app.app_id)
    }

    #[test]
    fn a_workspace_line_names_its_apps_and_counts_the_rest() {
        let apps = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        assert_eq!(workspace_title("1", &[]), "1");
        assert_eq!(
            workspace_title("C", &apps(&["Chrome", "Slack"])),
            "C   Chrome, Slack"
        );
        assert_eq!(
            workspace_title("2", &apps(&["A", "B", "C", "D", "E"])),
            "2   A, B, C +2"
        );
    }

    #[test]
    fn a_missing_name_falls_back_to_the_end_of_the_bundle_id() {
        assert_eq!(fallback_name("com.google.Chrome"), "Chrome");
        assert_eq!(fallback_name("plain"), "plain");
        assert_eq!(fallback_name("ends.with."), "ends.with.");
        assert_eq!(fallback_name(""), "");
    }

    #[test]
    fn the_menu_lists_the_apps_of_each_workspace() {
        let mut shown = indicator(&[("1", true)]);
        shown.workspaces[0].apps = vec![
            IndicatorApp {
                pid: 1,
                app_id: "com.google.Chrome".to_owned(),
            },
            IndicatorApp {
                pid: 2,
                app_id: "com.tinyspeck.slackmacgap".to_owned(),
            },
        ];
        let lines = text(&Menu::build(&shown, PRESENT, &by_id));
        assert!(
            lines.contains(&"*1   Chrome, slackmacgap".to_owned()),
            "{lines:?}"
        );
    }

    #[test]
    fn monitor_groups_are_separated_and_every_visible_workspace_is_checked() {
        let mut shown = indicator(&[("1", true), ("3", false), ("2", true), ("4", true)]);
        shown.workspaces[2].monitor = 1;
        shown.workspaces[2].focused = false;
        shown.workspaces[3].monitor = 2;
        shown.workspaces[3].focused = false;
        let lines = text(&Menu::build(&shown, PRESENT, &by_id));
        assert_eq!(
            lines[1..9],
            ["-", "*1", "3", "-", "*2", "-", "*4", "-"],
            "{lines:?}"
        );
    }

    #[test]
    fn one_monitor_has_no_separator_among_its_workspaces() {
        let shown = indicator(&[("1", false), ("2", true), ("C", false)]);
        let lines = text(&Menu::build(&shown, PRESENT, &by_id));
        assert_eq!(lines[1..6], ["-", "1", "*2", "C", "-"], "{lines:?}");
    }

    fn indicator(names: &[(&str, bool)]) -> Indicator {
        let mut workspaces = Vec::new();
        for (name, visible) in names {
            workspaces.push(IndicatorWorkspace {
                name: (*name).to_owned(),
                visible: *visible,
                monitor: 0,
                focused: *visible,
                apps: Vec::new(),
            });
        }
        Indicator {
            workspaces,
            update: crate::seams::UpdateDisplay::Idle,
            mode: None,
            config_error: None,
        }
    }

    /// The menu as text: `-` a separator, `~` a label, `*` a checked item, `x` a
    /// disabled one.
    fn text(menu: &Menu) -> Vec<String> {
        let mut lines = Vec::new();
        for entry in menu.entries() {
            lines.push(match entry {
                MenuEntry::Separator => "-".to_owned(),
                MenuEntry::Label(text) => format!("~{text}"),
                MenuEntry::Item(item) => {
                    let mark = match (item.checked, item.enabled) {
                        (true, _) => "*",
                        (false, false) => "x",
                        (false, true) => "",
                    };
                    format!("{mark}{}", item.title)
                }
            });
        }
        lines
    }

    fn version() -> String {
        format!("~micwm {}", env!("CARGO_PKG_VERSION"))
    }

    #[test]
    fn the_workspaces_come_first_in_order_with_the_visible_one_checked() {
        let menu = Menu::build(
            &indicator(&[("1", false), ("2", true), ("C", false)]),
            PRESENT,
            &by_id,
        );
        let expected = [
            &version(),
            "-",
            "1",
            "*2",
            "C",
            "-",
            "Settings…",
            "Open Config",
            "Reload Config",
            "Show Logs",
            "Check for Updates…",
            "-",
            "Start at Login",
            "*Share Anonymous Usage",
            "Send Crash Reports",
            "Restart micwm",
            "Quit micwm",
        ];
        assert_eq!(text(&menu), expected);
    }

    #[test]
    fn without_workspaces_no_two_separators_meet() {
        let menu = Menu::build(&Indicator::default(), PRESENT, &by_id);
        assert_eq!(
            text(&menu)[..3],
            [version(), "-".to_owned(), "Settings…".to_owned()]
        );
    }

    #[test]
    fn show_logs_is_disabled_without_a_log_file() {
        let menu = Menu::build(
            &indicator(&[("1", true)]),
            Files {
                logs: Logs::Missing,
                login: Login::Off,
                telemetry: DEFAULTS,
            },
            &by_id,
        );
        assert!(text(&menu).contains(&"xShow Logs".to_owned()));
    }

    #[test]
    fn a_config_error_shows_below_reload() {
        let mut shown = indicator(&[("1", true)]);
        shown.config_error = Some("init.lua:2: unknown command `clsoe`".to_owned());
        let lines = text(&Menu::build(&shown, PRESENT, &by_id));
        let reload = lines
            .iter()
            .position(|line| line == "Reload Config")
            .unwrap();
        assert_eq!(
            lines[reload + 1],
            "~Config error: init.lua:2: unknown command `clsoe`"
        );
    }

    #[test]
    fn each_item_maps_to_its_action() {
        let menu = Menu::build(&indicator(&[("1", true), ("back", false)]), PRESENT, &by_id);
        let mut actions = Vec::new();
        for entry in menu.entries() {
            if let MenuEntry::Item(item) = entry {
                actions.push(menu.action(item.id).cloned().unwrap());
            }
        }
        assert_eq!(
            actions,
            vec![
                MenuAction::Workspace("1".to_owned()),
                // A workspace named `back` is that workspace, not the previous one.
                MenuAction::Workspace("back".to_owned()),
                MenuAction::Settings,
                MenuAction::OpenConfig,
                MenuAction::ReloadConfig,
                MenuAction::ShowLogs,
                MenuAction::Check,
                MenuAction::StartAtLogin,
                MenuAction::Share(Sharing::Usage),
                MenuAction::Share(Sharing::Crashes),
                MenuAction::Restart,
                MenuAction::Quit,
            ]
        );
    }

    #[test]
    fn an_id_the_menu_did_not_give_has_no_action() {
        let menu = Menu::build(&Indicator::default(), PRESENT, &by_id);
        assert_eq!(menu.action(MenuId(100)), None);
        assert_eq!(menu.action(MenuId(u32::MAX)), None);
    }

    #[test]
    fn a_long_error_is_cut_to_its_first_line_and_a_width() {
        assert_eq!(error_label("a\nb"), "Config error: a");
        let long = "x".repeat(ERROR_WIDTH + 5);
        let label = error_label(&long);
        assert_eq!(label, format!("Config error: {}…", "x".repeat(ERROR_WIDTH)));
        let exact = "é".repeat(ERROR_WIDTH);
        assert_eq!(error_label(&exact), format!("Config error: {exact}"));
    }

    #[test]
    fn a_missing_config_is_written_with_its_directory_and_an_existing_one_kept() {
        let dir = TempDir::new();
        let path = dir.path().join("micwm").join("init.lua");
        assert_eq!(ensure_config(&path).unwrap(), Created::Written);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            micwm_config::DEFAULT_INIT_LUA
        );
        fs::write(&path, "-- mine\n").unwrap();
        assert_eq!(ensure_config(&path).unwrap(), Created::Existing);
        assert_eq!(fs::read_to_string(&path).unwrap(), "-- mine\n");
    }

    #[test]
    fn a_config_that_cannot_be_created_is_an_error() {
        let dir = TempDir::new();
        let blocker = dir.path().join("file");
        fs::write(&blocker, "").unwrap();
        // The directory would have to be a file that exists.
        assert!(ensure_config(&blocker.join("init.lua")).is_err());
    }

    #[test]
    fn open_falls_back_to_the_text_editor_and_logs_go_to_console() {
        let config = Path::new("/c/init.lua");
        let tries = open_config_args(config);
        assert_eq!(tries[0], vec![OsString::from("/c/init.lua")]);
        assert_eq!(
            tries[1],
            vec![OsString::from("-t"), OsString::from("/c/init.lua")]
        );
        let logs = show_logs_args(Path::new("/l/micwm.log"));
        assert_eq!(
            logs,
            vec![vec![
                OsString::from("-a"),
                OsString::from("Console"),
                OsString::from("/l/micwm.log"),
            ]]
        );
    }

    #[test]
    fn a_menu_choice_reaches_the_daemon_queue() {
        let (daemon, inputs) = crate::queue::queue();
        let after_stop = Rc::new(Cell::new(AfterStop::Exit));
        let context = MenuContext {
            daemon,
            config: PathBuf::from("/none/init.lua"),
            log: PathBuf::from("/none/micwm.log"),
            after_stop: Rc::clone(&after_stop),
            plist: PathBuf::from("/none/a.plist"),
            set_login: Box::new(|_| Ok(())),
            telemetry: PathBuf::from("/none/telemetry.json"),
            telemetry_env: Env::Allowed,
            open_settings: Rc::new(|| {}),
            refresh_menu: MenuRefresh::default(),
        };
        assert_eq!(
            context.files(),
            Files {
                logs: Logs::Missing,
                login: Login::Off,
                telemetry: DEFAULTS,
            }
        );
        context.perform(MenuAction::Workspace("3".to_owned()));
        context.perform(MenuAction::ReloadConfig);
        context.perform(MenuAction::Quit);
        assert_eq!(after_stop.get(), AfterStop::Exit, "quit is no restart");
        context.perform(MenuAction::Restart);
        assert_eq!(after_stop.get(), AfterStop::Restart);
        let got: Vec<String> = inputs
            .try_iter()
            .map(|input| format!("{input:?}"))
            .collect();
        assert_eq!(got.len(), 4);
        assert_eq!(got[0], "Command(Workspace(\"3\"))");
        assert!(
            got[1].starts_with("Request { request: Reload"),
            "{}",
            got[1]
        );
        assert_eq!(got[2..], ["Shutdown", "Shutdown"]);
    }

    #[test]
    fn a_choice_after_the_daemon_stopped_is_dropped() {
        let (daemon, inputs) = crate::queue::queue();
        drop(inputs);
        let context = MenuContext {
            daemon,
            config: PathBuf::from("/none/init.lua"),
            log: PathBuf::from("/none/micwm.log"),
            after_stop: Rc::new(Cell::new(AfterStop::Exit)),
            plist: PathBuf::from("/none/a.plist"),
            set_login: Box::new(|_| Ok(())),
            telemetry: PathBuf::from("/none/telemetry.json"),
            telemetry_env: Env::Allowed,
            open_settings: Rc::new(|| {}),
            refresh_menu: MenuRefresh::default(),
        };
        context.perform(MenuAction::Quit);
    }

    /// A context whose `set_login` writes or removes `plist` and records the calls,
    /// failing when `fails` is set.
    fn login_context(dir: &TempDir, fails: bool) -> (MenuContext, Rc<RefCell<Vec<Login>>>) {
        let (daemon, _inputs) = crate::queue::queue();
        let plist = dir.path().join("a.plist");
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&calls);
        let written = plist.clone();
        let set_login: SetLogin = Box::new(move |login| {
            seen.borrow_mut().push(login);
            if fails {
                return Err("cannot write a.plist".to_owned());
            }
            match login {
                Login::On => fs::write(&written, "").map_err(|error| error.to_string()),
                Login::Off => fs::remove_file(&written).map_err(|error| error.to_string()),
            }
        });
        let context = MenuContext {
            daemon,
            config: PathBuf::from("/none/init.lua"),
            log: PathBuf::from("/none/micwm.log"),
            after_stop: Rc::new(Cell::new(AfterStop::Exit)),
            plist,
            set_login,
            telemetry: dir.path().join("telemetry.json"),
            telemetry_env: Env::Allowed,
            open_settings: Rc::new(|| {}),
            refresh_menu: MenuRefresh::default(),
        };
        (context, calls)
    }

    #[test]
    fn settings_calls_the_opener() {
        let dir = TempDir::new();
        let (context, _logins) = login_context(&dir, false);
        let opened = Rc::new(Cell::new(0));
        let count = Rc::clone(&opened);
        let context = MenuContext {
            open_settings: Rc::new(move || count.set(count.get() + 1)),
            ..context
        };
        context.perform(MenuAction::Settings);
        assert_eq!(opened.get(), 1);
    }

    #[test]
    fn start_at_login_is_checked_with_the_agent_and_toggles_it() {
        let dir = TempDir::new();
        let (context, calls) = login_context(&dir, false);
        let checked = |context: &MenuContext| {
            let menu = Menu::build(&Indicator::default(), context.files(), &by_id);
            text(&menu).contains(&"*Start at Login".to_owned())
        };
        assert!(!checked(&context));
        context.perform(MenuAction::StartAtLogin);
        assert!(checked(&context));
        context.perform(MenuAction::StartAtLogin);
        assert!(!checked(&context));
        assert_eq!(*calls.borrow(), [Login::On, Login::Off]);
    }

    #[test]
    fn the_telemetry_items_show_and_flip_the_file() {
        let dir = TempDir::new();
        let (context, _calls) = login_context(&dir, false);
        let lines = |context: &MenuContext| {
            let menu = Menu::build(&Indicator::default(), context.files(), &by_id);
            let lines = text(&menu);
            let at = lines.iter().position(|l| l == "Start at Login").unwrap();
            lines[at + 1..at + 3].to_vec()
        };
        assert_eq!(
            lines(&context),
            ["*Share Anonymous Usage", "Send Crash Reports"]
        );
        context.perform(MenuAction::Share(Sharing::Usage));
        context.perform(MenuAction::Share(Sharing::Crashes));
        assert_eq!(
            lines(&context),
            ["Share Anonymous Usage", "*Send Crash Reports"]
        );
        let saved = settings::read(&context.telemetry);
        assert!(!saved.usage && saved.crashes);
    }

    #[test]
    fn the_menu_is_rebuilt_after_a_choice_that_changes_a_checkmark() {
        let rebuilt = [
            MenuAction::StartAtLogin,
            MenuAction::Share(Sharing::Usage),
            MenuAction::Share(Sharing::Crashes),
        ];
        for action in rebuilt {
            assert!(action.changes_checkmark(), "{action:?}");
        }
        let kept = [
            MenuAction::Check,
            MenuAction::Settings,
            MenuAction::OpenConfig,
            MenuAction::ReloadConfig,
            MenuAction::ShowLogs,
            MenuAction::Restart,
            MenuAction::Quit,
            MenuAction::Workspace("1".to_owned()),
        ];
        for action in kept {
            assert!(!action.changes_checkmark(), "{action:?}");
        }
    }

    #[test]
    fn a_refusing_environment_disables_the_telemetry_items() {
        let dir = TempDir::new();
        let (mut context, _calls) = login_context(&dir, false);
        context.telemetry_env = Env::Refused;
        let menu = Menu::build(&Indicator::default(), context.files(), &by_id);
        let lines = text(&menu);
        assert!(
            lines.contains(&"xShare Anonymous Usage".to_owned()),
            "{lines:?}"
        );
        assert!(
            lines.contains(&"xSend Crash Reports".to_owned()),
            "{lines:?}"
        );
    }

    #[test]
    fn a_telemetry_file_that_cannot_be_written_stays_as_it_was() {
        let dir = TempDir::new();
        let (mut context, _calls) = login_context(&dir, false);
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "").unwrap();
        context.telemetry = blocker.join("telemetry.json");
        context.perform(MenuAction::Share(Sharing::Usage));
        assert!(context.files().telemetry.consent.usage);
    }

    #[test]
    fn a_failed_toggle_leaves_the_state_as_it_was() {
        let dir = TempDir::new();
        let (context, calls) = login_context(&dir, true);
        context.perform(MenuAction::StartAtLogin);
        assert_eq!(*calls.borrow(), [Login::On]);
        assert_eq!(context.files().login, Login::Off);
    }

    #[test]
    fn the_menu_opens_the_exact_offer_for_review() -> anyhow::Result<()> {
        use crate::seams::UpdateDisplay;
        use micwm_ipc::Distribution;
        let version: crate::update::Version = "0.2.0".parse()?;
        let mut shown = Indicator::default();
        for method in [
            Distribution::Direct,
            Distribution::Homebrew,
            Distribution::Manual,
        ] {
            shown.update = UpdateDisplay::Result(version.view("0.1.0".parse()?, method));
            anyhow::ensure!(shown.update.available());
            let menu = Menu::build(&shown, PRESENT, &by_id);
            anyhow::ensure!(
                menu.actions
                    .contains(&MenuAction::Review(shown.update.clone()))
            );
            anyhow::ensure!(menu.actions.contains(&MenuAction::Check));
        }
        shown.update = UpdateDisplay::Busy("Verifying…".into());
        let menu = Menu::build(&shown, PRESENT, &by_id);
        anyhow::ensure!(!menu.actions.contains(&MenuAction::Check));
        shown.update = UpdateDisplay::Failed(micwm_ipc::UpdateAction::Check, "offline".into());
        let menu = Menu::build(&shown, PRESENT, &by_id);
        anyhow::ensure!(menu.actions.contains(&MenuAction::Check));
        Ok(())
    }
}
