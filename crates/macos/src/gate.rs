//! Holds inputs back until the first sweep, so the daemon lays the desktop out once.
//!
//! When the backend starts working, every app describes its windows. Sent one by one,
//! each description would make the daemon tile again. While the gate holds, what a
//! sweep carries anyway is dropped, and what it cannot carry waits and follows it.

use micwm_core::{Input, WindowId, WindowInfo};

/// Whether inputs pass or wait for the first sweep.
#[derive(Debug, Default)]
pub enum Gate {
    /// Every input passes as it is.
    #[default]
    Open,
    /// The first sweep has not been sent. Holds the inputs that follow it.
    Holding(Vec<Input>),
}

impl Gate {
    /// Starts holding. A gate that already holds keeps what it holds.
    pub fn hold(&mut self) {
        match self {
            Self::Open => *self = Self::Holding(Vec::new()),
            Self::Holding(_) => {}
        }
    }

    /// Opens the gate for a list of every window that the daemon gets some other way
    /// than as [`Input::Sweep`] (the return value of a blocking sweep). Returns the
    /// inputs that waited and are about windows in the list, in order.
    pub fn open_for(&mut self, windows: &[WindowInfo]) -> Vec<Input> {
        match std::mem::take(self) {
            Self::Open => Vec::new(),
            Self::Holding(waiting) => about_listed(windows, waiting),
        }
    }

    /// Takes an input and returns what goes to the daemon now, in order.
    ///
    /// While holding:
    /// - `WindowAppeared`, `WindowGone`, `FrameObserved`, and `WindowSettled` are
    ///   dropped: the registry has the change and the sweep is taken from the registry.
    /// - `PointerReleased` is dropped: it ends a drag the daemon saw no frame of.
    /// - `NativeStateChanged` and `WindowFocused` wait, since the daemon ignores them
    ///   for windows it does not know yet.
    /// - `Sweep` opens the gate: it goes out followed by what waited, without the
    ///   inputs about windows the sweep does not list.
    /// - Everything else passes.
    pub fn admit(&mut self, input: Input) -> Vec<Input> {
        let Self::Holding(waiting) = self else {
            return vec![input];
        };
        match input {
            Input::WindowAppeared(_)
            | Input::WindowGone(_)
            | Input::FrameObserved { .. }
            | Input::WindowSettled { .. }
            | Input::PointerReleased => Vec::new(),
            Input::NativeStateChanged { .. } | Input::WindowFocused(_) => {
                waiting.push(input);
                Vec::new()
            }
            Input::Sweep(windows) => {
                let mut out = self.open_for(&windows);
                out.insert(0, Input::Sweep(windows));
                out
            }
            Input::MonitorsChanged(_)
            | Input::LockChanged(_)
            | Input::Command(_)
            | Input::ConfigLoaded(_) => vec![input],
        }
    }
}

/// The inputs that waited and are about windows in the list, in order.
fn about_listed(windows: &[WindowInfo], waiting: Vec<Input>) -> Vec<Input> {
    let listed: Vec<WindowId> = windows.iter().map(|info| info.id).collect();
    let mut out = Vec::with_capacity(waiting.len());
    for input in waiting {
        let about = match &input {
            Input::NativeStateChanged { id, .. } | Input::WindowFocused(id) => Some(*id),
            Input::WindowAppeared(_)
            | Input::WindowGone(_)
            | Input::FrameObserved { .. }
            | Input::WindowSettled { .. }
            | Input::PointerReleased
            | Input::MonitorsChanged(_)
            | Input::Sweep(_)
            | Input::LockChanged(_)
            | Input::Command(_)
            | Input::ConfigLoaded(_) => None,
        };
        if about.is_none_or(|id| listed.contains(&id)) {
            out.push(input);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use micwm_core::{LockState, MonitorInfo, NativeState, Pid, Rect, SettledBy, WindowKind};

    use super::*;

    fn window(id: u32) -> WindowInfo {
        WindowInfo {
            id: WindowId(id),
            pid: Pid(1),
            app_id: "a".to_owned(),
            title: String::new(),
            frame: Rect::new(0, 0, 10, 10),
            kind: WindowKind::Tiled,
        }
    }

    fn minimized(id: u32) -> Input {
        Input::NativeStateChanged {
            id: WindowId(id),
            state: NativeState::Minimized,
        }
    }

    fn moved(id: u32) -> Input {
        Input::FrameObserved {
            id: WindowId(id),
            frame: Rect::new(1, 1, 10, 10),
        }
    }

    fn settled(id: u32, by: SettledBy) -> Input {
        Input::WindowSettled {
            id: WindowId(id),
            by,
        }
    }

    #[test]
    fn an_open_gate_passes_everything_unchanged() {
        let mut gate = Gate::default();
        for input in [
            Input::WindowAppeared(window(1)),
            Input::WindowGone(WindowId(1)),
            Input::WindowFocused(WindowId(1)),
            minimized(1),
            moved(1),
            settled(1, SettledBy::Time),
            settled(1, SettledBy::User),
            Input::PointerReleased,
            Input::Sweep(vec![window(1)]),
        ] {
            assert_eq!(gate.admit(input.clone()), vec![input]);
        }
    }

    #[test]
    fn a_holding_gate_drops_what_the_sweep_carries() {
        let mut gate = Gate::default();
        gate.hold();
        assert!(gate.admit(Input::WindowAppeared(window(1))).is_empty());
        assert!(gate.admit(Input::WindowAppeared(window(2))).is_empty());
        assert!(gate.admit(moved(1)).is_empty());
        assert!(gate.admit(Input::PointerReleased).is_empty());
        assert!(gate.admit(Input::WindowGone(WindowId(2))).is_empty());
        let sweep = Input::Sweep(vec![window(1)]);
        assert_eq!(gate.admit(sweep.clone()), vec![sweep]);
    }

    #[test]
    fn a_window_that_settles_before_the_first_sweep_is_not_reported() {
        let mut gate = Gate::default();
        gate.hold();
        for by in [SettledBy::Time, SettledBy::User] {
            assert!(gate.admit(settled(1, by)).is_empty());
        }
        let sweep = Input::Sweep(vec![window(1)]);
        assert_eq!(gate.admit(sweep.clone()), vec![sweep]);
    }

    #[test]
    fn native_state_and_focus_follow_the_first_sweep_in_order() {
        let mut gate = Gate::default();
        gate.hold();
        assert!(gate.admit(minimized(2)).is_empty());
        assert!(gate.admit(Input::WindowFocused(WindowId(1))).is_empty());
        let sweep = Input::Sweep(vec![window(1), window(2)]);
        assert_eq!(
            gate.admit(sweep.clone()),
            vec![sweep, minimized(2), Input::WindowFocused(WindowId(1))]
        );
    }

    #[test]
    fn what_waited_for_a_window_the_sweep_does_not_list_is_dropped() {
        let mut gate = Gate::default();
        gate.hold();
        assert!(gate.admit(minimized(7)).is_empty());
        assert!(gate.admit(Input::WindowFocused(WindowId(7))).is_empty());
        assert!(gate.admit(minimized(1)).is_empty());
        let sweep = Input::Sweep(vec![window(1)]);
        assert_eq!(gate.admit(sweep.clone()), vec![sweep, minimized(1)]);
    }

    #[test]
    fn the_first_sweep_opens_the_gate() {
        let mut gate = Gate::default();
        gate.hold();
        let _ = gate.admit(Input::Sweep(Vec::new()));
        let appeared = Input::WindowAppeared(window(3));
        assert_eq!(gate.admit(appeared.clone()), vec![appeared]);
        assert_eq!(gate.admit(minimized(3)), vec![minimized(3)]);
    }

    #[test]
    fn monitor_and_lock_changes_pass_a_holding_gate() {
        let mut gate = Gate::default();
        gate.hold();
        let monitors =
            Input::MonitorsChanged(vec![MonitorInfo::primary(Rect::new(0, 0, 100, 100))]);
        let lock = Input::LockChanged(LockState::Locked);
        assert_eq!(gate.admit(monitors.clone()), vec![monitors]);
        assert_eq!(gate.admit(lock.clone()), vec![lock]);
    }

    #[test]
    fn opening_for_a_list_returns_what_waited_for_its_windows_and_opens() {
        let mut gate = Gate::default();
        gate.hold();
        let _ = gate.admit(minimized(1));
        let _ = gate.admit(minimized(2));
        assert_eq!(gate.open_for(&[window(1)]), vec![minimized(1)]);
        assert!(gate.open_for(&[window(1)]).is_empty());
        assert_eq!(gate.admit(moved(1)), vec![moved(1)]);
    }

    #[test]
    fn opening_an_open_gate_returns_nothing() {
        let mut gate = Gate::default();
        assert!(gate.open_for(&[window(1)]).is_empty());
    }

    #[test]
    fn holding_twice_keeps_what_waits() {
        let mut gate = Gate::default();
        gate.hold();
        let _ = gate.admit(minimized(1));
        gate.hold();
        assert_eq!(gate.open_for(&[window(1)]), vec![minimized(1)]);
    }
}
