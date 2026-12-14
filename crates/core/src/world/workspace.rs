//! One workspace: a tiled layout, a list of floating windows, and a focus.

use std::collections::BTreeMap;

use crate::geometry::Rect;
use crate::ids::{WindowId, WorkspaceId};
use crate::layout::{BspEngine, LayoutEngine, LayoutKind};

#[derive(Debug)]
pub(super) struct Workspace {
    pub(super) id: WorkspaceId,
    pub(super) name: String,
    pub(super) engine: Box<dyn LayoutEngine>,
    pub(super) floating: Vec<WindowId>,
    /// The window that has focus while this workspace is visible. It may be fullscreen.
    pub(super) focused: Option<WindowId>,
    /// The tiled window shown over the whole area. Always the focused window.
    pub(super) zoomed: Option<WindowId>,
}

impl Workspace {
    pub(super) fn new(id: WorkspaceId, name: String, layout: LayoutKind) -> Self {
        let engine = layout
            .engine()
            .unwrap_or_else(|_| Box::new(BspEngine::default()));
        Self {
            id,
            name,
            engine,
            floating: Vec::new(),
            focused: None,
            zoomed: None,
        }
    }

    /// Tiles a window next to the focused one.
    pub(super) fn add_tiled(&mut self, id: WindowId, screen: Rect, gaps: u32) {
        self.floating.retain(|other| *other != id);
        self.engine.insert(id, self.focused, screen, gaps);
    }

    pub(super) fn add_floating(&mut self, id: WindowId) {
        self.engine.remove(id);
        if self.zoomed == Some(id) {
            self.zoomed = None;
        }
        if !self.floating.contains(&id) {
            self.floating.push(id);
        }
    }

    /// Takes a window out of the layout and the floating list. When it had focus, focus
    /// goes to the window before it in layout order, else the one after, else none.
    /// Returns whether it had focus.
    pub(super) fn detach(&mut self, id: WindowId) -> bool {
        let order = self.order();
        self.engine.remove(id);
        self.floating.retain(|other| *other != id);
        if self.zoomed == Some(id) {
            self.zoomed = None;
        }
        if self.focused != Some(id) {
            return false;
        }
        self.focused = match order.iter().position(|other| *other == id) {
            Some(0) => order.get(1).copied(),
            Some(index) => order.get(index - 1).copied(),
            None => order.last().copied(),
        };
        true
    }

    /// Sets the focus. Zoom ends when focus leaves the zoomed window.
    pub(super) fn set_focus(&mut self, id: Option<WindowId>) {
        self.focused = id;
        if self.zoomed != id {
            self.zoomed = None;
        }
    }

    /// Tiled windows in layout order, then floating windows.
    pub(super) fn order(&self) -> Vec<WindowId> {
        let mut order = self.engine.windows();
        order.extend(&self.floating);
        order
    }

    /// Frames of the tiled windows without zoom.
    pub(super) fn tree_frames(&self, screen: Rect, gaps: u32) -> BTreeMap<WindowId, Rect> {
        self.engine.frames(screen, gaps)
    }

    /// Frames of the tiled windows as shown: the zoomed window covers the whole area
    /// inside the gaps and the others keep their tiled frames underneath.
    pub(super) fn frames(&self, screen: Rect, gaps: u32) -> BTreeMap<WindowId, Rect> {
        let mut frames = self.tree_frames(screen, gaps);
        if let Some(frame) = self.zoomed.and_then(|id| frames.get_mut(&id)) {
            *frame = screen.inset(i32::try_from(gaps).unwrap_or(i32::MAX));
        }
        frames
    }
}
