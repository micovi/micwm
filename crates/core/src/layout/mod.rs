//! Layout engines: pure structures that arrange the tiled windows of one workspace.

mod bsp;

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use self::bsp::BspEngine;
use crate::command::Percent;
use crate::error::{Error, ParseError};
use crate::geometry::{Direction, Orientation, Ratio, Rect, Size};
use crate::ids::WindowId;

/// Which engine arranges a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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

/// The arrangement of a layout as plain data, for snapshots: windows at the leaves,
/// splits with their orientation and the ratio of the first child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutTree {
    /// A window.
    Window(WindowId),
    /// Two parts side by side or stacked.
    Split {
        /// How the parts are arranged.
        orientation: Orientation,
        /// The share of the first part.
        ratio: Ratio,
        /// The left or top part.
        first: Box<LayoutTree>,
        /// The right or bottom part.
        second: Box<LayoutTree>,
    },
}

impl LayoutTree {
    /// The windows at the leaves, first to last.
    #[must_use]
    pub fn windows(&self) -> Vec<WindowId> {
        let mut windows = Vec::new();
        self.collect(&mut windows);
        windows
    }

    fn collect(&self, out: &mut Vec<WindowId>) {
        match self {
            Self::Window(id) => out.push(*id),
            Self::Split { first, second, .. } => {
                first.collect(out);
                second.collect(out);
            }
        }
    }

    /// The tree with only the windows for which `keep` holds. A split that loses one
    /// side is replaced by the other side; `None` when no window is left.
    #[must_use]
    pub fn retain(&self, keep: &impl Fn(WindowId) -> bool) -> Option<Self> {
        match self {
            Self::Window(id) => keep(*id).then_some(Self::Window(*id)),
            Self::Split {
                orientation,
                ratio,
                first,
                second,
            } => match (first.retain(keep), second.retain(keep)) {
                (Some(first), Some(second)) => Some(Self::Split {
                    orientation: *orientation,
                    ratio: *ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            },
        }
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

    /// The arrangement as plain data; `None` without windows. The default describes
    /// the windows in layout order as a chain of even side-by-side splits.
    fn tree(&self) -> Option<LayoutTree> {
        let mut tree = None;
        for window in self.windows().into_iter().rev() {
            let leaf = LayoutTree::Window(window);
            tree = Some(match tree {
                None => leaf,
                Some(rest) => LayoutTree::Split {
                    orientation: Orientation::Horizontal,
                    ratio: Ratio::HALF,
                    first: Box::new(leaf),
                    second: Box::new(rest),
                },
            });
        }
        tree
    }

    /// Replaces every window with the arrangement of `tree`, which must name each
    /// window once. `available` and `gaps` are as for [`insert`](Self::insert). The
    /// default inserts the windows of the tree in order.
    fn set_tree(&mut self, tree: Option<&LayoutTree>, available: Rect, gaps: u32) {
        for window in self.windows() {
            self.remove(window);
        }
        let mut anchor = None;
        for window in tree.map(LayoutTree::windows).unwrap_or_default() {
            self.insert(window, anchor, available, gaps);
            anchor = Some(window);
        }
    }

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

    /// An engine with only the required methods: a list of windows, all full size.
    #[derive(Debug, Default)]
    struct Stack(Vec<WindowId>);

    impl LayoutEngine for Stack {
        fn kind(&self) -> LayoutKind {
            LayoutKind::Niri
        }

        fn insert(&mut self, window: WindowId, _: Option<WindowId>, _: Rect, _: u32) {
            self.0.push(window);
        }

        fn remove(&mut self, window: WindowId) -> bool {
            let before = self.0.len();
            self.0.retain(|other| *other != window);
            before != self.0.len()
        }

        fn replace(&mut self, _: WindowId, _: WindowId) -> bool {
            false
        }

        fn apply(&mut self, _: WindowId, _: LayoutCommand) -> bool {
            false
        }

        fn frames(&self, available: Rect, _: u32) -> BTreeMap<WindowId, Rect> {
            self.0.iter().map(|window| (*window, available)).collect()
        }

        fn windows(&self) -> Vec<WindowId> {
            self.0.clone()
        }
    }

    #[test]
    fn default_tree_methods_keep_the_window_order() {
        let ids = [WindowId(3), WindowId(1), WindowId(2)];
        let stack = Stack(ids.to_vec());
        let tree = stack.tree().unwrap();
        assert_eq!(tree.windows(), ids.to_vec());
        let mut copy = Stack(vec![WindowId(9)]);
        copy.set_tree(Some(&tree), Rect::default(), 0);
        assert_eq!(copy.windows(), ids.to_vec());
        assert_eq!(Stack::default().tree(), None);
        let minimums = BTreeMap::from([(WindowId(3), Size::new(5000, 5000))]);
        let area = Rect::new(0, 0, 10, 10);
        assert_eq!(
            stack.frames_with_minimums(area, 0, &minimums),
            stack.frames(area, 0)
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
