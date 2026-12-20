//! The Workspaces page: a card per workspace with the icons of its apps, and under
//! them the tray of running apps. An icon is dragged onto a card, or clicked and sent
//! with a digit. The card after the last workspace asks for the name of a new one.
//!
//! The page keeps nothing of its own: the board is made from the state each time it
//! is drawn or a pointer event arrives, and the drag, the scroll offset, the page each
//! crowded card shows, the added workspaces and the apps' faces live in [`State`],
//! because the page is built again after every change.

mod draw;

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSWindow;

use super::frame;
use crate::ffi::onboarding::{self as native, Canvas, KeyPress, Pointer};
use crate::ffi::settings::{NameSheet, ask_name, pick_app};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::rect;
use crate::settings::board::{self, Board};
use crate::settings::controls::{self, Switch};
use crate::settings::drag::{Drag, Key, Origin, Outcome};
use crate::settings::layout::{self, Hit};
use crate::settings::state::State;
use crate::settings::{Change, Snapshot};

/// The key codes of `1` to `9` on the top row, in that order.
const DIGITS: [u16; 9] = [18, 19, 20, 21, 23, 22, 26, 28, 25];
/// The key codes of `1` to `9` on the keypad, in that order.
const KEYPAD: [u16; 9] = [83, 84, 85, 86, 87, 88, 89, 91, 92];
/// The key codes of Delete and forward delete.
const DELETES: [u16; 2] = [51, 117];
/// The key code of Escape.
const ESCAPE: u16 = 53;

/// The title of the sheet that asks for a new workspace's name.
const NEW_TITLE: &str = "New workspace";
/// What the sheet says under its title until a name was refused.
const NEW_DETAIL: &str = "A name is one word, such as “web”. The workspace is kept \
                          once an app sits on it.";

/// What the page lets the user do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Assignments are on: icons can be dragged and selected.
    Live,
    /// Assignments are off: the board is dimmed and only the switch reacts.
    Off,
    /// `settings.json` cannot be read: nothing reacts.
    Frozen,
}

/// What the line under the tray says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hint {
    /// How to assign an app; nothing is selected or held.
    Idle,
    /// How to keep the workspace that was added and has no app yet; nothing is
    /// selected or held.
    Keep,
    /// What the keys do with the selected app, which is on a card.
    Seated,
    /// What the keys do with the selected app, which is in the tray.
    Waiting,
    /// Where to drop the held app, which came from a card.
    Moving,
    /// Where to drop the held app, which came from the tray.
    Placing,
    /// That assignments are off.
    Off,
}

/// The key a macOS key code is on the board; `None` for every other key.
#[must_use]
pub fn key_of(code: u16) -> Option<Key> {
    if code == ESCAPE {
        return Some(Key::Escape);
    }
    if DELETES.contains(&code) {
        return Some(Key::Delete);
    }
    for row in [DIGITS, KEYPAD] {
        if let Some(index) = row.iter().position(|digit| *digit == code) {
            return u8::try_from(index + 1).ok().map(Key::Digit);
        }
    }
    None
}

/// What the page lets the user do with these files.
#[must_use]
pub const fn mode_of(snapshot: &Snapshot) -> Mode {
    if snapshot.file_error.is_some() {
        Mode::Frozen
    } else if snapshot.values.assignments_enabled {
        Mode::Live
    } else {
        Mode::Off
    }
}

/// The app the line under the tray is about, and what the line says; `None` when it
/// says nothing. `unkept` is whether an added workspace has no app yet.
#[must_use]
pub fn hint_of(drag: &Drag, mode: Mode, unkept: bool) -> Option<(Option<&str>, Hint)> {
    match mode {
        Mode::Frozen => return None,
        Mode::Off => return Some((None, Hint::Off)),
        Mode::Live => {}
    }
    let hint = match drag {
        Drag::Idle if unkept => (None, Hint::Keep),
        Drag::Idle => (None, Hint::Idle),
        Drag::Pressed { app, from, .. } | Drag::Selected { app, from } => {
            let hint = match from {
                Origin::Workspace(_) => Hint::Seated,
                Origin::Tray => Hint::Waiting,
            };
            (Some(app.as_str()), hint)
        }
        Drag::Dragging { app, from, .. } => {
            let hint = match from {
                Origin::Workspace(_) => Hint::Moving,
                Origin::Tray => Hint::Placing,
            };
            (Some(app.as_str()), hint)
        }
    };
    Some(hint)
}

/// The app whose icon has the ring: the one the mouse is down on, or the selected one.
#[must_use]
pub fn ringed(drag: &Drag) -> Option<&str> {
    match drag {
        Drag::Pressed { app, .. } | Drag::Selected { app, .. } => Some(app),
        Drag::Idle | Drag::Dragging { .. } => None,
    }
}

/// The scroll indicator beside the grid with `cards` cards scrolled down by
/// `scroll`; `None` while every card fits.
#[must_use]
pub fn thumb(cards: usize, scroll: f64) -> Option<Box2> {
    let most = layout::max_scroll(cards);
    if most <= 0.0 {
        return None;
    }
    let grid = layout::grid();
    let height = (grid.h * grid.h / (grid.h + most)).round();
    let part = scroll.clamp(0.0, most) / most;
    Some(rect(
        grid.x + grid.w + draw::THUMB_GAP,
        grid.y + ((grid.h - height) * part).round(),
        draw::THUMB_WIDTH,
        height,
    ))
}

/// How far the grid is scrolled, never past the end of `board`.
fn scroll_of(state: &State, board: &Board) -> f64 {
    let most = layout::max_scroll(layout::cards(board));
    state.scroll.get().clamp(0.0, most)
}

/// What the page's closures share.
struct View {
    state: Rc<State>,
    mtm: MainThreadMarker,
    /// The page's canvas: the canvas owns the closures, so they must not own it.
    page: Weak<Canvas>,
}

impl View {
    fn redraw(&self) {
        if let Some(page) = self.page.load() {
            native::redraw(&page);
        }
    }
}

/// Builds the page from the state.
pub fn build(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let page = Canvas::new(mtm, frame());
    let view = Rc::new(View {
        state: Rc::clone(state),
        mtm,
        page: Weak::from_retained(&page),
    });
    let drawn = Rc::clone(&view);
    page.on_draw(move |p| draw::page(p, &drawn.state, drawn.mtm));
    page.on_pointer(move |event| pointer(&view, event));
    let (shown, flipped) = (Rc::clone(state), Rc::clone(state));
    let face = move || {
        let snapshot = shown.snapshot();
        Switch {
            on: snapshot.values.assignments_enabled,
            enabled: snapshot.file_error.is_none(),
        }
    };
    page.addSubview(&controls::toggle(
        mtm,
        draw::toggle_frame(),
        face,
        move || {
            let on = flipped.snapshot().values.assignments_enabled;
            *flipped.drag.borrow_mut() = Drag::Idle;
            flipped.apply(Change::AssignmentsEnabled(!on));
        },
    ));
    page
}

/// Replaces the drag with what `step` makes of it.
fn advance(state: &State, step: impl FnOnce(Drag) -> Drag) {
    let drag = state.drag.replace(Drag::Idle);
    *state.drag.borrow_mut() = step(drag);
}

/// Carries out what a release or a key asked for.
fn settle(state: &State, outcome: Outcome) {
    match outcome {
        Outcome::Nothing => state.redraw(),
        Outcome::Assign { app, workspace } => state.apply(Change::Assign { app, workspace }),
        Outcome::Unassign { app } => state.apply(Change::Unassign { app }),
    }
}

/// What a pointer event did to the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reaction {
    /// Nothing: the board does not react now.
    Ignored,
    /// What the page shows may have changed.
    Changed,
    /// The same, and the add button was pressed.
    Add,
    /// The same, and the card that adds a workspace was pressed.
    NewWorkspace,
}

/// A pointer event on the page: it moves the drag along, then the page is drawn again.
fn pointer(view: &View, event: Pointer) {
    match react(&view.state, event) {
        Reaction::Ignored => return,
        Reaction::Changed => {}
        Reaction::Add => add(view),
        Reaction::NewWorkspace => new_workspace(view),
    }
    view.redraw();
}

/// Moves the drag, the selection or the scroll offset along with a pointer event.
/// The grid scrolls and a crowded card shows its next apps whatever the mode;
/// everything else needs assignments to be on.
fn react(state: &State, event: Pointer) -> Reaction {
    let snapshot = state.snapshot();
    let board = state.board();
    let scroll = scroll_of(state, &board);
    match (event, mode_of(&snapshot)) {
        (Pointer::Scrolled(by), Mode::Live | Mode::Off | Mode::Frozen) => {
            let most = layout::max_scroll(layout::cards(&board));
            let scroll = (scroll + by).clamp(0.0, most);
            state.scroll.set(scroll);
            // The cards moved under a pointer that did not.
            advance(state, |drag| {
                drag.retargeted(|pointer| layout::target(pointer, &board, scroll))
            });
        }
        (Pointer::Down(at), Mode::Live) => return down(state, &board, at),
        (Pointer::Down(at), Mode::Off | Mode::Frozen) => return peek(state, &board, at),
        (Pointer::Dragged(at), Mode::Live) => {
            let target = layout::target(at, &board, scroll);
            advance(state, |drag| drag.moved(at, target));
        }
        (Pointer::Up(_), Mode::Live) => {
            let (drag, outcome) = state.drag.replace(Drag::Idle).release();
            *state.drag.borrow_mut() = drag;
            settle(state, outcome);
        }
        (Pointer::Dragged(_) | Pointer::Up(_), Mode::Off | Mode::Frozen) => {
            return Reaction::Ignored;
        }
    }
    Reaction::Changed
}

/// What is at `at` on the board as the page shows it now.
fn hit_at(state: &State, board: &Board, at: (f64, f64)) -> Hit {
    layout::hit(at, board, scroll_of(state, board), &state.pages.borrow())
}

/// The mouse went down at `at`: on an icon it starts a press, anywhere else it ends
/// the selection; on the add button it also asks for the panel, on the card that adds
/// a workspace for the sheet, and on the "+N" chip of a crowded card it shows the
/// card's next apps.
fn down(state: &State, board: &Board, at: (f64, f64)) -> Reaction {
    let (icon, reaction) = match hit_at(state, board, at) {
        Hit::Seat { app } => {
            let icon = board.origin(&app).map(|(from, locked)| (app, from, locked));
            (icon, Reaction::Changed)
        }
        Hit::Add => (None, Reaction::Add),
        Hit::NewWorkspace => (None, Reaction::NewWorkspace),
        Hit::More { workspace } => {
            state.turn(&workspace);
            (None, Reaction::Changed)
        }
        Hit::Card { .. } | Hit::Nothing => (None, Reaction::Changed),
    };
    advance(state, |drag| drag.press(icon, at));
    reaction
}

/// The mouse went down at `at` while the board does not react: the "+N" chip of a
/// crowded card still shows the card's next apps, as the grid still scrolls. The card
/// that adds a workspace does nothing, like the rest of the board.
fn peek(state: &State, board: &Board, at: (f64, f64)) -> Reaction {
    match hit_at(state, board, at) {
        Hit::More { workspace } => {
            state.turn(&workspace);
            Reaction::Changed
        }
        Hit::Seat { .. } | Hit::Card { .. } | Hit::Add | Hit::NewWorkspace | Hit::Nothing => {
            Reaction::Ignored
        }
    }
}

/// Opens the panel to choose an app. The chosen app waits in the tray, unless it has
/// a card already.
fn add(view: &View) {
    let Some(window) = view.page.load().and_then(|page| page.window()) else {
        return;
    };
    let state = Rc::clone(&view.state);
    pick_app(&window, move |face| {
        state.faces.add(face);
        state.redraw();
    });
}

/// Opens the sheet that asks for the name of a new workspace.
fn new_workspace(view: &View) {
    let Some(window) = view.page.load().and_then(|page| page.window()) else {
        return;
    };
    ask_new(view.mtm, &view.state, &window, &NameAsk::default());
}

/// What the sheet opens with: nothing, or the name that was refused and why.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct NameAsk {
    typed: String,
    refused: Option<String>,
}

/// Shows the sheet on `window`. A name that is taken adds its card; a name that is
/// refused opens the sheet again with what was typed and the reason, until the name
/// is taken or the sheet is cancelled.
fn ask_new(mtm: MainThreadMarker, state: &Rc<State>, window: &Retained<NSWindow>, ask: &NameAsk) {
    let sheet = NameSheet {
        title: NEW_TITLE,
        detail: ask.refused.as_deref().unwrap_or(NEW_DETAIL),
        typed: &ask.typed,
    };
    let (state, on) = (Rc::clone(state), window.clone());
    ask_name(window, &sheet, move |typed| {
        let Err(refused) = answer(&state, &typed) else {
            return;
        };
        let again = NameAsk {
            typed,
            refused: Some(refused),
        };
        let (state, on) = (Rc::clone(&state), on.clone());
        // The sheet that was answered is still up: the next one opens after it.
        native::soon(mtm, move || ask_new(mtm, &state, &on, &again));
    });
}

/// What the sheet's answer does: `typed` becomes a new card, or is refused with the
/// reason the sheet then shows. Nothing is added while the board does not react.
fn answer(state: &State, typed: &str) -> Result<(), String> {
    match mode_of(&state.snapshot()) {
        Mode::Live => {}
        Mode::Off | Mode::Frozen => return Ok(()),
    }
    let name = board::new_name(typed, &state.board()).map_err(|refused| refused.to_string())?;
    state.add_workspace(&name);
    Ok(())
}

/// A key went down while the page is shown. Says whether the page used it: a key it
/// has no use for, a key pressed with Command, Control or Option (a shortcut, such as
/// ⌘1), and every key while nothing is selected or held, is left to the window.
/// Shift makes no difference.
pub fn key(state: &State, press: KeyPress) -> bool {
    if press.chord {
        return false;
    }
    let Some(key) = key_of(press.code) else {
        return false;
    };
    match mode_of(&state.snapshot()) {
        Mode::Live => {}
        Mode::Off | Mode::Frozen => return false,
    }
    if *state.drag.borrow() == Drag::Idle {
        return false;
    }
    let (drag, outcome) = state.drag.replace(Drag::Idle).key(key);
    *state.drag.borrow_mut() = drag;
    settle(state, outcome);
    true
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use micwm_core::{LayoutKind, UpdateCheck};

    use super::*;
    use crate::ffi::settings::AppFace;
    use crate::settings::faces::Faces;
    use crate::settings::{Actions, Content, Locks, Telemetry, Values};

    const NOTES: &str = "com.apple.notes";

    /// The key with this code, pressed without Command, Control or Option.
    const fn alone(code: u16) -> KeyPress {
        KeyPress { code, chord: false }
    }

    fn snapshot(enabled: bool, error: Option<&str>) -> Snapshot {
        let mut assignments = BTreeMap::new();
        assignments.insert(NOTES.to_owned(), "2".to_owned());
        Snapshot {
            values: Values {
                gaps: 8,
                default_layout: LayoutKind::Bsp,
                update_check: UpdateCheck::Daily,
                border: None,
                hud: true,
                assignments_enabled: enabled,
                assignments,
            },
            locks: Locks::default(),
            workspaces: Vec::new(),
            file_error: error.map(str::to_owned),
        }
    }

    fn content(snapshot: Snapshot) -> Content {
        Content {
            snapshot,
            keys: Vec::new(),
            keys_note: String::new(),
            version: String::new(),
            login: false,
            telemetry: Telemetry {
                usage: false,
                crashes: false,
            },
            telemetry_allowed: true,
        }
    }

    /// A state whose changes are written to the returned log and change nothing.
    fn state(start: Snapshot) -> (Rc<State>, Rc<RefCell<Vec<Change>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let (asked, same) = (Rc::clone(&log), start.clone());
        let again = content(start.clone());
        let actions = Actions {
            change: Box::new(move |change| {
                asked.borrow_mut().push(change);
                Ok(same.clone())
            }),
            reset: Box::new(|| Err(String::new())),
            reload: Box::new(move || again.clone()),
            set_login: Box::new(|_| Ok(())),
            set_telemetry: Box::new(|_| Ok(())),
            open_config: Box::new(|| {}),
            check_updates: Box::new(|| {}),
        };
        (
            State::new(content(start), actions, Faces::fixed(Vec::new())),
            log,
        )
    }

    fn selected(from: Origin) -> Drag {
        Drag::Selected {
            app: NOTES.to_owned(),
            from,
        }
    }

    fn seated() -> Origin {
        Origin::Workspace("2".to_owned())
    }

    fn dragging(from: Origin) -> Drag {
        Drag::Dragging {
            app: NOTES.to_owned(),
            from,
            pointer: (300.0, 200.0),
            target: None,
        }
    }

    #[test]
    fn the_top_row_digits_delete_and_escape_are_keys_of_the_board() {
        let codes = [18, 19, 20, 21, 23, 22, 26, 28, 25];
        for (digit, code) in (1u8..).zip(codes) {
            assert_eq!(key_of(code), Some(Key::Digit(digit)), "key code {code}");
        }
        assert_eq!(key_of(51), Some(Key::Delete));
        assert_eq!(key_of(117), Some(Key::Delete));
        assert_eq!(key_of(53), Some(Key::Escape));
    }

    #[test]
    fn the_keypad_digits_are_keys_of_the_board_too() {
        let codes = [83, 84, 85, 86, 87, 88, 89, 91, 92];
        for (digit, code) in (1u8..).zip(codes) {
            assert_eq!(key_of(code), Some(Key::Digit(digit)), "key code {code}");
        }
    }

    #[test]
    fn other_keys_are_not() {
        // W, 0 on the top row, Return, 0 and = on the keypad (the code between its 7
        // and 8 is no key), and a code no keyboard has.
        for code in [13, 29, 36, 82, 81, 90, u16::MAX] {
            assert_eq!(key_of(code), None, "key code {code}");
        }
    }

    #[test]
    fn the_mode_follows_the_switch_unless_the_file_is_broken() {
        assert_eq!(mode_of(&snapshot(true, None)), Mode::Live);
        assert_eq!(mode_of(&snapshot(false, None)), Mode::Off);
        assert_eq!(mode_of(&snapshot(true, Some("bad"))), Mode::Frozen);
        assert_eq!(mode_of(&snapshot(false, Some("bad"))), Mode::Frozen);
    }

    #[test]
    fn the_hint_says_what_can_be_done_next() {
        let live = |drag: &Drag| hint_of(drag, Mode::Live, false).map(|(_, hint)| hint);
        assert_eq!(live(&Drag::Idle), Some(Hint::Idle));
        assert_eq!(live(&selected(seated())), Some(Hint::Seated));
        assert_eq!(live(&selected(Origin::Tray)), Some(Hint::Waiting));
        assert_eq!(live(&dragging(seated())), Some(Hint::Moving));
        assert_eq!(live(&dragging(Origin::Tray)), Some(Hint::Placing));
        let pressed = Drag::Idle.press(Some((NOTES.to_owned(), seated(), false)), (1.0, 1.0));
        assert_eq!(
            hint_of(&pressed, Mode::Live, false),
            Some((Some(NOTES), Hint::Seated))
        );
    }

    #[test]
    fn the_hint_says_how_to_keep_an_added_workspace_while_nothing_is_held() {
        let unkept = |drag: &Drag, mode| hint_of(drag, mode, true).map(|(_, hint)| hint);
        assert_eq!(unkept(&Drag::Idle, Mode::Live), Some(Hint::Keep));
        assert_eq!(unkept(&selected(seated()), Mode::Live), Some(Hint::Seated));
        assert_eq!(
            unkept(&dragging(Origin::Tray), Mode::Live),
            Some(Hint::Placing)
        );
        assert_eq!(unkept(&Drag::Idle, Mode::Off), Some(Hint::Off));
        assert_eq!(unkept(&Drag::Idle, Mode::Frozen), None);
    }

    #[test]
    fn the_hint_is_about_the_switch_while_off_and_silent_while_frozen() {
        let drag = selected(seated());
        assert_eq!(hint_of(&drag, Mode::Off, false), Some((None, Hint::Off)));
        assert_eq!(hint_of(&drag, Mode::Frozen, false), None);
    }

    #[test]
    fn the_ring_is_on_the_pressed_or_selected_icon_only() {
        let pressed = Drag::Idle.press(Some((NOTES.to_owned(), seated(), false)), (1.0, 1.0));
        assert_eq!(ringed(&pressed), Some(NOTES));
        assert_eq!(ringed(&selected(Origin::Tray)), Some(NOTES));
        assert_eq!(ringed(&dragging(seated())), None);
        assert_eq!(ringed(&Drag::Idle), None);
    }

    #[test]
    fn nine_cards_have_no_scroll_indicator() {
        assert_eq!(thumb(9, 0.0), None);
    }

    #[test]
    fn the_scroll_indicator_goes_from_the_top_of_the_grid_to_its_bottom() {
        let grid = layout::grid();
        let most = layout::max_scroll(12);
        let (Some(top), Some(bottom)) = (thumb(12, 0.0), thumb(12, most)) else {
            panic!("twelve workspaces scroll");
        };
        assert!((top.y - grid.y).abs() < 1e-9);
        assert!((bottom.y + bottom.h - (grid.y + grid.h)).abs() < 1e-9);
        assert!(top.h < grid.h && top.h > grid.h / 2.0);
        assert!(top.x >= grid.x + grid.w);
        assert!(top.x + top.w <= layout::WIDTH);
        assert_eq!(thumb(12, most * 5.0), thumb(12, most));
    }

    #[test]
    fn a_digit_sends_the_selected_app_and_ends_the_selection() {
        let (state, log) = state(snapshot(true, None));
        *state.drag.borrow_mut() = selected(seated());
        assert!(key(&state, alone(21)));
        let sent = Change::Assign {
            app: NOTES.to_owned(),
            workspace: "4".to_owned(),
        };
        assert_eq!(*log.borrow(), vec![sent]);
        assert_eq!(*state.drag.borrow(), Drag::Idle);
    }

    #[test]
    fn delete_forgets_the_selected_app_of_a_card() {
        let (state, log) = state(snapshot(true, None));
        *state.drag.borrow_mut() = selected(seated());
        assert!(key(&state, alone(51)));
        let forgotten = Change::Unassign {
            app: NOTES.to_owned(),
        };
        assert_eq!(*log.borrow(), vec![forgotten]);
    }

    #[test]
    fn escape_ends_a_drag_without_a_change() {
        let (state, log) = state(snapshot(true, None));
        *state.drag.borrow_mut() = dragging(seated());
        assert!(key(&state, alone(53)));
        assert_eq!(*state.drag.borrow(), Drag::Idle);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn keys_are_left_to_the_window_when_the_page_has_no_use_for_them() {
        let (idle, log) = state(snapshot(true, None));
        assert!(!key(&idle, alone(21)), "nothing is selected");
        *idle.drag.borrow_mut() = selected(seated());
        assert!(!key(&idle, alone(13)), "W is no key of the board");
        assert_eq!(*idle.drag.borrow(), selected(seated()));
        assert!(log.borrow().is_empty());
        for start in [snapshot(false, None), snapshot(true, Some("bad"))] {
            let (state, log) = state(start);
            *state.drag.borrow_mut() = selected(seated());
            assert!(!key(&state, alone(21)));
            assert!(log.borrow().is_empty());
        }
    }

    #[test]
    fn a_key_pressed_with_command_control_or_option_is_left_to_the_window() {
        let (state, log) = state(snapshot(true, None));
        *state.drag.borrow_mut() = selected(seated());
        for code in [21, 86, 51, 53] {
            let shortcut = KeyPress { code, chord: true };
            assert!(!key(&state, shortcut), "key code {code}");
        }
        assert_eq!(*state.drag.borrow(), selected(seated()));
        assert!(log.borrow().is_empty());
        assert!(key(&state, alone(86)), "the keypad's 4");
        assert_eq!(log.borrow().len(), 1);
    }

    fn center(frame: Box2) -> (f64, f64) {
        (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0)
    }

    /// The icon of Notes, the only app on the card of workspace 2.
    fn notes_seat() -> (f64, f64) {
        center(layout::card_icon(layout::card(1, 0.0), 0))
    }

    fn face(id: &str) -> AppFace {
        AppFace {
            id: id.to_owned(),
            name: String::new(),
            path: None,
        }
    }

    #[test]
    fn dragging_an_icon_from_the_tray_onto_a_card_assigns_the_app() {
        let (state, log) = state(snapshot(true, None));
        state.faces.add(face("a.waiting"));
        let over = center(layout::card(6, 0.0));
        let events = [
            Pointer::Down(center(layout::tray_icon(0))),
            Pointer::Dragged(over),
            Pointer::Up(over),
        ];
        for event in events {
            assert_eq!(react(&state, event), Reaction::Changed);
        }
        let sent = Change::Assign {
            app: "a.waiting".to_owned(),
            workspace: "7".to_owned(),
        };
        assert_eq!(*log.borrow(), vec![sent]);
        assert_eq!(*state.drag.borrow(), Drag::Idle);
    }

    #[test]
    fn dragging_an_icon_off_its_card_forgets_the_app() {
        let (state, log) = state(snapshot(true, None));
        let outside = (layout::CONTENT_X + 300.0, layout::HEIGHT - 20.0);
        for event in [
            Pointer::Down(notes_seat()),
            Pointer::Dragged(outside),
            Pointer::Up(outside),
        ] {
            assert_eq!(react(&state, event), Reaction::Changed);
        }
        let forgotten = Change::Unassign {
            app: NOTES.to_owned(),
        };
        assert_eq!(*log.borrow(), vec![forgotten]);
    }

    #[test]
    fn a_click_selects_an_icon_and_a_click_elsewhere_ends_the_selection() {
        let (state, log) = state(snapshot(true, None));
        let at = notes_seat();
        let _ = react(&state, Pointer::Down(at));
        let _ = react(&state, Pointer::Up(at));
        assert_eq!(*state.drag.borrow(), selected(seated()));
        let empty = center(layout::card(8, 0.0));
        let _ = react(&state, Pointer::Down(empty));
        let _ = react(&state, Pointer::Up(empty));
        assert_eq!(*state.drag.borrow(), Drag::Idle);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn a_locked_app_is_not_picked_up() {
        let mut start = snapshot(true, None);
        start.values.assignments.clear();
        start.locks.apps.insert(NOTES.to_owned(), "2".to_owned());
        let (state, log) = state(start);
        let over = center(layout::card(6, 0.0));
        let _ = react(&state, Pointer::Down(notes_seat()));
        let _ = react(&state, Pointer::Dragged(over));
        let _ = react(&state, Pointer::Up(over));
        assert_eq!(*state.drag.borrow(), Drag::Idle);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn the_add_button_asks_for_the_panel_and_ends_the_selection() {
        let (state, _) = state(snapshot(true, None));
        *state.drag.borrow_mut() = selected(seated());
        let add = center(layout::tray_icon(0));
        assert_eq!(react(&state, Pointer::Down(add)), Reaction::Add);
        assert_eq!(*state.drag.borrow(), Drag::Idle);
    }

    #[test]
    fn the_board_does_not_react_while_off_or_frozen_but_still_scrolls() {
        for start in [snapshot(false, None), snapshot(true, Some("bad"))] {
            let (state, log) = state(start);
            let over = center(layout::card(6, 0.0));
            for event in [
                Pointer::Down(notes_seat()),
                Pointer::Dragged(over),
                Pointer::Up(over),
            ] {
                assert_eq!(react(&state, event), Reaction::Ignored);
            }
            assert_eq!(*state.drag.borrow(), Drag::Idle);
            assert!(log.borrow().is_empty());
            assert_eq!(react(&state, Pointer::Scrolled(10.0)), Reaction::Changed);
        }
    }

    /// A snapshot with seven apps, `a.0` to `a.6`, on workspace 5 and none elsewhere.
    fn crowded(enabled: bool, error: Option<&str>) -> Snapshot {
        let mut start = snapshot(enabled, error);
        start.values.assignments.clear();
        for number in 0..7 {
            let assignments = &mut start.values.assignments;
            assignments.insert(format!("a.{number}"), "5".to_owned());
        }
        start
    }

    #[test]
    fn a_click_on_the_chip_of_a_crowded_card_shows_its_next_apps() {
        let (state, log) = state(crowded(true, None));
        let frame = layout::card(4, 0.0);
        let chip = center(layout::more_chip(frame));
        let first = center(layout::card_icon(frame, 0));
        *state.drag.borrow_mut() = Drag::Selected {
            app: "a.0".to_owned(),
            from: Origin::Workspace("5".to_owned()),
        };
        assert_eq!(react(&state, Pointer::Down(chip)), Reaction::Changed);
        let _ = react(&state, Pointer::Up(chip));
        assert_eq!(
            *state.drag.borrow(),
            Drag::Idle,
            "the selection is out of sight"
        );
        // The first slot now holds the fourth app, and it can be picked up.
        let _ = react(&state, Pointer::Down(first));
        let _ = react(&state, Pointer::Up(first));
        assert_eq!(state.drag.borrow().selected(), Some("a.3"));
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn a_drop_on_the_chip_goes_to_its_card() {
        let (state, log) = state(crowded(true, None));
        state.faces.add(face("a.waiting"));
        let chip = center(layout::more_chip(layout::card(4, 0.0)));
        let _ = react(&state, Pointer::Down(center(layout::tray_icon(0))));
        let _ = react(&state, Pointer::Dragged(chip));
        let _ = react(&state, Pointer::Up(chip));
        let sent = Change::Assign {
            app: "a.waiting".to_owned(),
            workspace: "5".to_owned(),
        };
        assert_eq!(*log.borrow(), vec![sent]);
        assert!(state.pages.borrow().is_empty(), "a drop turns no page");
    }

    #[test]
    fn the_chip_still_turns_the_page_while_off_or_frozen() {
        for start in [crowded(false, None), crowded(true, Some("bad"))] {
            let (state, _) = state(start);
            let chip = center(layout::more_chip(layout::card(4, 0.0)));
            assert_eq!(react(&state, Pointer::Down(chip)), Reaction::Changed);
            assert_eq!(state.pages.borrow().get("5"), Some(&1));
            assert_eq!(*state.drag.borrow(), Drag::Idle);
        }
    }

    #[test]
    fn the_grid_scrolls_to_the_card_that_adds_a_workspace_and_no_further() {
        // Nine workspaces and the card that adds one: a fourth row.
        let (nine, _) = state(snapshot(true, None));
        let _ = react(&nine, Pointer::Scrolled(40.0));
        assert!((nine.scroll.get() - 40.0).abs() < 1e-9);
        let _ = react(&nine, Pointer::Scrolled(4000.0));
        assert!((nine.scroll.get() - layout::max_scroll(10)).abs() < 1e-9);
        let _ = react(&nine, Pointer::Scrolled(-9000.0));
        assert!(nine.scroll.get().abs() < 1e-9);
        // Twelve workspaces fill four rows; the card that adds one makes a fifth.
        let mut start = snapshot(true, None);
        for name in ["a", "b", "c"] {
            start.workspaces.push(name.to_owned());
        }
        let (twelve, _) = state(start);
        let _ = react(&twelve, Pointer::Scrolled(4000.0));
        assert!((twelve.scroll.get() - layout::max_scroll(13)).abs() < 1e-9);
    }

    /// The middle of the card that adds a workspace, after scrolling to the end.
    fn add_card(state: &State) -> (f64, f64) {
        let _ = react(state, Pointer::Scrolled(9000.0));
        center(layout::add_card(&state.board(), state.scroll.get()))
    }

    #[test]
    fn the_card_that_adds_a_workspace_asks_for_the_sheet_and_ends_the_selection() {
        let (state, log) = state(snapshot(true, None));
        *state.drag.borrow_mut() = selected(seated());
        let at = add_card(&state);
        assert_eq!(react(&state, Pointer::Down(at)), Reaction::NewWorkspace);
        assert_eq!(*state.drag.borrow(), Drag::Idle);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn the_card_that_adds_a_workspace_does_nothing_while_off_or_frozen() {
        for start in [snapshot(false, None), snapshot(true, Some("bad"))] {
            let (state, _) = state(start);
            let at = add_card(&state);
            assert_eq!(react(&state, Pointer::Down(at)), Reaction::Ignored);
        }
    }

    #[test]
    fn a_drop_on_the_card_that_adds_a_workspace_is_a_drop_off_the_cards() {
        let (state, log) = state(snapshot(true, None));
        state.faces.add(face("a.waiting"));
        let over = add_card(&state);
        let _ = react(&state, Pointer::Down(center(layout::tray_icon(0))));
        let _ = react(&state, Pointer::Dragged(over));
        assert_eq!(state.drag.borrow().target(), None);
        let _ = react(&state, Pointer::Up(over));
        assert!(log.borrow().is_empty(), "an app from the tray stays there");
        assert_eq!(*state.drag.borrow(), Drag::Idle);
    }

    fn cards(state: &State) -> Vec<String> {
        let mut names = Vec::new();
        for column in state.board().columns {
            names.push(column.name);
        }
        names
    }

    #[test]
    fn a_name_the_sheet_answers_becomes_a_card_and_nothing_is_written() {
        let (state, log) = state(snapshot(true, None));
        assert_eq!(answer(&state, " music "), Ok(()));
        assert_eq!(cards(&state)[9..], ["music".to_owned()]);
        assert_eq!(state.unkept(), Some("music".to_owned()));
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn a_refused_name_adds_no_card_and_says_why() {
        let (state, log) = state(snapshot(true, None));
        assert_eq!(answer(&state, "music"), Ok(()));
        let refusals = [
            ("", board::Refused::Empty),
            ("my music", board::Refused::Spaces),
            ("#1", board::Refused::Hash),
            ("1:music", board::Refused::Colon),
            ("focused", board::Refused::Focused),
            ("music", board::Refused::Taken("music".to_owned())),
            ("2", board::Refused::Taken("2".to_owned())),
        ];
        for (typed, refused) in refusals {
            assert_eq!(answer(&state, typed), Err(refused.to_string()), "{typed:?}");
        }
        assert_eq!(cards(&state).len(), 10);
        assert!(log.borrow().is_empty());
    }

    #[test]
    fn an_answer_that_comes_while_the_board_does_not_react_adds_nothing() {
        for start in [snapshot(false, None), snapshot(true, Some("bad"))] {
            let (state, _) = state(start);
            assert_eq!(answer(&state, "music"), Ok(()));
            assert_eq!(cards(&state).len(), 9);
        }
    }

    #[test]
    fn an_app_dropped_on_an_added_workspace_is_assigned_to_it() {
        let (state, log) = state(snapshot(true, None));
        state.faces.add(face("a.waiting"));
        assert_eq!(answer(&state, "music"), Ok(()));
        let board = state.board();
        let over = center(layout::card(9, state.scroll.get()));
        assert_eq!(board.columns[9].name, "music");
        let _ = react(&state, Pointer::Down(center(layout::tray_icon(0))));
        let _ = react(&state, Pointer::Dragged(over));
        let _ = react(&state, Pointer::Up(over));
        let sent = Change::Assign {
            app: "a.waiting".to_owned(),
            workspace: "music".to_owned(),
        };
        assert_eq!(*log.borrow(), vec![sent]);
    }

    #[test]
    fn scrolling_during_a_drag_moves_the_drop_target_to_the_card_under_the_pointer() {
        let mut start = snapshot(true, None);
        let assignments = &mut start.values.assignments;
        assignments.insert("a.browser".to_owned(), "web".to_owned());
        let (state, log) = state(start);
        // The first card of the third row: workspace 7, and after a row's scroll the
        // tenth card, `web`.
        let over = center(layout::card(6, 0.0));
        let _ = react(&state, Pointer::Down(notes_seat()));
        let _ = react(&state, Pointer::Dragged(over));
        assert_eq!(state.drag.borrow().target(), Some("7"));
        let row = layout::CARD_H + layout::GAP;
        assert_eq!(react(&state, Pointer::Scrolled(row)), Reaction::Changed);
        assert_eq!(state.drag.borrow().target(), Some("web"));
        let _ = react(&state, Pointer::Up(over));
        let sent = Change::Assign {
            app: NOTES.to_owned(),
            workspace: "web".to_owned(),
        };
        assert_eq!(*log.borrow(), vec![sent]);
    }

    #[test]
    fn the_scroll_never_passes_the_end_of_the_board() {
        let (state, _) = state(snapshot(true, None));
        state.scroll.set(500.0);
        let board = state.board();
        let most = layout::max_scroll(layout::cards(&board));
        assert!((scroll_of(&state, &board) - most).abs() < 1e-9);
        state.scroll.set(-500.0);
        assert!(scroll_of(&state, &board).abs() < 1e-9);
    }
}
