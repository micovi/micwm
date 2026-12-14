//! The last known description of every window, kept for sweeps.
//!
//! App threads update the registry as they learn things. A sweep reads all of it, so
//! the windows of an app that does not answer are still listed, with what was last
//! known about them. Only certain removals take a window out.

use std::collections::BTreeMap;

use micwm_core::{Pid, Rect, WindowId, WindowInfo};

/// What one app's scan found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanOutcome {
    /// The app answered. `seen` are its current windows; `gone` are known windows that
    /// are proven destroyed. A known window in neither list keeps its description.
    Answered {
        /// The windows that were described.
        seen: Vec<WindowInfo>,
        /// The windows that are certainly gone.
        gone: Vec<WindowId>,
    },
    /// The app did not answer or failed. Nothing changes.
    Unanswered,
}

/// Last known window descriptions by window ID.
#[derive(Debug, Default)]
pub struct Registry {
    windows: BTreeMap<WindowId, WindowInfo>,
}

impl Registry {
    /// An empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a new window or a new description of a known one.
    pub fn upsert(&mut self, info: WindowInfo) {
        self.windows.insert(info.id, info);
    }

    /// Records the observed frame of a known window.
    pub fn set_frame(&mut self, window: WindowId, frame: Rect) {
        if let Some(info) = self.windows.get_mut(&window) {
            info.frame = frame;
        }
    }

    /// Removes a window that is certainly gone. Returns its last description.
    pub fn remove(&mut self, window: WindowId) -> Option<WindowInfo> {
        self.windows.remove(&window)
    }

    /// Removes every window of an app that terminated. Returns their IDs.
    pub fn remove_app(&mut self, pid: Pid) -> Vec<WindowId> {
        let ids: Vec<WindowId> = self
            .windows
            .values()
            .filter(|info| info.pid == pid)
            .map(|info| info.id)
            .collect();
        for id in &ids {
            self.windows.remove(id);
        }
        ids
    }

    /// Applies the result of one app's scan.
    pub fn apply_scan(&mut self, outcome: ScanOutcome) {
        match outcome {
            ScanOutcome::Answered { seen, gone } => {
                for id in gone {
                    self.windows.remove(&id);
                }
                for info in seen {
                    self.upsert(info);
                }
            }
            ScanOutcome::Unanswered => {}
        }
    }

    /// The app that owns a window.
    #[must_use]
    pub fn pid_of(&self, window: WindowId) -> Option<Pid> {
        self.windows.get(&window).map(|info| info.pid)
    }

    /// The last known description of a window.
    #[must_use]
    pub fn get(&self, window: WindowId) -> Option<&WindowInfo> {
        self.windows.get(&window)
    }

    /// Every known window, ordered by ID. This is the content of a sweep.
    #[must_use]
    pub fn all(&self) -> Vec<WindowInfo> {
        self.windows.values().cloned().collect()
    }

    /// The number of known windows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// Whether no window is known.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::WindowKind;

    use super::*;

    fn info(id: u32, pid: i32) -> WindowInfo {
        WindowInfo {
            id: WindowId(id),
            pid: Pid(pid),
            app_id: format!("app.{pid}"),
            title: format!("w{id}"),
            frame: Rect::new(0, 0, 100, 100),
            kind: WindowKind::Tiled,
        }
    }

    fn ids(registry: &Registry) -> Vec<u32> {
        registry.all().iter().map(|info| info.id.0).collect()
    }

    fn two_apps() -> Registry {
        let mut registry = Registry::new();
        registry.upsert(info(1, 10));
        registry.upsert(info(2, 10));
        registry.upsert(info(3, 20));
        registry
    }

    #[test]
    fn upsert_adds_and_updates() {
        let mut registry = Registry::new();
        assert!(registry.is_empty());
        registry.upsert(info(1, 10));
        let mut changed = info(1, 10);
        changed.title = "renamed".to_owned();
        registry.upsert(changed);
        assert_eq!(registry.len(), 1);
        assert_eq!(registry.get(WindowId(1)).unwrap().title, "renamed");
        assert_eq!(registry.pid_of(WindowId(1)), Some(Pid(10)));
        assert_eq!(registry.pid_of(WindowId(9)), None);
    }

    #[test]
    fn a_timeout_keeps_every_window_of_the_app_with_its_last_description() {
        let mut registry = two_apps();
        registry.set_frame(WindowId(1), Rect::new(5, 6, 7, 8));
        registry.apply_scan(ScanOutcome::Unanswered);
        assert_eq!(ids(&registry), vec![1, 2, 3]);
        assert_eq!(
            registry.get(WindowId(1)).unwrap().frame,
            Rect::new(5, 6, 7, 8)
        );
    }

    #[test]
    fn an_answer_removes_only_what_is_proven_gone() {
        let mut registry = two_apps();
        // Window 1 was described again, window 2 was neither seen nor proven gone
        // (say it sits on another Space or its own read timed out).
        registry.apply_scan(ScanOutcome::Answered {
            seen: vec![info(1, 10), info(4, 10)],
            gone: vec![],
        });
        assert_eq!(ids(&registry), vec![1, 2, 3, 4]);
        registry.apply_scan(ScanOutcome::Answered {
            seen: vec![info(1, 10)],
            gone: vec![WindowId(2)],
        });
        assert_eq!(ids(&registry), vec![1, 3, 4]);
    }

    #[test]
    fn a_terminated_app_loses_its_windows_and_no_others() {
        let mut registry = two_apps();
        assert_eq!(registry.remove_app(Pid(10)), vec![WindowId(1), WindowId(2)]);
        assert_eq!(ids(&registry), vec![3]);
        assert_eq!(registry.remove_app(Pid(10)), vec![]);
    }

    #[test]
    fn remove_returns_the_last_description_once() {
        let mut registry = two_apps();
        assert_eq!(registry.remove(WindowId(3)), Some(info(3, 20)));
        assert_eq!(registry.remove(WindowId(3)), None);
    }

    #[test]
    fn a_frame_for_an_unknown_window_is_dropped() {
        let mut registry = Registry::new();
        registry.set_frame(WindowId(1), Rect::new(1, 1, 1, 1));
        assert!(registry.is_empty());
    }
}
