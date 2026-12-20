//! What the settings window knows, shared by its pages: the two files' state, what
//! the window was opened with or has read again since, the error shown in the banner,
//! and the way to change a setting. No drawing here.
//!
//! A page reads the state while it is built and while it draws, and changes settings
//! only through [`State::apply`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::settings::board::Board;
use crate::settings::drag::Drag;
use crate::settings::faces::Faces;
use crate::settings::layout::{self, Pages};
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
    keys: RefCell<Vec<KeyRow>>,
    keys_note: RefCell<String>,
    version: RefCell<String>,
    telemetry_allowed: Cell<bool>,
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
    /// Which page of its apps each crowded card of the Workspaces page shows.
    pub pages: RefCell<Pages>,
    /// The workspaces added on the Workspaces page that no assignment names yet, in
    /// the order they were added. Nothing of them is written: one that gets an app is
    /// kept by that assignment and leaves this list, the others go with the window.
    added: RefCell<Vec<String>>,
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
            keys: RefCell::new(content.keys),
            keys_note: RefCell::new(content.keys_note),
            version: RefCell::new(content.version),
            telemetry_allowed: Cell::new(content.telemetry_allowed),
            login: Cell::new(content.login),
            telemetry: Cell::new(content.telemetry),
            drag: RefCell::new(Drag::Idle),
            scroll: Cell::new(0.0),
            pages: RefCell::new(Pages::new()),
            added: RefCell::new(Vec::new()),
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

    /// The key list of the Keys page.
    #[must_use]
    pub fn keys(&self) -> Vec<KeyRow> {
        self.keys.borrow().clone()
    }

    /// Where the keys were read from, shown under the list.
    #[must_use]
    pub fn keys_note(&self) -> String {
        self.keys_note.borrow().clone()
    }

    /// The version, shown in the sidebar and on the Updates page.
    #[must_use]
    pub fn version(&self) -> String {
        self.version.borrow().clone()
    }

    /// Whether the environment allows telemetry at all.
    #[must_use]
    pub fn telemetry_allowed(&self) -> bool {
        self.telemetry_allowed.get()
    }

    /// Everything the window shows now, as [`State::load`] takes it.
    #[must_use]
    pub fn content(&self) -> Content {
        Content {
            snapshot: self.snapshot(),
            keys: self.keys(),
            keys_note: self.keys_note(),
            version: self.version(),
            login: self.login.get(),
            telemetry: self.telemetry.get(),
            telemetry_allowed: self.telemetry_allowed(),
        }
    }

    /// The board of the Workspaces page: the assignments, the locked apps, the
    /// workspaces the key bindings name and those added in the window, and in the
    /// tray the apps that run or were added, as many as fit.
    #[must_use]
    pub fn board(&self) -> Board {
        let offered = self.faces.offered();
        let snapshot = self.snapshot.borrow();
        let mut named = snapshot.workspaces.clone();
        named.extend(self.added.borrow().iter().cloned());
        let mut board = Board::new(
            &snapshot.values.assignments,
            &snapshot.locks.apps,
            &named,
            &offered,
        );
        board.tray.truncate(layout::TRAY_APPS);
        board
    }

    /// Adds a card for the workspace `name`, scrolls the grid so that it shows, and
    /// redraws. Until an app is assigned to it, the card stays while the window is
    /// open, whatever is read again.
    /// Does nothing when the board has a card of that name.
    pub fn add_workspace(&self, name: &str) {
        if self
            .board()
            .columns
            .iter()
            .any(|column| column.name == name)
        {
            return;
        }
        self.added.borrow_mut().push(name.to_owned());
        let board = self.board();
        if let Some(index) = board.columns.iter().position(|column| column.name == name) {
            let most = layout::max_scroll(board.columns.len());
            let scroll = self.scroll.get().clamp(0.0, most);
            self.scroll.set(layout::reveal(index, scroll));
        }
        self.ask(Refresh::Redraw);
    }

    /// The workspace added last that nothing keeps yet: it has no app, and no key
    /// binding names it. The Workspaces page says how to keep it.
    #[must_use]
    pub fn unkept(&self) -> Option<String> {
        let board = self.board();
        let snapshot = self.snapshot.borrow();
        for name in self.added.borrow().iter().rev() {
            let empty = board
                .columns
                .iter()
                .any(|column| column.name == *name && column.apps.is_empty());
            if empty && !snapshot.workspaces.contains(name) {
                return Some(name.clone());
            }
        }
        None
    }

    /// Lets go of a pressed, dragged or selected app that is no longer where it was
    /// picked up, forgets the page of a card that is no longer crowded, and forgets
    /// the added workspaces that an assignment names. Call it
    /// after the running apps changed; the state does it itself after the snapshot
    /// changed.
    pub fn steady(&self) {
        let board = self.board();
        let drag = self.drag.replace(Drag::Idle);
        *self.drag.borrow_mut() = drag.kept_on(&board);
        layout::forget_uncrowded(&mut self.pages.borrow_mut(), &board);
        // An assignment keeps an added workspace from now on, and no longer once the
        // assignment is gone.
        let snapshot = self.snapshot.borrow();
        let assigned = &snapshot.values.assignments;
        self.added
            .borrow_mut()
            .retain(|name| !assigned.values().any(|workspace| workspace == name));
    }

    /// Shows the next apps of the crowded card of `workspace`, after a click on its
    /// "+N" chip; after the last ones, the first again. The caller redraws.
    pub fn turn(&self, workspace: &str) {
        layout::turn(&mut self.pages.borrow_mut(), &self.board(), workspace);
    }

    /// Reads everything again with `actions.reload` and shows it: see [`State::load`].
    pub fn reload(&self) {
        self.load((self.actions.reload)());
    }

    /// Replaces everything the window was opened with by `content`: the files were
    /// read again, because they can change while the window is open. The pages are
    /// built again when anything differs, and only drawn again otherwise.
    ///
    /// The page shown stays. So does the banner's last failure: what the user did
    /// still failed, and the message goes with their next change or page. A
    /// `settings.json` that cannot be read now freezes the window as it does at
    /// opening.
    pub fn load(&self, content: Content) {
        if self.content() == content {
            self.steady();
            self.ask(Refresh::Redraw);
            return;
        }
        *self.snapshot.borrow_mut() = content.snapshot;
        *self.keys.borrow_mut() = content.keys;
        *self.keys_note.borrow_mut() = content.keys_note;
        *self.version.borrow_mut() = content.version;
        self.telemetry_allowed.set(content.telemetry_allowed);
        self.login.set(content.login);
        self.telemetry.set(content.telemetry);
        self.steady();
        self.ask(Refresh::Rebuild);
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
        self.steady();
        self.ask(Refresh::Rebuild);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use micwm_core::{LayoutKind, UpdateCheck};

    use super::*;
    use crate::ffi::settings::AppFace;
    use crate::settings::drag::Origin;
    use crate::settings::faces::Faces;
    use crate::settings::{Locks, Values};

    fn snapshot(gaps: u32) -> Snapshot {
        Snapshot {
            values: Values {
                gaps,
                default_layout: LayoutKind::Bsp,
                update_check: UpdateCheck::Daily,
                border: None,
                hud: true,
                assignments_enabled: false,
                assignments: BTreeMap::new(),
            },
            locks: Locks::default(),
            workspaces: Vec::new(),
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
                | Change::Hud(_)
                | Change::AssignmentsEnabled(_)
                | Change::Assign { .. }
                | Change::Unassign { .. } => Err("disk full\nmore".to_owned()),
            }),
            reset: Box::new(move || reset.clone()),
            reload: Box::new(reloaded),
            set_login: Box::new(|_| Ok(())),
            set_telemetry: Box::new(|_| Ok(())),
            open_config: Box::new(|| {}),
            check_updates: Box::new(|| {}),
        }
    }

    fn content(snapshot: Snapshot) -> Content {
        Content {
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
        }
    }

    fn state(snapshot: Snapshot, reset: Result<Snapshot, String>) -> Rc<State> {
        State::new(content(snapshot), actions(reset), Faces::fixed(Vec::new()))
    }

    /// What `actions.reload` answers in these tests: everything differs from
    /// `content(snapshot(8))`, and `a.one` sits on workspace 4.
    fn reloaded() -> Content {
        let mut snapshot = snapshot(20);
        let assignments = &mut snapshot.values.assignments;
        assignments.insert("a.one".to_owned(), "4".to_owned());
        Content {
            snapshot,
            keys: vec![KeyRow {
                label: "Zoom".to_owned(),
                parts: Vec::new(),
            }],
            keys_note: "Read from ~/init.lua".to_owned(),
            version: "1.2.4".to_owned(),
            login: true,
            telemetry: Telemetry {
                usage: true,
                crashes: true,
            },
            telemetry_allowed: false,
        }
    }

    fn selected(workspace: &str) -> Drag {
        Drag::Selected {
            app: "a.one".to_owned(),
            from: Origin::Workspace(workspace.to_owned()),
        }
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

    #[test]
    fn a_reload_replaces_everything_the_window_was_opened_with() {
        let state = state(snapshot(8), Err(String::new()));
        let asked = watch(&state);
        state.reload();
        assert_eq!(state.content(), reloaded());
        assert_eq!(*asked.borrow(), vec![Refresh::Rebuild]);
    }

    #[test]
    fn the_pages_read_what_a_reload_brought() {
        let state = state(snapshot(8), Err(String::new()));
        state.reload();
        let read = (state.keys(), state.keys_note(), state.version());
        let wanted = reloaded();
        assert_eq!(read, (wanted.keys, wanted.keys_note, wanted.version));
        assert_eq!(state.snapshot().values.gaps, 20);
        let switches = (state.telemetry_allowed(), state.login.get());
        assert_eq!(switches, (false, true));
        assert_eq!(state.telemetry.get(), wanted.telemetry);
    }

    #[test]
    fn loading_the_same_content_only_redraws() {
        let state = state(snapshot(8), Err(String::new()));
        let asked = watch(&state);
        state.load(content(snapshot(8)));
        assert_eq!(*asked.borrow(), vec![Refresh::Redraw]);
    }

    #[test]
    fn a_reload_keeps_the_last_failure_and_the_page() {
        let state = state(snapshot(8), Err(String::new()));
        state.show(Page::Updates);
        state.set_error(Some("launchctl failed".to_owned()));
        state.reload();
        assert_eq!(state.page(), Page::Updates);
        let banner = Banner {
            message: "launchctl failed".to_owned(),
            reset: false,
        };
        assert_eq!(state.banner(), Some(banner));
    }

    #[test]
    fn a_reload_that_finds_the_file_broken_freezes_the_window() {
        let state = state(snapshot(8), Err(String::new()));
        state.load(content(broken()));
        assert!(state.frozen());
        assert_eq!(state.banner().map(|banner| banner.reset), Some(true));
    }

    #[test]
    fn a_reload_lets_go_of_an_app_that_is_no_longer_where_it_was() {
        let state = state(snapshot(8), Err(String::new()));
        state.load(reloaded());
        *state.drag.borrow_mut() = selected("4");
        state.load(reloaded());
        assert_eq!(*state.drag.borrow(), selected("4"), "it is still there");
        state.load(content(snapshot(8)));
        assert_eq!(*state.drag.borrow(), Drag::Idle);
    }

    #[test]
    fn a_change_lets_go_of_an_app_that_is_no_longer_where_it_was() {
        let state = state(reloaded().snapshot, Err(String::new()));
        *state.drag.borrow_mut() = selected("4");
        // The answer of `change` has no assignments.
        state.apply(Change::Gaps(12));
        assert_eq!(*state.drag.borrow(), Drag::Idle);
    }

    #[test]
    fn the_board_has_the_assignments_and_as_many_waiting_apps_as_fit() {
        let state = state(reloaded().snapshot, Err(String::new()));
        for number in 0..20 {
            state.faces.add(AppFace {
                id: format!("a.app{number}"),
                name: String::new(),
                path: None,
            });
        }
        let board = state.board();
        assert_eq!(board.columns[3].apps.len(), 1);
        assert_eq!(board.tray.len(), layout::TRAY_APPS);
        assert_eq!(board.tray.first().map(String::as_str), Some("a.app19"));
    }

    /// A snapshot with `apps` apps, `a.0` and so on, on workspace 5.
    fn crowd(apps: usize) -> Snapshot {
        let mut snapshot = snapshot(8);
        for number in 0..apps {
            let assignments = &mut snapshot.values.assignments;
            assignments.insert(format!("a.{number}"), "5".to_owned());
        }
        snapshot
    }

    #[test]
    fn a_crowded_card_keeps_its_page_until_it_is_no_longer_crowded() {
        let state = state(crowd(7), Err(String::new()));
        state.turn("5");
        state.turn("5");
        assert_eq!(state.pages.borrow().get("5"), Some(&2));
        state.load(content(crowd(6)));
        assert_eq!(state.pages.borrow().get("5"), Some(&2), "still crowded");
        state.load(content(crowd(4)));
        assert!(state.pages.borrow().is_empty());
    }

    fn names(state: &State) -> Vec<String> {
        let mut names = Vec::new();
        for column in state.board().columns {
            names.push(column.name);
        }
        names
    }

    #[test]
    fn an_added_workspace_has_a_card_and_the_grid_shows_it() {
        let state = state(snapshot(8), Err(String::new()));
        let asked = watch(&state);
        state.add_workspace("music");
        assert_eq!(names(&state)[9..], ["music".to_owned()]);
        assert_eq!(state.unkept(), Some("music".to_owned()));
        // The tenth card is on the fourth row.
        let row = layout::CARD_H + layout::GAP;
        assert!((state.scroll.get() - row).abs() < 1e-9);
        assert_eq!(*asked.borrow(), vec![Refresh::Redraw]);
    }

    #[test]
    fn adding_a_workspace_twice_or_one_the_board_has_adds_nothing() {
        let state = state(snapshot(8), Err(String::new()));
        state.add_workspace("music");
        let asked = watch(&state);
        state.add_workspace("music");
        state.add_workspace("3");
        assert_eq!(names(&state).len(), 10);
        assert!(asked.borrow().is_empty());
        assert_eq!(state.unkept(), Some("music".to_owned()));
    }

    #[test]
    fn an_added_workspace_stays_when_the_files_are_read_again() {
        let state = state(snapshot(8), Err(String::new()));
        state.add_workspace("music");
        state.reload();
        assert_eq!(names(&state)[9..], ["music".to_owned()]);
        state.load(content(snapshot(8)));
        state.load(content(broken()));
        assert_eq!(names(&state)[9..], ["music".to_owned()]);
        state.apply(Change::Gaps(12));
        state.reset();
        assert_eq!(names(&state)[9..], ["music".to_owned()]);
    }

    /// `snapshot(8)` with `a.one` on the workspace `chat`.
    fn chatting() -> Snapshot {
        let mut seated = snapshot(8);
        let assignments = &mut seated.values.assignments;
        assignments.insert("a.one".to_owned(), "chat".to_owned());
        seated
    }

    #[test]
    fn the_workspace_to_keep_is_the_last_added_one_that_nothing_keeps() {
        let state = state(snapshot(8), Err(String::new()));
        assert_eq!(state.unkept(), None);
        state.add_workspace("music");
        state.add_workspace("chat");
        assert_eq!(state.unkept(), Some("chat".to_owned()));
        // An app on `chat` keeps it.
        state.load(content(chatting()));
        assert_eq!(state.unkept(), Some("music".to_owned()));
        // A key binding that names `music` keeps it.
        let mut bound = chatting();
        bound.workspaces.push("music".to_owned());
        state.load(content(bound));
        assert_eq!(state.unkept(), None);
        assert_eq!(names(&state)[9..], ["chat".to_owned(), "music".to_owned()]);
    }

    #[test]
    fn an_added_workspace_that_got_an_app_goes_with_its_last_app() {
        let state = state(snapshot(8), Err(String::new()));
        state.add_workspace("music");
        state.add_workspace("chat");
        state.load(content(chatting()));
        assert_eq!(names(&state)[9..], ["chat".to_owned(), "music".to_owned()]);
        // Without the app `chat` is a workspace nothing names; `music` never had one.
        state.load(content(snapshot(8)));
        assert_eq!(names(&state)[9..], ["music".to_owned()]);
        assert_eq!(state.unkept(), Some("music".to_owned()));
    }

    #[test]
    fn a_workspace_that_lost_its_app_stays_while_a_binding_or_a_rule_names_it() {
        let state = state(snapshot(8), Err(String::new()));
        state.add_workspace("chat");
        state.add_workspace("mail");
        let mut seated = chatting();
        let assignments = &mut seated.values.assignments;
        assignments.insert("a.two".to_owned(), "mail".to_owned());
        state.load(content(seated));
        let mut named = snapshot(8);
        named.workspaces.push("chat".to_owned());
        let rules = &mut named.locks.apps;
        rules.insert("a.three".to_owned(), "mail".to_owned());
        state.load(content(named));
        assert_eq!(names(&state)[9..], ["chat".to_owned(), "mail".to_owned()]);
        assert_eq!(state.unkept(), None);
    }

    #[test]
    fn a_change_that_assigns_an_app_keeps_the_added_workspace() {
        let mut actions = actions(Err(String::new()));
        actions.change = Box::new(|_| Ok(chatting()));
        let state = State::new(content(snapshot(8)), actions, Faces::fixed(Vec::new()));
        state.add_workspace("chat");
        state.apply(Change::Assign {
            app: "a.one".to_owned(),
            workspace: "chat".to_owned(),
        });
        assert_eq!(names(&state)[9..], ["chat".to_owned()]);
        assert_eq!(state.unkept(), None);
        assert!(state.added.borrow().is_empty());
    }

    #[test]
    fn the_page_after_the_last_is_the_first() {
        let state = state(crowd(5), Err(String::new()));
        state.turn("5");
        assert_eq!(state.pages.borrow().get("5"), Some(&1));
        state.turn("5");
        assert!(state.pages.borrow().is_empty());
    }
}
