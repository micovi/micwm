//! Typed identifiers. Each stays fixed for the life of the object it names.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A window, identified by its `CGWindowID`. Printed as `window:<id>`; serialized as
/// the bare number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WindowId(pub u32);

/// A workspace. Printed as `workspace:<id>`. The name of a workspace is separate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkspaceId(pub u32);

/// A Unix process ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Pid(pub i32);

/// Counts state changes of a [`World`](crate::World). It only grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Revision(pub u64);

impl Revision {
    /// The revision after this one.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl fmt::Display for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "window:{}", self.0)
    }
}

impl fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "workspace:{}", self.0)
    }
}

impl fmt::Display for Pid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_print_with_their_type() {
        assert_eq!(WindowId(7).to_string(), "window:7");
        assert_eq!(WorkspaceId(2).to_string(), "workspace:2");
        assert_eq!(Pid(41).to_string(), "41");
    }

    #[test]
    fn revision_grows_and_saturates() {
        assert_eq!(Revision(1).next(), Revision(2));
        assert_eq!(Revision(u64::MAX).next(), Revision(u64::MAX));
    }
}
