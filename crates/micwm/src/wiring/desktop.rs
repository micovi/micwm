//! The macOS backend as the daemon's [`Desktop`].

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use micwm_core::{Command, Platform, PlatformError, Rect, WindowId, WindowInfo};
use micwm_macos::{Backend, Chip, ChipStyle, FailureRecord, MenuBarItem};

use crate::log;
use crate::queue::{DaemonInput, DaemonSender};
use crate::seams::{Desktop, DesktopStatus, Indicator, PlatformFailure, SweepReason, Swept};

/// The command a click on the chip at `index` stands for: showing that workspace.
/// `names` are the workspaces of the indicator last shown, in chip order. `None` for
/// an index that indicator did not have.
#[must_use]
pub fn click_command(names: &[String], index: usize) -> Option<Command> {
    names
        .get(index)
        .map(|name| Command::Workspace(name.clone()))
}

/// The menu bar item that shows the workspaces in use and switches to the one
/// clicked. Main thread only.
pub struct WorkspaceMenu {
    item: MenuBarItem,
    /// The workspace of each chip last shown. The click handler reads it; both run on
    /// the main thread, never at the same time.
    names: Rc<RefCell<Vec<String>>>,
}

impl WorkspaceMenu {
    /// Makes the item's chips clickable: a click queues `workspace <name>` for the
    /// daemon. Clicking the visible workspace changes nothing.
    pub fn new(mut item: MenuBarItem, daemon: DaemonSender) -> Self {
        let names = Rc::new(RefCell::new(Vec::new()));
        let shown = Rc::clone(&names);
        let reported = item.on_click(move |index| {
            let Some(command) = click_command(&shown.borrow(), index) else {
                return;
            };
            if daemon.send(DaemonInput::Command(command)).is_err() {
                log::debug(|| "menu bar click after the daemon stopped".to_owned());
            }
        });
        if !reported {
            log::warn("the menu bar item cannot report clicks; it only shows workspaces");
        }
        Self { item, names }
    }

    /// The visible workspace as a filled chip, the others as plain text, the mode as
    /// a note after them.
    fn show(&mut self, indicator: &Indicator) {
        let mut chips = Vec::with_capacity(indicator.workspaces.len());
        let mut names = Vec::with_capacity(indicator.workspaces.len());
        for workspace in &indicator.workspaces {
            let style = if workspace.visible {
                ChipStyle::Filled
            } else {
                ChipStyle::Plain
            };
            chips.push(Chip {
                text: workspace.name.clone(),
                style,
            });
            names.push(workspace.name.clone());
        }
        *self.names.borrow_mut() = names;
        self.item.show(&chips, indicator.mode.as_deref());
    }
}

/// A backend failure as the daemon reports it.
fn platform_failure(record: &FailureRecord) -> PlatformFailure {
    let once = FailureRecord {
        count: 1,
        ..record.clone()
    };
    PlatformFailure {
        what: once.to_string(),
        count: record.count,
    }
}

/// Owns the [`Backend`]. The daemon owns this in turn, so the backend has exactly one
/// owner on the main thread and is dropped there together with the daemon; everything
/// the wiring needs from it later (trust, counters, the final flush) goes through
/// [`Desktop`].
pub struct MacDesktop {
    backend: Backend,
    /// Where the workspaces in use are shown; `None` when the item could not be made.
    menu_bar: Option<WorkspaceMenu>,
}

impl MacDesktop {
    /// Wraps a started backend and the menu bar item that shows the workspaces.
    pub const fn new(backend: Backend, menu_bar: Option<WorkspaceMenu>) -> Self {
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

    fn failures(&self) -> Vec<PlatformFailure> {
        self.backend
            .failures()
            .iter()
            .map(platform_failure)
            .collect()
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

    fn show_indicator(&mut self, indicator: &Indicator) {
        if let Some(menu) = &mut self.menu_bar {
            menu.show(indicator);
        }
    }
}

#[cfg(test)]
mod tests {
    use micwm_macos::AxCall;

    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_click_shows_the_workspace_of_its_chip() {
        let shown = names(&["1", "3", "web"]);
        let text = |index| click_command(&shown, index).map(|command| command.to_string());
        assert_eq!(text(0).as_deref(), Some("workspace 1"));
        assert_eq!(text(2).as_deref(), Some("workspace web"));
        assert_eq!(text(3), None, "out of range: ignored");
        assert_eq!(click_command(&[], 0), None);
    }

    #[test]
    fn a_workspace_named_back_is_shown_and_not_taken_for_workspace_back() {
        assert_eq!(
            click_command(&names(&["back"]), 0),
            Some(Command::Workspace("back".to_owned()))
        );
    }

    #[test]
    fn a_failure_record_keeps_its_count_apart() {
        let record = FailureRecord {
            bundle_id: "com.example.app".to_owned(),
            call: AxCall::Read,
            name: "AXWindows",
            code: -25204,
            count: 15,
        };
        let failure = platform_failure(&record);
        assert_eq!(failure.count, 15);
        assert!(!failure.what.contains("x15"), "{}", failure.what);
        assert_eq!(failure.to_string(), record.to_string());
    }
}
