//! The arrangement across restarts: restored from the layout file by the first list
//! of all windows, saved after changes.

use micwm_core::{Revision, Snapshot, WindowInfo};

use super::Daemon;
use crate::log;
use crate::seams::Desktop;

/// Where the daemon stands with the layout file.
#[derive(Debug)]
pub(super) enum Arrangement {
    /// The first list of all windows has not been handled yet. It restores the
    /// arrangement read at start, if there was one. Nothing is saved meanwhile: the
    /// model is still empty (no permission yet, or the list is on its way), and saving
    /// it would replace the arrangement of the previous run.
    Waiting(Option<Snapshot>),
    /// The arrangement is the daemon's own. The file holds it as of this revision;
    /// `None` until the first save.
    Kept(Option<Revision>),
}

impl Arrangement {
    /// Whether the first list of all windows is still to come.
    pub(super) const fn is_waiting(&self) -> bool {
        match self {
            Self::Waiting(_) => true,
            Self::Kept(_) => false,
        }
    }

    /// Switches to [`Arrangement::Kept`] and returns what was read at start, if this
    /// was still waiting.
    pub(super) fn take_saved(&mut self) -> Option<Snapshot> {
        match std::mem::replace(self, Self::Kept(None)) {
            Self::Waiting(saved) => saved,
            kept @ Self::Kept(_) => {
                *self = kept;
                None
            }
        }
    }
}

impl<P: Desktop> Daemon<P> {
    /// Reads the arrangement a previous run saved. A file that cannot be used is
    /// logged and ignored; the first save replaces it.
    pub(super) fn load_layout(&mut self) {
        let saved = match self.layout.load() {
            Ok(saved) => saved,
            Err(error) => {
                log::warn(&format!("ignoring the saved layout: {error:#}"));
                None
            }
        };
        self.arrangement = Arrangement::Waiting(saved);
    }

    /// Handles the first list of all windows: restores the saved arrangement for the
    /// windows in it, or, without one or when the model rejects it, takes the list as
    /// any sweep. The restore asks for no focus; the platform reports the frontmost
    /// window after the list, as after every sweep.
    pub(super) fn first_sweep(&mut self, saved: Option<Snapshot>, windows: Vec<WindowInfo>) {
        let Some(saved) = saved else {
            self.apply_logged(micwm_core::Input::Sweep(windows));
            return;
        };
        match self.world.restore(&saved, &windows) {
            Ok(effects) => {
                log::info(&format!(
                    "restored the layout of the previous run: {} workspaces, {} windows \
                     back in place",
                    saved.workspaces.len(),
                    self.restored_count(&saved),
                ));
                self.carry_out(effects);
            }
            Err(error) => {
                log::warn(&format!(
                    "cannot restore the saved layout ({error}); tiling every window anew"
                ));
                self.apply_logged(micwm_core::Input::Sweep(windows));
            }
        }
    }

    /// How many windows of the snapshot the model kept.
    fn restored_count(&self, saved: &Snapshot) -> usize {
        let mut count = 0;
        for window in &saved.windows {
            let Some(view) = self.world.window(window.id) else {
                continue;
            };
            if view.pid == window.pid && view.app_id == window.app_id {
                count += 1;
            }
        }
        count
    }

    /// Writes the arrangement when it changed since the last save. A failure is
    /// logged and tried again after the next change.
    pub(super) fn save_layout(&mut self) -> bool {
        let Arrangement::Kept(saved) = self.arrangement else {
            return true;
        };
        let now = self.world.revision();
        if saved == Some(now) {
            return true;
        }
        match self.layout.save(&self.world.snapshot()) {
            Ok(()) => self.arrangement = Arrangement::Kept(Some(now)),
            Err(error) => {
                log::warn(&format!("cannot save the layout: {error:#}"));
                return false;
            }
        }
        true
    }
}
