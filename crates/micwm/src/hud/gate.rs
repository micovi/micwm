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

    use super::*;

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
}
