//! Parked frames on disk: saving them, and putting windows back on screen.

use micwm_core::{PlatformError, WindowInfo};

use super::{Daemon, FLUSH_TIMEOUT};
use crate::log;
use crate::seams::Desktop;
use crate::state_file::Frames;

impl<P: Desktop> Daemon<P> {
    /// Every frame that must survive a crash: the on-screen frame of each parked
    /// window, plus frames of a previous run that are still to be written back.
    fn frames_to_keep(&self) -> Frames {
        let mut frames = self.unrecovered.clone();
        frames.extend(self.world.restore_frames());
        frames
    }

    /// Adds what the model wants parked to the state file before any frame is written,
    /// and drops nothing yet: a window on its way back on screen stays in the file
    /// until its frame was requested. A crash between the two leaves a frame too many,
    /// which only costs a write at the next start.
    pub(super) fn persist_ahead(&mut self) {
        let mut frames = self.saved.clone();
        frames.extend(self.frames_to_keep());
        self.save(frames);
    }

    /// Brings the state file in line with the model. The file exists only while there
    /// is something to put back.
    pub(super) fn persist(&mut self) {
        let frames = self.frames_to_keep();
        self.save(frames);
    }

    fn save(&mut self, frames: Frames) {
        if frames == self.saved {
            return;
        }
        let result = if frames.is_empty() {
            self.state.remove()
        } else {
            self.state.save(&frames)
        };
        match result {
            Ok(()) => self.saved = frames,
            Err(error) => log::warn(&format!("cannot save parked frames: {error:#}")),
        }
    }

    /// Writes back the frames a previous run left in the state file. Frames that could
    /// not be written stay on disk and are tried again after the next sweep.
    pub(super) fn recover(&mut self) {
        let frames = match self.state.load() {
            Ok(Some(frames)) => frames,
            Ok(None) => return,
            Err(error) => {
                log::warn(&format!("ignoring the state file: {error:#}"));
                return;
            }
        };
        self.saved.clone_from(&frames);
        self.recovering.clone_from(&frames);
        self.unrecovered = self.write_frames(frames, Unknown::Keep);
    }

    /// Gives a window that is being recovered the frame it is written back to. Until
    /// that write was carried out the platform still describes it at the parking
    /// corner, and the model would take that for the place the user gave it.
    pub(super) fn describe_recovered(&self, window: &mut WindowInfo) {
        if let Some(frame) = self.recovering.get(&window.id) {
            window.frame = *frame;
        }
    }

    /// Tries the frames that [`Daemon::recover`] could not write once more. Called
    /// when the platform has just listed its windows, so a window it still does not
    /// know is gone for good.
    pub(super) fn retry_recovery(&mut self) {
        if self.unrecovered.is_empty() {
            return;
        }
        let frames = std::mem::take(&mut self.unrecovered);
        self.unrecovered = self.write_frames(frames, Unknown::Forget);
    }

    /// Puts every parked window back on screen, waits for the platform to carry the
    /// writes out, and settles the state file: deleted when every write was carried
    /// out, otherwise reduced to the windows that may still be off screen. When the
    /// platform did not finish in time nobody knows which those are, so all stay.
    pub(super) fn restore_parked(&mut self) -> bool {
        let frames = self.frames_to_keep();
        self.unrecovered = self.write_frames(frames.clone(), Unknown::Forget);
        let flushed = self.platform.flush(FLUSH_TIMEOUT);
        if !flushed {
            log::warn(
                "some windows did not confirm their frame before the deadline; \
                 the next start puts them back",
            );
            self.unrecovered = frames;
        }
        let result = if self.unrecovered.is_empty() {
            self.state.remove()
        } else {
            self.state.save(&self.unrecovered)
        };
        match result {
            Ok(()) => self.saved.clone_from(&self.unrecovered),
            Err(error) => {
                log::warn(&format!("cannot settle the state file: {error:#}"));
                return false;
            }
        }
        flushed && self.unrecovered.is_empty()
    }

    /// Writes each frame and returns the ones that were not accepted.
    fn write_frames(&mut self, frames: Frames, unknown: Unknown) -> Frames {
        let mut failed = Frames::new();
        for (window, frame) in frames {
            let Err(error) = self.platform.set_frame(window, frame) else {
                continue;
            };
            log::warn(&format!("cannot put {window} back on screen: {error}"));
            if keep_after(&error, unknown) {
                failed.insert(window, frame);
            }
        }
        failed
    }
}

/// What to do with the frame of a window the platform does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unknown {
    /// The platform may not have listed its windows yet; try again later.
    Keep,
    /// The window is gone.
    Forget,
}

fn keep_after(error: &PlatformError, unknown: Unknown) -> bool {
    match error {
        PlatformError::TimedOut | PlatformError::NotTrusted | PlatformError::Failed(_) => true,
        PlatformError::NoSuchWindow(_) => unknown == Unknown::Keep,
    }
}
