//! Carries out the effects of one `World::apply`, in the order the model gives them.

use micwm_core::{Effect, Input, Platform, PlatformError, WindowId};

use super::{Daemon, convert};
use crate::log;

impl<P: Platform> Daemon<P> {
    /// Maps each effect onto the platform or the subscribers. A platform failure is
    /// logged and never undoes the model: a window whose app timed out stays where the
    /// model put it and is written again on the next `sync`.
    pub(super) fn perform(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::SetFrame { window, frame } => {
                    report("set frame", window, self.platform.set_frame(window, frame));
                }
                Effect::Focus(window) => report("focus", window, self.platform.focus(window)),
                Effect::Close(window) => report("close", window, self.platform.close(window)),
                Effect::Publish(event) => self.subscribers.publish(&convert::event(&event)),
            }
        }
    }

    /// Asks the platform for every window and reconciles the model with the answer.
    pub(super) fn sweep(&mut self) -> Result<(), PlatformError> {
        let windows = self.platform.sweep()?;
        self.retry_recovery();
        self.apply_logged(Input::Sweep(windows));
        Ok(())
    }
}

fn report(action: &str, window: WindowId, result: Result<(), PlatformError>) {
    if let Err(error) = result {
        log::warn(&format!("{action} {window} failed: {error}"));
    }
}
