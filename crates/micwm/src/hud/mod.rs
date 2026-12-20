//! When the workspace strip shows: which modifiers call it up ([`trigger`]), what the
//! monitor's reports are worth passing on ([`Gate`]), and the state ([`Machine`]).
//! Nothing here touches the window system.

mod gate;
mod machine;
mod trigger;

pub use self::gate::Gate;
pub use self::machine::{Event, Machine};
pub use self::trigger::trigger;

/// Strategies the property tests of this module share.
#[cfg(test)]
mod strategies {
    use micwm_core::{Modifier, Modifiers};
    use proptest::prelude::*;

    /// Any set of the four modifiers.
    pub fn modifiers() -> impl Strategy<Value = Modifiers> {
        any::<[bool; 4]>().prop_map(|held| {
            let mut modifiers = Modifiers::NONE;
            for (modifier, held) in Modifier::ALL.into_iter().zip(held) {
                if held {
                    modifiers = modifiers.with(modifier);
                }
            }
            modifiers
        })
    }
}
