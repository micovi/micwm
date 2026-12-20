//! Dragging an app's icon between workspaces, and selecting one for the keyboard.

use crate::settings::board::Board;
pub use crate::settings::board::Origin;
use crate::settings::layout::DRAG_SLOP;

/// A key the board reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// `1` to `9`.
    Digit(u8),
    /// Delete or forward delete.
    Delete,
    /// Escape.
    Escape,
}

/// What a release or a key asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing.
    Nothing,
    /// Send the app to the workspace.
    Assign {
        /// The lower-cased bundle ID.
        app: String,
        /// The workspace name.
        workspace: String,
    },
    /// Forget the app's workspace.
    Unassign {
        /// The lower-cased bundle ID.
        app: String,
    },
}

/// Where the interaction is.
#[derive(Debug, Clone, PartialEq)]
pub enum Drag {
    /// Nothing is held or selected.
    Idle,
    /// The mouse is down on an icon and has not moved far.
    Pressed {
        /// The app.
        app: String,
        /// Where its icon is.
        from: Origin,
        /// Where the mouse went down.
        at: (f64, f64),
    },
    /// The icon follows the pointer.
    Dragging {
        /// The app.
        app: String,
        /// Where its icon was.
        from: Origin,
        /// Where the pointer is.
        pointer: (f64, f64),
        /// The workspace under the pointer.
        target: Option<String>,
    },
    /// The icon was clicked and takes the keyboard.
    Selected {
        /// The app.
        app: String,
        /// Where its icon is.
        from: Origin,
    },
}

/// What a drop or a digit does with an app that came from `from`.
fn settle(app: String, from: &Origin, to: Option<String>) -> Outcome {
    match (from, to) {
        (Origin::Workspace(old), Some(new)) if *old == new => Outcome::Nothing,
        (Origin::Workspace(_) | Origin::Tray, Some(workspace)) => {
            Outcome::Assign { app, workspace }
        }
        (Origin::Workspace(_), None) => Outcome::Unassign { app },
        (Origin::Tray, None) => Outcome::Nothing,
    }
}

impl Drag {
    /// The mouse went down at `at`, on the icon of an app (`(bundle ID, origin,
    /// locked)`) or on something else. A locked app does not react.
    #[must_use]
    pub fn press(self, icon: Option<(String, Origin, bool)>, at: (f64, f64)) -> Self {
        match icon {
            Some((app, from, false)) => Self::Pressed { app, from, at },
            Some((_, _, true)) | None => Self::Idle,
        }
    }

    /// The pointer moved to `pointer`, over the card of `target`.
    #[must_use]
    pub fn moved(self, pointer: (f64, f64), target: Option<String>) -> Self {
        match self {
            Self::Pressed { app, from, at } => {
                let far = (pointer.0 - at.0).hypot(pointer.1 - at.1) > DRAG_SLOP;
                if far {
                    Self::Dragging {
                        app,
                        from,
                        pointer,
                        target,
                    }
                } else {
                    Self::Pressed { app, from, at }
                }
            }
            Self::Dragging { app, from, .. } => Self::Dragging {
                app,
                from,
                pointer,
                target,
            },
            Self::Idle => Self::Idle,
            Self::Selected { app, from } => Self::Selected { app, from },
        }
    }

    /// The cards moved under the pointer, which stayed: a drag's target becomes what
    /// `target_at` finds at the pointer.
    #[must_use]
    pub fn retargeted(self, target_at: impl FnOnce((f64, f64)) -> Option<String>) -> Self {
        match self {
            Self::Dragging {
                app, from, pointer, ..
            } => Self::Dragging {
                app,
                from,
                pointer,
                target: target_at(pointer),
            },
            Self::Idle | Self::Pressed { .. } | Self::Selected { .. } => self,
        }
    }

    /// The mouse went up.
    #[must_use]
    pub fn release(self) -> (Self, Outcome) {
        match self {
            Self::Pressed { app, from, .. } | Self::Selected { app, from } => {
                (Self::Selected { app, from }, Outcome::Nothing)
            }
            Self::Dragging {
                app, from, target, ..
            } => (Self::Idle, settle(app, &from, target)),
            Self::Idle => (Self::Idle, Outcome::Nothing),
        }
    }

    /// A key went down. Escape ends everything; digits and Delete act on a selection.
    #[must_use]
    pub fn key(self, key: Key) -> (Self, Outcome) {
        match (self, key) {
            (Self::Selected { app, from }, Key::Digit(digit)) => {
                (Self::Idle, settle(app, &from, Some(digit.to_string())))
            }
            (Self::Selected { app, from }, Key::Delete) => (Self::Idle, settle(app, &from, None)),
            (
                Self::Idle | Self::Pressed { .. } | Self::Dragging { .. } | Self::Selected { .. },
                Key::Digit(_) | Key::Delete | Key::Escape,
            ) => (Self::Idle, Outcome::Nothing),
        }
    }

    /// The drag as it is while its app is still where it was picked up on `board` and
    /// can be moved; [`Drag::Idle`] when the app has gone, moved or been locked since.
    #[must_use]
    pub fn kept_on(self, board: &Board) -> Self {
        let (app, from) = match &self {
            Self::Idle => return self,
            Self::Pressed { app, from, .. }
            | Self::Dragging { app, from, .. }
            | Self::Selected { app, from } => (app, from),
        };
        let Some((now, locked)) = board.origin(app) else {
            return Self::Idle;
        };
        if locked || now != *from {
            return Self::Idle;
        }
        self
    }

    /// The app whose icon follows the pointer.
    #[must_use]
    pub fn lifted(&self) -> Option<&str> {
        match self {
            Self::Dragging { app, .. } => Some(app),
            Self::Idle | Self::Pressed { .. } | Self::Selected { .. } => None,
        }
    }

    /// The app that takes the keyboard.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        match self {
            Self::Selected { app, .. } => Some(app),
            Self::Idle | Self::Pressed { .. } | Self::Dragging { .. } => None,
        }
    }

    /// The workspace a release would assign to.
    #[must_use]
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::Dragging { target, .. } => target.as_deref(),
            Self::Idle | Self::Pressed { .. } | Self::Selected { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn from(workspace: &str) -> Origin {
        Origin::Workspace(workspace.to_owned())
    }

    fn pressed(origin: Origin) -> Drag {
        Drag::Idle.press(Some(("a.one".to_owned(), origin, false)), (10.0, 10.0))
    }

    fn dragging(origin: Origin, target: Option<&str>) -> Drag {
        pressed(origin).moved((30.0, 10.0), target.map(str::to_owned))
    }

    fn assign(workspace: &str) -> Outcome {
        Outcome::Assign {
            app: "a.one".to_owned(),
            workspace: workspace.to_owned(),
        }
    }

    const UNASSIGN: fn() -> Outcome = || Outcome::Unassign {
        app: "a.one".to_owned(),
    };

    #[test]
    fn a_press_on_nothing_or_on_a_locked_app_does_nothing() {
        assert_eq!(Drag::Idle.press(None, (0.0, 0.0)), Drag::Idle);
        let locked = Some(("a.one".to_owned(), from("2"), true));
        assert_eq!(Drag::Idle.press(locked, (0.0, 0.0)), Drag::Idle);
    }

    #[test]
    fn a_press_becomes_a_drag_only_past_the_slop() {
        let near = pressed(Origin::Tray).moved((13.0, 12.0), None);
        let Drag::Pressed { at, .. } = near else {
            panic!("not pressed: {near:?}");
        };
        assert_eq!(at, (10.0, 10.0));
        let far = pressed(Origin::Tray).moved((15.0, 10.0), Some("3".to_owned()));
        assert_eq!(
            far,
            Drag::Dragging {
                app: "a.one".to_owned(),
                from: Origin::Tray,
                pointer: (15.0, 10.0),
                target: Some("3".to_owned()),
            }
        );
    }

    #[test]
    fn a_drag_follows_the_pointer_and_its_target() {
        let drag = dragging(Origin::Tray, Some("3")).moved((90.0, 40.0), None);
        let Drag::Dragging {
            pointer, target, ..
        } = drag
        else {
            panic!("not dragging: {drag:?}");
        };
        assert_eq!((pointer, target), ((90.0, 40.0), None));
    }

    #[test]
    fn only_a_drag_takes_a_new_target_at_its_pointer() {
        let drag = dragging(Origin::Tray, Some("3")).retargeted(|pointer| {
            assert_eq!(pointer, (30.0, 10.0));
            Some("6".to_owned())
        });
        assert_eq!(drag.target(), Some("6"));
        let none = |_| None;
        assert_eq!(
            dragging(Origin::Tray, Some("3")).retargeted(none).target(),
            None
        );
        let selected = pressed(from("2")).release().0;
        for held in [Drag::Idle, pressed(from("2")), selected] {
            assert_eq!(held.clone().retargeted(|_| Some("6".to_owned())), held);
        }
    }

    #[test]
    fn a_release_on_a_card_assigns() {
        assert_eq!(
            dragging(Origin::Tray, Some("3")).release(),
            (Drag::Idle, assign("3"))
        );
        assert_eq!(
            dragging(from("2"), Some("3")).release(),
            (Drag::Idle, assign("3"))
        );
    }

    #[test]
    fn a_release_on_its_own_card_changes_nothing() {
        assert_eq!(
            dragging(from("2"), Some("2")).release(),
            (Drag::Idle, Outcome::Nothing)
        );
    }

    #[test]
    fn a_release_outside_unassigns_from_a_card_and_not_from_the_tray() {
        assert_eq!(
            dragging(from("2"), None).release(),
            (Drag::Idle, UNASSIGN())
        );
        assert_eq!(
            dragging(Origin::Tray, None).release(),
            (Drag::Idle, Outcome::Nothing)
        );
    }

    #[test]
    fn a_click_selects_and_a_second_click_on_nothing_clears() {
        let (selected, outcome) = pressed(from("2")).release();
        assert_eq!(outcome, Outcome::Nothing);
        assert_eq!(
            selected,
            Drag::Selected {
                app: "a.one".to_owned(),
                from: from("2"),
            }
        );
        assert_eq!(selected.press(None, (0.0, 0.0)), Drag::Idle);
    }

    #[test]
    fn keys_act_on_the_selection_only() {
        let selected = || pressed(from("2")).release().0;
        assert_eq!(selected().key(Key::Digit(5)), (Drag::Idle, assign("5")));
        assert_eq!(
            selected().key(Key::Digit(2)),
            (Drag::Idle, Outcome::Nothing)
        );
        assert_eq!(selected().key(Key::Delete), (Drag::Idle, UNASSIGN()));
        assert_eq!(selected().key(Key::Escape), (Drag::Idle, Outcome::Nothing));
        assert_eq!(
            Drag::Idle.key(Key::Digit(5)),
            (Drag::Idle, Outcome::Nothing)
        );
        let in_tray = pressed(Origin::Tray).release().0;
        assert_eq!(in_tray.key(Key::Delete), (Drag::Idle, Outcome::Nothing));
    }

    #[test]
    fn escape_cancels_a_drag() {
        assert_eq!(
            dragging(from("2"), Some("3")).key(Key::Escape),
            (Drag::Idle, Outcome::Nothing)
        );
        assert_eq!(
            dragging(from("2"), Some("3")).key(Key::Digit(4)).1,
            Outcome::Nothing
        );
    }

    fn board(assigned: &[(&str, &str)], locked: &[(&str, &str)], running: &[&str]) -> Board {
        let mut seats = [BTreeMap::new(), BTreeMap::new()];
        for (seats, pairs) in seats.iter_mut().zip([assigned, locked]) {
            for (app, workspace) in pairs {
                seats.insert((*app).to_owned(), (*workspace).to_owned());
            }
        }
        let mut ids = Vec::new();
        for app in running {
            ids.push((*app).to_owned());
        }
        Board::new(&seats[0], &seats[1], &[], &ids)
    }

    /// A press, a drag and a selection of `a.one`, which came from `origin`.
    fn held(origin: &Origin) -> [Drag; 3] {
        [
            pressed(origin.clone()),
            dragging(origin.clone(), Some("3")),
            pressed(origin.clone()).release().0,
        ]
    }

    #[test]
    fn an_app_that_is_still_where_it_was_stays_held() {
        let seated = board(&[("a.one", "2")], &[], &[]);
        for drag in held(&from("2")) {
            assert_eq!(drag.clone().kept_on(&seated), drag);
        }
        let waiting = board(&[], &[], &["a.one"]);
        for drag in held(&Origin::Tray) {
            assert_eq!(drag.clone().kept_on(&waiting), drag);
        }
        assert_eq!(Drag::Idle.kept_on(&seated), Drag::Idle);
    }

    #[test]
    fn an_app_that_moved_left_or_was_locked_is_let_go() {
        let moved = board(&[("a.one", "4")], &[], &[]);
        let gone = board(&[], &[], &[]);
        let quit = board(&[], &[], &["a.two"]);
        let locked = board(&[("a.one", "2")], &[("a.one", "2")], &[]);
        let seated = board(&[("a.one", "2")], &[], &["a.one"]);
        for drag in held(&from("2")) {
            assert_eq!(drag.clone().kept_on(&moved), Drag::Idle, "{drag:?}");
            assert_eq!(drag.clone().kept_on(&gone), Drag::Idle, "{drag:?}");
            assert_eq!(drag.clone().kept_on(&locked), Drag::Idle, "{drag:?}");
        }
        for drag in held(&Origin::Tray) {
            assert_eq!(drag.clone().kept_on(&quit), Drag::Idle, "{drag:?}");
            assert_eq!(drag.clone().kept_on(&seated), Drag::Idle, "{drag:?}");
        }
    }

    #[test]
    fn what_is_drawn_follows_the_state() {
        assert_eq!(Drag::Idle.lifted(), None);
        assert_eq!(dragging(from("2"), None).lifted(), Some("a.one"));
        assert_eq!(pressed(from("2")).release().0.selected(), Some("a.one"));
        assert_eq!(dragging(from("2"), Some("3")).target(), Some("3"));
    }
}
