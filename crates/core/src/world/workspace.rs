//! One workspace: a tiled layout, a list of floating windows, and a focus.

use std::collections::BTreeMap;

use crate::geometry::{Rect, Size};
use crate::ids::{WindowId, WorkspaceId};
use crate::layout::{BspEngine, LayoutEngine, LayoutKind};
use crate::monitor::MonitorId;

#[derive(Debug)]
pub(super) struct Workspace {
    pub(super) id: WorkspaceId,
    pub(super) name: String,
    /// The monitor this workspace belongs to.
    pub(super) home: MonitorId,
    pub(super) engine: Box<dyn LayoutEngine>,
    pub(super) floating: Vec<WindowId>,
    /// The window that has focus while this workspace is visible. It may be fullscreen.
    pub(super) focused: Option<WindowId>,
    /// The tiled window shown over the whole area. Always the focused window.
    pub(super) zoomed: Option<WindowId>,
    /// Windows that had the focus before the current one, most recent first. May hold
    /// windows that left; they are skipped.
    recent: Vec<WindowId>,
}

impl Workspace {
    pub(super) fn new(id: WorkspaceId, name: String, layout: LayoutKind, home: MonitorId) -> Self {
        let engine = layout
            .engine()
            .unwrap_or_else(|_| Box::new(BspEngine::default()));
        Self {
            id,
            name,
            home,
            engine,
            floating: Vec::new(),
            focused: None,
            zoomed: None,
            recent: Vec::new(),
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
    /// goes to the window that had it most recently, else to the window before it in
    /// layout order, else the one after, else none. Returns whether it had focus.
    pub(super) fn detach(&mut self, id: WindowId) -> bool {
        let order = self.order();
        self.engine.remove(id);
        self.floating.retain(|other| *other != id);
        self.recent.retain(|other| *other != id);
        if self.zoomed == Some(id) {
            self.zoomed = None;
        }
        if self.focused != Some(id) {
            return false;
        }
        let mut next = None;
        for candidate in &self.recent {
            if order.contains(candidate) {
                next = Some(*candidate);
                break;
            }
        }
        self.focused = next.or_else(|| match order.iter().position(|other| *other == id) {
            Some(0) => order.get(1).copied(),
            Some(index) => order.get(index - 1).copied(),
            None => order.last().copied(),
        });
        if let Some(next) = self.focused {
            self.recent.retain(|other| *other != next);
        }
        true
    }

    /// Sets the focus. Zoom ends when focus leaves the zoomed window.
    pub(super) fn set_focus(&mut self, id: Option<WindowId>) {
        if self.focused != id
            && let Some(old) = self.focused
        {
            self.recent.retain(|other| *other != old);
            self.recent.insert(0, old);
        }
        if let Some(id) = id {
            self.recent.retain(|other| *other != id);
        }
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

    /// Frames of the tiled windows without zoom, honouring minimum sizes.
    pub(super) fn tree_frames(
        &self,
        screen: Rect,
        gaps: u32,
        minimums: &BTreeMap<WindowId, Size>,
    ) -> BTreeMap<WindowId, Rect> {
        self.engine.frames_with_minimums(screen, gaps, minimums)
    }

    /// Frames of the tiled windows as shown: the zoomed window covers the whole area
    /// inside the gaps and the others keep their tiled frames underneath.
    pub(super) fn frames(
        &self,
        screen: Rect,
        gaps: u32,
        minimums: &BTreeMap<WindowId, Size>,
    ) -> BTreeMap<WindowId, Rect> {
        let mut frames = self.tree_frames(screen, gaps, minimums);
        if let Some(frame) = self.zoomed.and_then(|id| frames.get_mut(&id)) {
            *frame = screen.inset(i32::try_from(gaps).unwrap_or(i32::MAX));
        }
        frames
    }
}
