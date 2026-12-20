//! Carries out the effects of one `World::apply`, in the order the model gives them.

use micwm_core::{Effect, Input, MonitorInfo, PlatformError, WindowId};

use super::{Daemon, convert, describe};
use crate::log;
use crate::seams::{Desktop, SweepReason, Swept};

impl<P: Desktop> Daemon<P> {
    /// Maps each effect onto the platform or the subscribers. A platform failure is
    /// logged and never undoes the model: a window whose app timed out stays where the
    /// model put it and is written again on the next `sync`.
    pub(super) fn perform(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            log::debug(|| format!("effect: {}", describe::effect(&effect)));
            match effect {
                Effect::SetFrame { window, frame } => {
                    report("set frame", window, self.platform.set_frame(window, frame));
                }
                Effect::Focus(window) => report("focus", window, self.platform.focus(window)),
                Effect::Close(window) => report("close", window, self.platform.close(window)),
                Effect::ToggleShortcuts => self.toggle_shortcuts(),
                Effect::OpenSettings => self.platform.show_settings(),
                Effect::Exec(line) => {
                    if let Err(error) = self.platform.exec(&line) {
                        log::warn(&format!("exec `{line}` failed: {error}"));
                    }
                }
                Effect::Publish(event) => self.subscribers.publish(&convert::event(&event)),
            }
        }
    }

    /// Asks the platform for every window and reconciles the model with the answer,
    /// now or, when the platform works in the background, as soon as the list arrives.
    pub(super) fn sweep(&mut self, reason: SweepReason) -> Result<(), PlatformError> {
        match self.platform.list_windows(reason)? {
            Swept::Listed(windows) => self.platform_input(Input::Sweep(windows)),
            Swept::Queued => log::debug(|| "sweep requested; the list arrives later".to_owned()),
        }
        Ok(())
    }

    /// Logs each failure the platform reports that was not logged before. A failure
    /// that repeats is counted in `server status`, not logged again.
    pub(super) fn log_new_failures(&mut self) {
        for failure in self.platform.failures() {
            if self.failures_logged.insert(failure.what.clone()) {
                log::warn(&format!("window system call failed: {failure}"));
            }
        }
    }

    /// Reads the monitors again, in case a change went unnoticed. A list that cannot
    /// be read or is empty leaves the model with the monitors it has.
    pub(super) fn reread_monitors(&mut self) {
        match read_monitors(&self.platform) {
            Ok(list) => self.apply_logged(Input::MonitorsChanged(list)),
            Err(error) => log::warn(&format!("cannot read the displays: {error}")),
        }
    }
}

/// The monitors the platform reports, at least one.
pub(super) fn read_monitors<P: Desktop>(platform: &P) -> Result<Vec<MonitorInfo>, PlatformError> {
    let list = platform.monitors()?;
    if list.is_empty() {
        return Err(PlatformError::Failed("no display is listed".to_owned()));
    }
    Ok(list)
}

fn report(action: &str, window: WindowId, result: Result<(), PlatformError>) {
    if let Err(error) = result {
        log::warn(&format!("{action} {window} failed: {error}"));
    }
}
