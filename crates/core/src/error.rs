//! Error types of the crate.

use crate::ids::WindowId;
use crate::layout::LayoutKind;

/// A piece of text that could not be parsed. Each variant carries the offending text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// The command text was empty.
    #[error("empty command")]
    Empty,
    /// The first word is not a command.
    #[error("unknown command `{0}`")]
    UnknownCommand(String),
    /// A command lacks an argument.
    #[error("`{command}` needs {argument}")]
    MissingArgument {
        /// The command name.
        command: &'static str,
        /// What is missing, in words.
        argument: &'static str,
    },
    /// Text is left over after a complete command.
    #[error("unexpected argument `{0}`")]
    UnexpectedArgument(String),
    /// Not `left`, `right`, `up`, or `down`.
    #[error("invalid direction `{0}`")]
    InvalidDirection(String),
    /// Not a non-zero whole number from -100 to 100.
    #[error("invalid percent `{0}` (expected a non-zero whole number from -100 to 100)")]
    InvalidPercent(String),
    /// Not a direction, `next`, or `prev`.
    #[error("`{0}` is not a direction, `next`, or `prev`")]
    InvalidMonitorTarget(String),
    /// Not `bsp` or `niri`.
    #[error("invalid layout `{0}`")]
    InvalidLayout(String),
    /// Not a valid target.
    #[error("invalid target `{0}`")]
    InvalidTarget(String),
    /// Not a valid workspace or mode name.
    #[error("invalid name `{0}`")]
    InvalidName(String),
    /// Not a valid key chord such as `alt-shift-h`.
    #[error("invalid key chord `{0}`")]
    InvalidKeyChord(String),
}

/// Why [`World::apply`](crate::World::apply) rejected an input. The world is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// Command text could not be parsed.
    #[error(transparent)]
    Parse(#[from] ParseError),
    /// The target matches nothing.
    #[error("no match for target `{0}`")]
    UnknownTarget(String),
    /// The target matches more than one object.
    #[error("target `{target}` is ambiguous: {matches} matches")]
    AmbiguousTarget {
        /// The target as text.
        target: String,
        /// How many objects matched.
        matches: usize,
    },
    /// The config defines no mode of this name.
    #[error("unknown mode `{0}`")]
    UnknownMode(String),
    /// The command acts on the focused window and there is none.
    #[error("no focused window")]
    NoFocusedWindow,
    /// The command needs a tiled window.
    #[error("{0} is not tiled")]
    NotTiled(WindowId),
    /// The command needs a tiled or floating window.
    #[error("{0} is fullscreen, minimized, or ignored")]
    NotArranged(WindowId),
    /// The window cannot take focus.
    #[error("{0} is minimized or ignored")]
    NotFocusable(WindowId),
    /// The layout exists in the command grammar and has no engine yet.
    #[error("layout `{0}` is not supported yet")]
    UnsupportedLayout(LayoutKind),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_offending_text() {
        let parse = ParseError::MissingArgument {
            command: "resize",
            argument: "a percent",
        };
        assert_eq!(parse.to_string(), "`resize` needs a percent");
        assert_eq!(Error::from(parse).to_string(), "`resize` needs a percent");
        let ambiguous = Error::AmbiguousTarget {
            target: "web".to_owned(),
            matches: 2,
        };
        assert_eq!(
            ambiguous.to_string(),
            "target `web` is ambiguous: 2 matches"
        );
        assert_eq!(
            Error::NotTiled(WindowId(4)).to_string(),
            "window:4 is not tiled"
        );
        assert_eq!(
            Error::UnsupportedLayout(LayoutKind::Niri).to_string(),
            "layout `niri` is not supported yet"
        );
    }
}
