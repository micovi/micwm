//! Keeps the daemon's queue quiet: of all the keys and pointer events the monitor
//! reports, only the first after each modifier change can matter.

use micwm_core::Modifiers;
use micwm_macos::Watched;

/// Decides which reports go on to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gate {
    held: Modifiers,
    interrupted: bool,
}

impl Gate {
    /// Whether `watched` is worth passing on.
    pub fn pass(&mut self, watched: Watched) -> bool {
        match watched {
            Watched::Modifiers(held) => {
                self.held = held;
                self.interrupted = false;
                true
            }
            Watched::Key | Watched::Pointer => {
                if self.held.is_empty() || self.interrupted {
                    return false;
                }
                self.interrupted = true;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::Modifier;
    use proptest::collection::vec;
    use proptest::prelude::*;

    use super::*;
    use crate::hud::strategies::modifiers;
    use crate::hud::{Event, Machine};

    const ALT: Modifiers = Modifiers::NONE.with(Modifier::Alt);

    #[test]
    fn keys_without_a_modifier_do_not_pass() {
        let mut gate = Gate::default();
        assert!(!gate.pass(Watched::Key));
        assert!(!gate.pass(Watched::Pointer));

        assert!(gate.pass(Watched::Modifiers(ALT)));
        assert!(gate.pass(Watched::Modifiers(Modifiers::NONE)));
        assert!(!gate.pass(Watched::Key));
        assert!(!gate.pass(Watched::Pointer));
    }

    #[test]
    fn only_the_first_key_after_a_modifier_change_passes() {
        let mut gate = Gate::default();
        gate.pass(Watched::Modifiers(ALT));
        assert!(gate.pass(Watched::Key));
        assert!(!gate.pass(Watched::Key));
        assert!(!gate.pass(Watched::Pointer));

        let mut gate = Gate::default();
        gate.pass(Watched::Modifiers(ALT));
        assert!(gate.pass(Watched::Pointer));
        assert!(!gate.pass(Watched::Pointer));
        assert!(!gate.pass(Watched::Key));
    }

    #[test]
    fn a_new_modifier_change_opens_the_gate_again() {
        let mut gate = Gate::default();
        gate.pass(Watched::Modifiers(ALT));
        assert!(gate.pass(Watched::Key));
        assert!(!gate.pass(Watched::Key));
        assert!(gate.pass(Watched::Modifiers(ALT.with(Modifier::Shift))));
        assert!(gate.pass(Watched::Pointer));
        assert!(!gate.pass(Watched::Key));
    }

    #[test]
    fn every_modifier_change_passes() {
        let mut gate = Gate::default();
        assert!(gate.pass(Watched::Modifiers(Modifiers::NONE)));
        assert!(gate.pass(Watched::Modifiers(ALT)));
        assert!(gate.pass(Watched::Modifiers(ALT)));
        gate.pass(Watched::Key);
        assert!(gate.pass(Watched::Modifiers(ALT)));
        assert!(gate.pass(Watched::Modifiers(Modifiers::NONE)));
    }

    /// What the monitor reports, or the end of the timer started last.
    #[derive(Debug, Clone, Copy)]
    enum Step {
        Report(Watched),
        ExpireLatest,
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            3 => modifiers().prop_map(|held| Step::Report(Watched::Modifiers(held))),
            3 => Just(Step::Report(Watched::Key)),
            3 => Just(Step::Report(Watched::Pointer)),
            2 => Just(Step::ExpireLatest),
        ]
    }

    const fn event(watched: Watched) -> Event {
        match watched {
            Watched::Modifiers(held) => Event::Modifiers(held),
            Watched::Key => Event::Key,
            Watched::Pointer => Event::Pointer,
        }
    }

    /// A machine and the generation of the timer it started last.
    struct Fed {
        machine: Machine,
        latest: u64,
    }

    impl Fed {
        fn new(trigger: Modifiers) -> Self {
            let mut machine = Machine::default();
            machine.set_trigger(Some(trigger));
            Self { machine, latest: 0 }
        }

        fn feed(&mut self, event: Event) -> Option<u64> {
            let started = self.machine.feed(event);
            if let Some(generation) = started {
                self.latest = generation;
            }
            started
        }

        fn expire(&mut self) -> Option<u64> {
            self.feed(Event::Expired(self.latest))
        }
    }

    proptest! {
        /// The gate loses nothing the machine needs: a machine fed every report and
        /// one fed only what the gate passes start the same timers and agree on
        /// whether the strip shows, after every step.
        #[test]
        fn the_gate_is_lossless(
            trigger in modifiers().prop_filter("a trigger is never empty", |held| !held.is_empty()),
            steps in vec(step(), 0..80),
        ) {
            let mut gate = Gate::default();
            let mut direct = Fed::new(trigger);
            let mut gated = Fed::new(trigger);
            for step in steps {
                let (all, passed) = match step {
                    Step::Report(watched) => {
                        let all = direct.feed(event(watched));
                        let passed = if gate.pass(watched) {
                            gated.feed(event(watched))
                        } else {
                            None
                        };
                        (all, passed)
                    }
                    Step::ExpireLatest => (direct.expire(), gated.expire()),
                };
                prop_assert_eq!(all, passed, "timers after {:?}", step);
                prop_assert_eq!(
                    direct.machine.is_shown(),
                    gated.machine.is_shown(),
                    "shown after {:?}",
                    step
                );
            }
        }
    }
}
