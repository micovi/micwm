//! The interface between the daemon and the window system.
//!
//! `micwm-macos` implements [`Platform`] with Accessibility calls; tests implement it
//! with a fake. The daemon applies an [`Input`](crate::Input) to the
//! [`World`](crate::World) and maps each [`Effect`](crate::Effect) onto a method here:
//! `SetFrame` to [`Platform::set_frame`], `Focus` to [`Platform::focus`], `Close` to
//! [`Platform::close`]. `Publish` goes to event subscribers, not to the platform.

use crate::geometry::Rect;
use crate::ids::WindowId;
use crate::monitor::MonitorInfo;
use crate::window::WindowInfo;

/// Why a platform call did not succeed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    /// The app did not answer in time. The window may still exist and must stay in the
    /// model.
    #[error("the app did not answer in time")]
    TimedOut,
    /// The window is not known to the platform any more.
    #[error("{0} does not exist")]
    NoSuchWindow(WindowId),
    /// The Accessibility permission is missing.
    #[error("the Accessibility permission is not granted")]
    NotTrusted,
    /// Any other failure, with a description.
    #[error("{0}")]
    Failed(String),
}

/// The window system operations the daemon needs.
///
/// Calls may be asynchronous: `Ok` means the request was accepted. The real frame after
/// a write comes back later as [`Input::FrameObserved`](crate::Input::FrameObserved).
pub trait Platform {
    /// Writes the frame of a window. A newer write for the same window replaces a
    /// pending one.
    ///
    /// # Errors
    ///
    /// A [`PlatformError`] when the request cannot be made.
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError>;

    /// Raises a window and gives it keyboard focus.
    ///
    /// # Errors
    ///
    /// A [`PlatformError`] when the request cannot be made.
    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError>;

    /// Asks a window to close.
    ///
    /// # Errors
    ///
    /// A [`PlatformError`] when the request cannot be made.
    fn close(&mut self, window: WindowId) -> Result<(), PlatformError>;

    /// Lists every window that exists, for [`Input::Sweep`](crate::Input::Sweep). Windows
    /// of an app that timed out must be listed with their last known description.
    ///
    /// # Errors
    ///
    /// A [`PlatformError`] when the list cannot be built at all.
    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError>;

    /// Every connected monitor, for
    /// [`Input::MonitorsChanged`](crate::Input::MonitorsChanged).
    ///
    /// # Errors
    ///
    /// A [`PlatformError`] when the displays cannot be read.
    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::info;
    use crate::{Config, Effect, Input, WindowKind, World};

    /// Records calls, the way a daemon test would.
    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        hung: Option<WindowId>,
    }

    impl Platform for Fake {
        fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError> {
            if self.hung == Some(window) {
                return Err(PlatformError::TimedOut);
            }
            self.calls.push(format!("frame {window} {frame}"));
            Ok(())
        }

        fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
            self.calls.push(format!("focus {window}"));
            Ok(())
        }

        fn close(&mut self, window: WindowId) -> Result<(), PlatformError> {
            self.calls.push(format!("close {window}"));
            Ok(())
        }

        fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError> {
            Ok(vec![
                info(1, "a", WindowKind::Tiled),
                info(2, "b", WindowKind::Tiled),
            ])
        }

        fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
            Ok(vec![MonitorInfo::primary(Rect::new(0, 0, 800, 600))])
        }
    }

    fn perform(platform: &mut dyn Platform, effects: Vec<Effect>) -> Vec<PlatformError> {
        let mut errors = Vec::new();
        for effect in effects {
            let result = match effect {
                Effect::SetFrame { window, frame } => platform.set_frame(window, frame),
                Effect::Focus(window) => platform.focus(window),
                Effect::Close(window) => platform.close(window),
                Effect::Exec(_)
                | Effect::ToggleShortcuts
                | Effect::OpenSettings
                | Effect::Publish(_) => Ok(()),
            };
            errors.extend(result.err());
        }
        errors
    }

    #[test]
    fn effects_map_onto_the_platform() {
        let mut fake = Fake::default();
        let primary = fake.monitors().unwrap().remove(0);
        let mut world = World::new(Config::default(), primary);
        let sweep = fake.sweep().unwrap();
        let effects = world.apply(Input::Sweep(sweep)).unwrap();
        assert_eq!(perform(&mut fake, effects), vec![]);
        let effects = world
            .apply(Input::Command("close".parse().unwrap()))
            .unwrap();
        perform(&mut fake, effects);
        let effects = world.apply(Input::WindowGone(WindowId(2))).unwrap();
        perform(&mut fake, effects);
        assert_eq!(
            fake.calls,
            vec![
                "frame window:1 388x584+8+8",
                "frame window:2 388x584+404+8",
                "close window:2",
                "frame window:1 784x584+8+8",
                "focus window:1",
            ]
        );
    }

    #[test]
    fn a_timeout_is_an_error_and_the_window_stays_in_the_model() {
        let mut fake = Fake {
            hung: Some(WindowId(1)),
            ..Fake::default()
        };
        let mut world = World::new(
            Config::default(),
            MonitorInfo::primary(Rect::new(0, 0, 800, 600)),
        );
        let effects = world
            .apply(Input::WindowAppeared(info(1, "a", WindowKind::Tiled)))
            .unwrap();
        assert_eq!(perform(&mut fake, effects), vec![PlatformError::TimedOut]);
        assert!(world.window(WindowId(1)).is_some());
        assert_eq!(
            PlatformError::TimedOut.to_string(),
            "the app did not answer in time"
        );
        assert_eq!(
            PlatformError::NoSuchWindow(WindowId(3)).to_string(),
            "window:3 does not exist"
        );
    }
}
