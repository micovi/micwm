//! `whoami`: the window of a process or of its nearest ancestor that has one.

use micwm_core::{Pid, WindowId};

use crate::sys;

/// Looks up the parent of a process.
pub trait ParentLookup {
    /// The parent of `pid`, or `None` when it is unknown.
    fn parent(&self, pid: Pid) -> Option<Pid>;
}

/// The process table of the system.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcParents;

impl ParentLookup for ProcParents {
    fn parent(&self, pid: Pid) -> Option<Pid> {
        sys::parent_pid(pid.0).map(Pid)
    }
}

/// How many ancestors are tried before giving up. Guards against a cycle.
pub const MAX_DEPTH: usize = 64;

/// Walks from `start` up the process tree and returns the first window `window_of`
/// knows. Stops at pid 1, at a process without a known parent, and after
/// [`MAX_DEPTH`] steps.
pub fn window_of_ancestor(
    start: Pid,
    parents: &dyn ParentLookup,
    window_of: impl Fn(Pid) -> Option<WindowId>,
) -> Option<WindowId> {
    let mut pid = start;
    for _ in 0..MAX_DEPTH {
        if pid.0 <= 0 {
            return None;
        }
        if let Some(window) = window_of(pid) {
            return Some(window);
        }
        if pid.0 == 1 {
            return None;
        }
        pid = parents.parent(pid)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    struct Table(BTreeMap<i32, i32>);

    impl ParentLookup for Table {
        fn parent(&self, pid: Pid) -> Option<Pid> {
            self.0.get(&pid.0).copied().map(Pid)
        }
    }

    fn table(pairs: &[(i32, i32)]) -> Table {
        Table(pairs.iter().copied().collect())
    }

    fn terminal(pid: Pid) -> Option<WindowId> {
        (pid == Pid(300)).then_some(WindowId(7))
    }

    #[test]
    fn the_process_itself_is_tried_first() {
        let parents = table(&[]);
        assert_eq!(
            window_of_ancestor(Pid(300), &parents, terminal),
            Some(WindowId(7))
        );
    }

    #[test]
    fn walks_up_to_the_app_that_owns_a_window() {
        let parents = table(&[(900, 500), (500, 300), (300, 1)]);
        assert_eq!(
            window_of_ancestor(Pid(900), &parents, terminal),
            Some(WindowId(7))
        );
    }

    #[test]
    fn stops_at_launchd_and_at_an_unknown_parent() {
        let to_launchd = table(&[(900, 1), (1, 300)]);
        assert_eq!(window_of_ancestor(Pid(900), &to_launchd, terminal), None);
        let orphan = table(&[(900, 800)]);
        assert_eq!(window_of_ancestor(Pid(900), &orphan, terminal), None);
        assert_eq!(window_of_ancestor(Pid(0), &orphan, terminal), None);
    }

    #[test]
    fn a_cycle_ends_after_the_depth_limit() {
        let cycle = table(&[(900, 800), (800, 900)]);
        assert_eq!(window_of_ancestor(Pid(900), &cycle, terminal), None);
    }

    #[test]
    fn the_real_process_table_knows_our_parent() {
        let own = Pid(i32::try_from(std::process::id()).unwrap());
        assert!(ProcParents.parent(own).is_some());
    }
}
