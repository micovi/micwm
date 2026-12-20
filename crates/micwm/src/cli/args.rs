//! Command line parsing. Small enough to do by hand.

use std::fmt;

/// The help text.
pub const USAGE: &str = "\
micwm - a minimalist tiling window manager for macOS

Usage: micwm [--json] <command>

Window commands (the same text works in init.lua bindings):
  focus left|right|up|down|next|prev|<target>
  move left|right|up|down          swap <target>
  resize left|right|up|down <percent>
  zoom | float | close             split left|right|up|down
  retile                           put windows moved by hand back in place
  workspace <name>|back            back: the workspace shown before
  move-to-workspace <name> [--follow]
                                   --follow: go along with the window
  move-app <bundle-id> <name>      send every window of an app to a workspace
  focus-monitor left|right|up|down|next|prev
  move-to-monitor left|right|up|down|next|prev
                                   send the focused window to that monitor
  move-workspace-to-monitor left|right|up|down|next|prev
                                   show the focused workspace on that monitor
  layout bsp|niri                  mode <name>
  settings                         open the settings window
  exec <shell command>             run it with /bin/sh -c, without waiting

Queries:
  ls [windows|workspaces]          list windows and workspaces, and the
                                   monitors when there are several
  inspect <target>                 describe one window or workspace
  whoami                           the window this command runs in
  events                           print events as they happen

Updates:
  update check                     look for a newer stable release
  update install                   verify and install, restarting if running
  update recover                   restore from a retained update backup

Telemetry (anonymous; see Privacy in the README):
  telemetry status                 what is shared, and whether anything is sent
  telemetry usage on|off           version, macOS and language once a day (on
                                   by default)
  telemetry crashes on|off         where micwm crashed or an update failed
                                   (off by default)

Daemon:
  sync                             reconcile with the windows that exist
  reload                           load init.lua again
  server run|start|status|stop     run here, start in the background, query,
                                   or stop the daemon
  onboarding [--here]              the setup window; --here: in this process
  service install|uninstall|status start micwm at login through launchd, stop
                                   that, or show where it stands; install
                                   runs from inside micwm.app only
  debug windows                    list every window and how it classifies;
                                   needs no daemon and changes nothing
  debug dump-window [--pid <pid>]  dump the focused window of the frontmost app,
                                   or of <pid>, as a classification fixture

Options of `server status`:
  -v, --verbose  also list the recent Accessibility failures

Options of `server run`:
  --dry-run      log frame writes, focus changes, and closes instead of
                 carrying them out; registers no hotkeys
  --no-hotkeys   register no hotkeys
  -v, --verbose  log every input and effect

Targets: focused, window:<id>, workspace:<id>, #<position>, or a name.

Default keys, when ~/.config/micwm/init.lua does not exist: alt-h/j/k/l focus,
alt-shift-h/j/k/l move, alt-1..9 workspace, alt-shift-1..9 move-to-workspace,
alt-tab workspace back, alt-f zoom, alt-shift-space float, alt-r mode resize.

Opened from the Finder (no arguments, no terminal), micwm.app offers to move
itself to Applications when it runs from a disk image, opens the setup window
when the daemon runs, and otherwise starts the daemon.

Options:
  --json         print the daemon's answer as one line of JSON
  -h, --help     show this help
  -V, --version  show the version

Environment:
  MICWM_SOCKET   the daemon's socket, instead of micwm-<uid>.sock in the
                 per-user temp dir (getconf DARWIN_USER_TEMP_DIR)
  MICWM_STATE    the state file, instead of ~/.local/state/micwm/state.json;
                 layout.json, the arrangement kept across restarts, sits next
                 to it
  MICWM_CONFIG   the config file, instead of ~/.config/micwm/init.lua
  DO_NOT_TRACK   any value but 0 turns telemetry off, as does
                 MICWM_TELEMETRY=0; the choices are kept in telemetry.json
                 next to the state file
";

/// Where `onboarding` shows the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In `micwm.app` when it can, otherwise in this process.
    Auto,
    /// In this process.
    Here,
}

/// What `service` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceCommand {
    /// Write the launch agent and load it.
    Install,
    /// Unload the launch agent and remove it.
    Uninstall,
    /// Say whether it is installed and loaded.
    Status,
}

/// Which telemetry a `telemetry` switch changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sharing {
    /// `first_run`, `active`, `updated`.
    Usage,
    /// `crash`, `update_failed`.
    Crashes,
}

/// What `telemetry` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TelemetryCommand {
    /// Show the choices.
    Status,
    /// Turn one kind on (`true`) or off.
    Set(Sharing, bool),
}

/// What `ls` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Windows, then workspaces.
    All,
    /// Windows only.
    Windows,
    /// Workspaces only.
    Workspaces,
}

/// How much `server status` shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// Counts only.
    Summary,
    /// Also the list of recent failures.
    Full,
}

/// How answers are printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Aligned text for people.
    Human,
    /// The daemon's JSON, one message per line.
    Json,
}

/// What `server run` does with frame writes, focus changes, and closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writes {
    /// Carries them out.
    Real,
    /// Logs them. Implies [`HotkeyMode::Off`].
    DryRun,
}

/// Whether `server run` registers the key bindings with the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyMode {
    /// Registers them.
    Register,
    /// Registers nothing; commands come from the socket only.
    Off,
}

/// How much `server run` logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verbosity {
    /// Errors and lifecycle lines.
    Quiet,
    /// Also every input and effect.
    Verbose,
}

/// The options of `server run`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOptions {
    /// What happens to writes.
    pub writes: Writes,
    /// Whether hotkeys are registered. Always off in a dry run.
    pub hotkeys: HotkeyMode,
    /// How much is logged.
    pub verbosity: Verbosity,
}

impl Default for RunOptions {
    /// A normal run: real writes, hotkeys, quiet.
    fn default() -> Self {
        Self {
            writes: Writes::Real,
            hotkeys: HotkeyMode::Register,
            verbosity: Verbosity::Quiet,
        }
    }
}

/// What the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Check for or explicitly install a release.
    Update(micwm_ipc::UpdateAction),
    /// Recover from the retained old copy after an interrupted install.
    Recover,
    /// Print the help text.
    Help,
    /// Print the version.
    Version,
    /// Send command text to the daemon.
    Command(String),
    /// List windows and workspaces.
    Ls(Scope),
    /// Describe a target.
    Inspect(String),
    /// Find the caller's window.
    Whoami,
    /// Follow the event stream.
    Events,
    /// Full reconcile.
    Sync,
    /// Load the config again.
    Reload,
    /// Run the daemon in this process.
    ServerRun(RunOptions),
    /// Start the daemon in the background: through its launch agent when one is
    /// installed, otherwise as a detached process.
    ServerStart,
    /// Ask the daemon how it is.
    ServerStatus(Detail),
    /// Stop the daemon.
    ServerStop,
    /// List every window with its classification, without a daemon.
    DebugWindows,
    /// Dump a window's attributes; the arguments go to the integrator's seam.
    DumpWindow(Vec<String>),
    /// Show the setup window.
    Onboarding(Place),
    /// Install, uninstall, or query the launch agent.
    Service(ServiceCommand),
    /// Show or change what telemetry may send.
    Telemetry(TelemetryCommand),
    /// What opening `micwm.app` from the Finder does. Not typed: chosen when there are
    /// no arguments and no terminal.
    Open,
}

/// A parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// What to do.
    pub action: Action,
    /// How to print the answer.
    pub format: Format,
}

/// A command line that makes no sense. The message says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

fn usage(message: impl Into<String>) -> UsageError {
    UsageError(message.into())
}

/// Parses the arguments after the program name.
///
/// `--json`, `--help`, and `--version` may stand anywhere. Other options belong to
/// `server run` and `debug dump-window`. Words that are not a query or daemon
/// subcommand are joined with spaces and sent to the daemon as command text.
///
/// # Errors
///
/// [`UsageError`] for an unknown option, a missing or surplus argument, or no command.
pub fn parse(args: &[String]) -> Result<Invocation, UsageError> {
    let mut format = Format::Human;
    let mut early = None;
    let mut words: Vec<&str> = Vec::new();
    for (index, arg) in args.iter().enumerate() {
        match arg.as_str() {
            "--json" => format = Format::Json,
            "--help" | "-h" => early = early.or(Some(Action::Help)),
            "--version" | "-V" => early = early.or(Some(Action::Version)),
            // Everything after `exec` is the shell command, options included.
            "exec" if words.is_empty() => {
                words.extend(args.iter().skip(index).map(String::as_str));
                break;
            }
            word => words.push(word),
        }
    }
    let action = match early {
        Some(action) => action,
        None => parse_words(&words)?,
    };
    Ok(Invocation { action, format })
}

fn parse_words(words: &[&str]) -> Result<Action, UsageError> {
    match words.split_first() {
        Some((&"server", rest)) => parse_server(rest),
        Some((&"update", rest)) => parse_update(rest),
        Some((&"debug", rest)) => parse_debug(rest),
        Some((&"onboarding", rest)) => parse_onboarding(rest),
        Some((&"service", rest)) => parse_service(rest),
        Some((&"telemetry", rest)) => parse_telemetry(rest),
        // The `--follow` of `move-to-workspace` belongs to the command text; the daemon
        // rejects other words that start with `--` there. The words of `exec` are joined
        // with spaces, like ssh does: quote the whole line to keep its quotes.
        Some((&("move-to-workspace" | "exec"), _)) => Ok(Action::Command(words.join(" "))),
        Some((first, rest)) => {
            reject_options(words)?;
            parse_plain(first, rest, words)
        }
        None => Err(usage("no command given")),
    }
}

/// The subcommands that take no options of their own.
fn parse_plain(first: &str, rest: &[&str], words: &[&str]) -> Result<Action, UsageError> {
    match first {
        "help" => Ok(Action::Help),
        "ls" => parse_ls(rest),
        "inspect" => match rest {
            [target] => Ok(Action::Inspect((*target).to_owned())),
            _ => Err(usage("`inspect` takes exactly one target")),
        },
        "whoami" => bare("whoami", rest, Action::Whoami),
        "events" => bare("events", rest, Action::Events),
        "sync" => bare("sync", rest, Action::Sync),
        "reload" => bare("reload", rest, Action::Reload),
        _ => Ok(Action::Command(words.join(" "))),
    }
}

/// Fails on the first word that looks like a long option. A single dash is left alone:
/// `resize left -5` is command text.
fn reject_options(words: &[&str]) -> Result<(), UsageError> {
    for word in words {
        if word.starts_with("--") {
            return Err(usage(format!("unknown option `{word}`")));
        }
    }
    Ok(())
}

fn parse_onboarding(rest: &[&str]) -> Result<Action, UsageError> {
    match rest {
        [] => Ok(Action::Onboarding(Place::Auto)),
        ["--here"] => Ok(Action::Onboarding(Place::Here)),
        _ => {
            reject_options(rest)?;
            Err(usage("`onboarding` takes no arguments"))
        }
    }
}

fn parse_service(rest: &[&str]) -> Result<Action, UsageError> {
    reject_options(rest)?;
    let command = match rest {
        ["install"] => ServiceCommand::Install,
        ["uninstall"] => ServiceCommand::Uninstall,
        ["status"] => ServiceCommand::Status,
        _ => {
            return Err(usage("`service` takes `install`, `uninstall`, or `status`"));
        }
    };
    Ok(Action::Service(command))
}

fn parse_telemetry(rest: &[&str]) -> Result<Action, UsageError> {
    reject_options(rest)?;
    let sharing = match rest {
        ["status"] => return Ok(Action::Telemetry(TelemetryCommand::Status)),
        ["usage", _] => Sharing::Usage,
        ["crashes", _] => Sharing::Crashes,
        _ => {
            return Err(usage(
                "`telemetry` takes `status`, `usage on|off`, or `crashes on|off`",
            ));
        }
    };
    let on = match rest.get(1) {
        Some(&"on") => true,
        Some(&"off") => false,
        _ => {
            return Err(usage(format!(
                "`telemetry {}` takes `on` or `off`",
                rest[0]
            )));
        }
    };
    Ok(Action::Telemetry(TelemetryCommand::Set(sharing, on)))
}

fn bare(name: &str, rest: &[&str], action: Action) -> Result<Action, UsageError> {
    if rest.is_empty() {
        Ok(action)
    } else {
        Err(usage(format!("`{name}` takes no arguments")))
    }
}

fn parse_ls(rest: &[&str]) -> Result<Action, UsageError> {
    match rest {
        [] => Ok(Action::Ls(Scope::All)),
        ["windows"] => Ok(Action::Ls(Scope::Windows)),
        ["workspaces"] => Ok(Action::Ls(Scope::Workspaces)),
        _ => Err(usage("`ls` takes `windows`, `workspaces`, or nothing")),
    }
}

fn parse_update(rest: &[&str]) -> Result<Action, UsageError> {
    use micwm_ipc::UpdateAction;
    if let ["check"] = rest {
        return Ok(Action::Update(UpdateAction::Check));
    }
    if let ["install"] = rest {
        return Ok(Action::Update(UpdateAction::Install));
    }
    if let ["recover"] = rest {
        return Ok(Action::Recover);
    }
    Err(usage("`update` takes `check`, `install`, or `recover`"))
}

fn parse_server(rest: &[&str]) -> Result<Action, UsageError> {
    if let ["run", options @ ..] = rest {
        return parse_run(options).map(Action::ServerRun);
    }
    if let ["status", options @ ..] = rest {
        return parse_status(options).map(Action::ServerStatus);
    }
    reject_options(rest)?;
    match rest {
        ["start"] => Ok(Action::ServerStart),
        ["stop"] => Ok(Action::ServerStop),
        _ => Err(usage("`server` takes `run`, `start`, `status`, or `stop`")),
    }
}

fn parse_status(options: &[&str]) -> Result<Detail, UsageError> {
    let mut detail = Detail::Summary;
    for option in options {
        match *option {
            "--verbose" | "-v" => detail = Detail::Full,
            other => {
                return Err(usage(format!(
                    "`server status` takes `--verbose`, not `{other}`"
                )));
            }
        }
    }
    Ok(detail)
}

fn parse_run(options: &[&str]) -> Result<RunOptions, UsageError> {
    let mut run = RunOptions::default();
    for option in options {
        match *option {
            "--dry-run" => run.writes = Writes::DryRun,
            "--no-hotkeys" => run.hotkeys = HotkeyMode::Off,
            "--verbose" | "-v" => run.verbosity = Verbosity::Verbose,
            other => {
                return Err(usage(format!(
                    "`server run` takes `--dry-run`, `--no-hotkeys`, and `--verbose`, \
                     not `{other}`"
                )));
            }
        }
    }
    match run.writes {
        Writes::DryRun => run.hotkeys = HotkeyMode::Off,
        Writes::Real => {}
    }
    Ok(run)
}

fn parse_debug(rest: &[&str]) -> Result<Action, UsageError> {
    match rest.split_first() {
        Some((&"windows", args)) if !args.is_empty() => {
            reject_options(args)?;
            Err(usage("`debug windows` takes no arguments"))
        }
        Some((&"windows", _)) => Ok(Action::DebugWindows),
        Some((&"dump-window", args)) => Ok(Action::DumpWindow(
            args.iter().map(|arg| (*arg).to_owned()).collect(),
        )),
        Some(_) | None => Err(usage("`debug` takes `windows` or `dump-window`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_line(line: &str) -> Result<Invocation, UsageError> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }

    fn action(line: &str) -> Action {
        let invocation = parse_line(line).unwrap();
        assert_eq!(invocation.format, Format::Human, "{line}");
        invocation.action
    }

    fn error(line: &str) -> String {
        parse_line(line).unwrap_err().to_string()
    }

    #[test]
    fn update_grammar() -> anyhow::Result<()> {
        for (verb, action) in [
            ("check", micwm_ipc::UpdateAction::Check),
            ("install", micwm_ipc::UpdateAction::Install),
        ] {
            let got = parse_line(&format!("update {verb} --json"))?;
            anyhow::ensure!(got.action == Action::Update(action));
            anyhow::ensure!(got.format == Format::Json);
        }
        anyhow::ensure!(parse_line("update install --force").is_err());
        anyhow::ensure!(parse_line("update").is_err());
        anyhow::ensure!(parse_line("update check now").is_err());
        Ok(())
    }

    #[test]
    fn onboarding_takes_only_here() {
        assert_eq!(action("onboarding"), Action::Onboarding(Place::Auto));
        assert_eq!(action("onboarding --here"), Action::Onboarding(Place::Here));
        assert_eq!(error("onboarding --x"), "unknown option `--x`");
        assert_eq!(error("onboarding x"), "`onboarding` takes no arguments");
    }

    #[test]
    fn settings_goes_to_the_daemon_as_a_command() {
        assert_eq!(action("settings"), Action::Command("settings".to_owned()));
    }

    #[test]
    fn other_words_are_command_text() {
        assert_eq!(
            action("focus left"),
            Action::Command("focus left".to_owned())
        );
        assert_eq!(
            action("resize left -5"),
            Action::Command("resize left -5".to_owned())
        );
        assert_eq!(action("zoom"), Action::Command("zoom".to_owned()));
        assert_eq!(
            action("workspace back"),
            Action::Command("workspace back".to_owned())
        );
        for line in [
            "move-to-workspace web --follow",
            "move-to-workspace --follow web",
        ] {
            assert_eq!(action(line), Action::Command(line.to_owned()), "{line}");
        }
        assert_eq!(
            parse_line("move-to-workspace web --follow --json"),
            Ok(Invocation {
                action: Action::Command("move-to-workspace web --follow".to_owned()),
                format: Format::Json,
            })
        );
    }

    #[test]
    fn exec_takes_every_word_after_it_verbatim() {
        assert_eq!(
            action("exec open -a Terminal"),
            Action::Command("exec open -a Terminal".to_owned())
        );
        assert_eq!(
            action("exec ls -h --json --version"),
            Action::Command("exec ls -h --json --version".to_owned())
        );
        assert_eq!(
            parse_line("--json exec say hi"),
            Ok(Invocation {
                action: Action::Command("exec say hi".to_owned()),
                format: Format::Json,
            })
        );
        let quoted = [
            "exec".to_owned(),
            "open -a \"Visual Studio Code\"".to_owned(),
        ];
        assert_eq!(
            parse(&quoted).map(|invocation| invocation.action),
            Ok(Action::Command(
                "exec open -a \"Visual Studio Code\"".to_owned()
            ))
        );
        assert_eq!(action("exec"), Action::Command("exec".to_owned()));
        assert_eq!(
            action("focus exec"),
            Action::Command("focus exec".to_owned())
        );
    }

    #[test]
    fn queries_and_daemon_subcommands() {
        let cases = [
            ("ls", Action::Ls(Scope::All)),
            ("ls windows", Action::Ls(Scope::Windows)),
            ("ls workspaces", Action::Ls(Scope::Workspaces)),
            ("inspect focused", Action::Inspect("focused".to_owned())),
            ("whoami", Action::Whoami),
            ("events", Action::Events),
            ("sync", Action::Sync),
            ("reload", Action::Reload),
            ("server run", Action::ServerRun(RunOptions::default())),
            ("debug windows", Action::DebugWindows),
            (
                "debug dump-window --pid 412",
                Action::DumpWindow(vec!["--pid".to_owned(), "412".to_owned()]),
            ),
            ("server status", Action::ServerStatus(Detail::Summary)),
            ("server status -v", Action::ServerStatus(Detail::Full)),
            (
                "server status --verbose",
                Action::ServerStatus(Detail::Full),
            ),
            ("server stop", Action::ServerStop),
            ("server start", Action::ServerStart),
            ("service install", Action::Service(ServiceCommand::Install)),
            (
                "service uninstall",
                Action::Service(ServiceCommand::Uninstall),
            ),
            ("service status", Action::Service(ServiceCommand::Status)),
            (
                "telemetry status",
                Action::Telemetry(TelemetryCommand::Status),
            ),
            (
                "telemetry usage off",
                Action::Telemetry(TelemetryCommand::Set(Sharing::Usage, false)),
            ),
            (
                "telemetry crashes on",
                Action::Telemetry(TelemetryCommand::Set(Sharing::Crashes, true)),
            ),
            ("debug dump-window", Action::DumpWindow(vec![])),
            (
                "debug dump-window 412",
                Action::DumpWindow(vec!["412".to_owned()]),
            ),
        ];
        for (line, expected) in cases {
            assert_eq!(action(line), expected, "{line}");
        }
    }

    #[test]
    fn server_run_options_combine_and_a_dry_run_never_registers_hotkeys() {
        let run = |line: &str| match action(line) {
            Action::ServerRun(options) => options,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(
            run("server run --no-hotkeys"),
            RunOptions {
                hotkeys: HotkeyMode::Off,
                ..RunOptions::default()
            }
        );
        for line in ["server run -v", "server run --verbose"] {
            assert_eq!(run(line).verbosity, Verbosity::Verbose, "{line}");
        }
        let dry = RunOptions {
            writes: Writes::DryRun,
            hotkeys: HotkeyMode::Off,
            verbosity: Verbosity::Quiet,
        };
        assert_eq!(run("server run --dry-run"), dry);
        assert_eq!(run("server run --dry-run --no-hotkeys"), dry);
        assert_eq!(
            run("server run -v --dry-run"),
            RunOptions {
                verbosity: Verbosity::Verbose,
                ..dry
            }
        );
    }

    #[test]
    fn json_may_stand_anywhere() {
        for line in [
            "--json ls windows",
            "ls --json windows",
            "ls windows --json",
        ] {
            assert_eq!(
                parse_line(line),
                Ok(Invocation {
                    action: Action::Ls(Scope::Windows),
                    format: Format::Json
                }),
                "{line}"
            );
        }
    }

    #[test]
    fn help_and_version_win_over_everything_else() {
        for line in ["--help", "-h", "help", "focus --help", "--help --version"] {
            assert_eq!(action(line), Action::Help, "{line}");
        }
        for line in ["--version", "-V", "ls -V", "--version --help"] {
            assert_eq!(action(line), Action::Version, "{line}");
        }
    }

    #[test]
    fn mistakes_are_named() {
        let server = "`server` takes `run`, `start`, `status`, or `stop`";
        let service = "`service` takes `install`, `uninstall`, or `status`";
        let telemetry = "`telemetry` takes `status`, `usage on|off`, or `crashes on|off`";
        let cases = [
            ("", "no command given"),
            ("--json", "no command given"),
            ("ls --jsno", "unknown option `--jsno`"),
            ("ls doors", "`ls` takes `windows`, `workspaces`, or nothing"),
            ("inspect", "`inspect` takes exactly one target"),
            ("inspect a b", "`inspect` takes exactly one target"),
            ("whoami now", "`whoami` takes no arguments"),
            ("events all", "`events` takes no arguments"),
            ("sync x", "`sync` takes no arguments"),
            ("reload x", "`reload` takes no arguments"),
            ("server", server),
            ("service", service),
            ("service start", service),
            ("service install now", service),
            ("service install --yes", "unknown option `--yes`"),
            ("server restart", server),
            ("telemetry", telemetry),
            ("telemetry status now", telemetry),
            ("telemetry usage", telemetry),
            (
                "telemetry usage maybe",
                "`telemetry usage` takes `on` or `off`",
            ),
            (
                "telemetry crashes yes",
                "`telemetry crashes` takes `on` or `off`",
            ),
            ("telemetry crashes on --now", "unknown option `--now`"),
            ("debug", "`debug` takes `windows` or `dump-window`"),
            (
                "debug dump-tree",
                "`debug` takes `windows` or `dump-window`",
            ),
            ("debug windows all", "`debug windows` takes no arguments"),
            ("debug windows --pid 1", "unknown option `--pid`"),
            ("--dry-run", "unknown option `--dry-run`"),
            (
                "server status --dry-run",
                "`server status` takes `--verbose`, not `--dry-run`",
            ),
            (
                "server status all",
                "`server status` takes `--verbose`, not `all`",
            ),
            ("focus left --verbose", "unknown option `--verbose`"),
            (
                "server run --dry",
                "`server run` takes `--dry-run`, `--no-hotkeys`, and `--verbose`, not `--dry`",
            ),
            (
                "server run now",
                "`server run` takes `--dry-run`, `--no-hotkeys`, and `--verbose`, not `now`",
            ),
        ];
        for (line, expected) in cases {
            assert_eq!(error(line), expected, "{line}");
        }
    }

    #[test]
    fn the_usage_text_fits_a_terminal() {
        for line in USAGE.lines() {
            assert!(line.len() <= 80, "{line}");
        }
    }
}
