//! Accessibility attribute, action, and notification names.

/// `kAXWindowsAttribute`.
pub const WINDOWS: &str = "AXWindows";
/// `kAXFocusedWindowAttribute`.
pub const FOCUSED_WINDOW: &str = "AXFocusedWindow";
/// `kAXMainWindowAttribute`.
pub const MAIN_WINDOW: &str = "AXMainWindow";
/// The app-level switch that VoiceOver-style clients set; it makes some apps animate
/// frame changes.
pub const ENHANCED_USER_INTERFACE: &str = "AXEnhancedUserInterface";
/// `kAXHiddenAttribute` of an app: hidden with Cmd-H.
pub const HIDDEN: &str = "AXHidden";
/// `kAXRoleAttribute`.
pub const ROLE: &str = "AXRole";
/// `kAXSubroleAttribute`.
pub const SUBROLE: &str = "AXSubrole";
/// `kAXIdentifierAttribute`.
pub const IDENTIFIER: &str = "AXIdentifier";
/// `kAXTitleAttribute`.
pub const TITLE: &str = "AXTitle";
/// `kAXPositionAttribute`.
pub const POSITION: &str = "AXPosition";
/// `kAXSizeAttribute`.
pub const SIZE: &str = "AXSize";
/// `kAXMainAttribute`.
pub const MAIN: &str = "AXMain";
/// `kAXMinimizedAttribute`.
pub const MINIMIZED: &str = "AXMinimized";
/// The native fullscreen state of a window.
pub const FULLSCREEN: &str = "AXFullScreen";
/// `kAXEnabledAttribute`.
pub const ENABLED: &str = "AXEnabled";
/// `kAXCloseButtonAttribute`.
pub const CLOSE_BUTTON: &str = "AXCloseButton";
/// `kAXFullScreenButtonAttribute`.
pub const FULLSCREEN_BUTTON: &str = "AXFullScreenButton";
/// `kAXMinimizeButtonAttribute`.
pub const MINIMIZE_BUTTON: &str = "AXMinimizeButton";
/// `kAXZoomButtonAttribute`.
pub const ZOOM_BUTTON: &str = "AXZoomButton";
/// `kAXRaiseAction`.
pub const RAISE: &str = "AXRaise";
/// `kAXPressAction`.
pub const PRESS: &str = "AXPress";

/// The notifications the backend observes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Notification {
    /// An app created a window.
    WindowCreated,
    /// An app's focused window changed.
    FocusedWindowChanged,
    /// An app was hidden.
    ApplicationHidden,
    /// A hidden app was shown again.
    ApplicationShown,
    /// A window was destroyed.
    Destroyed,
    /// A window was minimized.
    Miniaturized,
    /// A window left the Dock.
    Deminiaturized,
    /// A window moved.
    Moved,
    /// A window changed size.
    Resized,
}

impl Notification {
    /// The notifications registered on an app element.
    pub const APP: [Self; 4] = [
        Self::WindowCreated,
        Self::FocusedWindowChanged,
        Self::ApplicationHidden,
        Self::ApplicationShown,
    ];
    /// The notifications registered on each window element.
    pub const WINDOW: [Self; 5] = [
        Self::Destroyed,
        Self::Miniaturized,
        Self::Deminiaturized,
        Self::Moved,
        Self::Resized,
    ];

    /// The name the Accessibility API uses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::WindowCreated => "AXWindowCreated",
            Self::FocusedWindowChanged => "AXFocusedWindowChanged",
            Self::ApplicationHidden => "AXApplicationHidden",
            Self::ApplicationShown => "AXApplicationShown",
            Self::Destroyed => "AXUIElementDestroyed",
            Self::Miniaturized => "AXWindowMiniaturized",
            Self::Deminiaturized => "AXWindowDeminiaturized",
            Self::Moved => "AXWindowMoved",
            Self::Resized => "AXWindowResized",
        }
    }

    /// The notification with a given name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::APP
            .into_iter()
            .chain(Self::WINDOW)
            .find(|notification| notification.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        let all: Vec<Notification> = Notification::APP
            .into_iter()
            .chain(Notification::WINDOW)
            .collect();
        assert_eq!(all.len(), 9);
        for notification in all {
            assert_eq!(
                Notification::from_name(notification.name()),
                Some(notification)
            );
        }
    }

    #[test]
    fn unknown_names_are_rejected() {
        assert_eq!(Notification::from_name("AXTitleChanged"), None);
        assert_eq!(Notification::from_name(""), None);
    }

    #[test]
    fn the_names_are_the_documented_ones() {
        assert_eq!(Notification::WindowCreated.name(), "AXWindowCreated");
        assert_eq!(Notification::Destroyed.name(), "AXUIElementDestroyed");
        assert_eq!(Notification::Moved.name(), "AXWindowMoved");
    }
}
