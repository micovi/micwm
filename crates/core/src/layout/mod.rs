//! Layout engines: pure structures that arrange the tiled windows of one workspace.

mod bsp;

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

pub use self::bsp::BspEngine;
use crate::command::Percent;
use crate::error::{Error, ParseError};
use crate::geometry::{Direction, Rect, Size};
use crate::ids::WindowId;

/// Which engine arranges a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LayoutKind {
    /// Binary split tree.
    #[default]
    Bsp,
    /// Scrolling columns. Parsed, and not implemented in v1.
    Niri,
}

impl LayoutKind {
    const fn name(self) -> &'static str {
        match self {
            Self::Bsp => "bsp",
            Self::Niri => "niri",
        }
    }

    /// Builds an empty engine of this kind.
    ///
    /// # Errors
    ///
    /// [`Error::UnsupportedLayout`] for [`LayoutKind::Niri`].
    pub fn engine(self) -> Result<Box<dyn LayoutEngine>, Error> {
        match self {
            Self::Bsp => Ok(Box::new(BspEngine::default())),
            Self::Niri => Err(Error::UnsupportedLayout(self)),
        }
    }
}

impl fmt::Display for LayoutKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for LayoutKind {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for kind in [Self::Bsp, Self::Niri] {
            if kind.name() == s {
                return Ok(kind);
            }
        }
        Err(ParseError::InvalidLayout(s.to_owned()))
    }
}

/// A command an engine applies to one of its windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutCommand {
    /// Move the window one step in a direction.
    Move(Direction),
    /// Exchange places with another window of the same engine.
    Swap(WindowId),
    /// Move an edge of the window in a direction by a percentage of its split.
    Resize {
        /// Where the edge moves.
        direction: Direction,
        /// How far, in percent of the split.
        percent: Percent,
    },
    /// Place the next inserted window on this side of its anchor.
    Split(Direction),
}

/// A pure tiling layout. It holds windows and turns an available rectangle into frames.
pub trait LayoutEngine: fmt::Debug + Send {
    /// The kind of this engine.
    fn kind(&self) -> LayoutKind;

    /// Adds `window` next to `anchor`. Without an anchor, or with one the engine does not
    /// hold, the engine picks the place. `available` and `gaps` are what
    /// [`frames`](Self::frames) would get now; engines use them to choose a split
    /// orientation. Inserting a window twice does nothing.
    fn insert(&mut self, window: WindowId, anchor: Option<WindowId>, available: Rect, gaps: u32);

    /// Removes `window`. Returns whether the engine held it.
    fn remove(&mut self, window: WindowId) -> bool;

    /// Puts `new` in the place of `old`. Returns `false`, changing nothing, when `old` is
    /// absent or `new` is already present.
    fn replace(&mut self, old: WindowId, new: WindowId) -> bool;

    /// Applies `command` to `window`. Returns whether the layout changed.
    fn apply(&mut self, window: WindowId, command: LayoutCommand) -> bool;

    /// The frame of every window for the given available rectangle. `gaps` is kept free
    /// around the rectangle and between neighbors.
    fn frames(&self, available: Rect, gaps: u32) -> BTreeMap<WindowId, Rect>;

    /// Like [`frames`](Self::frames), honouring a minimum size per window where the
    /// room allows it: within a split, a child gets at least what its windows need and
    /// its sibling the rest; stored ratios do not change. Where both children's
    /// minimums cannot fit, the ratio decides and windows that refuse their frame
    /// overlap. The default ignores the minimums.
    fn frames_with_minimums(
        &self,
        available: Rect,
        gaps: u32,
        minimums: &BTreeMap<WindowId, Size>,
    ) -> BTreeMap<WindowId, Rect> {
        let _ = minimums;
        self.frames(available, gaps)
    }

    /// The windows in layout order.
    fn windows(&self) -> Vec<WindowId>;

    /// Whether the engine holds `window`.
    fn contains(&self, window: WindowId) -> bool {
        self.windows().contains(&window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_parses_and_prints() {
        assert_eq!("bsp".parse(), Ok(LayoutKind::Bsp));
        assert_eq!("niri".parse(), Ok(LayoutKind::Niri));
        assert_eq!(LayoutKind::Niri.to_string(), "niri");
        assert_eq!(
            "grid".parse::<LayoutKind>(),
            Err(ParseError::InvalidLayout("grid".to_owned()))
        );
    }

    #[test]
    fn only_bsp_has_an_engine() {
        assert_eq!(LayoutKind::Bsp.engine().unwrap().kind(), LayoutKind::Bsp);
        assert_eq!(
            LayoutKind::Niri.engine().unwrap_err(),
            Error::UnsupportedLayout(LayoutKind::Niri)
        );
    }
}
