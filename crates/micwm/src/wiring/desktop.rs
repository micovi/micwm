//! The macOS backend as the daemon's [`Desktop`].

use std::time::Duration;

use micwm_core::{Platform, PlatformError, Rect, WindowId, WindowInfo};
use micwm_macos::{Backend, MenuBarItem};

use crate::seams::{Desktop, DesktopStatus, SweepReason, Swept};

/// Owns the [`Backend`]. The daemon owns this in turn, so the backend has exactly one
/// owner on the main thread and is dropped there together with the daemon; everything
/// the wiring needs from it later (trust, counters, the final flush) goes through
/// [`Desktop`].
pub struct MacDesktop {
    backend: Backend,
    /// Where the workspaces in use are shown; `None` when the item could not be made.
    menu_bar: Option<MenuBarItem>,
}

impl MacDesktop {
    /// Wraps a started backend and the menu bar item that shows the workspaces.
    pub const fn new(backend: Backend, menu_bar: Option<MenuBarItem>) -> Self {
        Self { backend, menu_bar }
    }
}

impl Platform for MacDesktop {
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError> {
        self.backend.set_frame(window, frame)
    }

    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.backend.focus(window)
    }

    fn close(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.backend.close(window)
    }

    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError> {
        self.backend.sweep()
    }

    fn screen(&self) -> Result<Rect, PlatformError> {
        self.backend.screen()
    }
}

impl Desktop for MacDesktop {
    /// Asking also lets the backend notice that the permission was granted since the
    /// last look; it then starts observing apps and sends its first sweep.
    fn status(&self) -> DesktopStatus {
        let stats = self.backend.stats();
        DesktopStatus {
            accessibility: self.backend.trusted(),
            dry_run: false,
            timeouts: stats.timeouts,
            failures: stats.failures,
        }
    }

    /// Never blocks the main thread: the list always arrives on the queue.
    ///
    /// At start nothing is requested, because the backend sends one sweep by itself
    /// when it starts with the permission, or as soon as the permission is granted.
    /// A second request here would scan every app twice.
    fn list_windows(&mut self, reason: SweepReason) -> Result<Swept, PlatformError> {
        match reason {
            SweepReason::Start => Ok(Swept::Queued),
            SweepReason::Sync => {
                if !self.backend.trusted() {
                    return Err(PlatformError::NotTrusted);
                }
                self.backend.request_sweep();
                Ok(Swept::Queued)
            }
        }
    }

    fn flush(&mut self, timeout: Duration) -> bool {
        self.backend.flush(timeout)
    }

    fn show_indicator(&mut self, text: &str) {
        if let Some(item) = &mut self.menu_bar {
            item.set_text(text);
        }
    }
}
