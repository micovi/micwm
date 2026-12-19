//! What the settings window knows, shared by its pages: the two files' state, what
//! the window was opened with, the error shown in the banner, and the way to change a
//! setting. No drawing here.
//!
//! A page reads the state while it is built and while it draws, and changes settings
//! only through [`State::apply`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::settings::drag::Drag;
use crate::settings::faces::Faces;
use crate::settings::{Actions, Change, Content, KeyRow, Page, Snapshot, Telemetry};

/// What the state asks of the window after something changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// Draw everything again; the views stay.
    Redraw,
    /// Build the pages again from the state, after the event being handled.
    Rebuild,
}

/// Carries out a [`Refresh`].
type RefreshFn = Rc<dyn Fn(Refresh)>;

/// The error banner at the bottom of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    /// The first line of what went wrong.
    pub message: String,
    /// Whether "Reset settings" is offered: `settings.json` cannot be read.
    pub reset: bool,
}

/// The state of the window, one `Rc` shared by the window and every page.
pub struct State {
    snapshot: RefCell<Snapshot>,
    error: RefCell<Option<String>>,
    page: Cell<Page>,
    refresh: RefCell<Option<RefreshFn>>,
    /// The key list of the Keys page.
    pub keys: Vec<KeyRow>,
    /// Where the keys were read from, shown under the list.
    pub keys_note: String,
    /// The version, shown in the sidebar and on the Updates page.
    pub version: String,
    /// Whether the environment allows telemetry at all.
    pub telemetry_allowed: bool,
    /// Whether micwm starts at login. A page sets it after `actions.set_login`
    /// succeeded.
    pub login: Cell<bool>,
    /// The telemetry choices. A page sets them after `actions.set_telemetry`
    /// succeeded.
    pub telemetry: Cell<Telemetry>,
    /// Where the drag or the selection on the Workspaces page is.
    pub drag: RefCell<Drag>,
    /// How far the grid of the Workspaces page is scrolled down.
    pub scroll: Cell<f64>,
    /// The names and icons of the apps on the Workspaces page.
    pub faces: Faces,
    /// What the window calls. Use [`State::apply`] and [`State::reset`] instead of
    /// `actions.change` and `actions.reset`.
    pub actions: Actions,
}

impl State {
    /// The state of a window opened with `content`, on the General page, that knows
    /// apps by `faces`.
    #[must_use]
    pub fn new(content: Content, actions: Actions, faces: Faces) -> Rc<Self> {
        Rc::new(Self {
            snapshot: RefCell::new(content.snapshot),
            error: RefCell::new(None),
            page: Cell::new(Page::General),
            refresh: RefCell::new(None),
            keys: content.keys,
            keys_note: content.keys_note,
            version: content.version,
            telemetry_allowed: content.telemetry_allowed,
            login: Cell::new(content.login),
            telemetry: Cell::new(content.telemetry),
            drag: RefCell::new(Drag::Idle),
            scroll: Cell::new(0.0),
            faces,
            actions,
        })
    }

    /// Sets what carries out a [`Refresh`]; the window does this once.
    pub fn on_refresh(&self, refresh: impl Fn(Refresh) + 'static) {
        *self.refresh.borrow_mut() = Some(Rc::new(refresh));
    }

    fn ask(&self, what: Refresh) {
        let refresh = self.refresh.borrow().clone();
        if let Some(refresh) = refresh {
            refresh(what);
        }
    }

    /// The values in effect, the locks and the file error, as of the last load.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.borrow().clone()
    }

    /// Whether `settings.json` cannot be read. Every control is then drawn dimmed and
    /// does not react; only "Reset settings" changes anything.
    #[must_use]
    pub fn frozen(&self) -> bool {
        self.snapshot.borrow().file_error.is_some()
    }

    /// The page that is shown.
    #[must_use]
    pub fn page(&self) -> Page {
        self.page.get()
    }

    /// Shows another page. The last failure goes from the banner: it was about a
    /// control of the page that is left. Why `settings.json` cannot be read stays.
    pub fn show(&self, page: Page) {
        if self.page.replace(page) != page {
            *self.error.borrow_mut() = None;
            self.ask(Refresh::Redraw);
        }
    }

    /// Draws the whole window again. Call it after changing what a page shows without
    /// [`State::apply`]: `login`, `telemetry`, `drag`, a page's own cells.
    pub fn redraw(&self) {
        self.ask(Refresh::Redraw);
    }

    /// Shows `error` in the banner, or takes the banner's error away, and redraws.
    pub fn set_error(&self, error: Option<String>) {
        *self.error.borrow_mut() = error;
        self.ask(Refresh::Redraw);
    }

    /// What the banner shows: the last failure, else why `settings.json` cannot be
    /// read; `None` without either.
    #[must_use]
    pub fn banner(&self) -> Option<Banner> {
        let snapshot = self.snapshot.borrow();
        let error = self.error.borrow();
        let message = error.as_deref().or(snapshot.file_error.as_deref())?;
        Some(Banner {
            message: message.lines().next().unwrap_or_default().to_owned(),
            reset: snapshot.file_error.is_some(),
        })
    }

    /// Carries out a change: on success the new snapshot replaces the old one and the
    /// banner's error goes; on failure the banner says why and the snapshot stays, so
    /// every control shows its previous value. Either way the pages are built again.
    /// Does nothing while [`State::frozen`].
    pub fn apply(&self, change: Change) {
        if self.frozen() {
            return;
        }
        let result = (self.actions.change)(change);
        self.take(result);
    }

    /// "Reset settings": replaces the unreadable `settings.json`, like [`State::apply`].
    pub fn reset(&self) {
        let result = (self.actions.reset)();
        self.take(result);
    }

    fn take(&self, result: Result<Snapshot, String>) {
        match result {
            Ok(snapshot) => {
                *self.snapshot.borrow_mut() = snapshot;
                *self.error.borrow_mut() = None;
            }
            Err(error) => *self.error.borrow_mut() = Some(error),
        }
        self.ask(Refresh::Rebuild);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use micwm_core::{LayoutKind, UpdateCheck};

    use super::*;
    use crate::settings::faces::Faces;
    use crate::settings::{Locks, Values};

    fn snapshot(gaps: u32) -> Snapshot {
        Snapshot {
            values: Values {
                gaps,
                default_layout: LayoutKind::Bsp,
                update_check: UpdateCheck::Daily,
                border: None,
                assignments_enabled: false,
                assignments: BTreeMap::new(),
            },
            locks: Locks::default(),
            file_error: None,
        }
    }

    fn broken() -> Snapshot {
        Snapshot {
            file_error: Some("settings.json: line 3\nexpected a number".to_owned()),
            ..snapshot(8)
        }
    }

    /// Actions whose `change` sets the gaps, or fails for more than 48, and whose
    /// `reset` answers with `reset`.
    fn actions(reset: Result<Snapshot, String>) -> Actions {
        Actions {
            change: Box::new(|change| match change {
                Change::Gaps(gaps) if gaps <= 48 => Ok(snapshot(gaps)),
                Change::Gaps(_)
                | Change::DefaultLayout(_)
                | Change::UpdateCheck(_)
                | Change::Border(_)
                | Change::AssignmentsEnabled(_)
                | Change::Assign { .. }
                | Change::Unassign { .. } => Err("disk full\nmore".to_owned()),
            }),
            reset: Box::new(move || reset.clone()),
            set_login: Box::new(|_| Ok(())),
            set_telemetry: Box::new(|_| Ok(())),
            open_config: Box::new(|| {}),
            check_updates: Box::new(|| {}),
        }
    }

    fn state(snapshot: Snapshot, reset: Result<Snapshot, String>) -> Rc<State> {
        let content = Content {
            snapshot,
            keys: Vec::new(),
            keys_note: String::new(),
            version: "1.2.3".to_owned(),
            login: false,
            telemetry: Telemetry {
                usage: false,
                crashes: false,
            },
            telemetry_allowed: true,
        };
        State::new(content, actions(reset), Faces::fixed(Vec::new()))
    }

    /// The refreshes a state asked for.
    fn watch(state: &State) -> Rc<RefCell<Vec<Refresh>>> {
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&asked);
        state.on_refresh(move |what| log.borrow_mut().push(what));
        asked
    }

    #[test]
    fn a_change_that_works_replaces_the_snapshot_and_clears_the_error() {
        let state = state(snapshot(8), Err(String::new()));
        let asked = watch(&state);
        state.set_error(Some("earlier".to_owned()));
        state.apply(Change::Gaps(12));
        assert_eq!(state.snapshot().values.gaps, 12);
        assert_eq!(state.banner(), None);
        assert_eq!(*asked.borrow(), vec![Refresh::Redraw, Refresh::Rebuild]);
    }

    #[test]
    fn a_change_that_fails_keeps_the_snapshot_and_shows_its_first_line() {
        let state = state(snapshot(8), Err(String::new()));
        let asked = watch(&state);
        state.apply(Change::Gaps(99));
        assert_eq!(state.snapshot().values.gaps, 8);
        let banner = Banner {
            message: "disk full".to_owned(),
            reset: false,
        };
        assert_eq!(state.banner(), Some(banner));
        assert_eq!(*asked.borrow(), vec![Refresh::Rebuild]);
    }

    #[test]
    fn a_file_error_freezes_the_window_and_offers_a_reset() {
        let state = state(broken(), Ok(snapshot(8)));
        let asked = watch(&state);
        assert!(state.frozen());
        let banner = Banner {
            message: "settings.json: line 3".to_owned(),
            reset: true,
        };
        assert_eq!(state.banner(), Some(banner));
        state.apply(Change::Gaps(12));
        assert_eq!(state.snapshot(), broken());
        assert!(asked.borrow().is_empty());
    }

    #[test]
    fn a_reset_that_works_thaws_the_window() {
        let state = state(broken(), Ok(snapshot(8)));
        let asked = watch(&state);
        state.reset();
        assert!(!state.frozen());
        assert_eq!(state.banner(), None);
        assert_eq!(*asked.borrow(), vec![Refresh::Rebuild]);
    }

    #[test]
    fn a_reset_that_fails_says_why_and_is_offered_again() {
        let state = state(broken(), Err("read-only file system".to_owned()));
        state.reset();
        assert!(state.frozen());
        let banner = Banner {
            message: "read-only file system".to_owned(),
            reset: true,
        };
        assert_eq!(state.banner(), Some(banner));
    }

    #[test]
    fn showing_another_page_redraws_once() {
        let state = state(snapshot(8), Err(String::new()));
        let asked = watch(&state);
        assert_eq!(state.page(), Page::General);
        state.show(Page::Keys);
        state.show(Page::Keys);
        assert_eq!(state.page(), Page::Keys);
        state.redraw();
        assert_eq!(*asked.borrow(), vec![Refresh::Redraw, Refresh::Redraw]);
    }

    #[test]
    fn showing_another_page_takes_the_last_failure_away() {
        let state = state(snapshot(8), Err(String::new()));
        state.set_error(Some("launchctl failed".to_owned()));
        state.show(Page::General);
        assert!(state.banner().is_some(), "the page did not change");
        state.show(Page::Workspaces);
        assert_eq!(state.banner(), None);
    }

    #[test]
    fn showing_another_page_keeps_the_file_error() {
        let state = state(broken(), Err("read-only file system".to_owned()));
        state.reset();
        state.show(Page::Keys);
        let banner = Banner {
            message: "settings.json: line 3".to_owned(),
            reset: true,
        };
        assert_eq!(state.banner(), Some(banner));
    }

    #[test]
    fn an_error_can_be_shown_and_taken_away() {
        let state = state(snapshot(8), Err(String::new()));
        state.set_error(Some("launchctl failed".to_owned()));
        assert_eq!(state.banner().map(|banner| banner.reset), Some(false));
        state.set_error(None);
        assert_eq!(state.banner(), None);
    }
}
