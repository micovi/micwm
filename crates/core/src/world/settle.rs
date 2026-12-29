//! New windows: some apps place a window themselves just after opening it. Until such
//! a window is settled its frame is requested again, a bounded number of times.

use super::{Window, World};
use crate::event::SettledBy;
use crate::geometry::Rect;
use crate::ids::WindowId;
use crate::window::WindowState;

/// How many times the frame of a new window is requested again because of its frame
/// reports. One more request can follow when it settles.
pub(super) const REPEATED_REQUESTS: u8 = 3;

/// Whether an app may still be placing a window by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Settling {
    /// The window appeared a moment ago.
    New {
        /// How many repeated requests are left.
        repeats: u8,
        /// What the window did with the last request.
        answer: Answer,
    },
    /// Where the window is now is where it was left: it is not asked again.
    Settled,
}

/// What a new window did with the frame last requested for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// No report showed it at that frame yet. A report may answer an earlier request.
    Awaited,
    /// A report showed it at exactly that frame. Reports arrive in order, so another
    /// frame after it is a later move or resize.
    Taken,
}

impl Settling {
    /// The state with another answer to the last request; a settled window has none.
    pub(super) const fn answered(self, answer: Answer) -> Self {
        match self {
            Self::New { repeats, answer: _ } => Self::New { repeats, answer },
            Self::Settled => Self::Settled,
        }
    }
}

impl Window {
    /// Whether a frame shows that the app of a new window put it elsewhere: at another
    /// position than requested, or at any other frame once it had taken the requested
    /// one. Another size at the requested position before that is how the app answers
    /// the request: it refused the size.
    fn is_put_elsewhere(&self, frame: Rect, answer: Answer) -> bool {
        let Some(requested) = self.requested else {
            return false;
        };
        match answer {
            Answer::Awaited => (requested.x, requested.y) != (frame.x, frame.y),
            Answer::Taken => requested != frame,
        }
    }

    /// Whether a report may answer an earlier request than the last one.
    fn is_late(&self, frame: Rect, answer: Answer) -> bool {
        match answer {
            Answer::Awaited => self
                .earlier
                .iter()
                .any(|earlier| (earlier.x, earlier.y) == (frame.x, frame.y)),
            Answer::Taken => false,
        }
    }
}

impl World {
    /// A window joined the layout on its own, outside a sweep: its app may still place
    /// it. The frame it was described with counts as taken; a request that follows
    /// changes that.
    pub(super) fn start_settling(&mut self, id: WindowId) {
        if let Some(window) = self.windows.get_mut(&id) {
            window.settling = Settling::New {
                repeats: REPEATED_REQUESTS,
                answer: Answer::Taken,
            };
        }
    }

    /// Has the frame of a new window requested again when a frame report shows that
    /// its app put it elsewhere, and returns whether it did. Reports from a parking
    /// place and late answers to earlier requests do not count.
    pub(super) fn repeat_request(&mut self, id: WindowId, frame: Rect) -> bool {
        if !self.is_tiled_on_screen(id) || self.is_from_parking(id, frame) {
            return false;
        }
        let Some(window) = self.windows.get_mut(&id) else {
            return false;
        };
        let Settling::New { repeats, answer } = window.settling else {
            return false;
        };
        let Some(repeats) = repeats.checked_sub(1) else {
            return false;
        };
        if !window.is_put_elsewhere(frame, answer) || window.is_late(frame, answer) {
            return false;
        }
        window.settling = Settling::New { repeats, answer };
        window.requested = None;
        true
    }

    /// Notes that a new window took the frame last requested for it.
    pub(super) fn note_answer(&mut self, id: WindowId, frame: Rect) {
        if let Some(window) = self.windows.get_mut(&id)
            && window.requested == Some(frame)
        {
            window.settling = window.settling.answered(Answer::Taken);
        }
    }

    /// A new window is settled: from now on it stays where it is seen. When that is
    /// because of the time, its frame is requested one last time if the window is
    /// elsewhere now. Its frame was just read, so it is no late answer.
    pub(super) fn window_settled(&mut self, id: WindowId, by: SettledBy) {
        let on_screen = self.is_tiled_on_screen(id);
        let Some(window) = self.windows.get_mut(&id) else {
            return;
        };
        let elsewhere = match (window.settling, by) {
            (Settling::New { repeats: _, answer }, SettledBy::Time) => {
                window.is_put_elsewhere(window.info.frame, answer)
            }
            (Settling::New { .. }, SettledBy::User)
            | (Settling::Settled, SettledBy::Time | SettledBy::User) => false,
        };
        window.settling = Settling::Settled;
        if on_screen && elsewhere {
            window.requested = None;
        }
    }

    /// Whether a window is tiled, or zoomed, on a workspace that is shown.
    fn is_tiled_on_screen(&self, id: WindowId) -> bool {
        self.windows.get(&id).is_some_and(|window| {
            window.state() == WindowState::Tiled && self.is_shown(window.workspace)
        })
    }
}
