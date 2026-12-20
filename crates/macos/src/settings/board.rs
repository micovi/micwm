//! Which app sits on which workspace, and which wait in the tray.

use std::cmp::Ordering;
use std::collections::BTreeMap;

/// The workspaces that are always shown.
pub const NUMBERED: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

/// Where an app is on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// On the card of this workspace.
    Workspace(String),
    /// In the tray of running apps.
    Tray,
}

/// An app on a workspace card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    /// The lower-cased bundle ID.
    pub app: String,
    /// Whether a rule of `init.lua` put it there; it cannot be moved.
    pub locked: bool,
}

/// One workspace card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// The workspace name.
    pub name: String,
    /// Its apps: the assigned ones, which can be moved, then the locked ones, each
    /// group by bundle ID. A card shows only its first few apps at once, and the ones
    /// that can be moved are the ones to reach first.
    pub apps: Vec<Seat>,
}

/// The cards in order, and the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// `1` to `9`, then every other workspace that is named or has an app, each once:
    /// numbers by value, then names without regard to case, as in the menu bar.
    pub columns: Vec<Column>,
    /// Running apps without a seat, in the order given, each once.
    pub tray: Vec<String>,
}

impl Board {
    /// The board for the assignments of `settings.json`, the workspaces `init.lua`
    /// rules name, the workspaces in `named` (those the key bindings name, and those
    /// added in the window), and the running apps. A locked app is shown only where
    /// its rule says. Bundle IDs in `running` are compared without case.
    #[must_use]
    pub fn new(
        assigned: &BTreeMap<String, String>,
        locked: &BTreeMap<String, String>,
        named: &[String],
        running: &[String],
    ) -> Self {
        let mut extra: Vec<&str> = Vec::new();
        for workspace in assigned.values().chain(locked.values()).chain(named) {
            let workspace = workspace.as_str();
            if !NUMBERED.contains(&workspace) && !extra.contains(&workspace) {
                extra.push(workspace);
            }
        }
        extra.sort_by(|a, b| by_name(a, b));
        let mut columns = Vec::new();
        for name in NUMBERED.into_iter().chain(extra) {
            columns.push(column(name, assigned, locked));
        }
        let mut tray: Vec<String> = Vec::new();
        for app in running {
            let app = app.to_ascii_lowercase();
            let seated = assigned.contains_key(&app) || locked.contains_key(&app);
            if !seated && !tray.contains(&app) {
                tray.push(app);
            }
        }
        Self { columns, tray }
    }

    /// Where an app is, and whether it is locked there.
    #[must_use]
    pub fn origin(&self, app: &str) -> Option<(Origin, bool)> {
        for column in &self.columns {
            for seat in &column.apps {
                if seat.app == app {
                    return Some((Origin::Workspace(column.name.clone()), seat.locked));
                }
            }
        }
        if self.tray.iter().any(|other| other == app) {
            return Some((Origin::Tray, false));
        }
        None
    }
}

/// The order of the cards after `9`, which is the order of the menu bar: numbers by
/// value before names, names without regard to case; what is still equal (`07` and
/// `7`, `Web` and `web`) by the exact text.
fn by_name(a: &str, b: &str) -> Ordering {
    let folded = match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.to_lowercase().cmp(&b.to_lowercase()),
    };
    folded.then_with(|| a.cmp(b))
}

fn column(
    name: &str,
    assigned: &BTreeMap<String, String>,
    locked: &BTreeMap<String, String>,
) -> Column {
    let mut apps = Vec::new();
    for (app, workspace) in assigned {
        if workspace == name && !locked.contains_key(app) {
            apps.push(Seat {
                app: app.clone(),
                locked: false,
            });
        }
    }
    for (app, workspace) in locked {
        if workspace == name {
            apps.push(Seat {
                app: app.clone(),
                locked: true,
            });
        }
    }
    Column {
        name: name.to_owned(),
        apps,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for (app, workspace) in pairs {
            map.insert((*app).to_owned(), (*workspace).to_owned());
        }
        map
    }

    fn names(board: &Board) -> Vec<&str> {
        let mut names = Vec::new();
        for column in &board.columns {
            names.push(column.name.as_str());
        }
        names
    }

    #[test]
    fn nine_numbered_workspaces_always_come_first() {
        let board = Board::new(&map(&[]), &map(&[]), &[], &[]);
        assert_eq!(names(&board), ["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
        assert!(board.tray.is_empty());
    }

    #[test]
    fn named_workspaces_follow_in_order_and_once() {
        let assigned = map(&[("a.one", "web"), ("a.two", "3"), ("a.three", "mail")]);
        let locked = map(&[("a.four", "web"), ("a.five", "chat")]);
        let board = Board::new(&assigned, &locked, &[], &[]);
        assert_eq!(names(&board)[9..], ["chat", "mail", "web"]);
    }

    fn owned(names: &[&str]) -> Vec<String> {
        let mut owned = Vec::new();
        for name in names {
            owned.push((*name).to_owned());
        }
        owned
    }

    #[test]
    fn a_named_workspace_has_a_card_without_any_app() {
        let named = owned(&["C", "3", "web", "C"]);
        let board = Board::new(&map(&[]), &map(&[]), &named, &[]);
        assert_eq!(names(&board)[9..], ["C", "web"]);
        assert!(board.columns[9].apps.is_empty());
    }

    #[test]
    fn a_workspace_named_and_assigned_has_one_card_with_its_apps() {
        let named = owned(&["C", "web"]);
        let assigned = map(&[("a.one", "C")]);
        let locked = map(&[("a.two", "web")]);
        let board = Board::new(&assigned, &locked, &named, &[]);
        assert_eq!(names(&board)[9..], ["C", "web"]);
        assert_eq!(board.columns[9].apps.len(), 1);
        assert_eq!(board.columns[10].apps.len(), 1);
    }

    #[test]
    fn after_nine_come_numbers_by_value_then_names_without_regard_to_case() {
        let named = owned(&["web", "Zed", "12", "apple", "10", "Web", "0", "C", "07"]);
        let board = Board::new(&map(&[]), &map(&[]), &named, &[]);
        let wanted = ["0", "07", "10", "12", "apple", "C", "Web", "web", "Zed"];
        assert_eq!(names(&board)[..9], NUMBERED);
        assert_eq!(names(&board)[9..], wanted);
    }

    #[test]
    fn the_order_of_the_cards_does_not_depend_on_the_order_of_the_names() {
        let forward = owned(&["b", "A", "11", "a", "B"]);
        let mut backward = forward.clone();
        backward.reverse();
        let one = Board::new(&map(&[]), &map(&[]), &forward, &[]);
        let other = Board::new(&map(&[]), &map(&[]), &backward, &[]);
        assert_eq!(one, other);
        assert_eq!(names(&one)[9..], ["11", "A", "a", "B", "b"]);
    }

    #[test]
    fn a_locked_app_sits_where_its_rule_says_and_wins_over_an_assignment() {
        let assigned = map(&[("a.one", "2"), ("a.two", "2")]);
        let locked = map(&[("a.one", "5")]);
        let board = Board::new(&assigned, &locked, &[], &[]);
        assert_eq!(
            board.columns[1].apps,
            vec![Seat {
                app: "a.two".to_owned(),
                locked: false
            }]
        );
        assert_eq!(
            board.columns[4].apps,
            vec![Seat {
                app: "a.one".to_owned(),
                locked: true
            }]
        );
    }

    #[test]
    fn a_card_has_the_apps_that_can_be_moved_before_the_locked_ones() {
        let assigned = map(&[("a.two", "2"), ("a.four", "2"), ("a.five", "3")]);
        let locked = map(&[("a.one", "2"), ("a.three", "2")]);
        let board = Board::new(&assigned, &locked, &[], &[]);
        let mut seats = Vec::new();
        for seat in &board.columns[1].apps {
            seats.push((seat.app.as_str(), seat.locked));
        }
        let wanted = [
            ("a.four", false),
            ("a.two", false),
            ("a.one", true),
            ("a.three", true),
        ];
        assert_eq!(seats, wanted);
    }

    #[test]
    fn the_tray_holds_running_apps_without_a_seat_once_and_in_order() {
        let assigned = map(&[("a.one", "2")]);
        let running = ["a.two".to_owned(), "A.One".to_owned(), "a.two".to_owned()];
        let board = Board::new(&assigned, &map(&[]), &[], &running);
        assert_eq!(board.tray, vec!["a.two".to_owned()]);
    }

    #[test]
    fn an_app_is_found_with_its_origin() {
        let board = Board::new(
            &map(&[("a.one", "2")]),
            &map(&[("a.l", "3")]),
            &[],
            &["a.t".to_owned()],
        );
        assert_eq!(
            board.origin("a.one"),
            Some((Origin::Workspace("2".to_owned()), false))
        );
        assert_eq!(
            board.origin("a.l"),
            Some((Origin::Workspace("3".to_owned()), true))
        );
        assert_eq!(board.origin("a.t"), Some((Origin::Tray, false)));
        assert_eq!(board.origin("a.none"), None);
    }
}
