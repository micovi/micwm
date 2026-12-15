//! Binary split engine: a tree whose leaves are windows and whose inner nodes are
//! splits with an orientation and a ratio.

use std::collections::BTreeMap;

use crate::command::Percent;
use crate::geometry::{Direction, Orientation, Ratio, Rect, Size};
use crate::ids::WindowId;
use crate::layout::{LayoutCommand, LayoutEngine, LayoutKind, LayoutTree};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    First,
    Second,
}

impl Side {
    /// The side a window must be on for its edge toward `direction` to be the divider.
    const fn before(direction: Direction) -> Self {
        if direction.is_forward() {
            Self::First
        } else {
            Self::Second
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Split {
    orientation: Orientation,
    ratio: Ratio,
    first: Node,
    second: Node,
}

impl Split {
    const fn child(&self, side: Side) -> &Node {
        match side {
            Side::First => &self.first,
            Side::Second => &self.second,
        }
    }

    const fn child_mut(&mut self, side: Side) -> &mut Node {
        match side {
            Side::First => &mut self.first,
            Side::Second => &mut self.second,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Leaf(WindowId),
    Split(Box<Split>),
}

impl Node {
    fn leaves(&self, out: &mut Vec<WindowId>) {
        match self {
            Self::Leaf(id) => out.push(*id),
            Self::Split(split) => {
                split.first.leaves(out);
                split.second.leaves(out);
            }
        }
    }

    /// Fills `path` with the sides leading to `window`. Returns whether it was found.
    fn path_to(&self, window: WindowId, path: &mut Vec<Side>) -> bool {
        match self {
            Self::Leaf(id) => *id == window,
            Self::Split(split) => {
                for side in [Side::First, Side::Second] {
                    path.push(side);
                    if split.child(side).path_to(window, path) {
                        return true;
                    }
                    path.pop();
                }
                false
            }
        }
    }

    fn at(&self, path: &[Side]) -> Option<&Self> {
        let mut node = self;
        for side in path {
            let Self::Split(split) = node else {
                return None;
            };
            node = split.child(*side);
        }
        Some(node)
    }

    fn at_mut(&mut self, path: &[Side]) -> Option<&mut Self> {
        let mut node = self;
        for side in path {
            let Self::Split(split) = node else {
                return None;
            };
            node = split.child_mut(*side);
        }
        Some(node)
    }

    fn split_at(&self, path: &[Side]) -> Option<&Split> {
        match self.at(path)? {
            Self::Leaf(_) => None,
            Self::Split(split) => Some(split),
        }
    }

    /// The smallest size the subtree's windows need: along a split the children's
    /// minimums and the gap add up, across it the larger one counts.
    fn minimum(&self, minimums: &BTreeMap<WindowId, Size>, gap: i32) -> Size {
        match self {
            Self::Leaf(id) => minimums.get(id).copied().unwrap_or_default(),
            Self::Split(split) => {
                let first = split.first.minimum(minimums, gap);
                let second = split.second.minimum(minimums, gap);
                let sum = |a: i32, b: i32| a.max(0).saturating_add(gap).saturating_add(b.max(0));
                match split.orientation {
                    Orientation::Horizontal => {
                        Size::new(sum(first.w, second.w), first.h.max(second.h))
                    }
                    Orientation::Vertical => {
                        Size::new(first.w.max(second.w), sum(first.h, second.h))
                    }
                }
            }
        }
    }

    fn layout(
        &self,
        rect: Rect,
        gap: i32,
        minimums: &BTreeMap<WindowId, Size>,
        out: &mut BTreeMap<WindowId, Rect>,
    ) {
        match self {
            Self::Leaf(id) => {
                out.insert(*id, rect);
            }
            Self::Split(split) => {
                let orientation = split.orientation;
                let least = if minimums.is_empty() {
                    (0, 0)
                } else {
                    (
                        split.first.minimum(minimums, gap).along(orientation),
                        split.second.minimum(minimums, gap).along(orientation),
                    )
                };
                let (first, second) = rect.split_at_least(orientation, split.ratio, gap, least);
                split.first.layout(first, gap, minimums, out);
                split.second.layout(second, gap, minimums, out);
            }
        }
    }

    fn to_tree(&self) -> LayoutTree {
        match self {
            Self::Leaf(id) => LayoutTree::Window(*id),
            Self::Split(split) => LayoutTree::Split {
                orientation: split.orientation,
                ratio: split.ratio,
                first: Box::new(split.first.to_tree()),
                second: Box::new(split.second.to_tree()),
            },
        }
    }

    fn from_tree(tree: &LayoutTree) -> Self {
        match tree {
            LayoutTree::Window(id) => Self::Leaf(*id),
            LayoutTree::Split {
                orientation,
                ratio,
                first,
                second,
            } => Self::Split(Box::new(Split {
                orientation: *orientation,
                ratio: *ratio,
                first: Self::from_tree(first),
                second: Self::from_tree(second),
            })),
        }
    }

    /// The leaf of this subtree that is closest when entering it along `orientation`
    /// from `near`.
    fn nearest_leaf(&self, orientation: Orientation, near: Side) -> WindowId {
        let mut node = self;
        loop {
            match node {
                Self::Leaf(id) => return *id,
                Self::Split(split) if split.orientation == orientation => node = split.child(near),
                Self::Split(split) => node = &split.first,
            }
        }
    }
}

/// The binary split engine.
///
/// - A new window splits its anchor along the anchor's longer side and takes the right
///   or bottom half. `LayoutCommand::Split(direction)` makes the next insertion go to
///   that side of the anchor instead.
/// - `Move` exchanges the window with its neighbor across the nearest divider in that
///   direction.
/// - `Resize` moves the window's edge toward the direction; a window with no divider on
///   that side moves its opposite edge the same way.
#[derive(Debug, Default)]
pub struct BspEngine {
    root: Option<Node>,
    next_split: Option<Direction>,
}

impl BspEngine {
    fn path_to(&self, window: WindowId) -> Option<(&Node, Vec<Side>)> {
        let root = self.root.as_ref()?;
        let mut path = Vec::new();
        root.path_to(window, &mut path).then_some((root, path))
    }

    fn set_leaf(&mut self, path: &[Side], window: WindowId) {
        if let Some(node) = self.root.as_mut().and_then(|root| root.at_mut(path)) {
            *node = Node::Leaf(window);
        }
    }

    fn default_direction(&self, anchor: WindowId, available: Rect, gaps: u32) -> Direction {
        let frame = self
            .frames(available, gaps)
            .get(&anchor)
            .copied()
            .unwrap_or(available);
        if frame.w >= frame.h {
            Direction::Right
        } else {
            Direction::Down
        }
    }

    /// The window across the nearest divider from `window` toward `direction`.
    fn neighbor(&self, window: WindowId, direction: Direction) -> Option<WindowId> {
        let (root, mut path) = self.path_to(window)?;
        let orientation = direction.orientation();
        let from = Side::before(direction);
        while let Some(side) = path.pop() {
            let split = root.split_at(&path)?;
            if split.orientation == orientation && side == from {
                let into = Side::before(opposite(direction));
                return Some(split.child(into).nearest_leaf(orientation, from));
            }
        }
        None
    }

    fn swap(&mut self, a: WindowId, b: WindowId) -> bool {
        if a == b {
            return false;
        }
        let Some((_, path_a)) = self.path_to(a) else {
            return false;
        };
        let Some((_, path_b)) = self.path_to(b) else {
            return false;
        };
        self.set_leaf(&path_a, b);
        self.set_leaf(&path_b, a);
        true
    }

    /// The depth of the split whose divider `Resize` moves: the nearest one along the
    /// direction's axis with the window before the divider, else the nearest on that axis.
    fn divider(&self, window: WindowId, direction: Direction) -> Option<Vec<Side>> {
        let (root, path) = self.path_to(window)?;
        let orientation = direction.orientation();
        let mut fallback = None;
        for depth in (0..path.len()).rev() {
            let split = root.split_at(&path[..depth])?;
            if split.orientation != orientation {
                continue;
            }
            if path.get(depth) == Some(&Side::before(direction)) {
                return Some(path[..depth].to_vec());
            }
            fallback = fallback.or(Some(depth));
        }
        fallback.map(|depth| path[..depth].to_vec())
    }

    fn resize(&mut self, window: WindowId, direction: Direction, percent: Percent) -> bool {
        let Some(path) = self.divider(window, direction) else {
            return false;
        };
        let Some(Node::Split(split)) = self.root.as_mut().and_then(|root| root.at_mut(&path))
        else {
            return false;
        };
        let delta = if direction.is_forward() {
            percent.get()
        } else {
            -percent.get()
        };
        let ratio = split.ratio.adjusted(delta);
        let changed = ratio != split.ratio;
        split.ratio = ratio;
        changed
    }
}

const fn opposite(direction: Direction) -> Direction {
    match direction {
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
    }
}

impl LayoutEngine for BspEngine {
    fn kind(&self) -> LayoutKind {
        LayoutKind::Bsp
    }

    fn insert(&mut self, window: WindowId, anchor: Option<WindowId>, available: Rect, gaps: u32) {
        if self.contains(window) {
            return;
        }
        let pending = self.next_split.take();
        let anchor = anchor
            .filter(|a| self.contains(*a))
            .or_else(|| self.windows().pop());
        let Some(anchor) = anchor else {
            self.root = Some(Node::Leaf(window));
            return;
        };
        let direction = pending.unwrap_or_else(|| self.default_direction(anchor, available, gaps));
        let Some((_, path)) = self.path_to(anchor) else {
            return;
        };
        let (first, second) = if direction.is_forward() {
            (anchor, window)
        } else {
            (window, anchor)
        };
        let split = Split {
            orientation: direction.orientation(),
            ratio: Ratio::HALF,
            first: Node::Leaf(first),
            second: Node::Leaf(second),
        };
        if let Some(node) = self.root.as_mut().and_then(|root| root.at_mut(&path)) {
            *node = Node::Split(Box::new(split));
        }
    }

    fn remove(&mut self, window: WindowId) -> bool {
        let Some((_, mut path)) = self.path_to(window) else {
            return false;
        };
        let Some(side) = path.pop() else {
            self.root = None;
            return true;
        };
        let Some(parent) = self.root.as_mut().and_then(|root| root.at_mut(&path)) else {
            return false;
        };
        match std::mem::replace(parent, Node::Leaf(window)) {
            Node::Leaf(_) => {}
            Node::Split(split) => {
                *parent = match side {
                    Side::First => split.second,
                    Side::Second => split.first,
                };
            }
        }
        true
    }

    fn replace(&mut self, old: WindowId, new: WindowId) -> bool {
        if self.contains(new) {
            return false;
        }
        let Some((_, path)) = self.path_to(old) else {
            return false;
        };
        self.set_leaf(&path, new);
        true
    }

    fn apply(&mut self, window: WindowId, command: LayoutCommand) -> bool {
        if !self.contains(window) {
            return false;
        }
        match command {
            LayoutCommand::Move(direction) => match self.neighbor(window, direction) {
                Some(neighbor) => self.swap(window, neighbor),
                None => false,
            },
            LayoutCommand::Swap(other) => self.swap(window, other),
            LayoutCommand::Resize { direction, percent } => self.resize(window, direction, percent),
            LayoutCommand::Split(direction) => {
                let changed = self.next_split != Some(direction);
                self.next_split = Some(direction);
                changed
            }
        }
    }

    fn frames(&self, available: Rect, gaps: u32) -> BTreeMap<WindowId, Rect> {
        self.frames_with_minimums(available, gaps, &BTreeMap::new())
    }

    fn frames_with_minimums(
        &self,
        available: Rect,
        gaps: u32,
        minimums: &BTreeMap<WindowId, Size>,
    ) -> BTreeMap<WindowId, Rect> {
        let mut frames = BTreeMap::new();
        if let Some(root) = &self.root {
            let gap = i32::try_from(gaps).unwrap_or(i32::MAX);
            root.layout(available.inset(gap), gap, minimums, &mut frames);
        }
        frames
    }

    fn windows(&self) -> Vec<WindowId> {
        let mut windows = Vec::new();
        if let Some(root) = &self.root {
            root.leaves(&mut windows);
        }
        windows
    }

    fn tree(&self) -> Option<LayoutTree> {
        self.root.as_ref().map(Node::to_tree)
    }

    fn set_tree(&mut self, tree: Option<&LayoutTree>, _available: Rect, _gaps: u32) {
        self.root = tree.map(Node::from_tree);
        self.next_split = None;
    }
}

#[cfg(test)]
mod tests;
