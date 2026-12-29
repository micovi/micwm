//! When a new window counts as settled, and who moved it until then.
//!
//! A window that was just opened may not stay in the frame it is given: its app moves it
//! again, or takes the size but ends up at another place, as Chrome does now and then.
//! For a short period after a window appears the daemon therefore asks for its frame
//! again when the window is not in it. The period ends by itself, or as soon as the user
//! moves the window, and the daemon learns which of the two it was.

use std::time::{Duration, Instant};

use micwm_core::{Rect, SettledBy, WindowId, WindowKind};

/// How long an app may take to place a window it has just opened.
pub const SETTLING_PERIOD: Duration = Duration::from_secs(1);

/// Where a window is in its settling period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settling {
    /// The window has only been described as ignored so far: no period runs.
    Ignored,
    /// The period runs until this moment.
    Until(Instant),
    /// The period is over.
    Settled,
}

/// Whether the left mouse button is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftButton {
    Down,
    Up,
}

/// Why the frame of a window was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// Read back after this process wrote a frame.
    Written,
    /// The app said that the window moved or changed size.
    Notified(LeftButton),
    /// The left mouse button was released, which may have ended a drag.
    PointerReleased,
    /// The settling period is over.
    PeriodOver(LeftButton),
}

/// What reading a frame showed, compared with the last known one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Changed,
    Unchanged,
    /// The app did not answer.
    Unreadable,
}

impl Change {
    /// Compares a frame just read with the last known one.
    #[must_use]
    pub fn between(known: Rect, read: Rect) -> Self {
        if known == read {
            Self::Unchanged
        } else {
            Self::Changed
        }
    }
}

/// Something to tell the daemon about a window whose frame was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// The frame.
    Frame,
    /// The settling period is over.
    Settled(SettledBy),
}

impl Settling {
    /// The state of a window that was just described as `kind`. The period starts when
    /// the window is first described as something else than ignored; after that a new
    /// description changes nothing.
    #[must_use]
    pub fn described(previous: Option<Self>, kind: WindowKind, now: Instant) -> Self {
        match (previous, kind) {
            (Some(started @ (Self::Until(_) | Self::Settled)), _) => started,
            (None | Some(Self::Ignored), WindowKind::Ignored) => Self::Ignored,
            (None | Some(Self::Ignored), WindowKind::Tiled | WindowKind::Floating) => {
                Self::Until(now + SETTLING_PERIOD)
            }
        }
    }

    /// Whether a frame that was read ends the period, and why. `None` while the period
    /// goes on, and for a window without one.
    #[must_use]
    pub fn ended_by(self, reading: Reading, change: Change) -> Option<SettledBy> {
        match self {
            Self::Ignored | Self::Settled => return None,
            Self::Until(_) => {}
        }
        match (reading, change) {
            (
                Reading::Notified(LeftButton::Down)
                | Reading::PointerReleased
                | Reading::PeriodOver(LeftButton::Down),
                Change::Changed,
            ) => Some(SettledBy::User),
            (Reading::PeriodOver(_), _) => Some(SettledBy::Time),
            (Reading::Written | Reading::Notified(_) | Reading::PointerReleased, _) => None,
        }
    }

    /// What the daemon is told after a frame was read, in order. A frame the user gave
    /// the window goes after the word that it is settled, so the daemon leaves it there;
    /// when the period ran out the frame goes first, so the daemon can still correct it.
    #[must_use]
    pub fn reports(self, reading: Reading, change: Change) -> Vec<Report> {
        let mut reports = Vec::new();
        if is_news(reading, change) {
            reports.push(Report::Frame);
        }
        match self.ended_by(reading, change) {
            Some(SettledBy::User) => reports.insert(0, Report::Settled(SettledBy::User)),
            Some(SettledBy::Time) => reports.push(Report::Settled(SettledBy::Time)),
            None => {}
        }
        reports
    }
}

/// Whether a frame goes to the daemon. It waits for an answer to every write; otherwise
/// only a change is news.
fn is_news(reading: Reading, change: Change) -> bool {
    match (reading, change) {
        (Reading::Written, Change::Unchanged) | (_, Change::Changed) => true,
        (_, Change::Unreadable)
        | (
            Reading::Notified(_) | Reading::PointerReleased | Reading::PeriodOver(_),
            Change::Unchanged,
        ) => false,
    }
}

/// The window whose period ends first, and when it does.
#[must_use]
pub fn next_deadline(
    windows: impl IntoIterator<Item = (WindowId, Settling)>,
) -> Option<(WindowId, Instant)> {
    let mut next: Option<(WindowId, Instant)> = None;
    for (id, settling) in windows {
        let Settling::Until(deadline) = settling else {
            continue;
        };
        if next.is_none_or(|(_, earliest)| deadline < earliest) {
            next = Some((id, deadline));
        }
    }
    next
}

/// The window whose period is over at `now`, the one that ended first when there are
/// several.
#[must_use]
pub fn due(
    windows: impl IntoIterator<Item = (WindowId, Settling)>,
    now: Instant,
) -> Option<WindowId> {
    let (id, deadline) = next_deadline(windows)?;
    (deadline <= now).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(1);

    #[test]
    fn a_new_window_settles_after_the_period() {
        let now = Instant::now();
        for kind in [WindowKind::Tiled, WindowKind::Floating] {
            let settling = Settling::described(None, kind, now);
            assert_eq!(settling, Settling::Until(now + SETTLING_PERIOD));
            let windows = [(WindowId(1), settling)];
            assert_eq!(due(windows, now), None);
            assert_eq!(due(windows, now + SETTLING_PERIOD), Some(WindowId(1)));
            let started_later = [(WindowId(1), Settling::described(None, kind, now + TICK))];
            assert_eq!(due(started_later, now + SETTLING_PERIOD), None);
        }
    }

    #[test]
    fn an_ignored_window_has_no_period_until_it_is_promoted() {
        let now = Instant::now();
        let ignored = Settling::described(None, WindowKind::Ignored, now);
        assert_eq!(ignored, Settling::Ignored);
        assert_eq!(next_deadline([(WindowId(1), ignored)]), None);
        let later = now + SETTLING_PERIOD * 5;
        assert_eq!(
            Settling::described(Some(ignored), WindowKind::Ignored, later),
            Settling::Ignored
        );
        assert_eq!(
            Settling::described(Some(ignored), WindowKind::Tiled, later),
            Settling::Until(later + SETTLING_PERIOD)
        );
    }

    #[test]
    fn a_new_description_keeps_a_period_that_started() {
        let now = Instant::now();
        for known in [Settling::Until(now + TICK), Settling::Settled] {
            for kind in [WindowKind::Tiled, WindowKind::Floating, WindowKind::Ignored] {
                assert_eq!(Settling::described(Some(known), kind, now), known);
            }
        }
    }

    #[test]
    fn the_earliest_deadline_among_several_windows_comes_first() {
        let now = Instant::now();
        let windows = [
            (WindowId(1), Settling::Settled),
            (WindowId(2), Settling::Until(now + TICK * 9)),
            (WindowId(3), Settling::Until(now + TICK * 4)),
            (WindowId(4), Settling::Ignored),
            (WindowId(5), Settling::Until(now + TICK * 6)),
        ];
        assert_eq!(next_deadline(windows), Some((WindowId(3), now + TICK * 4)));
        assert_eq!(due(windows, now), None);
        assert_eq!(due(windows, now + TICK * 20), Some(WindowId(3)));
        assert_eq!(next_deadline(windows[..1].iter().copied()), None);
    }

    #[test]
    fn a_change_with_the_button_down_or_at_its_release_is_the_user() {
        let settling = Settling::Until(Instant::now());
        for reading in [
            Reading::Notified(LeftButton::Down),
            Reading::PointerReleased,
            Reading::PeriodOver(LeftButton::Down),
        ] {
            assert_eq!(
                settling.ended_by(reading, Change::Changed),
                Some(SettledBy::User)
            );
        }
    }

    #[test]
    fn a_change_by_the_app_or_by_a_write_does_not_end_the_period() {
        let settling = Settling::Until(Instant::now());
        for reading in [Reading::Notified(LeftButton::Up), Reading::Written] {
            assert_eq!(settling.ended_by(reading, Change::Changed), None);
        }
    }

    #[test]
    fn an_unchanged_frame_is_never_the_user() {
        let settling = Settling::Until(Instant::now());
        for reading in [
            Reading::Written,
            Reading::Notified(LeftButton::Down),
            Reading::Notified(LeftButton::Up),
            Reading::PointerReleased,
        ] {
            assert_eq!(settling.ended_by(reading, Change::Unchanged), None);
        }
        assert_eq!(
            settling.ended_by(Reading::PeriodOver(LeftButton::Down), Change::Unchanged),
            Some(SettledBy::Time)
        );
    }

    #[test]
    fn the_end_of_the_period_with_the_button_up_is_time() {
        let settling = Settling::Until(Instant::now());
        for change in [Change::Changed, Change::Unchanged] {
            assert_eq!(
                settling.ended_by(Reading::PeriodOver(LeftButton::Up), change),
                Some(SettledBy::Time)
            );
        }
    }

    #[test]
    fn a_window_without_a_running_period_is_never_settled_again() {
        for settling in [Settling::Ignored, Settling::Settled] {
            for reading in [
                Reading::Written,
                Reading::Notified(LeftButton::Down),
                Reading::PointerReleased,
                Reading::PeriodOver(LeftButton::Down),
                Reading::PeriodOver(LeftButton::Up),
            ] {
                assert_eq!(settling.ended_by(reading, Change::Changed), None);
            }
        }
    }

    #[test]
    fn a_frame_the_user_gave_goes_after_the_word_that_the_window_is_settled() {
        let user = vec![Report::Settled(SettledBy::User), Report::Frame];
        let settling = Settling::Until(Instant::now());
        for reading in [
            Reading::Notified(LeftButton::Down),
            Reading::PointerReleased,
            Reading::PeriodOver(LeftButton::Down),
        ] {
            assert_eq!(settling.reports(reading, Change::Changed), user);
        }
    }

    #[test]
    fn the_last_frame_goes_before_the_word_that_the_time_is_over() {
        let settling = Settling::Until(Instant::now());
        let over = Reading::PeriodOver(LeftButton::Up);
        let time = Report::Settled(SettledBy::Time);
        assert_eq!(
            settling.reports(over, Change::Changed),
            vec![Report::Frame, time]
        );
        assert_eq!(settling.reports(over, Change::Unchanged), vec![time]);
    }

    #[test]
    fn a_window_that_cannot_be_read_when_its_time_is_over_is_settled_all_the_same() {
        let settling = Settling::Until(Instant::now());
        for button in [LeftButton::Up, LeftButton::Down] {
            let reports = settling.reports(Reading::PeriodOver(button), Change::Unreadable);
            assert_eq!(reports, vec![Report::Settled(SettledBy::Time)]);
        }
    }

    #[test]
    fn a_frame_is_reported_after_every_write_and_otherwise_when_it_changed() {
        let settled = Settling::Settled;
        let frame = vec![Report::Frame];
        assert_eq!(settled.reports(Reading::Written, Change::Unchanged), frame);
        for reading in [
            Reading::Notified(LeftButton::Up),
            Reading::PointerReleased,
            Reading::PeriodOver(LeftButton::Up),
        ] {
            assert_eq!(settled.reports(reading, Change::Changed), frame);
            assert_eq!(settled.reports(reading, Change::Unchanged), vec![]);
        }
    }
}
