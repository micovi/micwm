//! The queue of pending frame writes of one app.
//!
//! The main thread pushes; the app's thread pops. A write for a window that already
//! has one pending replaces it and keeps its place in line, so a burst of layout
//! changes costs one write per window and no window is starved.

use std::collections::{HashMap, VecDeque};

use micwm_core::{Rect, WindowId};

/// What [`WriteQueue::push`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// The window had no pending write; one was added at the back.
    Queued,
    /// The window had a pending write; its frame was replaced.
    Replaced,
}

/// Pending frame writes, at most one per window, in first-come order.
#[derive(Debug, Default)]
pub struct WriteQueue {
    order: VecDeque<WindowId>,
    frames: HashMap<WindowId, Rect>,
}

impl WriteQueue {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a write, replacing a pending one for the same window.
    pub fn push(&mut self, window: WindowId, frame: Rect) -> Pushed {
        if self.frames.insert(window, frame).is_some() {
            return Pushed::Replaced;
        }
        self.order.push_back(window);
        Pushed::Queued
    }

    /// Takes the oldest pending write.
    pub fn pop(&mut self) -> Option<(WindowId, Rect)> {
        let window = self.order.pop_front()?;
        let frame = self.frames.remove(&window)?;
        Some((window, frame))
    }

    /// Drops the pending write of a window that is gone. Returns whether there was one.
    pub fn cancel(&mut self, window: WindowId) -> bool {
        if self.frames.remove(&window).is_none() {
            return false;
        }
        self.order.retain(|queued| *queued != window);
        true
    }

    /// The number of pending writes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// Whether nothing is pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;

    use super::*;

    fn frame(n: i32) -> Rect {
        Rect::new(n, n, 100, 100)
    }

    #[test]
    fn writes_come_out_in_order() {
        let mut queue = WriteQueue::new();
        assert!(queue.is_empty());
        assert_eq!(queue.push(WindowId(1), frame(1)), Pushed::Queued);
        assert_eq!(queue.push(WindowId(2), frame(2)), Pushed::Queued);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop(), Some((WindowId(1), frame(1))));
        assert_eq!(queue.pop(), Some((WindowId(2), frame(2))));
        assert_eq!(queue.pop(), None);
    }

    #[test]
    fn a_newer_write_replaces_the_pending_one_and_keeps_its_place() {
        let mut queue = WriteQueue::new();
        queue.push(WindowId(1), frame(1));
        queue.push(WindowId(2), frame(2));
        assert_eq!(queue.push(WindowId(1), frame(9)), Pushed::Replaced);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop(), Some((WindowId(1), frame(9))));
        assert_eq!(queue.pop(), Some((WindowId(2), frame(2))));
        assert!(queue.is_empty());
    }

    #[test]
    fn a_write_after_a_pop_is_queued_again() {
        let mut queue = WriteQueue::new();
        queue.push(WindowId(1), frame(1));
        queue.pop();
        assert_eq!(queue.push(WindowId(1), frame(2)), Pushed::Queued);
        assert_eq!(queue.pop(), Some((WindowId(1), frame(2))));
    }

    #[test]
    fn cancel_drops_only_that_window() {
        let mut queue = WriteQueue::new();
        queue.push(WindowId(1), frame(1));
        queue.push(WindowId(2), frame(2));
        assert!(queue.cancel(WindowId(1)));
        assert!(!queue.cancel(WindowId(1)));
        assert!(!queue.cancel(WindowId(7)));
        assert_eq!(queue.pop(), Some((WindowId(2), frame(2))));
        assert_eq!(queue.pop(), None);
    }

    proptest! {
        /// Draining yields each pushed window once, with its latest frame, ordered by
        /// the first push since it was last popped.
        #[test]
        fn drain_yields_the_latest_frame_per_window(
            pushes in proptest::collection::vec((0u32..6, -50i32..50), 0..60),
        ) {
            let mut queue = WriteQueue::new();
            let mut latest = BTreeMap::new();
            let mut first_seen = Vec::new();
            for (id, n) in pushes {
                queue.push(WindowId(id), frame(n));
                if latest.insert(id, n).is_none() {
                    first_seen.push(id);
                }
            }
            prop_assert_eq!(queue.len(), first_seen.len());
            let mut drained = Vec::new();
            while let Some((window, rect)) = queue.pop() {
                drained.push((window.0, rect));
            }
            let expected: Vec<(u32, Rect)> =
                first_seen.iter().map(|id| (*id, frame(latest[id]))).collect();
            prop_assert_eq!(drained, expected);
            prop_assert!(queue.is_empty());
        }
    }
}
