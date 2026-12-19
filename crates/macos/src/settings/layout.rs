//! Where everything is in the settings window, in points from the top left, and what
//! a point hits on the Workspaces page.

use crate::onboarding::art::Box2;
use crate::settings::board::Board;

/// The window's content width.
pub const WIDTH: f64 = 720.0;
/// The window's content height, title bar included.
pub const HEIGHT: f64 = 460.0;
/// The sidebar's width.
pub const SIDEBAR: f64 = 168.0;
/// The left edge of a page's content.
pub const CONTENT_X: f64 = SIDEBAR + 24.0;
/// The width of a page's content.
pub const CONTENT_W: f64 = WIDTH - SIDEBAR - 48.0;
/// The top of a page's title.
pub const TITLE_TOP: f64 = 26.0;
/// The top of the workspace grid.
pub const GRID_TOP: f64 = 96.0;
/// Between cards.
pub const GAP: f64 = 8.0;
/// Cards per row.
pub const COLUMNS: usize = 3;
/// A card's height.
pub const CARD_H: f64 = 76.0;
/// Rows visible without scrolling.
pub const ROWS: usize = 3;
/// The height of the grid's viewport.
pub const GRID_H: f64 = 3.0 * CARD_H + 2.0 * GAP;
/// The top of the tray.
pub const TRAY_TOP: f64 = GRID_TOP + GRID_H + 10.0;
/// The tray's height.
pub const TRAY_H: f64 = 46.0;
/// The side of an app icon.
pub const ICON: f64 = 30.0;
/// From one icon to the next.
pub const ICON_STEP: f64 = 34.0;
/// The width of the tray's label, before its first icon.
pub const TRAY_LABEL: f64 = 72.0;
/// Apps the tray shows: as many as fit with the add button after them.
pub const TRAY_APPS: usize = 11;
/// Icons a card shows before it counts the rest.
pub const CARD_ICONS: usize = 4;
/// How far the pointer moves before a press becomes a drag.
pub const DRAG_SLOP: f64 = 4.0;

const fn rect(x: f64, y: f64, w: f64, h: f64) -> Box2 {
    Box2 { x, y, w, h }
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn contains(rect: Box2, point: (f64, f64)) -> bool {
    point.0 >= rect.x && point.0 < rect.x + rect.w && point.1 >= rect.y && point.1 < rect.y + rect.h
}

/// The grid's viewport.
#[must_use]
pub const fn grid() -> Box2 {
    rect(CONTENT_X, GRID_TOP, CONTENT_W, GRID_H)
}

/// The tray.
#[must_use]
pub const fn tray() -> Box2 {
    rect(CONTENT_X, TRAY_TOP, CONTENT_W, TRAY_H)
}

/// The card of the `index`-th workspace with the grid scrolled down by `scroll`.
#[must_use]
pub fn card(index: usize, scroll: f64) -> Box2 {
    let width = (CONTENT_W - GAP * (count(COLUMNS) - 1.0)) / count(COLUMNS);
    let column = count(index % COLUMNS);
    let row = count(index / COLUMNS);
    rect(
        CONTENT_X + column * (width + GAP),
        GRID_TOP + row * (CARD_H + GAP) - scroll,
        width,
        CARD_H,
    )
}

/// The `slot`-th icon of a card.
#[must_use]
pub fn card_icon(card: Box2, slot: usize) -> Box2 {
    rect(
        card.x + 10.0 + count(slot) * ICON_STEP,
        card.y + CARD_H - ICON - 12.0,
        ICON,
        ICON,
    )
}

/// The `slot`-th icon of the tray; the slot after the last app is the add button.
#[must_use]
pub fn tray_icon(slot: usize) -> Box2 {
    rect(
        CONTENT_X + TRAY_LABEL + count(slot) * ICON_STEP,
        TRAY_TOP + (TRAY_H - ICON) / 2.0,
        ICON,
        ICON,
    )
}

/// How many icons a card with `apps` apps shows, and how many it only counts.
#[must_use]
pub const fn shown(apps: usize) -> (usize, usize) {
    if apps <= CARD_ICONS {
        (apps, 0)
    } else {
        (CARD_ICONS - 1, apps - (CARD_ICONS - 1))
    }
}

/// How far the grid can scroll with `workspaces` cards.
#[must_use]
pub fn max_scroll(workspaces: usize) -> f64 {
    let rows = workspaces.div_ceil(COLUMNS);
    count(rows.saturating_sub(ROWS)) * (CARD_H + GAP)
}

/// What a point is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// An app's icon, on a card or in the tray.
    Seat {
        /// The lower-cased bundle ID.
        app: String,
    },
    /// A card, outside its icons.
    Card {
        /// The workspace name.
        workspace: String,
    },
    /// The add button of the tray.
    Add,
    /// Nothing that reacts.
    Nothing,
}

/// What `point` is on, with the grid scrolled down by `scroll`.
#[must_use]
pub fn hit(point: (f64, f64), board: &Board, scroll: f64) -> Hit {
    if contains(grid(), point) {
        return hit_grid(point, board, scroll);
    }
    for slot in 0..=board.tray.len() {
        if contains(tray_icon(slot), point) {
            return match board.tray.get(slot) {
                Some(app) => Hit::Seat { app: app.clone() },
                None => Hit::Add,
            };
        }
    }
    Hit::Nothing
}

fn hit_grid(point: (f64, f64), board: &Board, scroll: f64) -> Hit {
    for (index, column) in board.columns.iter().enumerate() {
        let frame = card(index, scroll);
        if !contains(frame, point) {
            continue;
        }
        let (icons, _) = shown(column.apps.len());
        for (slot, seat) in column.apps.iter().take(icons).enumerate() {
            if contains(card_icon(frame, slot), point) {
                return Hit::Seat {
                    app: seat.app.clone(),
                };
            }
        }
        return Hit::Card {
            workspace: column.name.clone(),
        };
    }
    Hit::Nothing
}

/// The workspace a drop at `point` goes to: the card under it, icons included.
#[must_use]
pub fn target(point: (f64, f64), board: &Board, scroll: f64) -> Option<String> {
    if !contains(grid(), point) {
        return None;
    }
    for (index, column) in board.columns.iter().enumerate() {
        if contains(card(index, scroll), point) {
            return Some(column.name.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::settings::board::Board;

    fn board() -> Board {
        let mut assigned = BTreeMap::new();
        assigned.insert("a.one".to_owned(), "1".to_owned());
        assigned.insert("a.two".to_owned(), "1".to_owned());
        assigned.insert("a.web".to_owned(), "web".to_owned());
        Board::new(&assigned, &BTreeMap::new(), &["a.run".to_owned()])
    }

    fn center(rect: Box2) -> (f64, f64) {
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    #[test]
    fn cards_form_three_columns_inside_the_page() {
        let first = card(0, 0.0);
        let third = card(2, 0.0);
        let fourth = card(3, 0.0);
        assert!((first.x - CONTENT_X).abs() < 1e-9);
        assert!((first.y - GRID_TOP).abs() < 1e-9);
        assert!((third.x + third.w - (CONTENT_X + CONTENT_W)).abs() < 1e-9);
        assert!((fourth.x - first.x).abs() < 1e-9);
        assert!((fourth.y - (first.y + CARD_H + GAP)).abs() < 1e-9);
    }

    #[test]
    fn a_point_hits_an_icon_before_its_card() {
        let board = board();
        let icon = card_icon(card(0, 0.0), 1);
        assert_eq!(
            hit(center(icon), &board, 0.0),
            Hit::Seat {
                app: "a.two".to_owned()
            }
        );
        let corner = (
            card(0, 0.0).x + card(0, 0.0).w - 3.0,
            card(0, 0.0).y + CARD_H - 3.0,
        );
        assert_eq!(
            hit(corner, &board, 0.0),
            Hit::Card {
                workspace: "1".to_owned()
            }
        );
    }

    #[test]
    fn the_tray_has_its_apps_and_then_the_add_button() {
        let board = board();
        assert_eq!(
            hit(center(tray_icon(0)), &board, 0.0),
            Hit::Seat {
                app: "a.run".to_owned()
            }
        );
        assert_eq!(hit(center(tray_icon(1)), &board, 0.0), Hit::Add);
        assert_eq!(hit(center(tray_icon(2)), &board, 0.0), Hit::Nothing);
    }

    #[test]
    fn a_full_tray_keeps_the_add_button_inside() {
        let add = tray_icon(TRAY_APPS);
        let tray = tray();
        assert!(add.x + add.w <= tray.x + tray.w - 10.0);
        let next = tray_icon(TRAY_APPS + 1);
        assert!(next.x + next.w > tray.x + tray.w - 10.0);
    }

    #[test]
    fn scrolling_moves_cards_and_hides_what_leaves_the_grid() {
        let board = board();
        // Ten workspaces: four rows, one more than fits.
        assert!((max_scroll(10) - (CARD_H + GAP)).abs() < 1e-9);
        assert!(max_scroll(9).abs() < 1e-9);
        let tenth = card(9, max_scroll(10));
        assert_eq!(
            hit(center(card_icon(tenth, 0)), &board, max_scroll(10)),
            Hit::Seat {
                app: "a.web".to_owned()
            }
        );
        // The first row is scrolled out: a point where it was now hits the second row.
        let was_first = center(card(0, 0.0));
        assert_eq!(
            hit(was_first, &board, max_scroll(10)),
            Hit::Card {
                workspace: "4".to_owned()
            }
        );
        // Below the grid, cards do not take hits.
        assert_eq!(
            hit((CONTENT_X + 5.0, GRID_TOP + GRID_H + 2.0), &board, 0.0),
            Hit::Nothing
        );
    }

    #[test]
    fn a_card_shows_four_icons_and_counts_the_rest() {
        assert_eq!(shown(3), (3, 0));
        assert_eq!(shown(4), (4, 0));
        assert_eq!(shown(6), (3, 3));
    }

    #[test]
    fn the_drop_target_is_the_card_under_the_pointer() {
        let board = board();
        assert_eq!(
            target(center(card(4, 0.0)), &board, 0.0),
            Some("5".to_owned())
        );
        assert_eq!(target(center(tray_icon(0)), &board, 0.0), None);
    }
}
