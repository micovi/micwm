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
  workspace <name>                 move-to-workspace <name>
  layout bsp|niri                  mode <name>

Queries:
  ls [windows|workspaces]          list windows and workspaces
  inspect <target>                 describe one window or workspace
  whoami                           the window this command runs in
  events                           print events as they happen

Daemon:
  sync                             reconcile with the windows that exist
  reload                           load init.lua again
  server run|status|stop           start, query, or stop the daemon
  debug dump-window [args]         dump a window's attributes as a fixture

Targets: focused, window:<id>, workspace:<id>, #<position>, or a name.

Options:
  --json         print the daemon's answer as one line of JSON
  -h, --help     show this help
  -V, --version  show the version
";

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

/// How answers are printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Aligned text for people.
    Human,
    /// The daemon's JSON, one message per line.
    Json,
}

/// What the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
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
    ServerRun,
    /// Ask the daemon how it is.
    ServerStatus,
    /// Stop the daemon.
    ServerStop,
    /// Dump a window's attributes; the arguments go to the integrator's seam.
    DumpWindow(Vec<String>),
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
/// `--json`, `--help`, and `--version` may stand anywhere. Words that are not a query
/// or daemon subcommand are joined with spaces and sent to the daemon as command text.
///
/// # Errors
///
/// [`UsageError`] for an unknown option, a missing or surplus argument, or no command.
pub fn parse(args: &[String]) -> Result<Invocation, UsageError> {
    let mut format = Format::Human;
    let mut early = None;
    let mut words: Vec<&str> = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--json" => format = Format::Json,
            "--help" | "-h" => early = early.or(Some(Action::Help)),
            "--version" | "-V" => early = early.or(Some(Action::Version)),
            option if option.starts_with("--") => {
                return Err(usage(format!("unknown option `{option}`")));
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
    let Some((first, rest)) = words.split_first() else {
        return Err(usage("no command given"));
    };
    match *first {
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
        "server" => parse_server(rest),
        "debug" => parse_debug(rest),
        _ => Ok(Action::Command(words.join(" "))),
    }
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

fn parse_server(rest: &[&str]) -> Result<Action, UsageError> {
    match rest {
        ["run"] => Ok(Action::ServerRun),
        ["status"] => Ok(Action::ServerStatus),
        ["stop"] => Ok(Action::ServerStop),
        _ => Err(usage("`server` takes `run`, `status`, or `stop`")),
    }
}

fn parse_debug(rest: &[&str]) -> Result<Action, UsageError> {
    match rest.split_first() {
        Some((&"dump-window", args)) => Ok(Action::DumpWindow(
            args.iter().map(|arg| (*arg).to_owned()).collect(),
        )),
        Some(_) | None => Err(usage("`debug` takes `dump-window`")),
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
            ("server run", Action::ServerRun),
            ("server status", Action::ServerStatus),
            ("server stop", Action::ServerStop),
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
        let server = "`server` takes `run`, `status`, or `stop`";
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
            ("server restart", server),
            ("debug", "`debug` takes `dump-window`"),
            ("debug dump-tree", "`debug` takes `dump-window`"),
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
