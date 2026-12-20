//! The command set shared by key bindings, the CLI, and the socket.

use std::fmt;
use std::str::{FromStr, SplitWhitespace};

use crate::error::ParseError;
use crate::geometry::Direction;
use crate::layout::LayoutKind;
use crate::target::{Target, is_name};

/// A non-zero whole percentage from -100 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Percent(i32);

impl Percent {
    /// Builds a percentage. `None` when `value` is zero or outside -100..=100.
    #[must_use]
    pub fn new(value: i32) -> Option<Self> {
        (value != 0 && (-100..=100).contains(&value)).then_some(Self(value))
    }

    /// The percentage as a number.
    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }
}

impl fmt::Display for Percent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Percent {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || ParseError::InvalidPercent(s.to_owned());
        let digits = s.strip_prefix('-').unwrap_or(s);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        s.parse().ok().and_then(Self::new).ok_or_else(invalid)
    }
}

/// What `focus` moves to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusTarget {
    /// The nearest window in a direction, by frame geometry.
    Direction(Direction),
    /// The next window of the workspace in layout order, wrapping around.
    Next,
    /// The previous window of the workspace in layout order, wrapping around.
    Prev,
    /// A window named by a [`Target`].
    Target(Target),
}

/// Which monitor a monitor command means, seen from the focused one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonitorTarget {
    /// The monitor on that side.
    Direction(Direction),
    /// The next monitor from left to right, then top to bottom, wrapping around.
    Next,
    /// The previous monitor in that order, wrapping around.
    Prev,
}

impl fmt::Display for MonitorTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direction(direction) => write!(f, "{direction}"),
            Self::Next => f.write_str("next"),
            Self::Prev => f.write_str("prev"),
        }
    }
}

impl FromStr for MonitorTarget {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Ok(direction) = s.parse() {
            return Ok(Self::Direction(direction));
        }
        match s {
            "next" => Ok(Self::Next),
            "prev" => Ok(Self::Prev),
            other => Err(ParseError::InvalidMonitorTarget(other.to_owned())),
        }
    }
}

/// A command that changes state. See the crate docs for the text grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `focus <direction>|next|prev|<target>`. A direction without a window on that
    /// side leads to the monitor there.
    Focus(FocusTarget),
    /// `move <direction>`: move the focused tiled window within its layout.
    Move(Direction),
    /// `swap <target>`: exchange the focused tiled window with another tiled window.
    Swap(Target),
    /// `resize <direction> <percent>`: move an edge of the focused tiled window.
    Resize {
        /// Where the edge moves.
        direction: Direction,
        /// How far, in percent of the parent split.
        percent: Percent,
    },
    /// `zoom`: toggle display-only zoom of the focused tiled window.
    Zoom,
    /// `float`: toggle the focused window between tiled and floating.
    Float,
    /// `split <direction>`: put the next new window on that side of the focused one.
    Split(Direction),
    /// `workspace <name>`: show a workspace on its monitor and focus that monitor,
    /// creating the workspace on the focused monitor when needed. Never `back`.
    Workspace(String),
    /// `workspace back`: show the workspace that had the focus before the current one.
    WorkspaceBack,
    /// `move-to-workspace <name>`: send the focused window to a workspace. On one
    /// shown on another monitor it is on screen there at once.
    MoveToWorkspace(String),
    /// `move-to-workspace <name> --follow`: send the focused window to a workspace,
    /// show that workspace, and keep the window focused. The flag may also come
    /// before the name.
    MoveToWorkspaceFollow(String),
    /// `move-app <bundle-id> <workspace>`: send every window of an app to a
    /// workspace. The bundle ID is compared without case.
    MoveApp {
        /// The bundle ID of the app.
        app: String,
        /// The workspace name.
        workspace: String,
    },
    /// `focus-monitor <direction>|next|prev`: focus a monitor and the focused window
    /// of the workspace it shows.
    FocusMonitor(MonitorTarget),
    /// `move-to-monitor <direction>|next|prev`: send the focused window to the
    /// workspace shown on a monitor; the focus follows it.
    MoveToMonitor(MonitorTarget),
    /// `move-workspace-to-monitor <direction>|next|prev`: move the focused workspace
    /// to a monitor, show it there, and make that monitor its home.
    MoveWorkspaceToMonitor(MonitorTarget),
    /// `layout bsp|niri`: choose the layout of the focused workspace.
    Layout(LayoutKind),
    /// `close`: ask the focused window to close.
    Close,
    /// `retile`: put every tiled window of the focused workspace back in its place,
    /// forgetting where it was moved by hand and the sizes learned from that.
    Retile,
    /// `mode <name>`: switch the binding mode.
    Mode(String),
    /// `shortcuts`: show the overlay with every key binding, or hide it when shown.
    Shortcuts,
    /// `settings`: open the settings window.
    Settings,
    /// `exec <shell command>`: run the rest of the line with `/bin/sh -c`, without
    /// waiting for it. The text is kept verbatim, trimmed at both ends.
    Exec(String),
}

impl fmt::Display for FocusTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direction(direction) => write!(f, "{direction}"),
            Self::Next => f.write_str("next"),
            Self::Prev => f.write_str("prev"),
            Self::Target(target) => write!(f, "{target}"),
        }
    }
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Focus(target) => write!(f, "focus {target}"),
            Self::Move(direction) => write!(f, "move {direction}"),
            Self::Swap(target) => write!(f, "swap {target}"),
            Self::Resize { direction, percent } => write!(f, "resize {direction} {percent}"),
            Self::Zoom => f.write_str("zoom"),
            Self::Float => f.write_str("float"),
            Self::Split(direction) => write!(f, "split {direction}"),
            Self::Workspace(name) => write!(f, "workspace {name}"),
            Self::WorkspaceBack => write!(f, "workspace {BACK}"),
            Self::MoveToWorkspace(name) => write!(f, "move-to-workspace {name}"),
            Self::MoveToWorkspaceFollow(name) => {
                write!(f, "move-to-workspace {name} {FOLLOW}")
            }
            Self::MoveApp { app, workspace } => write!(f, "move-app {app} {workspace}"),
            Self::FocusMonitor(target) => write!(f, "focus-monitor {target}"),
            Self::MoveToMonitor(target) => write!(f, "move-to-monitor {target}"),
            Self::MoveWorkspaceToMonitor(target) => {
                write!(f, "move-workspace-to-monitor {target}")
            }
            Self::Layout(kind) => write!(f, "layout {kind}"),
            Self::Close => f.write_str("close"),
            Self::Retile => f.write_str("retile"),
            Self::Mode(name) => write!(f, "mode {name}"),
            Self::Shortcuts => f.write_str("shortcuts"),
            Self::Settings => f.write_str("settings"),
            Self::Exec(line) => write!(f, "{EXEC} {line}"),
        }
    }
}

/// The words of a command after its name.
struct Arguments<'a> {
    command: &'static str,
    words: SplitWhitespace<'a>,
}

impl<'a> Arguments<'a> {
    fn next(&mut self, argument: &'static str) -> Result<&'a str, ParseError> {
        let command = self.command;
        self.words
            .next()
            .ok_or(ParseError::MissingArgument { command, argument })
    }

    fn name(&mut self) -> Result<String, ParseError> {
        let word = self.next("a name")?;
        if is_name(word) {
            Ok(word.to_owned())
        } else {
            Err(ParseError::InvalidName(word.to_owned()))
        }
    }

    fn direction(&mut self) -> Result<Direction, ParseError> {
        self.next("a direction")?.parse()
    }

    fn focus(&mut self) -> Result<FocusTarget, ParseError> {
        let word = self.next("a direction, `next`, `prev`, or a target")?;
        if let Ok(direction) = word.parse() {
            return Ok(FocusTarget::Direction(direction));
        }
        match word {
            "next" => Ok(FocusTarget::Next),
            "prev" => Ok(FocusTarget::Prev),
            target => Ok(FocusTarget::Target(target.parse()?)),
        }
    }

    fn monitor(&mut self) -> Result<MonitorTarget, ParseError> {
        self.next("a direction, `next`, or `prev`")?.parse()
    }

    /// `workspace <name>` or `workspace back`.
    fn workspace(&mut self) -> Result<Command, ParseError> {
        let name = self.name()?;
        if name == BACK {
            Ok(Command::WorkspaceBack)
        } else {
            Ok(Command::Workspace(name))
        }
    }

    /// A name and an optional `--follow` before or after it. Any other word that
    /// starts with `--` is not a name.
    fn move_to_workspace(&mut self) -> Result<Command, ParseError> {
        let mut follow = false;
        let mut name = None;
        for _ in 0..2 {
            let Some(word) = self.words.next() else {
                break;
            };
            if word == FOLLOW && !follow {
                follow = true;
            } else if word.starts_with("--") || name.is_some() {
                return Err(ParseError::UnexpectedArgument(word.to_owned()));
            } else if is_name(word) {
                name = Some(word.to_owned());
            } else {
                return Err(ParseError::InvalidName(word.to_owned()));
            }
        }
        let name = name.ok_or(ParseError::MissingArgument {
            command: self.command,
            argument: "a name",
        })?;
        if follow {
            Ok(Command::MoveToWorkspaceFollow(name))
        } else {
            Ok(Command::MoveToWorkspace(name))
        }
    }

    /// A bundle ID and a workspace name.
    fn move_app(&mut self) -> Result<Command, ParseError> {
        let app = self.next("a bundle ID")?.to_owned();
        let workspace = self.name()?;
        Ok(Command::MoveApp { app, workspace })
    }

    fn resize(&mut self) -> Result<Command, ParseError> {
        let direction = self.direction()?;
        let percent = self.next("a percent")?.parse()?;
        Ok(Command::Resize { direction, percent })
    }
}

/// The word that makes `workspace` go back to the previous workspace.
const BACK: &str = "back";
/// The flag of `move-to-workspace` that also shows the workspace.
const FOLLOW: &str = "--follow";

/// The command that takes the rest of the line as a shell command.
const EXEC: &str = "exec";

/// The shell command after `exec`, trimmed; whitespace inside it is kept.
fn exec(rest: &str) -> Result<Command, ParseError> {
    let line = rest.trim();
    if line.is_empty() {
        return Err(ParseError::MissingArgument {
            command: EXEC,
            argument: "a shell command",
        });
    }
    Ok(Command::Exec(line.to_owned()))
}

/// The command names, in the order of the grammar.
const NAMES: [&str; 19] = [
    "focus",
    "move",
    "swap",
    "resize",
    "zoom",
    "float",
    "split",
    "workspace",
    "move-to-workspace",
    "move-app",
    "focus-monitor",
    "move-to-monitor",
    "move-workspace-to-monitor",
    "layout",
    "close",
    "retile",
    "mode",
    "shortcuts",
    "settings",
];

fn parse(command: &'static str, words: SplitWhitespace<'_>) -> Result<Command, ParseError> {
    let mut arguments = Arguments { command, words };
    let parsed = match command {
        "focus" => Command::Focus(arguments.focus()?),
        "move" => Command::Move(arguments.direction()?),
        "swap" => Command::Swap(arguments.next("a target")?.parse()?),
        "resize" => arguments.resize()?,
        "zoom" => Command::Zoom,
        "float" => Command::Float,
        "split" => Command::Split(arguments.direction()?),
        "workspace" => arguments.workspace()?,
        "move-to-workspace" => arguments.move_to_workspace()?,
        "move-app" => arguments.move_app()?,
        "focus-monitor" => Command::FocusMonitor(arguments.monitor()?),
        "move-to-monitor" => Command::MoveToMonitor(arguments.monitor()?),
        "move-workspace-to-monitor" => Command::MoveWorkspaceToMonitor(arguments.monitor()?),
        "layout" => Command::Layout(arguments.next("`bsp` or `niri`")?.parse()?),
        "close" => Command::Close,
        "retile" => Command::Retile,
        "mode" => Command::Mode(arguments.name()?),
        "shortcuts" => Command::Shortcuts,
        "settings" => Command::Settings,
        other => return Err(ParseError::UnknownCommand(other.to_owned())),
    };
    match arguments.words.next() {
        Some(extra) => Err(ParseError::UnexpectedArgument(extra.to_owned())),
        None => Ok(parsed),
    }
}

impl FromStr for Command {
    type Err = ParseError;

    /// Parses one command. Words are separated by whitespace.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut words = s.split_whitespace();
        let first = words.next().ok_or(ParseError::Empty)?;
        if first == EXEC {
            return exec(s.trim_start().strip_prefix(EXEC).unwrap_or_default());
        }
        for name in NAMES {
            if name == first {
                return parse(name, words);
            }
        }
        Err(ParseError::UnknownCommand(first.to_owned()))
    }
}

#[cfg(test)]
mod tests;
