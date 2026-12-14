//! The last known description of every window, kept for sweeps.
//!
//! App threads update the registry as they learn things. A sweep reads all of it, so
//! the windows of an app that does not answer are still listed, with what was last
//! known about them. Only certain removals take a window out.

use std::collections::BTreeMap;

use micwm_core::{Pid, Rect, WindowId, WindowInfo};

use crate::ax_error::{AxError, AxResult};

/// Decides which known windows of an app a scan proves gone.
///
/// `listed` are the windows the app listed. A known window that is not listed may
/// just sit on another Space, so each one is asked through `probe`; only an answer
/// that the element no longer exists removes it. After a timeout the app is not asked
/// again and the remaining windows stay.
pub fn proven_gone(
    known: &[WindowId],
    listed: &[WindowId],
    mut probe: impl FnMut(WindowId) -> AxResult<()>,
) -> Vec<WindowId> {
    let mut gone = Vec::new();
    for id in known {
        if listed.contains(id) {
            continue;
        }
        let Err(error) = probe(*id) else {
            continue;
        };
        if error.proves_gone() {
            gone.push(*id);
        } else if error == AxError::TimedOut {
            break;
        }
    }
    gone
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
    use crate::ax_error::AxFailure;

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

    const INVALID: AxError = AxError::Failed(AxFailure::InvalidElement);
    const KNOWN: [WindowId; 3] = [WindowId(1), WindowId(2), WindowId(3)];

    #[test]
    fn listed_windows_are_never_probed_or_removed() {
        let gone = proven_gone(&KNOWN, &KNOWN, |id| panic!("probed {id}"));
        assert_eq!(gone, vec![]);
    }

    #[test]
    fn an_unlisted_window_that_still_answers_stays() {
        // Window 2 is on another Space: not listed, but its element is alive.
        let gone = proven_gone(&KNOWN, &[WindowId(1), WindowId(3)], |_| Ok(()));
        assert_eq!(gone, vec![]);
    }

    #[test]
    fn an_unlisted_window_whose_element_is_invalid_is_gone() {
        let gone = proven_gone(&KNOWN, &[WindowId(1)], |id| {
            if id == WindowId(2) {
                Err(INVALID)
            } else {
                Ok(())
            }
        });
        assert_eq!(gone, vec![WindowId(2)]);
    }

    #[test]
    fn a_timeout_never_makes_a_window_look_gone() {
        let gone = proven_gone(&KNOWN, &[], |_| Err(AxError::TimedOut));
        assert_eq!(gone, vec![]);
    }

    #[test]
    fn after_a_timeout_the_app_is_not_asked_again() {
        let mut probed = Vec::new();
        let gone = proven_gone(&KNOWN, &[], |id| {
            probed.push(id);
            if id == WindowId(1) {
                Err(INVALID)
            } else {
                Err(AxError::TimedOut)
            }
        });
        assert_eq!(gone, vec![WindowId(1)]);
        assert_eq!(probed, vec![WindowId(1), WindowId(2)]);
    }

    #[test]
    fn other_failures_prove_nothing() {
        let gone = proven_gone(&KNOWN, &[], |_| {
            Err(AxError::Failed(AxFailure::Other(-25200)))
        });
        assert_eq!(gone, vec![]);
    }

    #[test]
    fn frames_are_recorded_for_known_windows() {
        let mut registry = two_apps();
        registry.set_frame(WindowId(1), Rect::new(5, 6, 7, 8));
        assert_eq!(ids(&registry), vec![1, 2, 3]);
        assert_eq!(
            registry.get(WindowId(1)).unwrap().frame,
            Rect::new(5, 6, 7, 8)
        );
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
