//! What the platform reports about a window, and the states a window can be in.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::ids::{Pid, WindowId};

/// How a window takes part in the layout, as classified by the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowKind {
    /// A standard window that joins the tiled layout.
    Tiled,
    /// A dialog or similar that keeps its own frame.
    Floating,
    /// A popup, menu, or other surface the manager never touches.
    Ignored,
}

/// The native macOS state of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NativeState {
    /// Neither fullscreen nor minimized.
    #[default]
    Normal,
    /// Native fullscreen.
    Fullscreen,
    /// Minimized to the Dock.
    Minimized,
}

/// A window as the platform sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    /// The `CGWindowID`.
    pub id: WindowId,
    /// The owning process.
    pub pid: Pid,
    /// The bundle ID of the owning app, for example `com.apple.finder`.
    pub app_id: String,
    /// The title. May be empty.
    pub title: String,
    /// The current frame on screen.
    pub frame: Rect,
    /// The classification.
    pub kind: WindowKind,
}

/// The lifecycle state of a window in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowState {
    /// In the tiled layout of its workspace.
    Tiled,
    /// In the floating list of its workspace.
    Floating,
    /// Native fullscreen; out of the layout until it returns to normal.
    Fullscreen,
    /// Minimized; out of the layout until it returns to normal.
    Minimized,
    /// Tracked and never touched.
    Ignored,
}

impl WindowState {
    /// The state for a classification and a native state. An ignored window stays ignored
    /// whatever its native state.
    #[must_use]
    pub const fn of(kind: WindowKind, native: NativeState) -> Self {
        match (kind, native) {
            (
                WindowKind::Ignored,
                NativeState::Normal | NativeState::Fullscreen | NativeState::Minimized,
            ) => Self::Ignored,
            (WindowKind::Tiled | WindowKind::Floating, NativeState::Fullscreen) => Self::Fullscreen,
            (WindowKind::Tiled | WindowKind::Floating, NativeState::Minimized) => Self::Minimized,
            (WindowKind::Tiled, NativeState::Normal) => Self::Tiled,
            (WindowKind::Floating, NativeState::Normal) => Self::Floating,
        }
    }

    /// Whether the window is tiled or floating, so the manager sets its frame.
    #[must_use]
    pub const fn is_arranged(self) -> bool {
        match self {
            Self::Tiled | Self::Floating => true,
            Self::Fullscreen | Self::Minimized | Self::Ignored => false,
        }
    }

    /// The lowercase name: `tiled`, `floating`, `fullscreen`, `minimized`, `ignored`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tiled => "tiled",
            Self::Floating => "floating",
            Self::Fullscreen => "fullscreen",
            Self::Minimized => "minimized",
            Self::Ignored => "ignored",
        }
    }
}

impl fmt::Display for WindowState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_state_wins_unless_ignored() {
        assert_eq!(
            WindowState::of(WindowKind::Tiled, NativeState::Fullscreen),
            WindowState::Fullscreen
        );
        assert_eq!(
            WindowState::of(WindowKind::Floating, NativeState::Minimized),
            WindowState::Minimized
        );
        assert_eq!(
            WindowState::of(WindowKind::Ignored, NativeState::Fullscreen),
            WindowState::Ignored
        );
        assert_eq!(
            WindowState::of(WindowKind::Floating, NativeState::Normal).to_string(),
            "floating"
        );
        assert!(WindowState::Tiled.is_arranged());
        assert!(!WindowState::Ignored.is_arranged());
    }
}
