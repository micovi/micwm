//! Targets: one way to name a window or a workspace in commands and queries.

use std::fmt;
use std::str::FromStr;

use crate::error::{Error, ParseError};
use crate::ids::{WindowId, WorkspaceId};

/// The word for the focused window (or the focused workspace).
pub const FOCUSED: &str = "focused";

/// Names a window or a workspace.
///
/// | Text | Meaning |
/// |---|---|
/// | `focused` | the focused window; for workspaces, the one shown on the focused monitor |
/// | `window:<id>` | the window with that ID |
/// | `workspace:<id>` | the workspace with that ID |
/// | `#<n>` | position, counted from 1: the n-th window of the focused workspace (tiled in tree order, then floating), or the n-th workspace in creation order |
/// | anything else | a name: a workspace name, or for windows an app ID (`com.apple.finder`), its last part (`finder`), or an exact title; app IDs compare without case |
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    /// `focused`.
    Focused,
    /// `window:<id>`.
    Window(WindowId),
    /// `workspace:<id>`.
    Workspace(WorkspaceId),
    /// `#<n>`, counted from 1.
    Position(usize),
    /// A workspace name, app ID, or window title.
    Name(String),
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Focused => f.write_str(FOCUSED),
            Self::Window(id) => write!(f, "{id}"),
            Self::Workspace(id) => write!(f, "{id}"),
            Self::Position(n) => write!(f, "#{n}"),
            Self::Name(name) => f.write_str(name),
        }
    }
}

impl FromStr for Target {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || ParseError::InvalidTarget(s.to_owned());
        if s == FOCUSED {
            return Ok(Self::Focused);
        }
        if let Some(id) = s.strip_prefix("window:") {
            return parse_number(id)
                .map(|id| Self::Window(WindowId(id)))
                .ok_or_else(invalid);
        }
        if let Some(id) = s.strip_prefix("workspace:") {
            return parse_number(id)
                .map(|id| Self::Workspace(WorkspaceId(id)))
                .ok_or_else(invalid);
        }
        if let Some(position) = s.strip_prefix('#') {
            let position = parse_number::<usize>(position).filter(|n| *n > 0);
            return position.map(Self::Position).ok_or_else(invalid);
        }
        if is_name(s) {
            Ok(Self::Name(s.to_owned()))
        } else {
            Err(invalid())
        }
    }
}

/// Parses plain decimal digits; no sign, no spaces.
fn parse_number<T: FromStr>(digits: &str) -> Option<T> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Whether `text` can be a workspace or mode name: one word, without `:`, not starting
/// with `#`, and not `focused`.
#[must_use]
pub fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text != FOCUSED
        && !text.starts_with('#')
        && !text.contains(':')
        && !text.contains(char::is_whitespace)
}

/// Whether a window with this app ID and title is named by `name`.
#[must_use]
pub fn window_has_name(name: &str, app_id: &str, title: &str) -> bool {
    let last_part = app_id.rsplit('.').next().unwrap_or(app_id);
    name.eq_ignore_ascii_case(app_id) || name.eq_ignore_ascii_case(last_part) || name == title
}

/// What a target resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved<T> {
    /// Exactly one match.
    One(T),
    /// No match.
    None,
    /// More than one match.
    Several(Vec<T>),
}

impl<T> Resolved<T> {
    /// Sorts a list of matches into one, none, or several.
    #[must_use]
    pub fn from_matches(mut matches: Vec<T>) -> Self {
        let Some(last) = matches.pop() else {
            return Self::None;
        };
        if matches.is_empty() {
            return Self::One(last);
        }
        matches.push(last);
        Self::Several(matches)
    }

    /// The single match.
    ///
    /// # Errors
    ///
    /// [`Error::UnknownTarget`] for no match and [`Error::AmbiguousTarget`] for several;
    /// both carry `target` as text.
    pub fn one(self, target: &Target) -> Result<T, Error> {
        match self {
            Self::One(found) => Ok(found),
            Self::None => Err(Error::UnknownTarget(target.to_string())),
            Self::Several(matches) => Err(Error::AmbiguousTarget {
                target: target.to_string(),
                matches: matches.len(),
            }),
        }
    }
}

/// A window or a workspace, as returned by [`World::resolve`](crate::World::resolve).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectId {
    /// A window.
    Window(WindowId),
    /// A workspace.
    Workspace(WorkspaceId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_form() {
        assert_eq!("focused".parse(), Ok(Target::Focused));
        assert_eq!("window:42".parse(), Ok(Target::Window(WindowId(42))));
        assert_eq!("workspace:3".parse(), Ok(Target::Workspace(WorkspaceId(3))));
        assert_eq!("#2".parse(), Ok(Target::Position(2)));
        assert_eq!("web".parse(), Ok(Target::Name("web".to_owned())));
        assert_eq!("7".parse(), Ok(Target::Name("7".to_owned())));
    }

    #[test]
    fn display_round_trips() {
        for text in [
            "focused",
            "window:42",
            "workspace:3",
            "#2",
            "com.apple.finder",
        ] {
            assert_eq!(text.parse::<Target>().unwrap().to_string(), text);
        }
    }

    #[test]
    fn rejects_malformed_targets_with_the_text() {
        for text in [
            "",
            "window:",
            "window:x",
            "window:+1",
            "workspace:-1",
            "#0",
            "#x",
            "a:b",
        ] {
            assert_eq!(
                text.parse::<Target>(),
                Err(ParseError::InvalidTarget(text.to_owned())),
                "{text}"
            );
        }
    }

    #[test]
    fn names_match_app_id_last_part_or_title() {
        assert!(window_has_name("com.apple.Finder", "com.apple.finder", ""));
        assert!(window_has_name("finder", "com.apple.finder", ""));
        assert!(window_has_name("Inbox", "com.apple.mail", "Inbox"));
        assert!(!window_has_name("inbox", "com.apple.mail", "Inbox"));
        assert!(!window_has_name("apple", "com.apple.mail", "Inbox"));
    }

    #[test]
    fn matches_sort_into_one_none_several() {
        let target = Target::Name("x".to_owned());
        assert_eq!(Resolved::from_matches(vec![1]).one(&target), Ok(1));
        assert_eq!(
            Resolved::<u8>::from_matches(vec![]).one(&target),
            Err(Error::UnknownTarget("x".to_owned()))
        );
        assert_eq!(
            Resolved::from_matches(vec![1, 2]),
            Resolved::Several(vec![1, 2])
        );
        assert_eq!(
            Resolved::from_matches(vec![1, 2]).one(&target),
            Err(Error::AmbiguousTarget {
                target: "x".to_owned(),
                matches: 2
            })
        );
    }
}
