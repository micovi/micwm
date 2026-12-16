//! The key binding overlay: a tall panel at the right edge of the screen that lists
//! every binding, mode by mode, in the style of the setup window.

pub use crate::onboarding::{KeyPart, KeyRow};

/// What the overlay lists.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cheatsheet {
    /// The sections, top to bottom: the `default` mode first, then the other modes.
    pub sections: Vec<Section>,
}

/// The bindings of one mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The heading, for example `Keys` or `Resize mode`.
    pub title: String,
    /// Whether this is the mode that is active now.
    pub active: bool,
    /// The bindings as rows of keycaps.
    pub rows: Vec<KeyRow>,
}
