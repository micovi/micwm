# Settings Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A settings window opened by the `settings` command and the menu, with General, Workspaces (drag apps onto workspaces), Keys and Updates pages, that writes `settings.json` and reloads.

**Architecture:** `settings` is a core command like `shortcuts`: it emits an effect that the daemon hands to the desktop seam, which opens the window on the main thread. The window lives in `micwm-macos` and knows only plain data (`Content`, `Change`, `Actions`); `micwm` builds that data from `SettingsFile` and `Loaded` and carries out changes (save, reload, `move-app`). Geometry, hit-testing and the drag state machine are pure modules with tests; drawing reuses the setup window's canvas, painter, palette and fonts.

**Tech Stack:** Rust 1.98, `objc2`/`objc2-app-kit` 0.3.2 (already dependencies), `micwm-config` from part 1.

This is part 2 of 2 for `docs/superpowers/specs/2026-12-19-settings-panel-design.md`. Part 1 (`2026-12-19-settings-file-and-move-app.md`) is done.

**How this plan is written.** Tasks 1, 2, 4, 5 and 11 are logic: they come with complete code and tests. Tasks 6 to 10 draw with AppKit; for those the plan fixes the public signatures, the geometry (from Task 4), the behaviour and the acceptance check, and names the existing file to copy the pattern from. Their code is written against the compiler and checked by rendering PNG snapshots (Task 7 adds the snapshot example) and looking at them.

**Conventions for every task:**

- Branch `settings-panel`, repo root `/Users/ovee/dev/micovi/micwm`.
- Before each commit, each run separately: `cargo fmt`, `cargo clippy --all-targets --all-features -- -D warnings`, the tests named in the task, `prek run`.
- Clippy is pedantic: functions ≤ 100 lines, cognitive complexity ≤ 8, ≤ 5 positional parameters. No `unwrap` outside tests, no `#[allow]`, no wildcard `_ =>` arm on an enum, `for` loops with accumulators rather than iterator chains.
- Commit subjects: imperative, ≤ 72 characters.
- The repo does not use `matches!`. Where a test below uses it, write `let <pattern> = value else { panic!(...) };` instead.

**One change to the spec, made in Task 12:** the border colour is chosen from swatches only (accent, tomato, amber, leaf, mint). There is no hex field. A custom `#rrggbb` already in `settings.json` is shown as a sixth swatch and kept. Reason: a text field needs a native control and a delegate that nothing else in the app has.

## File Structure

| File | Responsibility |
|---|---|
| `crates/core/src/command.rs`, `event.rs`, `world/` | the `settings` command and `Effect::OpenSettings` |
| `crates/micwm/src/seams.rs`, `daemon/effects.rs`, `testing.rs` | `Desktop::show_settings` |
| `crates/micwm/src/wiring/menu.rs`, `desktop.rs`, `mod.rs` | the menu item; the opener closure |
| `crates/micwm/src/settings/mod.rs` (new) | builds `Content`, applies a `Change`: save, reload, `move-app` |
| `crates/macos/src/settings/mod.rs` (new) | `Content`, `Snapshot`, `Values`, `Locks`, `Change`, `Actions`, `show` |
| `crates/macos/src/settings/board.rs` (new) | which apps sit on which workspace and in the tray (pure) |
| `crates/macos/src/settings/layout.rs` (new) | rectangles and hit-testing (pure) |
| `crates/macos/src/settings/drag.rs` (new) | the drag and selection state machine (pure) |
| `crates/macos/src/settings/window.rs` (new) | the window: sidebar, page switching, banner, state |
| `crates/macos/src/settings/controls.rs` (new) | toggle, slider, segmented choice, swatch |
| `crates/macos/src/settings/pages/{general,workspaces,keys,updates}.rs` (new) | one page each |
| `crates/macos/src/ffi/onboarding/canvas.rs`, `paint.rs` | pointer events with positions; app icons |
| `crates/macos/src/ffi/settings.rs` (new) | installed/running app lookup, the file panel |
| `crates/macos/examples/settings.rs` (new) | preview and PNG snapshots |

---

### Task 1: The `settings` command

**Files:**
- Modify: `crates/core/src/command.rs`, `crates/core/src/event.rs`, `crates/core/src/world/mod.rs`, `crates/core/src/world/command.rs`, `crates/core/src/platform.rs`, `crates/core/src/lib.rs`
- Test: `crates/core/src/command/tests.rs`, `crates/core/src/world/tests/commands.rs`, `crates/core/src/world/tests/mod.rs`, `crates/core/src/world/tests/invariants.rs`

- [ ] **Step 1: Write the failing tests**

In `crates/core/src/command/tests.rs`, add the arm `Just(Command::Settings),` to the `prop_oneof!` of `fn command()` after `Just(Command::Shortcuts),`, and add:

```rust
#[test]
fn settings_takes_no_argument() {
    assert_eq!(parse("settings"), Ok(Command::Settings));
    assert_eq!(Command::Settings.to_string(), "settings");
    assert_eq!(
        parse("settings now"),
        Err(ParseError::UnexpectedArgument(name("now")))
    );
}
```

In `crates/core/src/world/tests/commands.rs`, next to the test that asserts `run(&mut world, "shortcuts")`:

```rust
#[test]
fn settings_asks_for_the_window_and_changes_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "settings"), vec![Effect::OpenSettings]);
    assert_eq!(world.revision(), revision);
}
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm-core settings`
Expected: does not compile, no variant `Settings` / `OpenSettings`.

- [ ] **Step 3: Implement**

`crates/core/src/command.rs`:

- In `enum Command`, after `Shortcuts`:

```rust
    /// `settings`: open the settings window.
    Settings,
```

- In `Display`, after the `Shortcuts` arm: `Self::Settings => f.write_str("settings"),`
- `NAMES` becomes `[&str; 16]` with `"settings"` after `"shortcuts"`.
- In `fn parse`, after the `"shortcuts"` arm: `"settings" => Command::Settings,`

`crates/core/src/event.rs`, in `enum Effect` after `ToggleShortcuts`:

```rust
    /// Open the settings window, or bring it to the front.
    OpenSettings,
```

`crates/core/src/world/mod.rs`: add `settings: bool,` to `struct Out` after `shortcuts`, and in `finish` after the `out.shortcuts` block:

```rust
        if out.settings {
            effects.push(Effect::OpenSettings);
        }
```

`crates/core/src/world/command.rs`, in `World::run` after the `Shortcuts` arm:

```rust
            Command::Settings => {
                out.settings = true;
                Ok(())
            }
```

Then make every exhaustive match on `Effect` compile by adding `Effect::OpenSettings` next to `Effect::ToggleShortcuts`, with the same treatment: `crates/core/src/platform.rs:126`, `crates/core/src/world/tests/mod.rs` (three helpers), `crates/core/src/world/tests/invariants.rs:246`. In `crates/core/src/lib.rs` add to the grammar `//!           | "settings"` after the `"shortcuts"` line, to the table `//! | `settings` | Emits [`Effect::OpenSettings`]; the world does not change. |`, and mention it in the sentence near line 55 that lists the order of effects ("at most one `Effect::ToggleShortcuts`, at most one `Effect::OpenSettings`, then ...").

The `micwm` crate will not compile until Task 2; build only the core crate in this task.

- [ ] **Step 4: Run to see them pass**

Run: `cargo test -p micwm-core`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/core
git commit -m "Add the settings command"
```

(`prek run` runs clippy on the workspace, which fails on `micwm` until Task 2. Do Task 2 in the same session and commit both before running `prek run`, or commit Task 1 with `cargo clippy -p micwm-core --all-targets -- -D warnings` as its check.)

---

### Task 2: From the daemon to the desktop seam and the menu

**Files:**
- Modify: `crates/micwm/src/seams.rs`, `crates/micwm/src/daemon/effects.rs`, `crates/micwm/src/daemon/describe.rs`, `crates/micwm/src/testing.rs`, `crates/micwm/src/dry_run.rs`, `crates/micwm/src/wiring/menu.rs`, `crates/micwm/src/wiring/desktop.rs`, `crates/micwm/src/wiring/mod.rs`, `crates/micwm/src/onboarding/keys.rs`, `crates/micwm/src/cli/args.rs`
- Test: `crates/micwm/src/daemon/tests/mod.rs`, the `tests` module of `crates/micwm/src/wiring/menu.rs`

- [ ] **Step 1: Write the failing tests**

In `crates/micwm/src/daemon/tests/mod.rs`, next to the tests of the `shortcuts` command (search `take_shortcuts`), using the same rig:

```rust
#[test]
fn the_settings_command_opens_the_window_once_per_command() {
    let mut rig = Rig::new();
    rig.ok("settings");
    rig.ok("settings");
    assert_eq!(rig.desktop.take_settings(), 2);
    assert_eq!(rig.desktop.take_settings(), 0);
}
```

(Use the rig's real constructor and accessor names from the neighbouring shortcuts test; `take_settings` is new.)

In the `tests` module of `crates/micwm/src/wiring/menu.rs`:

- In `each_item_maps_to_its_action` and the tests that list the menu's text (`text(&menu)`), add the item `Settings…` directly before `Open Config`, mapped to `MenuAction::Settings`.
- Add:

```rust
    #[test]
    fn settings_calls_the_opener() {
        let dir = TempDir::new();
        let (context, _logins) = login_context(&dir, false);
        let opened = Rc::new(Cell::new(0));
        let count = Rc::clone(&opened);
        let context = MenuContext {
            open_settings: Rc::new(move || count.set(count.get() + 1)),
            ..context
        };
        context.perform(MenuAction::Settings);
        assert_eq!(opened.get(), 1);
    }
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm settings`
Expected: does not compile.

- [ ] **Step 3: Implement**

`crates/micwm/src/seams.rs`, in `trait Desktop` after `show_shortcuts`:

```rust
    /// Opens the settings window, or brings the open one to the front. The default
    /// opens nothing.
    fn show_settings(&mut self) {}
```

`crates/micwm/src/daemon/effects.rs`, in `perform`: `Effect::OpenSettings => self.platform.show_settings(),`

`crates/micwm/src/daemon/describe.rs`: `Effect::OpenSettings => "open the settings window".to_owned(),`

`crates/micwm/src/testing.rs`: add `pub settings: usize,` to the fake desktop's state (initialised to 0), implement `fn show_settings(&mut self) { self.state().settings += 1; }`, and add:

```rust
    /// How often `show_settings` was called since the last call.
    pub fn take_settings(&self) -> usize {
        std::mem::take(&mut self.state().settings)
    }
```

`crates/micwm/src/dry_run.rs`: if `DryRun` forwards `show_shortcuts`/`show_indicator` to the wrapped desktop, forward `show_settings` the same way; the window moves no windows.

`crates/micwm/src/wiring/menu.rs`:

- `MenuAction::Settings` with the doc `/// Opens the settings window.`, added to the `false` group of `changes_checkmark`.
- In `Menu::build`, before `Open Config`: `menu.push("Settings…", MenuAction::Settings, false, true);`
- `MenuContext` gains:

```rust
    /// Opens the settings window on the main thread.
    pub open_settings: Rc<dyn Fn()>,
```

- In `perform`: `MenuAction::Settings => { (self.open_settings)(); Ok(()) }`
- Every place that builds a `MenuContext` in tests gets `open_settings: Rc::new(|| {})`.

`crates/micwm/src/wiring/desktop.rs`: `MacDesktop` gains a field `open_settings: Rc<dyn Fn()>`, a fourth parameter of `MacDesktop::new`, and:

```rust
    fn show_settings(&mut self) {
        (self.open_settings)();
    }
```

`crates/micwm/src/wiring/mod.rs`: in `run_server`, before the menu bar item is built:

```rust
    // Replaced by the real window in a later change.
    let open_settings: Rc<dyn Fn()> =
        Rc::new(|| log::warn("the settings window is not built yet"));
```

pass `Rc::clone(&open_settings)` into `menu_context` (new parameter, stored in the field) and `open_settings` into `MacDesktop::new`. `menu_context` has three parameters today; keep it at ≤ 5.

`crates/micwm/src/onboarding/keys.rs`: where `Command::Shortcuts` gets its label for the key list (near line 229), give `Command::Settings` the label `"Settings"` the same way, and add a case to that file's tests next to the shortcuts one.

`crates/micwm/src/cli/args.rs`, in `USAGE` under the window commands:

```text
  settings                         open the settings window
```

- [ ] **Step 4: Run to see them pass**

Run: `cargo test --workspace`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/micwm
git commit -m "Route the settings command to the desktop and the menu"
```

---

### Task 3: The window's data

**Files:**
- Create: `crates/macos/src/settings/mod.rs`
- Modify: `crates/macos/src/lib.rs` (`pub mod settings;`)

Plain data, no behaviour, so no test in this task; Tasks 4, 5 and 11 test code that uses it.

- [ ] **Step 1: Write the module**

```rust
//! The settings window: what it shows, what it reports, and how it is opened.

pub mod board;
pub mod drag;
pub mod layout;

use std::collections::BTreeMap;

use micwm_core::{BorderStyle, LayoutKind, UpdateCheck};

pub use crate::onboarding::{KeyRow, Telemetry};

/// The settings in effect and the app assignments of `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Values {
    /// Points around the screen edge and between tiled windows.
    pub gaps: u32,
    /// The layout of new workspaces.
    pub default_layout: LayoutKind,
    /// The background release-check policy.
    pub update_check: UpdateCheck,
    /// The ring around the focused window.
    pub border: Option<BorderStyle>,
    /// Whether the assignments apply.
    pub assignments_enabled: bool,
    /// The workspace of each assigned app, by lower-cased bundle ID.
    pub assignments: BTreeMap<String, String>,
}

/// What `init.lua` set, which the window shows and cannot change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Locks {
    /// `gaps` is set by `m.set`.
    pub gaps: bool,
    /// `default_layout` is set by `m.set`.
    pub default_layout: bool,
    /// `update_check` is set by `m.set`.
    pub update_check: bool,
    /// `border` is set by `m.set`.
    pub border: bool,
    /// The workspace an `m.rule` sends each app to, by lower-cased bundle ID.
    pub apps: BTreeMap<String, String>,
}

/// The state of the two files after a load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// The values in effect.
    pub values: Values,
    /// What `init.lua` locks.
    pub locks: Locks,
    /// Why `settings.json` could not be read; the window then offers a reset and
    /// changes nothing else.
    pub file_error: Option<String>,
}

/// One thing the user changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The gaps, in points.
    Gaps(u32),
    /// The layout of new workspaces.
    DefaultLayout(LayoutKind),
    /// The release-check policy.
    UpdateCheck(UpdateCheck),
    /// The focus border, or none.
    Border(Option<BorderStyle>),
    /// Whether app assignments apply.
    AssignmentsEnabled(bool),
    /// Send an app to a workspace, now and from now on.
    Assign {
        /// The bundle ID.
        app: String,
        /// The workspace name.
        workspace: String,
    },
    /// Forget an app's workspace.
    Unassign {
        /// The bundle ID.
        app: String,
    },
}

/// Everything the window shows when it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// The two files.
    pub snapshot: Snapshot,
    /// The key list of the Keys page.
    pub keys: Vec<KeyRow>,
    /// Where the keys were read from, shown under the list.
    pub keys_note: String,
    /// The version, shown in the sidebar and on the Updates page.
    pub version: String,
    /// Whether micwm starts at login.
    pub login: bool,
    /// The telemetry choices.
    pub telemetry: Telemetry,
    /// Whether the environment allows telemetry at all.
    pub telemetry_allowed: bool,
}

/// What the window calls. Every call runs on the main thread.
pub struct Actions {
    /// Writes a change to `settings.json`, reloads, and returns the new state; or says
    /// why it could not, in which case nothing changed.
    pub change: Box<dyn Fn(Change) -> Result<Snapshot, String>>,
    /// Replaces a `settings.json` that cannot be read with an empty one.
    pub reset: Box<dyn Fn() -> Result<Snapshot, String>>,
    /// Turns starting at login on or off.
    pub set_login: Box<dyn Fn(bool) -> Result<(), String>>,
    /// Writes the telemetry choices.
    pub set_telemetry: Box<dyn Fn(Telemetry) -> Result<(), String>>,
    /// Opens `init.lua` in the editor.
    pub open_config: Box<dyn Fn()>,
    /// Starts a release check.
    pub check_updates: Box<dyn Fn()>,
}
```

(`show` is added in Task 7. `board`, `drag`, `layout` are created empty here with a module doc line each and filled in Tasks 4 and 5.)

- [ ] **Step 2: Build and commit**

Run: `cargo clippy -p micwm-macos --all-targets -- -D warnings`
Expected: clean.

```bash
git add crates/macos/src/settings crates/macos/src/lib.rs
git commit -m "Describe what the settings window shows and reports"
```

---

### Task 4: The board and its geometry

**Files:**
- Create: `crates/macos/src/settings/board.rs`, `crates/macos/src/settings/layout.rs` (tests inside each, in a `#[cfg(test)] mod tests`)

- [ ] **Step 1: Write the failing tests**

At the end of `board.rs`:

```rust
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
        let board = Board::new(&map(&[]), &map(&[]), &[]);
        assert_eq!(names(&board), ["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
        assert!(board.tray.is_empty());
    }

    #[test]
    fn named_workspaces_follow_in_order_and_once() {
        let assigned = map(&[("a.one", "web"), ("a.two", "3"), ("a.three", "mail")]);
        let locked = map(&[("a.four", "web"), ("a.five", "chat")]);
        let board = Board::new(&assigned, &locked, &[]);
        assert_eq!(names(&board)[9..], ["chat", "mail", "web"]);
    }

    #[test]
    fn a_locked_app_sits_where_its_rule_says_and_wins_over_an_assignment() {
        let assigned = map(&[("a.one", "2"), ("a.two", "2")]);
        let locked = map(&[("a.one", "5")]);
        let board = Board::new(&assigned, &locked, &[]);
        assert_eq!(
            board.columns[1].apps,
            vec![Seat { app: "a.two".to_owned(), locked: false }]
        );
        assert_eq!(
            board.columns[4].apps,
            vec![Seat { app: "a.one".to_owned(), locked: true }]
        );
    }

    #[test]
    fn the_tray_holds_running_apps_without_a_seat_once_and_in_order() {
        let assigned = map(&[("a.one", "2")]);
        let running = ["a.two".to_owned(), "A.One".to_owned(), "a.two".to_owned()];
        let board = Board::new(&assigned, &map(&[]), &running);
        assert_eq!(board.tray, vec!["a.two".to_owned()]);
    }

    #[test]
    fn an_app_is_found_with_its_origin() {
        let board = Board::new(&map(&[("a.one", "2")]), &map(&[("a.l", "3")]), &["a.t".to_owned()]);
        assert_eq!(board.origin("a.one"), Some((Origin::Workspace("2".to_owned()), false)));
        assert_eq!(board.origin("a.l"), Some((Origin::Workspace("3".to_owned()), true)));
        assert_eq!(board.origin("a.t"), Some((Origin::Tray, false)));
        assert_eq!(board.origin("a.none"), None);
    }
}
```

At the end of `layout.rs`:

```rust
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
            Hit::Seat { app: "a.two".to_owned() }
        );
        let corner = (card(0, 0.0).x + card(0, 0.0).w - 3.0, card(0, 0.0).y + CARD_H - 3.0);
        assert_eq!(hit(corner, &board, 0.0), Hit::Card { workspace: "1".to_owned() });
    }

    #[test]
    fn the_tray_has_its_apps_and_then_the_add_button() {
        let board = board();
        assert_eq!(
            hit(center(tray_icon(0)), &board, 0.0),
            Hit::Seat { app: "a.run".to_owned() }
        );
        assert_eq!(hit(center(tray_icon(1)), &board, 0.0), Hit::Add);
        assert_eq!(hit(center(tray_icon(2)), &board, 0.0), Hit::Nothing);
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
            Hit::Seat { app: "a.web".to_owned() }
        );
        // The first row is scrolled out: a point where it was now hits the second row.
        let was_first = center(card(0, 0.0));
        assert_eq!(
            hit(was_first, &board, max_scroll(10)),
            Hit::Card { workspace: "4".to_owned() }
        );
        // Below the grid, cards do not take hits.
        assert_eq!(hit((CONTENT_X + 5.0, GRID_TOP + GRID_H + 2.0), &board, 0.0), Hit::Nothing);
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
        assert_eq!(target(center(card(4, 0.0)), &board, 0.0), Some("5".to_owned()));
        assert_eq!(target(center(tray_icon(0)), &board, 0.0), None);
    }
}
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm-macos settings::`
Expected: does not compile.

- [ ] **Step 3: Implement `board.rs`**

```rust
//! Which app sits on which workspace, and which wait in the tray.

use std::collections::{BTreeMap, BTreeSet};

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
    /// Its apps: locked ones first, then assigned ones, each group by bundle ID.
    pub apps: Vec<Seat>,
}

/// The cards in order, and the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// `1` to `9`, then every other workspace an app is on, by name.
    pub columns: Vec<Column>,
    /// Running apps without a seat, in the order given, each once.
    pub tray: Vec<String>,
}

impl Board {
    /// The board for the assignments of `settings.json`, the workspaces `init.lua`
    /// rules name, and the running apps. A locked app is shown only where its rule
    /// says. Bundle IDs in `running` are compared without case.
    #[must_use]
    pub fn new(
        assigned: &BTreeMap<String, String>,
        locked: &BTreeMap<String, String>,
        running: &[String],
    ) -> Self {
        let mut extra = BTreeSet::new();
        for workspace in assigned.values().chain(locked.values()) {
            if !NUMBERED.contains(&workspace.as_str()) {
                extra.insert(workspace.clone());
            }
        }
        let mut columns = Vec::new();
        for name in NUMBERED {
            columns.push(column(name, assigned, locked));
        }
        for name in &extra {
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

fn column(
    name: &str,
    assigned: &BTreeMap<String, String>,
    locked: &BTreeMap<String, String>,
) -> Column {
    let mut apps = Vec::new();
    for (app, workspace) in locked {
        if workspace == name {
            apps.push(Seat {
                app: app.clone(),
                locked: true,
            });
        }
    }
    for (app, workspace) in assigned {
        if workspace == name && !locked.contains_key(app) {
            apps.push(Seat {
                app: app.clone(),
                locked: false,
            });
        }
    }
    Column {
        name: name.to_owned(),
        apps,
    }
}
```

- [ ] **Step 4: Implement `layout.rs`**

```rust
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
    point.0 >= rect.x
        && point.0 < rect.x + rect.w
        && point.1 >= rect.y
        && point.1 < rect.y + rect.h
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
```

- [ ] **Step 5: Run to see them pass, then commit**

Run: `cargo test -p micwm-macos settings::`
Expected: PASS. If a geometry assertion is off by the icon inset (the corner point of a card landing on an icon), move the test point, not the constants.

```bash
git add crates/macos/src/settings
git commit -m "Lay out the workspace board and hit-test it"
```

---

### Task 5: The drag and selection state machine

**Files:**
- Create: `crates/macos/src/settings/drag.rs` (tests inside)

- [ ] **Step 1: Write the failing tests**

At the end of `drag.rs`:

```rust
#[cfg(test)]
mod tests {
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
        assert!(matches!(near, Drag::Pressed { .. }));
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
        let Drag::Dragging { pointer, target, .. } = drag else {
            panic!("not dragging: {drag:?}");
        };
        assert_eq!((pointer, target), ((90.0, 40.0), None));
    }

    #[test]
    fn a_release_on_a_card_assigns() {
        assert_eq!(dragging(Origin::Tray, Some("3")).release(), (Drag::Idle, assign("3")));
        assert_eq!(dragging(from("2"), Some("3")).release(), (Drag::Idle, assign("3")));
    }

    #[test]
    fn a_release_on_its_own_card_changes_nothing() {
        assert_eq!(dragging(from("2"), Some("2")).release(), (Drag::Idle, Outcome::Nothing));
    }

    #[test]
    fn a_release_outside_unassigns_from_a_card_and_not_from_the_tray() {
        assert_eq!(dragging(from("2"), None).release(), (Drag::Idle, UNASSIGN()));
        assert_eq!(dragging(Origin::Tray, None).release(), (Drag::Idle, Outcome::Nothing));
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
        assert_eq!(selected().key(Key::Digit(2)), (Drag::Idle, Outcome::Nothing));
        assert_eq!(selected().key(Key::Delete), (Drag::Idle, UNASSIGN()));
        assert_eq!(selected().key(Key::Escape), (Drag::Idle, Outcome::Nothing));
        assert_eq!(Drag::Idle.key(Key::Digit(5)), (Drag::Idle, Outcome::Nothing));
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

    #[test]
    fn what_is_drawn_follows_the_state() {
        assert_eq!(Drag::Idle.lifted(), None);
        assert_eq!(dragging(from("2"), None).lifted(), Some("a.one"));
        assert_eq!(pressed(from("2")).release().0.selected(), Some("a.one"));
        assert_eq!(dragging(from("2"), Some("3")).target(), Some("3"));
    }
}
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm-macos settings::drag`
Expected: does not compile.

- [ ] **Step 3: Implement**

```rust
//! Dragging an app's icon between workspaces, and selecting one for the keyboard.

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

    /// The mouse went up.
    #[must_use]
    pub fn release(self) -> (Self, Outcome) {
        match self {
            Self::Pressed { app, from, .. } => (Self::Selected { app, from }, Outcome::Nothing),
            Self::Dragging {
                app, from, target, ..
            } => (Self::Idle, settle(app, &from, target)),
            Self::Idle => (Self::Idle, Outcome::Nothing),
            Self::Selected { app, from } => (Self::Selected { app, from }, Outcome::Nothing),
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
```

Note for the test `keys_act_on_the_selection_only`: a digit in the tray's selection assigns; Delete there does nothing, by `settle`. The catch-all arm in `key` is a tuple pattern that names every variant, as the repo's style asks; if the compiler reports it unreachable for the two `Selected` cases above it, keep the order as written (specific arms first).

- [ ] **Step 4: Run to see them pass, then commit**

Run: `cargo test -p micwm-macos settings::drag`
Expected: PASS.

```bash
git add crates/macos/src/settings/drag.rs
git commit -m "Model dragging and selecting an app on the board"
```

---

### Task 6: Pointer positions, app icons and app lookup (FFI)

**Files:**
- Modify: `crates/macos/src/ffi/onboarding/canvas.rs`, `crates/macos/src/ffi/onboarding/paint.rs`, `crates/macos/src/ffi/onboarding/mod.rs`, `crates/macos/src/ffi/mod.rs`, `crates/macos/Cargo.toml`
- Create: `crates/macos/src/ffi/settings.rs`

Contracts (names and signatures are fixed; later tasks use them):

**`Canvas`** (pattern: the existing `on_click` / `mouseDown:` / `mouseUp:` in the same file):

```rust
/// A pointer event on a canvas, in the canvas's coordinates (top left origin).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    Down((f64, f64)),
    Dragged((f64, f64)),
    Up((f64, f64)),
    /// A scroll by this many points down.
    Scrolled(f64),
}

impl Canvas {
    /// Makes the canvas report pointer events. A canvas with a pointer handler does
    /// not move the window when dragged, and takes precedence over `on_click`.
    pub fn on_pointer(&self, pointer: impl Fn(Pointer) + 'static);
}
```

- Implement `mouseDown:`, `mouseDragged:`, `mouseUp:` and `scrollWheel:` (use `event.scrollingDeltaY()`; a positive delta scrolls content down, so report its negative) so that with a pointer handler set they call it and do not call `super`; without one, behaviour is exactly as today. `mouseDownCanMoveWindow` returns `false` when a pointer handler is set.
- Positions come from `self.convertPoint_fromView(event.locationInWindow(), None)`, as `mouse_up` does today.

**`Painter`**:

```rust
    /// Draws the icon of the app at `bundle_path` in `rect`, or a rounded grey square
    /// with `fallback`'s first letter when the path is `None` or has no icon.
    pub fn app_icon(&self, bundle_path: Option<&Path>, rect: Box2, fallback: &str);

    /// Strokes a rounded rectangle with a dashed line inside its edge.
    pub fn dashed(&self, rect: Box2, radius: f64, role: Role, width: f64);
```

- `app_icon` uses `NSWorkspace::sharedWorkspace().iconForFile(...)` and draws with `drawInRect:fromRect:operation:fraction:` honouring the painter's alpha; the canvas is flipped, so pass `respectFlipped: true` (the `drawInRect:fromRect:operation:fraction:respectFlipped:hints:` variant). Cache nothing: AppKit caches icons.
- `dashed` follows `stroke` in the same file with `setLineDash:count:phase:` of `[4.0, 3.0]`.

**`crates/macos/src/ffi/settings.rs`** (new, `pub(crate)`):

```rust
/// An app as the board shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppFace {
    /// The lower-cased bundle ID.
    pub id: String,
    /// The localized name, or the last part of the bundle ID when it is not installed.
    pub name: String,
    /// The app bundle, for its icon.
    pub path: Option<PathBuf>,
}

/// The regular apps running now (those with a Dock icon), micwm itself excluded, in
/// launch order.
pub fn running_apps(mtm: MainThreadMarker) -> Vec<AppFace>;

/// The face of an installed app by bundle ID; a face without a path when it is not
/// installed.
pub fn app_face(mtm: MainThreadMarker, bundle_id: &str) -> AppFace;

/// The face of the app bundle at `path`, when it is one with a bundle ID.
pub fn app_at(path: &Path) -> Option<AppFace>;

/// Shows the file panel on `/Applications`, limited to app bundles, and calls `picked`
/// with the chosen app. Does not block: it is a sheet on `window`.
pub fn pick_app(window: &NSWindow, picked: impl Fn(AppFace) + 'static);
```

- `running_apps`: `NSWorkspace::runningApplications()`, keep `activationPolicy() == Regular`, skip `NSRunningApplication::currentApplication()`'s pid; `bundleIdentifier`, `localizedName`, `bundleURL`.
- `app_face`: `NSWorkspace::URLForApplicationWithBundleIdentifier`, then `app_at`; name fallback: the text after the last `.` of the bundle ID.
- `app_at`: `NSBundle::bundleWithURL` → `bundleIdentifier`; name from `NSFileManager::displayNameAtPath` without a trailing `.app`.
- `pick_app`: `NSOpenPanel`, `setDirectoryURL(/Applications)`, `setAllowedContentTypes([UTType.applicationBundle])` (or `setAllowedFileTypes(["app"])` if the `UniformTypeIdentifiers` crate is not a dependency: do not add a dependency), `beginSheetModalForWindow:completionHandler:` with a `block2::RcBlock`.
- Add the needed `objc2-app-kit` features to `crates/macos/Cargo.toml` (`NSOpenPanel`, `NSSavePanel`, `NSPanel`, and whatever the compiler names) and `objc2-foundation` features (`NSBundle`, `NSFileManager`). Features of crates that are already dependencies are not new dependencies.

Tests: the pure helper for the name fallback (`"com.spotify.client"` → `"client"`, `"Notes"` → `"Notes"`, `""` → `""`) gets a unit test. The AppKit calls are exercised by Task 7's example.

- [ ] **Step 1:** Write the name-fallback test, see it fail.
- [ ] **Step 2:** Implement the three parts.
- [ ] **Step 3:** `cargo test -p micwm-macos`, `cargo clippy --all-targets --all-features -- -D warnings`. The existing onboarding and shortcuts examples must still build and the onboarding snapshot must be unchanged: `cargo run -p micwm-macos --example onboarding -- --snapshot <scratch dir>` and compare a file's size and look with one from before the change.
- [ ] **Step 4:** Commit: `git commit -m "Report pointer positions and draw app icons"`.

---

### Task 7: The window shell and the preview example

**Files:**
- Create: `crates/macos/src/settings/window.rs`, `crates/macos/src/settings/controls.rs`, `crates/macos/src/settings/pages/mod.rs`, `crates/macos/examples/settings.rs`
- Modify: `crates/macos/src/settings/mod.rs`

Pattern to copy: `crates/macos/src/onboarding/window.rs` (the `OPEN` thread-local, `show`, `CloseWatch`, `bring_forward`, `soon`) and `crates/macos/src/onboarding/window/snapshot.rs` with `crates/macos/examples/onboarding.rs` (rendering to PNG without showing).

Public API added to `settings/mod.rs`:

```rust
/// The pages of the window, in sidebar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page { General, Workspaces, Keys, Updates }

/// Opens the window on `page`, or brings the open one to the front.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn show(content: Content, actions: Actions) -> Result<(), Error>;

/// Renders every page to `<dir>/<page>-<light|dark>.png` without showing the window,
/// plus `workspaces-dragging-*.png` (an icon lifted over card 3), `workspaces-off-*.png`
/// (assignments disabled), `general-locked-*.png` (all four settings locked) and
/// `general-error-*.png` (a file error with the reset button).
pub fn snapshot(content: Content, dir: &Path) -> io::Result<()>;
```

Behaviour of the shell:

- Window: `native::new_window(mtm, (layout::WIDTH, layout::HEIGHT))`, root canvas filled with `Role::Paper`.
- Sidebar: `rect(0, 0, layout::SIDEBAR, layout::HEIGHT)`, draws `Scene` art full height (use the meadow scene the setup window's first step uses; inside `p.daylight`), then one raised button per page starting at y = 52, 32 points tall, 4 points apart, 10 points from the sidebar's sides; the current page's button is `Role::Raised` with a `Role::Ledge` strip of `style::LEDGE` under it, the others have no fill; labels `General`, `Workspaces`, `Keys`, `Updates` in `style::BUTTON_FONT`; the version at the bottom left in `style::BODY`, `Role::Secondary`. A click on a button switches the page (hide/show page canvases, no cross-fade).
- Page area: `rect(layout::SIDEBAR, 0, WIDTH - SIDEBAR, HEIGHT)`. Each page draws its title with `pages::draw::title`'s runs, left-aligned at `layout::CONTENT_X`, `layout::TITLE_TOP` (add a left-aligned variant beside the centred one in `onboarding/pages/draw.rs` if needed), with the last word emphasised: "Make it *yours*" (General), "Apps that know their *place*" (Workspaces), "Every key, one *list*" (Keys), "Stay *current*" (Updates).
- State, in one `Rc<State>` as the setup window does: `snapshot: RefCell<Snapshot>`, `page: Cell<Page>`, `error: RefCell<Option<String>>`, `login: Cell<bool>`, `telemetry: Cell<Telemetry>`, plus what Tasks 8 and 9 add.
- `apply(change)`: calls `actions.change`; `Ok(snapshot)` replaces the state's snapshot and clears `error`; `Err(message)` sets `error` and leaves the snapshot, so every control shows its previous value again. Then redraw everything.
- Banner: when `error` or `snapshot.file_error` is set, a red-outlined card 44 points tall at the bottom of the page area (`CONTENT_X`, `HEIGHT - 58`, `CONTENT_W`) with the first line of the message ellipsized (`pages::draw::ellipsize`); for `file_error` it has a "Reset settings" button at its right that calls `actions.reset` and applies the result like `apply`. While `file_error` is set, controls are drawn dimmed and do not react.
- Pages in this task are placeholders that draw only their title; Tasks 8 to 10 replace them.

`controls.rs` (drawn canvases with `on_click` / `on_pointer`, pattern: `onboarding/pages/button.rs`):

```rust
/// A switch, 34 x 20, that shows `on()` and calls `flip` on a click unless `locked()`.
pub fn toggle(mtm, frame: Box2, state: impl Fn() -> Switch + 'static, flip: impl Fn() + 'static) -> Retained<Canvas>;
/// What a control shows.
pub struct Switch { pub on: bool, pub enabled: bool }

/// A slider over `range`, 160 x 20: the value while dragging is passed to `preview`,
/// and to `commit` on mouse up.
pub fn slider(mtm, frame: Box2, range: RangeInclusive<u32>, face: impl Fn() -> (u32, bool) + 'static, on: SliderHandlers) -> Retained<Canvas>;
pub struct SliderHandlers { pub preview: Box<dyn Fn(u32)>, pub commit: Box<dyn Fn(u32)> }

/// A choice between labels, drawn as joined segments; calls `pick(index)`.
pub fn segments(mtm, frame: Box2, labels: &'static [&'static str], face: impl Fn() -> (usize, bool) + 'static, pick: impl Fn(usize) + 'static) -> Retained<Canvas>;
```

The pure parts get tests in `controls.rs`: `slider_value(x: f64, width: f64, range) -> u32` (clamps at both ends, rounds to the nearest whole value; test 0, width, beyond both, the middle) and `segment_at(x, width, count) -> usize`.

Example `crates/macos/examples/settings.rs`: sample `Content` (gaps 8, border on, assignments enabled with 5 apps over workspaces 1, 2, 4, 9 and `web`, one locked app, `update_check` locked), actions that update an in-memory `Snapshot` and print the change; `-- --snapshot <dir>` calls `settings::snapshot`.

- [ ] **Step 1:** Tests for `slider_value` and `segment_at`, see them fail.
- [ ] **Step 2:** Implement the shell, the controls and the example.
- [ ] **Step 3:** `cargo run -p micwm-macos --example settings -- --snapshot <scratch dir>`, then open the PNGs with the Read tool and check: sidebar art and four buttons, current page raised, title with the serif italic accent word, version at the bottom, light and dark both legible. Fix what is off.
- [ ] **Step 4:** `cargo test -p micwm-macos`, clippy, commit: `git commit -m "Open a settings window with a sidebar and four pages"`.

---

### Task 8: The General page

**Files:**
- Create: `crates/macos/src/settings/pages/general.rs`

One card (`pages::draw::card`) from `CONTENT_X`, y = 84, width `CONTENT_W`, with rows 38 points tall separated by `Role::Separator` lines; label at the left in `style::BODY`, control at the right:

| Row | Control | Change |
|---|---|---|
| Gaps | slider 0..=48, value shown as `"{n} pt"` left of it | `Change::Gaps` on commit |
| Default layout | segments `bsp`, `niri` | `Change::DefaultLayout` |
| Focus border | toggle | `Change::Border(Some(BorderStyle::default()))` / `Change::Border(None)` |
| Border width | slider 1..=20, shown only when the border is on | `Change::Border(Some(style with width))` |
| Border radius | slider 0..=40, shown only when the border is on | same with radius |
| Border colour | swatches (20-point circles): accent (`Role::Accent`), tomato, amber, leaf, mint (the palette's `Role::Tomato`, `Amber`, `Leaf`, `Mint` hex values as `BorderColor::Rgb`); a sixth when the current colour is none of them; the current one has a `Role::Label` ring | same with colour |

A second card below with: Start at login (toggle → `actions.set_login`; on `Err` set the banner and keep the old state) and the two telemetry choices (toggles → `actions.set_telemetry`), disabled when `!content.telemetry_allowed`.

Locked rows (`snapshot.locks`): label and control at `Role::Tertiary`, the note "set in init.lua" in `style::BODY` italic-free `Role::Tertiary` between them, no reaction. A locked border locks all four border rows.

A gaps value above 48 draws the knob at the end and the number as it is.

Pure helpers with tests in the file: `swatches(current: Option<BorderColor>) -> Vec<BorderColor>` (five presets, plus the custom one last when it is not a preset) and `rows(border_on: bool) -> Vec<Row>` (which rows exist, so layout and hit areas agree).

- [ ] **Step 1:** Tests for `swatches` and `rows`, see them fail.
- [ ] **Step 2:** Implement the page.
- [ ] **Step 3:** Render snapshots; check `general-*.png`, `general-locked-*.png`, `general-error-*.png` by eye: rows aligned, sliders at the right positions for the sample values, locked rows dimmed with the note, banner with the reset button.
- [ ] **Step 4:** Tests, clippy, commit: `git commit -m "Draw the General page of the settings window"`.

---

### Task 9: The Workspaces page

**Files:**
- Create: `crates/macos/src/settings/pages/workspaces.rs`
- Modify: `crates/macos/src/settings/window.rs` (state: `drag: RefCell<Drag>`, `scroll: Cell<f64>`, `running: RefCell<Vec<AppFace>>`, `faces: RefCell<BTreeMap<String, AppFace>>`)

One canvas over the page area with `on_pointer` and the window's key handler; everything is drawn by this canvas from `Board::new(&values.assignments, &locks.apps, &running ids)` and the geometry of `layout`.

Drawing:

- Subtitle under the title: "Drag an app onto a workspace. Its windows always open there." and, at its right end, a toggle for `Change::AssignmentsEnabled`.
- Grid, clipped to `layout::grid()` (`p.clipped`): each `card(index, scroll)` with `pages::draw::card`; the workspace name at its top right in a monospaced `style` font, `Role::Tertiary`; `shown(n)` icons at `card_icon(card, slot)` via `p.app_icon`; when it counts the rest, `+n` in the last slot. A locked seat has a small lock (a 9-point `Role::Label` rounded square with a `Role::OnLabel` keyhole dot) at the icon's bottom right. The selected app's icon has a 2-point `Role::Accent` ring. The drop target card gets `p.dashed(card, style::CARD_RADIUS, Role::Accent, 2.0)` and an accent fill at 8% alpha.
- Tray: `pages::draw::card(layout::tray())`, the label "Running" in `Role::Tertiary`, icons at `tray_icon(slot)`, then the add button (a `Role::Quaternary` rounded square with a `+`) at `tray_icon(tray.len())`.
- The lifted icon is not drawn in its seat; it is drawn last, unclipped, centred on the pointer at 90% alpha with `pages::draw::drop_shadow`.
- With assignments disabled: grid and tray at 40% alpha (`p.set_alpha`), and pointer events other than the toggle are ignored.

Events (the canvas maps them onto `Drag`, then redraws):

- `Pointer::Down(at)`: `Hit::Add` → `ffi::settings::pick_app`, whose callback remembers the face and adds it to `running` so it appears in the tray; otherwise `drag.press(icon, at)` with `icon` from `Hit::Seat` and `board.origin(app)`.
- `Pointer::Dragged(at)`: `drag.moved(at, layout::target(at, &board, scroll))`.
- `Pointer::Up(_)`: `drag.release()`; `Outcome::Assign` → `window.apply(Change::Assign { .. })`, `Outcome::Unassign` → `window.apply(Change::Unassign { .. })`.
- `Pointer::Scrolled(dy)`: `scroll = (scroll + dy).clamp(0.0, layout::max_scroll(board.columns.len()))`.
- Keys (macOS key codes): 18, 19, 20, 21, 23, 22, 26, 28, 25 are `1` to `9` in that order; 51 and 117 are Delete; 53 is Escape. A pure `fn key_of(code: u16) -> Option<Key>` with a test for all eleven codes and one unknown code. Keys are handled only on the Workspaces page.
- Faces: `ffi::settings::running_apps` once when the window opens and each time it becomes key; `ffi::settings::app_face` for assigned and locked apps that are not running, cached in `faces`.

- [ ] **Step 1:** Test for `key_of`, see it fail.
- [ ] **Step 2:** Implement the page and its events.
- [ ] **Step 3:** Render snapshots; check `workspaces-*.png` (cards 1 to 9 visible, icons and names in place, locked seat with its lock), `workspaces-dragging-*.png` (dashed target, lifted icon with shadow, no icon left in the seat), `workspaces-off-*.png` (dimmed).
- [ ] **Step 4:** Run the example without `--snapshot` and try by hand: drag from tray to a card, card to card, card to outside, click then a digit, click then Delete, Escape during a drag, scroll with ten or more workspaces, the add button. The example prints each change. Report what you tried and saw.
- [ ] **Step 5:** Tests, clippy, commit: `git commit -m "Assign apps to workspaces by dragging their icons"`.

---

### Task 10: The Keys and Updates pages

**Files:**
- Create: `crates/macos/src/settings/pages/keys.rs`, `crates/macos/src/settings/pages/updates.rs`

- **Keys:** the list the setup window's keys step draws (`crates/macos/src/onboarding/pages/keys.rs`: `keys_column`, `keycap`, the scroll view), at `CONTENT_X`, y = 84, width `CONTENT_W`, height 300; `content.keys_note` under it in `Role::Tertiary`; a bordered button "Open init.lua" at the bottom right that calls `actions.open_config`. Reuse the existing drawing functions; if one is private to the onboarding page and needs a different width, give it a width parameter rather than copying it.
- **Updates:** a card with "micwm {version}" and, at its right, a bordered button "Check now" → `actions.check_updates`; a second row "Check for updates" with segments `daily`, `manual` → `Change::UpdateCheck`, locked like the General rows.

- [ ] **Step 1:** Implement both pages.
- [ ] **Step 2:** Render snapshots and check `keys-*.png` and `updates-*.png` by eye.
- [ ] **Step 3:** Tests, clippy, commit: `git commit -m "Show the keys and the update settings in the window"`.

---

### Task 11: Build the content and carry out changes

**Files:**
- Create: `crates/micwm/src/settings/mod.rs`
- Modify: `crates/micwm/src/lib.rs` (`mod settings;`), `crates/micwm/src/wiring/mod.rs`

- [ ] **Step 1: Write the failing tests**

In `crates/micwm/src/settings/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use micwm_core::{BorderStyle, Command, LayoutKind};
    use micwm_macos::settings::Change;

    use super::*;
    use crate::queue::DaemonInput;
    use crate::testing::TempDir;

    fn files(dir: &TempDir) -> Files {
        Files {
            init_lua: dir.path().join("init.lua"),
            settings: dir.path().join("settings.json"),
        }
    }

    #[test]
    fn a_snapshot_has_the_values_in_effect_and_what_init_lua_locks() {
        let dir = TempDir::new();
        let files = files(&dir);
        fs::write(
            &files.settings,
            r#"{ "version": 1, "gaps": 20,
                 "app_workspaces": { "enabled": true, "apps": { "a.one": "2" } } }"#,
        )
        .unwrap();
        fs::write(
            &files.init_lua,
            "local m = require('micwm')\n\
             m.set { default_layout = 'niri' }\n\
             m.rule { app = 'A.Two', workspace = 'web' }\n\
             m.rule { app = 'a.three', float = true }\n",
        )
        .unwrap();
        let snapshot = snapshot(&files);
        assert_eq!(snapshot.file_error, None);
        assert_eq!(snapshot.values.gaps, 20);
        assert_eq!(snapshot.values.default_layout, LayoutKind::Niri);
        assert!(snapshot.values.assignments_enabled);
        assert_eq!(snapshot.values.assignments["a.one"], "2");
        assert!(snapshot.locks.default_layout);
        assert!(!snapshot.locks.gaps);
        assert_eq!(snapshot.locks.apps.len(), 1);
        assert_eq!(snapshot.locks.apps["a.two"], "web");
    }

    #[test]
    fn a_broken_settings_file_is_reported_with_the_defaults() {
        let dir = TempDir::new();
        let files = files(&dir);
        fs::write(&files.settings, "{").unwrap();
        let snapshot = snapshot(&files);
        assert!(snapshot.file_error.unwrap().contains("settings.json"));
        assert_eq!(snapshot.values.gaps, 8);
    }

    #[test]
    fn a_change_is_written_and_the_daemon_is_told_to_reload() {
        let dir = TempDir::new();
        let files = files(&dir);
        let (sender, inputs) = crate::queue::queue();
        let snapshot = change(&files, &sender, Change::Gaps(12)).unwrap();
        assert_eq!(snapshot.values.gaps, 12);
        let file = micwm_config::SettingsFile::load(&files.settings).unwrap();
        assert_eq!(file.gaps, Some(12));
        let DaemonInput::Request { request, .. } = inputs.try_recv().unwrap() else {
            panic!("not a request");
        };
        assert_eq!(request, micwm_ipc::Request::Reload);
    }

    #[test]
    fn assigning_writes_the_app_reloads_and_then_moves_its_windows() {
        let dir = TempDir::new();
        let files = files(&dir);
        let (sender, inputs) = crate::queue::queue();
        let assign = Change::Assign {
            app: "Com.Example.App".to_owned(),
            workspace: "3".to_owned(),
        };
        let snapshot = change(&files, &sender, assign).unwrap();
        assert_eq!(snapshot.values.assignments["com.example.app"], "3");
        let mut seen = Vec::new();
        while let Ok(input) = inputs.try_recv() {
            seen.push(input);
        }
        assert!(matches!(seen[0], DaemonInput::Request { .. }));
        let DaemonInput::Command(command) = &seen[1] else {
            panic!("not a command");
        };
        let moved = Command::MoveApp {
            app: "com.example.app".to_owned(),
            workspace: "3".to_owned(),
        };
        assert_eq!(command, &moved);
        assert_eq!(seen.len(), 2);
    }

    #[test]
    fn unassigning_removes_the_app_and_moves_nothing() {
        let dir = TempDir::new();
        let files = files(&dir);
        let (sender, inputs) = crate::queue::queue();
        let assign = Change::Assign {
            app: "a.one".to_owned(),
            workspace: "3".to_owned(),
        };
        change(&files, &sender, assign).unwrap();
        while inputs.try_recv().is_ok() {}
        let unassign = Change::Unassign {
            app: "a.one".to_owned(),
        };
        let snapshot = change(&files, &sender, unassign).unwrap();
        assert!(snapshot.values.assignments.is_empty());
        assert!(matches!(inputs.try_recv().unwrap(), DaemonInput::Request { .. }));
        assert!(inputs.try_recv().is_err());
    }

    #[test]
    fn a_change_that_cannot_be_written_changes_nothing_and_says_why() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new();
        let files = files(&dir);
        // A directory that can be read and not written: the file is missing, which
        // reads as an empty one, and the save fails.
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let (sender, inputs) = crate::queue::queue();
        let result = change(&files, &sender, Change::Gaps(12));
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let Err(error) = result else {
            // Root writes anywhere; there is nothing to check then.
            return;
        };
        assert!(error.contains("cannot write the file"), "{error}");
        assert!(inputs.try_recv().is_err());
        assert!(!files.settings.exists());
    }

    #[test]
    fn a_change_is_refused_while_the_file_cannot_be_read_and_reset_replaces_it() {
        let dir = TempDir::new();
        let files = files(&dir);
        fs::write(&files.settings, "{").unwrap();
        let (sender, inputs) = crate::queue::queue();
        let error = change(&files, &sender, Change::Gaps(12)).unwrap_err();
        assert!(error.contains("settings.json"), "{error}");
        assert_eq!(fs::read_to_string(&files.settings).unwrap(), "{");
        assert!(inputs.try_recv().is_err());

        let snapshot = reset(&files, &sender).unwrap();
        assert_eq!(snapshot.file_error, None);
        assert_eq!(
            fs::read_to_string(&files.settings).unwrap(),
            "{\n  \"version\": 1\n}\n"
        );
        assert!(matches!(inputs.try_recv().unwrap(), DaemonInput::Request { .. }));
    }

    #[test]
    fn turning_the_border_on_and_off_round_trips() {
        let dir = TempDir::new();
        let files = files(&dir);
        let (sender, _inputs) = crate::queue::queue();
        let on = change(&files, &sender, Change::Border(Some(BorderStyle::default()))).unwrap();
        assert_eq!(on.values.border, Some(BorderStyle::default()));
        let off = change(&files, &sender, Change::Border(None)).unwrap();
        assert_eq!(off.values.border, None);
        let _ = mpsc::channel::<()>();
    }
}
```

(Use the queue constructor the crate's other tests use to get a `DaemonSender` and its receiver; `crate::queue::queue()` stands for it. Drop the stray `mpsc` line and import if clippy flags them.)

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm settings::`
Expected: does not compile.

- [ ] **Step 3: Implement**

```rust
//! The settings window's content and what its changes do: write `settings.json`,
//! reload, and move an app's windows.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc;

use micwm_config::{Loaded, SettingKey, SettingsFile};
use micwm_core::Command;
use micwm_ipc::Request;
use micwm_macos::settings::{Change, Locks, Snapshot, Values};

use crate::queue::{DaemonInput, DaemonSender};

/// The two files the window reads and the one it writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    /// `init.lua`.
    pub init_lua: PathBuf,
    /// `settings.json`.
    pub settings: PathBuf,
}

/// The values in effect and what `init.lua` locks. A `settings.json` that cannot be
/// read is reported in `file_error`, with the values `init.lua` alone gives; when
/// `init.lua` cannot be read either, the built-in defaults.
#[must_use]
pub fn snapshot(files: &Files) -> Snapshot {
    match micwm_config::load_pair(&files.init_lua, &files.settings) {
        Ok(loaded) => of(&loaded, &read(files).unwrap_or_default(), None),
        Err(error) => {
            let message = error.to_string();
            let config = micwm_config::load(&files.init_lua)
                .unwrap_or_else(|_| micwm_config::default_config());
            let loaded = Loaded {
                config,
                locked: micwm_config::Locked::default(),
            };
            let file_error = match read(files) {
                Ok(_) => None,
                Err(_) => Some(message),
            };
            of(&loaded, &SettingsFile::default(), file_error)
        }
    }
}

/// The file as it is; a missing file is an empty one.
fn read(files: &Files) -> Result<SettingsFile, String> {
    match SettingsFile::load(&files.settings) {
        Ok(file) => Ok(file),
        Err(error) if error.is_not_found() => Ok(SettingsFile::default()),
        Err(error) => Err(error.to_string()),
    }
}

fn of(loaded: &Loaded, file: &SettingsFile, file_error: Option<String>) -> Snapshot {
    let settings = &loaded.config.settings;
    let mut apps = BTreeMap::new();
    for rule in &loaded.config.rules {
        let app = rule.app.to_ascii_lowercase();
        if let Some(workspace) = &rule.workspace
            && loaded.locked.apps.contains(&app)
        {
            // Later rules win, so the last one stays.
            apps.insert(app, workspace.clone());
        }
    }
    Snapshot {
        values: Values {
            gaps: settings.gaps,
            default_layout: settings.default_layout,
            update_check: settings.update_check,
            border: settings.border,
            assignments_enabled: file.app_workspaces.enabled,
            assignments: file.app_workspaces.apps.clone(),
        },
        locks: Locks {
            gaps: loaded.locked.settings.contains(&SettingKey::Gaps),
            default_layout: loaded.locked.settings.contains(&SettingKey::DefaultLayout),
            update_check: loaded.locked.settings.contains(&SettingKey::UpdateCheck),
            border: loaded.locked.settings.contains(&SettingKey::Border),
            apps,
        },
        file_error,
    }
}

/// Writes one change to `settings.json`, asks the daemon to reload, and for an
/// assignment sends the app's windows to the workspace.
///
/// # Errors
///
/// When the file cannot be read (it is then left alone), the change is not valid, or
/// the file cannot be written. Nothing was changed and nothing was sent.
pub fn change(files: &Files, daemon: &DaemonSender, change: Change) -> Result<Snapshot, String> {
    let mut file = read(files)?;
    let mut moved = None;
    match change {
        Change::Gaps(gaps) => file.gaps = Some(gaps),
        Change::DefaultLayout(layout) => file.default_layout = Some(layout),
        Change::UpdateCheck(check) => file.update_check = Some(check),
        Change::Border(border) => file.border = border,
        Change::AssignmentsEnabled(enabled) => file.app_workspaces.enabled = enabled,
        Change::Assign { app, workspace } => {
            file.app_workspaces
                .assign(&app, &workspace)
                .map_err(|error| error.to_string())?;
            moved = Some(Command::MoveApp {
                app: app.to_ascii_lowercase(),
                workspace,
            });
        }
        Change::Unassign { app } => {
            file.app_workspaces.unassign(&app);
        }
    }
    file.save(&files.settings).map_err(|error| error.to_string())?;
    reload(daemon);
    if let Some(command) = moved {
        // After the reload in the queue; a stopped daemon is the only failure.
        let _ = daemon.send(DaemonInput::Command(command));
    }
    Ok(snapshot(files))
}

/// Replaces `settings.json` with an empty one and reloads.
///
/// # Errors
///
/// When the file cannot be written.
pub fn reset(files: &Files, daemon: &DaemonSender) -> Result<Snapshot, String> {
    SettingsFile::default()
        .save(&files.settings)
        .map_err(|error| error.to_string())?;
    reload(daemon);
    Ok(snapshot(files))
}

/// The daemon logs a failed reload and shows it in the menu; no one waits for it.
fn reload(daemon: &DaemonSender) {
    let (reply, _answer) = mpsc::channel();
    let request = Request::Reload;
    let _ = daemon.send(DaemonInput::Request { request, reply });
}
```

Notes for the implementer:

- `change`'s `match` has seven arms; if clippy's cognitive-complexity limit objects, move the `match` into `fn apply(file: &mut SettingsFile, change: Change) -> Result<Option<Command>, String>`.
- In `snapshot`, the `file_error` logic must make `a_broken_settings_file_is_reported_with_the_defaults` pass: when `load_pair` fails because of `settings.json`, `read` fails too and the message is reported; when it fails because of `init.lua`, `file_error` stays `None` (the menu already shows that error) and the window works on the file. Simplify the code if you find a clearer way that passes the tests.

Then `open`, the function the opener closure of Task 2 calls. It builds `micwm_macos::settings::Content` and `Actions` and calls `micwm_macos::settings::show`:

```rust
/// What `open` needs besides the files.
pub struct Opener {
    /// The files.
    pub files: Files,
    /// Where changes are sent.
    pub daemon: DaemonSender,
    /// The menu's context, for the login item, telemetry and opening the config.
    pub menu: Rc<MenuContext>,
}

/// Opens the settings window, or brings it to the front. Main thread only.
pub fn open(opener: &Opener);
```

- `keys` and `keys_note`: as `crate::onboarding::content` builds them (reuse `keys_from`; make it `pub(crate)`).
- `version`: `env!("CARGO_PKG_VERSION")`.
- `login`, `telemetry`, `telemetry_allowed`: from `opener.menu.files()`.
- `Actions::set_login` → `(menu.set_login)(Login::On|Off)`; `set_telemetry` → the same writer the setup window uses (`crate::onboarding::set_telemetry`, made `pub(crate)`, with the state path); `open_config` → `menu.perform(MenuAction::OpenConfig)`; `check_updates` → `menu.perform(MenuAction::Check)`; `change` and `reset` → the functions above.
- A failure of `show` is logged with `log::warn`, like `crate::onboarding::open` does.

In `crates/micwm/src/wiring/mod.rs`, replace the placeholder closure from Task 2. The menu context needs the opener and the opener needs the menu context, so build the `Rc<MenuContext>` first with an opener that reads a `Rc<RefCell<Option<Opener>>>` filled right after; or give `MenuContext::open_settings` a `RefCell` set after construction. Choose the one that keeps `StatusMenu::new`'s signature closest to today's, and say which in the report.

- [ ] **Step 4: Run to see them pass**

Run: `cargo test --workspace`
Expected: PASS.

- [ ] **Step 5: Try it for real**

Follow "Trying a build safely" in `README.md` to run a dry-run daemon, run `micwm settings` (with that daemon's socket), and check: the window opens; a second `micwm settings` brings it forward; the menu item opens it; changing gaps writes `~/.config/micwm/settings.json` (use `MICWM_CONFIG` pointing into a scratch directory so the real config is not touched) and `micwm server status` shows no config error. Report what you ran and saw.

- [ ] **Step 6: Commit**

```bash
git add crates/micwm
git commit -m "Open the settings window from the daemon and apply its changes"
```

---

### Task 12: Documentation

**Files:**
- Modify: `README.md`, `site/docs.html`, `crates/config/default_init.lua`, `docs/superpowers/specs/2026-12-19-settings-panel-design.md`

- [ ] **Step 1:** `README.md`: a `### Settings window` section before `### settings.json`: how to open it (`micwm settings`, the menu, a binding such as `m.bind("alt-comma", "settings")`), the four pages in one sentence each, that changes are written to `settings.json` and applied at once, that a setting given to `m.set` in `init.lua` is shown as "set in init.lua" and cannot be changed in the window, and how to preview it without a daemon (`cargo run -p micwm-macos --example settings`). Add `settings` to the command line examples and the default keys table only if a default binding is added (none is: do not add one). In `### settings.json` change "Edit it by hand or with a script" to say the settings window writes it and it can also be edited by hand.
- [ ] **Step 2:** `site/docs.html`: the same content in the page's existing structure and markup.
- [ ] **Step 3:** `crates/config/default_init.lua`: one commented example line, `-- m.bind("alt-comma", "settings") -- the settings window`, next to the shortcuts binding. `cargo test -p micwm-config` must still pass.
- [ ] **Step 4:** The spec: in "General", replace the colour swatches sentence with "swatches for the color: accent and the palette's tomato, amber, leaf and mint; a color from `settings.json` that is none of these is shown as a sixth swatch"; in "The window", say it is opened by the `settings` command (CLI, menu, or a binding); in "Code", name `crates/micwm/src/settings/mod.rs` and the seam `Desktop::show_settings`.
- [ ] **Step 5:** Commit: `git commit -m "Describe the settings window"`.

---

## Manual check

On a real daemon (not a dry run), with `MICWM_CONFIG` unset:

1. `micwm settings` opens the window; the sidebar switches pages.
2. General: drag the gaps slider; windows re-tile on mouse up. Turn the border on, change width, radius and colour; the ring follows.
3. Workspaces: turn the feature on, drag a running app onto workspace 5; its windows go there now, and a new window of it opens there. Drag it out; its windows stay, and a new one opens on the current workspace.
4. Put `m.set { gaps = 8 }` in `init.lua`, reload, reopen the window: Gaps is dimmed with "set in init.lua".
5. Break `settings.json` by hand: the window shows the error and "Reset settings"; the reset clears it.
