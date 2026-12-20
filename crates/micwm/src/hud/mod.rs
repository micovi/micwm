//! When the workspace strip shows: which modifiers call it up ([`trigger`]), what the
//! monitor's reports are worth passing on ([`Gate`]), and the state ([`Machine`]).
//! Nothing here touches the window system.

mod gate;
mod machine;
mod trigger;

pub use self::gate::Gate;
pub use self::machine::{Event, Machine};
pub use self::trigger::trigger;
