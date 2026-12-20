//! Where everything is in the settings window, in points from the top left, and what
//! a point hits on the Workspaces page.

use std::collections::BTreeMap;

use crate::onboarding::art::Box2;
use crate::settings::board::{Board, Column, Seat};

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
/// Slots for icons on a card. A card with more apps than slots shows one icon fewer
/// and the "+N" chip in the last slot.
pub const CARD_ICONS: usize = 4;

/// Which page of its apps each crowded card shows, by workspace name. A card that is
/// not in the map shows its first page.
pub type Pages = BTreeMap<String, usize>;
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

/// Where a crowded card has its "+N" chip: the last slot, whatever the page.
#[must_use]
pub fn more_chip(card: Box2) -> Box2 {
    card_icon(card, CARD_ICONS - 1)
}

/// How many pages the apps of a card with `apps` apps take: one when they all fit.
#[must_use]
pub const fn page_count(apps: usize) -> usize {
    if apps <= CARD_ICONS {
        1
    } else {
        apps.div_ceil(CARD_ICONS - 1)
    }
}

/// The apps a card with `apps` apps shows on `page`: the index of the first, how
/// many, and how many apps it does not show (the N of "+N"). The page after the last
/// is the first again.
#[must_use]
pub const fn visible(apps: usize, page: usize) -> (usize, usize, usize) {
    if apps <= CARD_ICONS {
        return (0, apps, 0);
    }
    let each = CARD_ICONS - 1;
    let start = (page % page_count(apps)) * each;
    let left = apps - start;
    let count = if left < each { left } else { each };
    (start, count, apps - count)
}

/// The apps a card shows now, in slot order, and how many it does not show. Drawing
/// and hit-testing both go through this.
#[must_use]
pub fn seats<'a>(column: &'a Column, pages: &Pages) -> (&'a [Seat], usize) {
    let page = pages.get(&column.name).copied().unwrap_or(0);
    let (start, count, rest) = visible(column.apps.len(), page);
    let seats = column.apps.get(start..start + count).unwrap_or(&[]);
    (seats, rest)
}

/// The page of `workspace` after a click on its "+N" chip.
pub fn turn(pages: &mut Pages, board: &Board, workspace: &str) {
    let mut apps = 0;
    for column in &board.columns {
        if column.name == workspace {
            apps = column.apps.len();
        }
    }
    let now = pages.get(workspace).copied().unwrap_or(0);
    let next = (now + 1) % page_count(apps);
    if next == 0 {
        pages.remove(workspace);
    } else {
        pages.insert(workspace.to_owned(), next);
    }
}

/// Forgets the page of every card that shows all its apps at once, so a card that
/// becomes crowded again starts at its first page.
pub fn forget_uncrowded(pages: &mut Pages, board: &Board) {
    let mut crowded = Vec::new();
    for column in &board.columns {
        if page_count(column.apps.len()) > 1 {
            crowded.push(column.name.as_str());
        }
    }
    pages.retain(|workspace, _| crowded.contains(&workspace.as_str()));
}

/// How many cards the grid has: one per workspace, and after them the card that adds
/// a workspace.
#[must_use]
pub const fn cards(board: &Board) -> usize {
    board.columns.len() + 1
}

/// The card that adds a workspace, after the last workspace of `board`, with the grid
/// scrolled down by `scroll`.
#[must_use]
pub fn add_card(board: &Board, scroll: f64) -> Box2 {
    card(board.columns.len(), scroll)
}

/// How far the grid can scroll with `cards` cards.
#[must_use]
pub fn max_scroll(cards: usize) -> f64 {
    let rows = cards.div_ceil(COLUMNS);
    count(rows.saturating_sub(ROWS)) * (CARD_H + GAP)
}

/// How far the grid is scrolled once the `index`-th card shows whole: `scroll` when
/// it does already, otherwise the nearest offset that shows it.
#[must_use]
pub fn reveal(index: usize, scroll: f64) -> f64 {
    let top = count(index / COLUMNS) * (CARD_H + GAP);
    scroll.clamp(top + CARD_H - GRID_H, top).max(0.0)
}

/// What a point is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// An app's icon, on a card or in the tray.
    Seat {
        /// The lower-cased bundle ID.
        app: String,
    },
    /// The "+N" chip of a crowded card: a click shows the card's next apps.
    More {
        /// The workspace name.
        workspace: String,
    },
    /// A card, outside its icons.
    Card {
        /// The workspace name.
        workspace: String,
    },
    /// The add button of the tray.
    Add,
    /// The card after the last workspace: a click asks for a new workspace's name.
    NewWorkspace,
    /// Nothing that reacts.
    Nothing,
}

/// What `point` is on, with the grid scrolled down by `scroll` and the crowded cards
/// showing `pages`.
#[must_use]
pub fn hit(point: (f64, f64), board: &Board, scroll: f64, pages: &Pages) -> Hit {
    if contains(grid(), point) {
        return hit_grid(point, board, scroll, pages);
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

fn hit_grid(point: (f64, f64), board: &Board, scroll: f64, pages: &Pages) -> Hit {
    for (index, column) in board.columns.iter().enumerate() {
        let frame = card(index, scroll);
        if !contains(frame, point) {
            continue;
        }
        let (shown, rest) = seats(column, pages);
        for (slot, seat) in shown.iter().enumerate() {
            if contains(card_icon(frame, slot), point) {
                return Hit::Seat {
                    app: seat.app.clone(),
                };
            }
        }
        if rest > 0 && contains(more_chip(frame), point) {
            return Hit::More {
                workspace: column.name.clone(),
            };
        }
        return Hit::Card {
            workspace: column.name.clone(),
        };
    }
    if contains(add_card(board, scroll), point) {
        return Hit::NewWorkspace;
    }
    Hit::Nothing
}

/// The workspace a drop at `point` goes to: the card under it, its icons and its
/// "+N" chip included. The card that adds a workspace takes no drop.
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
        Board::new(&assigned, &BTreeMap::new(), &[], &["a.run".to_owned()])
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
            hit(center(icon), &board, 0.0, &Pages::new()),
            Hit::Seat {
                app: "a.two".to_owned()
            }
        );
        let corner = (
            card(0, 0.0).x + card(0, 0.0).w - 3.0,
            card(0, 0.0).y + CARD_H - 3.0,
        );
        assert_eq!(
            hit(corner, &board, 0.0, &Pages::new()),
            Hit::Card {
                workspace: "1".to_owned()
            }
        );
    }

    #[test]
    fn the_tray_has_its_apps_and_then_the_add_button() {
        let board = board();
        assert_eq!(
            hit(center(tray_icon(0)), &board, 0.0, &Pages::new()),
            Hit::Seat {
                app: "a.run".to_owned()
            }
        );
        assert_eq!(
            hit(center(tray_icon(1)), &board, 0.0, &Pages::new()),
            Hit::Add
        );
        assert_eq!(
            hit(center(tray_icon(2)), &board, 0.0, &Pages::new()),
            Hit::Nothing
        );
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
            hit(
                center(card_icon(tenth, 0)),
                &board,
                max_scroll(10),
                &Pages::new()
            ),
            Hit::Seat {
                app: "a.web".to_owned()
            }
        );
        // The first row is scrolled out: a point where it was now hits the second row.
        let was_first = center(card(0, 0.0));
        assert_eq!(
            hit(was_first, &board, max_scroll(10), &Pages::new()),
            Hit::Card {
                workspace: "4".to_owned()
            }
        );
        // Below the grid, cards do not take hits.
        assert_eq!(
            hit(
                (CONTENT_X + 5.0, GRID_TOP + GRID_H + 2.0),
                &board,
                0.0,
                &Pages::new()
            ),
            Hit::Nothing
        );
    }

    /// A board with `names` after the nine numbered workspaces, and no apps.
    fn named(names: &[&str]) -> Board {
        let mut owned = Vec::new();
        for name in names {
            owned.push((*name).to_owned());
        }
        Board::new(&BTreeMap::new(), &BTreeMap::new(), &owned, &[])
    }

    #[test]
    fn the_card_that_adds_a_workspace_comes_after_the_last_card() {
        let nine = named(&[]);
        assert_eq!(cards(&nine), 10);
        // The tenth card starts a fourth row: out of sight until the grid scrolls.
        let most = max_scroll(cards(&nine));
        assert!((most - (CARD_H + GAP)).abs() < 1e-9);
        // Where it would be is under the grid, and the grid's cards end with the grid.
        let hidden = center(add_card(&nine, 0.0));
        assert!(!contains(grid(), hidden));
        assert_ne!(hit(hidden, &nine, 0.0, &Pages::new()), Hit::NewWorkspace);
        let shown = center(add_card(&nine, most));
        assert_eq!(hit(shown, &nine, most, &Pages::new()), Hit::NewWorkspace);
        assert_eq!(add_card(&nine, most), card(9, most));
    }

    #[test]
    fn with_ten_workspaces_the_card_that_adds_one_is_the_eleventh() {
        let ten = named(&["web"]);
        assert_eq!(cards(&ten), 11);
        let most = max_scroll(cards(&ten));
        let tenth = center(card(9, most));
        let web = Hit::Card {
            workspace: "web".to_owned(),
        };
        assert_eq!(hit(tenth, &ten, most, &Pages::new()), web);
        let eleventh = center(card(10, most));
        assert_eq!(hit(eleventh, &ten, most, &Pages::new()), Hit::NewWorkspace);
        // Scrolled a little less, the same card is that much lower.
        let less = most - 20.0;
        let lower = center(add_card(&ten, less));
        assert!((lower.1 - eleventh.1 - 20.0).abs() < 1e-9);
        assert_eq!(hit(lower, &ten, less, &Pages::new()), Hit::NewWorkspace);
        // After it there is nothing.
        let twelfth = center(card(11, most));
        assert_eq!(hit(twelfth, &ten, most, &Pages::new()), Hit::Nothing);
    }

    #[test]
    fn the_card_that_adds_a_workspace_takes_no_drop() {
        for board in [named(&[]), named(&["web"]), named(&["a", "b", "c"])] {
            let most = max_scroll(cards(&board));
            let add = center(add_card(&board, most));
            assert_eq!(hit(add, &board, most, &Pages::new()), Hit::NewWorkspace);
            assert_eq!(target(add, &board, most), None);
        }
    }

    #[test]
    fn a_full_last_row_gives_the_card_that_adds_a_workspace_a_row_of_its_own() {
        // Twelve workspaces fill four rows; the thirteenth card starts the fifth.
        let twelve = named(&["a", "b", "c"]);
        assert!((max_scroll(cards(&twelve)) - 2.0 * (CARD_H + GAP)).abs() < 1e-9);
        assert!((add_card(&twelve, 0.0).x - CONTENT_X).abs() < 1e-9);
    }

    #[test]
    fn revealing_a_card_scrolls_no_further_than_it_takes() {
        let row = CARD_H + GAP;
        // The first three rows show without scrolling.
        assert!(reveal(0, 0.0).abs() < 1e-9);
        assert!(reveal(8, 0.0).abs() < 1e-9);
        // The fourth row shows after one row's scroll, from above and from below.
        assert!((reveal(9, 0.0) - row).abs() < 1e-9);
        assert!((reveal(11, 3.0 * row) - 3.0 * row).abs() < 1e-9);
        assert!((reveal(9, 5.0 * row) - 3.0 * row).abs() < 1e-9);
        // A card that shows whole stays where it is.
        assert!((reveal(9, 1.5 * row) - 1.5 * row).abs() < 1e-9);
        // A card of the first row, scrolled half out, comes back.
        assert!(reveal(1, row / 2.0).abs() < 1e-9);
    }

    #[test]
    fn a_revealed_card_is_whole_inside_the_grid() {
        for index in 0..30 {
            let frame = card(index, reveal(index, 40.0));
            let above = frame.y < GRID_TOP - 1e-9;
            let below = frame.y + frame.h > GRID_TOP + GRID_H + 1e-9;
            assert!(!above && !below, "card {index}");
        }
    }

    #[test]
    fn a_card_shows_four_icons_or_three_and_counts_the_others() {
        assert_eq!(visible(0, 0), (0, 0, 0));
        assert_eq!(visible(3, 0), (0, 3, 0));
        assert_eq!(visible(4, 0), (0, 4, 0));
        assert_eq!(visible(4, 7), (0, 4, 0));
        assert_eq!(visible(5, 0), (0, 3, 2));
        assert_eq!(visible(6, 0), (0, 3, 3));
    }

    #[test]
    fn a_crowded_card_has_a_page_for_every_three_apps() {
        let counts = [4, 5, 6, 7].map(page_count);
        assert_eq!(counts, [1, 2, 2, 3]);
    }

    #[test]
    fn the_pages_of_a_crowded_card_follow_each_other_and_wrap() {
        let pages = [1, 2, 3].map(|page| visible(7, page));
        assert_eq!(pages, [(3, 3, 4), (6, 1, 6), (0, 3, 4)]);
        assert_eq!(visible(5, 1), (3, 2, 3));
    }

    #[test]
    fn every_app_of_a_card_is_on_exactly_one_page() {
        for apps in 0..40 {
            let mut seen = Vec::new();
            for page in 0..page_count(apps) {
                let (start, count, rest) = visible(apps, page);
                assert_eq!(count + rest, apps);
                assert!(count > 0 || apps == 0);
                seen.extend(start..start + count);
            }
            let all: Vec<usize> = (0..apps).collect();
            assert_eq!(seen, all, "{apps} apps");
        }
    }

    /// A board with `apps` apps, `a.0` and so on, on workspace 5.
    fn crowd(apps: usize) -> Board {
        let mut assigned = BTreeMap::new();
        for number in 0..apps {
            assigned.insert(format!("a.{number}"), "5".to_owned());
        }
        Board::new(&assigned, &BTreeMap::new(), &[], &[])
    }

    fn seat(app: &str) -> Hit {
        Hit::Seat {
            app: app.to_owned(),
        }
    }

    #[test]
    fn the_last_slot_of_a_crowded_card_is_its_chip() {
        let (board, frame) = (crowd(7), card(4, 0.0));
        let none = Pages::new();
        let chip = center(more_chip(frame));
        let more = Hit::More {
            workspace: "5".to_owned(),
        };
        assert_eq!(hit(chip, &board, 0.0, &none), more);
        assert_eq!(
            hit(center(card_icon(frame, 2)), &board, 0.0, &none),
            seat("a.2")
        );
        // With four apps the same slot is the fourth app.
        assert_eq!(hit(chip, &crowd(4), 0.0, &none), seat("a.3"));
        assert_eq!(target(chip, &board, 0.0), Some("5".to_owned()));
    }

    /// What the card of workspace 5 shows after `turns` clicks on its chip: the app
    /// in its first slot, what its second slot is, and how many apps it does not show.
    fn after(board: &Board, turns: usize) -> (Hit, Hit, usize) {
        let frame = card(4, 0.0);
        let mut pages = Pages::new();
        for _ in 0..turns {
            turn(&mut pages, board, "5");
        }
        let slot = |slot| hit(center(card_icon(frame, slot)), board, 0.0, &pages);
        (slot(0), slot(1), seats(&board.columns[4], &pages).1)
    }

    #[test]
    fn a_point_hits_the_apps_of_the_page_the_card_shows() {
        let board = crowd(7);
        assert_eq!(after(&board, 0), (seat("a.0"), seat("a.1"), 4));
        assert_eq!(after(&board, 1), (seat("a.3"), seat("a.4"), 4));
        // The last page has one app; its other slots are the card.
        let card_5 = Hit::Card {
            workspace: "5".to_owned(),
        };
        assert_eq!(after(&board, 2), (seat("a.6"), card_5, 6));
        assert_eq!(after(&board, 3), after(&board, 0));
    }

    #[test]
    fn what_is_drawn_is_what_is_hit() {
        let board = crowd(7);
        let mut pages = Pages::new();
        turn(&mut pages, &board, "5");
        let (shown, rest) = seats(&board.columns[4], &pages);
        assert_eq!((shown[0].app.as_str(), shown.len(), rest), ("a.3", 3, 4));
        let first = center(card_icon(card(4, 0.0), 0));
        assert_eq!(hit(first, &board, 0.0, &pages), seat("a.3"));
        turn(&mut pages, &board, "5");
        turn(&mut pages, &board, "5");
        assert!(pages.is_empty(), "the first page again");
    }

    #[test]
    fn a_card_that_is_no_longer_crowded_forgets_its_page() {
        let mut pages = Pages::new();
        turn(&mut pages, &crowd(7), "5");
        forget_uncrowded(&mut pages, &crowd(5));
        assert_eq!(pages.get("5"), Some(&1));
        forget_uncrowded(&mut pages, &crowd(4));
        assert!(pages.is_empty());
        // A page left over from more apps shows as the page it wraps to.
        pages.insert("5".to_owned(), 2);
        let board = crowd(5);
        assert_eq!(seats(&board.columns[4], &pages).0[0].app, "a.0");
    }

    #[test]
    fn turning_the_page_of_a_card_that_fits_does_nothing() {
        let mut pages = Pages::new();
        turn(&mut pages, &crowd(4), "5");
        turn(&mut pages, &crowd(7), "none");
        assert!(pages.is_empty());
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
