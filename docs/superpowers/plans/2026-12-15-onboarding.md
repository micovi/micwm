# Onboarding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A native five-step first-run window for micwm (spec:
`docs/superpowers/specs/2026-12-15-onboarding-design.md`), opened by `micwm onboarding`,
by the daemon's first start, and by a future "Setup…" menu item.

**Architecture:** Pure content building (key rows, paths, marker, launch plan) lives in
`crates/micwm/src/onboarding/` and is unit tested. The window lives in
`crates/macos/src/onboarding/` and takes a plain `Content` value plus callbacks; all new
`unsafe` code is in `crates/macos/src/ffi/onboarding.rs`. One repeating `NSTimer` drives
both the illustrations and the permission poll.

**Tech Stack:** Rust, `objc2 0.6.5`, `objc2-app-kit 0.3.2`, `objc2-foundation 0.3.2`
(features only, no new crates), `proptest` (already a workspace dependency).

**Rules** (from `docs/superpowers/plans/2026-12-14-micwm-v1.md`): `cargo fmt`, `cargo
clippy --all-targets --all-features -- -D warnings`, functions ≤100 lines, complexity ≤8,
≤5 params, no `unwrap` outside tests, no wildcard `match` arms and no `matches!` (use
`if let` or full matches), `let…else`, small commits with imperative subjects. Do not
touch `crates/macos/src/menu_bar.rs`, `crates/macos/src/ffi/appkit.rs`,
`crates/micwm/src/wiring/desktop.rs`. Never run the daemon or CLI commands against the
user's running daemon.

**Visual reference:** `/private/tmp/claude-501/s/595380273926/scratchpad/mockups/` (PNG
per step, light and dark, plus `NOTES.md` with sizes and colors). Use system semantic
colors (`labelColor`, `secondaryLabelColor`, `separatorColor`, `systemGreenColor`,
`controlBackgroundColor`) instead of the hex values, so the appearance follows the system.

---

## File map

| File | Responsibility |
|---|---|
| `crates/macos/Cargo.toml` | Add AppKit/Foundation features |
| `crates/macos/src/onboarding/mod.rs` | Public API: `Content`, `Actions`, `show` |
| `crates/macos/src/onboarding/content.rs` | Plain data types (`KeyRow`, `KeyPart`, `Checker`, …) |
| `crates/macos/src/onboarding/art.rs` | Pure geometry of the illustrations per animation phase (tested) |
| `crates/macos/src/onboarding/style.rs` | Sizes and fonts from `NOTES.md` |
| `crates/macos/src/onboarding/window.rs` | The window, page switching, footer, the ticker |
| `crates/macos/src/onboarding/pages.rs` | One builder per step |
| `crates/macos/src/ffi/onboarding.rs` | Action target, ticker timer, drawing view, pill button, URL/Finder/pasteboard helpers |
| `crates/macos/src/ffi/mod.rs` | `pub mod onboarding;` |
| `crates/macos/src/lib.rs` | `pub mod onboarding;` |
| `crates/micwm/src/onboarding/mod.rs` | `open()`, `first_run()`, `run_command()`, content assembly |
| `crates/micwm/src/onboarding/keys.rs` | Bindings → key rows, symbols (tested, proptest) |
| `crates/micwm/src/onboarding/files.rs` | Marker, config creation, autostart check, `~` display, `should_show` (tested) |
| `crates/micwm/src/onboarding/launch.rs` | Where the window runs and which app the check is about (tested) |
| `crates/micwm/src/lib.rs` | `pub mod onboarding;` |
| `crates/micwm/src/cli/{args,mod,tests}.rs` | `onboarding` action and seam |
| `crates/micwm/src/wiring/mod.rs` | Seam entry; first-run hook before `report_permission` |
| `README.md` | A short "Setup window" section |

---

### Task 1: Content types in `micwm-macos`

**Files:** Create `crates/macos/src/onboarding/mod.rs`, `crates/macos/src/onboarding/content.rs`; modify `crates/macos/src/lib.rs`.

- [ ] **Step 1: Write `content.rs`**

```rust
//! What the onboarding window shows: plain data, built by the caller.

use std::path::PathBuf;

/// One piece of a key row: a keycap or a word between keycaps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyPart {
    /// Drawn as a keycap, for example `⌥` or `1–9`.
    Cap(String),
    /// Plain secondary text, for example `+` or `then`.
    Text(String),
}

/// A row of the keys step: a label and its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    /// What the keys do, for example `Focus`.
    pub label: String,
    /// The keys, left to right.
    pub parts: Vec<KeyPart>,
}

/// Which app `AXIsProcessTrusted` answers for in this process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checker {
    /// The micwm app bundle at this path.
    App(PathBuf),
    /// Another app, such as the terminal the command runs in, by name or bundle id.
    Host(String),
}

/// Whether the config file exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFile {
    /// It exists.
    Present,
    /// It does not; the step offers to create it.
    Missing,
}

/// Whether the launch agent is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autostart {
    /// The plist exists.
    Installed,
    /// It does not.
    Missing,
}

/// Everything the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// Which app the permission check is about.
    pub checker: Checker,
    /// Up to three workspace names for the menu bar illustration.
    pub workspaces: Vec<String>,
    /// The rows of the keys step.
    pub keys: Vec<KeyRow>,
    /// The line under the keys, for example `Read from ~/.config/micwm/init.lua`.
    pub keys_note: String,
    /// The config file.
    pub config_path: PathBuf,
    /// The config file as shown, with `~` for the home directory.
    pub config_display: String,
    /// Whether it exists.
    pub config: ConfigFile,
    /// Whether micwm starts at login.
    pub autostart: Autostart,
}
```

- [ ] **Step 2: Write `onboarding/mod.rs` with the API and a stub `show`**

```rust
//! The first-run window: five steps that explain micwm and get the Accessibility
//! permission granted. [`show`] opens it on the main thread.

mod content;

pub use self::content::{Autostart, Checker, ConfigFile, Content, KeyPart, KeyRow};

use crate::error::Error;

/// What the window asks of its owner.
pub struct Actions {
    /// "Create from defaults": writes the config file, or says why it could not.
    pub create_config: Box<dyn Fn() -> Result<(), String>>,
    /// Runs once when the window closes, by "Done" or the close button.
    pub closed: Box<dyn Fn()>,
}

/// Opens the window, or brings the open one to the front. Returns at once; the window
/// lives while the app's run loop runs.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn show(content: Content, actions: Actions) -> Result<(), Error> {
    let _ = (content, actions);
    Err(Error::NotMainThread)
}
```

- [ ] **Step 3:** Add `pub mod onboarding;` to `crates/macos/src/lib.rs` (after `pub mod names;`) and mention it in the crate docs' "What is pure" list only for `onboarding::art` later (Task 9).
- [ ] **Step 4:** `cargo clippy -p micwm-macos --all-targets -- -D warnings` → clean.
- [ ] **Step 5:** Commit `Add the onboarding content types`.

### Task 2: Key symbols

**Files:** Create `crates/micwm/src/onboarding/mod.rs` (just `pub mod keys; pub mod files; pub mod launch;` added as each lands), `crates/micwm/src/onboarding/keys.rs`; modify `crates/micwm/src/lib.rs` (`pub mod onboarding;`), `crates/micwm/Cargo.toml` (`[dev-dependencies] proptest.workspace = true`).

- [ ] **Step 1: Failing tests** in `keys.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use micwm_macos::onboarding::KeyPart::{Cap, Text};

    fn chord(text: &str) -> KeyChord { text.parse().unwrap() }

    #[test]
    fn keys_become_symbols() {
        for (key, symbol) in [
            ("left", "←"), ("down", "↓"), ("up", "↑"), ("right", "→"), ("tab", "⇥"),
            ("space", "Space"), ("escape", "esc"), ("return", "↩"), ("h", "H"),
            ("1", "1"), ("f5", "F5"), ("comma", "comma"),
        ] {
            assert_eq!(key_symbol(key), symbol, "{key}");
        }
    }

    #[test]
    fn a_chord_is_its_modifiers_in_mac_order_then_its_key() {
        assert_eq!(
            chord_caps(&chord("cmd-shift-alt-ctrl-h")),
            ["⌃", "⌥", "⇧", "⌘", "H"].map(|s| Cap(s.to_owned())).to_vec()
        );
        assert_eq!(chord_caps(&chord("escape")), vec![Cap("esc".to_owned())]);
        let _ = Text(String::new());
    }
}
```

- [ ] **Step 2:** `cargo test -p micwm onboarding::keys` → FAIL (functions missing).
- [ ] **Step 3: Implement**

```rust
//! The keys step: the `default` mode's bindings turned into rows of keycaps.

use micwm_core::{KeyChord, Modifier, Modifiers};
use micwm_macos::onboarding::KeyPart;

/// The symbol of a modifier, as macOS menus print it.
#[must_use]
pub fn modifier_symbol(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::Ctrl => "⌃",
        Modifier::Alt => "⌥",
        Modifier::Shift => "⇧",
        Modifier::Cmd => "⌘",
    }
}

/// The text on a key's cap: arrows and a few named keys as symbols, single letters
/// and function keys in upper case, other names as written.
#[must_use]
pub fn key_symbol(key: &str) -> String {
    let symbol = match key {
        "left" => "←",
        "down" => "↓",
        "up" => "↑",
        "right" => "→",
        "tab" => "⇥",
        "space" => "Space",
        "escape" => "esc",
        "return" => "↩",
        "backspace" => "⌫",
        "delete" => "⌦",
        other => {
            let function_key = other.len() > 1 && other.starts_with('f')
                && other[1..].chars().all(|c| c.is_ascii_digit());
            if other.chars().count() == 1 || function_key {
                return other.to_uppercase();
            }
            other
        }
    };
    symbol.to_owned()
}

/// The modifiers of a chord as caps.
#[must_use]
pub fn modifier_caps(modifiers: Modifiers) -> Vec<KeyPart> {
    let mut caps = Vec::new();
    for modifier in modifiers.to_vec() {
        caps.push(KeyPart::Cap(modifier_symbol(modifier).to_owned()));
    }
    caps
}

/// A whole chord as caps.
#[must_use]
pub fn chord_caps(chord: &KeyChord) -> Vec<KeyPart> {
    let mut caps = modifier_caps(chord.modifiers);
    caps.push(KeyPart::Cap(key_symbol(chord.key.as_str())));
    caps
}
```

(`other =>` here is a binding over `&str`, not an enum wildcard; it is allowed.)

- [ ] **Step 4:** Tests pass. **Step 5:** Commit `Turn key chords into keycap symbols`.

### Task 3: Grouping bindings into rows

**Files:** Modify `crates/micwm/src/onboarding/keys.rs`.

- [ ] **Step 1: Failing tests** (add to the test module):

```rust
    fn config(lua: &str) -> Config { micwm_config::load_str(lua, "test").unwrap() }

    fn caps(parts: &[&str]) -> Vec<KeyPart> {
        parts.iter().map(|p| match p.strip_prefix('~') {
            Some(text) => Text(text.to_owned()),
            None => Cap((*p).to_owned()),
        }).collect()
    }

    #[test]
    fn the_users_config_groups_into_eight_rows() {
        let rows = key_rows(&config(micwm_config::DEFAULT_INIT_LUA));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Focus", "Move window", "Workspace", "Send to workspace",
            "Previous workspace", "Zoom", "Float", "Resize"]);
        assert_eq!(rows[0].parts, caps(&["⌥", "~+", "←", "↓", "↑", "→"]));
        assert_eq!(rows[2].parts, caps(&["⌥", "~+", "1–9"]));
        assert_eq!(rows[7].parts, caps(&["⌥", "R", "~then", "←", "↓", "↑", "→", "~·", "esc", "~to finish"]));
    }

    #[test]
    fn hjkl_groups_like_arrows_and_letters_follow_digits() {
        let rows = key_rows(&config(r#"local m = require("micwm")
            m.bind("alt-h", "focus left") m.bind("alt-j", "focus down")
            m.bind("alt-k", "focus up") m.bind("alt-l", "focus right")
            m.bind("alt-1", "workspace 1") m.bind("alt-2", "workspace 2")
            m.bind("alt-3", "workspace 3") m.bind("alt-5", "workspace 5")
            m.bind("alt-c", "workspace C")"#));
        assert_eq!(rows[0].parts, caps(&["⌥", "~+", "H", "J", "K", "L"]));
        assert_eq!(rows[1].parts, caps(&["⌥", "~+", "1–3", "5", "C"]));
    }

    #[test]
    fn incomplete_or_mixed_directions_stay_single_rows() {
        let rows = key_rows(&config(r#"local m = require("micwm")
            m.bind("alt-h", "focus left") m.bind("ctrl-j", "focus down")
            m.bind("alt-x", "workspace web")"#));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["focus left", "workspace web", "focus down"]);
    }

    #[test]
    fn an_empty_config_has_no_rows() {
        assert!(key_rows(&Config::default()).is_empty());
    }
```

(The leftover order is the `BTreeMap` order of chords: `alt-h`, `alt-x`, `ctrl-j`.)

Property test:

```rust
    proptest::proptest! {
        #[test]
        fn every_binding_lands_in_exactly_one_row(picks in proptest::collection::vec(0usize..40, 0..40)) {
            let all: Vec<(KeyChord, Command)> = sample_bindings();
            let mut config = Config::default();
            for pick in picks {
                let (chord, command) = all[pick % all.len()].clone();
                config.bind(DEFAULT_MODE, chord, command);
            }
            let mut seen = Vec::new();
            for grouped in group(&config) { seen.extend(grouped.chords); }
            seen.sort();
            let expected: Vec<KeyChord> = config.bindings.get(DEFAULT_MODE)
                .map(|b| b.keys().cloned().collect()).unwrap_or_default();
            proptest::prop_assert_eq!(seen, expected);
        }
    }

    fn sample_bindings() -> Vec<(KeyChord, Command)> {
        let mut out = Vec::new();
        for mods in ["alt", "alt-shift", "ctrl"] {
            for (key, dir) in [("left", "left"), ("down", "down"), ("up", "up"), ("right", "right"), ("h", "left")] {
                out.push((chord(&format!("{mods}-{key}")), format!("focus {dir}").parse().unwrap()));
            }
            for name in ["1", "2", "3", "c", "x"] {
                out.push((chord(&format!("{mods}-{name}")), format!("workspace {name}").parse().unwrap()));
            }
        }
        for (key, text) in [("alt-tab", "workspace back"), ("alt-f", "zoom"), ("alt-r", "mode resize"), ("alt-q", "close")] {
            out.push((chord(key), text.parse().unwrap()));
        }
        out
    }
```

- [ ] **Step 2:** Run → FAIL.
- [ ] **Step 3: Implement** (in `keys.rs`):

```rust
use std::collections::BTreeMap;
use micwm_core::{Command, Config, DEFAULT_MODE, Direction, FocusTarget};
use micwm_macos::onboarding::KeyRow;

type Bindings = BTreeMap<KeyChord, Command>;

/// A row and the chords it stands for.
struct Grouped {
    row: KeyRow,
    chords: Vec<KeyChord>,
}

const DIRECTIONS: [Direction; 4] = [Direction::Left, Direction::Down, Direction::Up, Direction::Right];

/// The rows of the keys step for the `default` mode of `config`. See the spec for the
/// order; nothing bound is left out.
#[must_use]
pub fn key_rows(config: &Config) -> Vec<KeyRow> {
    let mut rows = Vec::new();
    for grouped in group(config) {
        rows.push(grouped.row);
    }
    rows
}

fn group(config: &Config) -> Vec<Grouped> {
    let mut left = config.bindings.get(DEFAULT_MODE).cloned().unwrap_or_default();
    let mut out = Vec::new();
    out.extend(directional(&mut left, "Focus", focus_direction));
    out.extend(directional(&mut left, "Move window", move_direction));
    out.extend(named(&mut left, "Workspace", workspace_name));
    out.extend(named(&mut left, "Send to workspace", send_name));
    out.extend(named(&mut left, "Send and follow", follow_name));
    out.extend(singles(&mut left, "Previous workspace", |c| *c == Command::WorkspaceBack));
    out.extend(singles(&mut left, "Zoom", |c| *c == Command::Zoom));
    out.extend(singles(&mut left, "Float", |c| *c == Command::Float));
    out.extend(modes(&mut left, config));
    for (chord, command) in left {
        out.push(Grouped {
            row: KeyRow { label: command.to_string(), parts: chord_caps(&chord) },
            chords: vec![chord],
        });
    }
    out
}

fn focus_direction(command: &Command) -> Option<Direction> {
    if let Command::Focus(FocusTarget::Direction(direction)) = command { Some(*direction) } else { None }
}
fn move_direction(command: &Command) -> Option<Direction> {
    if let Command::Move(direction) = command { Some(*direction) } else { None }
}
fn any_direction(command: &Command) -> Option<Direction> {
    if let Command::Resize { direction, .. } = command {
        return Some(*direction);
    }
    focus_direction(command).or_else(|| move_direction(command))
}
fn workspace_name(command: &Command) -> Option<&str> {
    if let Command::Workspace(name) = command { Some(name) } else { None }
}
fn send_name(command: &Command) -> Option<&str> {
    if let Command::MoveToWorkspace(name) = command { Some(name) } else { None }
}
fn follow_name(command: &Command) -> Option<&str> {
    if let Command::MoveToWorkspaceFollow(name) = command { Some(name) } else { None }
}

/// The four directions bound with one modifier set become one row.
fn directional(left: &mut Bindings, label: &str, pick: fn(&Command) -> Option<Direction>) -> Vec<Grouped> {
    let mut by_modifiers: BTreeMap<Modifiers, Vec<(Direction, KeyChord)>> = BTreeMap::new();
    for (chord, command) in left.iter() {
        if let Some(direction) = pick(command) {
            by_modifiers.entry(chord.modifiers).or_default().push((direction, chord.clone()));
        }
    }
    let mut out = Vec::new();
    for (modifiers, entries) in by_modifiers {
        let Some(ordered) = in_direction_order(&entries) else { continue };
        let mut parts = with_plus(modifiers);
        for chord in &ordered {
            parts.push(KeyPart::Cap(key_symbol(chord.key.as_str())));
            left.remove(chord);
        }
        out.push(Grouped { row: KeyRow { label: label.to_owned(), parts }, chords: ordered });
    }
    out
}

/// The chords for left, down, up, right when each is bound exactly once.
fn in_direction_order(entries: &[(Direction, KeyChord)]) -> Option<Vec<KeyChord>> {
    if entries.len() != DIRECTIONS.len() {
        return None;
    }
    let mut ordered = Vec::new();
    for wanted in DIRECTIONS {
        let (_, chord) = entries.iter().find(|(direction, _)| *direction == wanted)?;
        ordered.push(chord.clone());
    }
    Some(ordered)
}

fn with_plus(modifiers: Modifiers) -> Vec<KeyPart> {
    let mut parts = modifier_caps(modifiers);
    if !modifiers.is_empty() {
        parts.push(KeyPart::Text("+".to_owned()));
    }
    parts
}

/// Workspace bindings whose key is the workspace's one-character name, per modifier set.
fn named(left: &mut Bindings, label: &str, pick: fn(&Command) -> Option<&str>) -> Vec<Grouped> {
    let mut by_modifiers: BTreeMap<Modifiers, Vec<(String, KeyChord)>> = BTreeMap::new();
    for (chord, command) in left.iter() {
        let Some(name) = pick(command) else { continue };
        if name.chars().count() == 1 && name.eq_ignore_ascii_case(chord.key.as_str()) {
            by_modifiers.entry(chord.modifiers).or_default().push((name.to_uppercase(), chord.clone()));
        }
    }
    let mut out = Vec::new();
    for (modifiers, entries) in by_modifiers {
        let mut parts = with_plus(modifiers);
        let mut names = Vec::new();
        let mut chords = Vec::new();
        for (name, chord) in entries {
            left.remove(&chord);
            names.push(name);
            chords.push(chord);
        }
        for cap in name_caps(names) {
            parts.push(KeyPart::Cap(cap));
        }
        out.push(Grouped { row: KeyRow { label: label.to_owned(), parts }, chords });
    }
    out
}

/// Where a one-character name sorts: digits in keyboard order (1…9, 0), then the rest.
fn rank(name: &str) -> (u8, String) {
    match name.parse::<u8>() {
        Ok(0) => (10, String::new()),
        Ok(digit) => (digit, String::new()),
        Err(_) => (11, name.to_owned()),
    }
}

/// Names in order, with runs of three or more consecutive digits as `a–b`.
#[must_use]
pub fn name_caps(mut names: Vec<String>) -> Vec<String> {
    names.sort_by_key(|name| rank(name));
    names.dedup();
    let mut caps = Vec::new();
    let mut run: Vec<String> = Vec::new();
    for name in names {
        let follows = run.last().is_some_and(|last| {
            let (a, b) = (rank(last).0, rank(&name).0);
            a <= 10 && b <= 10 && b == a + 1
        });
        if !follows {
            flush_run(&mut run, &mut caps);
        }
        run.push(name);
    }
    flush_run(&mut run, &mut caps);
    caps
}

fn flush_run(run: &mut Vec<String>, caps: &mut Vec<String>) {
    if let ([first, .., last], true) = (run.as_slice(), run.len() >= 3) {
        caps.push(format!("{first}–{last}"));
    } else {
        caps.append(&mut run.clone());
    }
    run.clear();
}

fn singles(left: &mut Bindings, label: &str, pick: impl Fn(&Command) -> bool) -> Vec<Grouped> {
    let chords: Vec<KeyChord> = left.iter().filter(|(_, c)| pick(c)).map(|(k, _)| k.clone()).collect();
    let mut out = Vec::new();
    for chord in chords {
        left.remove(&chord);
        out.push(Grouped { row: KeyRow { label: label.to_owned(), parts: chord_caps(&chord) }, chords: vec![chord] });
    }
    out
}

/// `mode <name>`: its chord, `then`, and the mode's keys.
fn modes(left: &mut Bindings, config: &Config) -> Vec<Grouped> {
    let mut entries = Vec::new();
    for (chord, command) in left.iter() {
        if let Command::Mode(name) = command {
            if name != DEFAULT_MODE {
                entries.push((chord.clone(), name.clone()));
            }
        }
    }
    let mut out = Vec::new();
    for (chord, name) in entries {
        left.remove(&chord);
        let mut parts = chord_caps(&chord);
        parts.push(KeyPart::Text("then".to_owned()));
        parts.extend(mode_parts(config, &name));
        out.push(Grouped { row: KeyRow { label: capitalized(&name), parts }, chords: vec![chord] });
    }
    out
}

fn mode_parts(config: &Config, mode: &str) -> Vec<KeyPart> {
    let mut left = config.bindings.get(mode).cloned().unwrap_or_default();
    let mut groups: Vec<Vec<KeyPart>> = Vec::new();
    for grouped in directional(&mut left, "", any_direction) {
        groups.push(grouped.row.parts);
    }
    for (chord, command) in left {
        let mut parts = chord_caps(&chord);
        if command == Command::Mode(DEFAULT_MODE.to_owned()) {
            parts.push(KeyPart::Text("to finish".to_owned()));
        }
        groups.push(parts);
    }
    let mut out = Vec::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            out.push(KeyPart::Text("·".to_owned()));
        }
        out.extend(group);
    }
    out
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
```

Note: in `mode_parts`, a directional group with no modifiers has no `+` (`with_plus` adds it only for modifiers), matching the expected `["⌥", "R", "then", "←", …]`.

- [ ] **Step 4:** Run tests; fix `clippy` (split functions if one exceeds complexity 8). Pass.
- [ ] **Step 5:** Commit `Group the default mode's bindings into onboarding rows`.

### Task 4: Workspace names for the menu bar illustration

**Files:** Modify `keys.rs`.

- [ ] **Step 1: Test**

```rust
    #[test]
    fn menu_bar_names_come_from_workspace_bindings() {
        assert_eq!(menu_bar_names(&config(micwm_config::DEFAULT_INIT_LUA)), ["1", "2", "3"]);
        let lua = r#"require("micwm").bind("alt-c", "workspace C") require("micwm").bind("alt-1", "workspace 1")"#;
        assert_eq!(menu_bar_names(&config(lua)), ["1", "C"]);
        assert_eq!(menu_bar_names(&Config::default()), ["1", "2", "3"]);
    }
```

- [ ] **Step 2: Implement**

```rust
/// Up to three workspace names bound in the `default` mode, digits first; `1 2 3` when
/// fewer than two are bound.
#[must_use]
pub fn menu_bar_names(config: &Config) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(bindings) = config.bindings.get(DEFAULT_MODE) {
        for command in bindings.values() {
            if let Some(name) = workspace_name(command) {
                names.push(name.to_owned());
            }
        }
    }
    names.sort_by_key(|name| rank(name));
    names.dedup();
    if names.len() < 2 {
        return ["1", "2", "3"].map(str::to_owned).to_vec();
    }
    names.truncate(3);
    names
}
```

`rank` of a multi-character name like `web` is `(11, "web")`, so words sort after digits alphabetically.

- [ ] **Step 3:** Pass. **Step 4:** Commit `Pick workspace names for the onboarding menu bar picture`.

### Task 5: Files: marker, config creation, autostart, `~` display, `should_show`

**Files:** Create `crates/micwm/src/onboarding/files.rs`.

- [ ] **Step 1: Tests** (use `std::env::temp_dir().join(format!("micwm-onb-{}-{name}", std::process::id()))` dirs, removed at the end):

```rust
    #[test]
    fn the_marker_sits_next_to_the_state_file() {
        assert_eq!(marker_path(Path::new("/s/micwm/state.json")), Path::new("/s/micwm/onboarded"));
    }

    #[test]
    fn create_config_writes_the_defaults_once() {
        let dir = scratch("create");
        let path = dir.join("micwm/init.lua");
        create_config(&path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), micwm_config::DEFAULT_INIT_LUA);
        fs::write(&path, "-- mine").unwrap();
        let error = create_config(&path).unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "-- mine");
    }

    #[test]
    fn create_config_reports_a_write_error() {
        let dir = scratch("blocked");
        fs::write(dir.join("micwm"), "a file where the directory should be").unwrap();
        let error = create_config(&dir.join("micwm/init.lua")).unwrap_err();
        assert!(error.starts_with("cannot create"), "{error}");
    }

    #[test]
    fn write_marker_creates_the_directory() {
        let dir = scratch("marker");
        let path = dir.join("state/onboarded");
        write_marker(&path).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn autostart_is_the_agent_plist() {
        let dir = scratch("agent");
        assert_eq!(autostart(&dir), Autostart::Missing);
        fs::create_dir_all(dir.join("Library/LaunchAgents")).unwrap();
        fs::write(dir.join("Library/LaunchAgents/dev.micovi.micwm.plist"), "").unwrap();
        assert_eq!(autostart(&dir), Autostart::Installed);
    }

    #[test]
    fn home_is_shown_as_a_tilde() {
        let home = Path::new("/Users/o");
        assert_eq!(display_path(Path::new("/Users/o/.config/micwm/init.lua"), Some(home)), "~/.config/micwm/init.lua");
        assert_eq!(display_path(Path::new("/etc/x"), Some(home)), "/etc/x");
        assert_eq!(display_path(Path::new("/Users/other/x"), Some(home)), "/Users/other/x");
        assert_eq!(display_path(Path::new("/etc/x"), None), "/etc/x");
    }

    #[test]
    fn the_daemon_shows_it_once_and_only_when_something_is_missing() {
        for marker in [false, true] { for trusted in [false, true] { for config in [false, true] {
            for writes in [Writes::Real, Writes::DryRun] {
                let expected = !marker && writes == Writes::Real && (!trusted || !config);
                let state = FirstRun { marker, trusted, config, writes };
                assert_eq!(should_show(state), expected, "{state:?}");
            }
        }}}
    }
```

- [ ] **Step 2:** FAIL. **Step 3: Implement**

```rust
//! Files the onboarding reads and writes.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use micwm_macos::onboarding::Autostart;

use crate::cli::BUNDLE_ID;
use crate::cli::args::Writes;

/// The marker's file name, in the state file's directory.
pub const MARKER: &str = "onboarded";

/// Where the marker goes for this state file.
#[must_use]
pub fn marker_path(state: &Path) -> PathBuf {
    state.with_file_name(MARKER)
}

/// Writes the empty marker, creating its directory.
///
/// # Errors
///
/// When the directory or the file cannot be written.
pub fn write_marker(path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, b"")
}

/// Writes the built-in config to `path`, never over an existing file.
///
/// # Errors
///
/// A message naming the path: it exists already, or it cannot be created.
pub fn create_config(path: &Path) -> Result<(), String> {
    let shown = path.display();
    let created = path.parent().map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| OpenOptions::new().write(true).create_new(true).open(path));
    let mut file = match created {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(format!("{shown} already exists"));
        }
        Err(error) => return Err(format!("cannot create {shown}: {error}")),
    };
    file.write_all(micwm_config::DEFAULT_INIT_LUA.as_bytes())
        .map_err(|error| format!("cannot write {shown}: {error}"))
}

/// Whether the launch agent `scripts/install.sh --yes` writes is there.
#[must_use]
pub fn autostart(home: &Path) -> Autostart {
    let plist = home.join("Library/LaunchAgents").join(format!("{BUNDLE_ID}.plist"));
    if plist.exists() { Autostart::Installed } else { Autostart::Missing }
}

/// `path` with the home directory written as `~`.
#[must_use]
pub fn display_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home.and_then(|home| path.strip_prefix(home).ok()) {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

/// What the daemon knows at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstRun {
    /// The marker exists.
    pub marker: bool,
    /// The Accessibility permission is there.
    pub trusted: bool,
    /// The config file exists.
    pub config: bool,
    /// A real run or a dry run.
    pub writes: Writes,
}

/// Whether the daemon opens the window at start.
#[must_use]
pub fn should_show(state: FirstRun) -> bool {
    let missing = !state.trusted || !state.config;
    match state.writes {
        Writes::Real => !state.marker && missing,
        Writes::DryRun => false,
    }
}
```

Check that `cli::args` is reachable (`pub mod args` in `cli/mod.rs`; if private, use `crate::cli::Writes` re-export or make the module `pub(crate)`), and that `Writes` derives `Debug, Copy, PartialEq`.

- [ ] **Step 4:** Pass. **Step 5:** Commit `Add onboarding marker, config creation, and autostart checks`.

### Task 6: Launch plan

**Files:** Create `crates/micwm/src/onboarding/launch.rs`.

- [ ] **Step 1: Tests**

```rust
    const EXE_IN_APP: &str = "/Users/o/Applications/micwm.app/Contents/MacOS/micwm";

    #[test]
    fn the_bundle_is_found_from_the_executable() {
        assert_eq!(bundle_of(Path::new(EXE_IN_APP)), Some(PathBuf::from("/Users/o/Applications/micwm.app")));
        assert_eq!(bundle_of(Path::new("/r/target/release/micwm")), None);
    }

    #[test]
    fn inside_the_app_it_runs_here() {
        let launch = plan(Path::new(EXE_IN_APP), Some(OsStr::new(BUNDLE_ID)), None, |_| true);
        assert_eq!(launch, Launch::Here);
    }

    #[test]
    fn from_a_terminal_it_opens_the_bundle_it_belongs_to_or_the_installed_app() {
        let terminal = Some(OsStr::new("com.example.term"));
        assert_eq!(plan(Path::new(EXE_IN_APP), terminal, None, |_| false),
            Launch::Open(PathBuf::from("/Users/o/Applications/micwm.app")));
        let home = Path::new("/Users/o");
        assert_eq!(plan(Path::new("/r/target/release/micwm"), terminal, Some(home), |p| p.ends_with("micwm.app")),
            Launch::Open(PathBuf::from("/Users/o/Applications/micwm.app")));
        assert_eq!(plan(Path::new("/r/target/release/micwm"), terminal, Some(home), |_| false), Launch::Here);
    }

    #[test]
    fn the_check_is_about_the_app_only_inside_it() {
        assert_eq!(checker(Path::new(EXE_IN_APP), Some(OsStr::new(BUNDLE_ID))),
            Checker::App(PathBuf::from("/Users/o/Applications/micwm.app")));
        assert_eq!(checker(Path::new(EXE_IN_APP), None),
            Checker::App(PathBuf::from("/Users/o/Applications/micwm.app")));
        assert_eq!(checker(Path::new("/r/micwm"), Some(OsStr::new("com.example.term"))),
            Checker::Host("com.example.term".to_owned()));
        assert_eq!(checker(Path::new("/r/micwm"), None), Checker::Host("this terminal".to_owned()));
    }

    #[test]
    fn open_asks_for_a_new_instance_with_the_onboarding_argument() {
        assert_eq!(open_args(Path::new("/A/micwm.app")), ["-n", "/A/micwm.app", "--args", "onboarding"].map(OsString::from).to_vec());
    }
```

- [ ] **Step 2:** FAIL. **Step 3: Implement**

```rust
//! Where the window runs, so that the permission check is about micwm.app.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use micwm_macos::onboarding::Checker;

use crate::cli::BUNDLE_ID;

/// How `micwm onboarding` shows the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// In this process.
    Here,
    /// In a new instance of this app bundle, through `open`.
    Open(PathBuf),
}

/// The app bundle the executable sits in (`<x>.app/Contents/MacOS/<exe>`).
#[must_use]
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let shaped = macos.file_name() == Some(OsStr::new("MacOS"))
        && contents.file_name() == Some(OsStr::new("Contents"))
        && bundle.extension() == Some(OsStr::new("app"));
    shaped.then(|| bundle.to_path_buf())
}

/// Chooses where the window runs. `launched` is `__CFBundleIdentifier`.
pub fn plan(exe: &Path, launched: Option<&OsStr>, home: Option<&Path>, exists: impl Fn(&Path) -> bool) -> Launch {
    if launched == Some(OsStr::new(BUNDLE_ID)) {
        return Launch::Here;
    }
    if let Some(bundle) = bundle_of(exe) {
        return Launch::Open(bundle);
    }
    let installed = home.map(|home| home.join("Applications/micwm.app"));
    match installed {
        Some(app) if exists(&app) => Launch::Open(app),
        Some(_) | None => Launch::Here,
    }
}

/// Which app the check in this process answers for.
#[must_use]
pub fn checker(exe: &Path, launched: Option<&OsStr>) -> Checker {
    let ours = launched.is_none_or(|id| id == OsStr::new(BUNDLE_ID));
    if let (Some(bundle), true) = (bundle_of(exe), ours) {
        return Checker::App(bundle);
    }
    Checker::Host(launched.map_or_else(|| "this terminal".to_owned(), |id| id.to_string_lossy().into_owned()))
}

/// The arguments of `/usr/bin/open` for the app.
#[must_use]
pub fn open_args(app: &Path) -> Vec<OsString> {
    vec![OsString::from("-n"), app.as_os_str().to_owned(), OsString::from("--args"), OsString::from("onboarding")]
}
```

- [ ] **Step 4:** Pass. **Step 5:** Commit `Decide where the onboarding window runs`.

### Task 7: Content assembly and entry points (`micwm::onboarding`)

**Files:** Modify `crates/micwm/src/onboarding/mod.rs`.

- [ ] **Step 1: Test** the pure part, `content_from`:

```rust
    #[test]
    fn a_config_error_falls_back_to_the_defaults_and_says_where() {
        let error = micwm_config::load_str("this is not lua", "init.lua").unwrap_err();
        let (rows, note) = keys_from(Err(error), "~/.config/micwm/init.lua");
        assert_eq!(rows, keys::key_rows(&micwm_config::default_config()));
        assert!(note.starts_with("init.lua has an error on line 1"), "{note}");
    }

    #[test]
    fn a_missing_file_says_defaults() {
        let missing = micwm_config::load(Path::new("/nonexistent/micwm/init.lua")).unwrap_err();
        let (_, note) = keys_from(Err(missing), "~/x");
        assert_eq!(note, "Built-in defaults; no init.lua yet");
    }

    #[test]
    fn a_good_file_names_where_it_was_read() {
        let (_, note) = keys_from(Ok(micwm_config::default_config()), "~/x/init.lua");
        assert_eq!(note, "Read from ~/x/init.lua");
    }
```

- [ ] **Step 2: Implement**

```rust
//! The first-run window: content from the config and the files, and the three ways
//! to open it. The window itself is [`micwm_macos::onboarding`].

pub mod files;
pub mod keys;
pub mod launch;

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use micwm_core::Config;
use micwm_macos::onboarding::{self as window, Actions, ConfigFile, Content, KeyRow};
use micwm_macos::MainLoop;

use crate::cli::args::Writes;
use crate::log;
use crate::server::ServerPaths;
use crate::wiring::config::FileConfig;   // make `config` pub(crate) in wiring if needed

fn keys_from(loaded: Result<Config, micwm_config::ConfigError>, shown: &str) -> (Vec<KeyRow>, String) {
    match loaded {
        Ok(config) => (keys::key_rows(&config), format!("Read from {shown}")),
        Err(error) => {
            let defaults = keys::key_rows(&micwm_config::default_config());
            if error.is_not_found() {
                return (defaults, "Built-in defaults; no init.lua yet".to_owned());
            }
            let place = error.line.map_or_else(String::new, |line| format!(" on line {line}"));
            (defaults, format!("init.lua has an error{place}; showing the defaults"))
        }
    }
}

/// Builds the window's content from the config file and the environment.
#[must_use]
pub fn content(config_path: &Path) -> Content {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let exe = std::env::current_exe().unwrap_or_default();
    let launched = std::env::var_os("__CFBundleIdentifier");
    let shown = files::display_path(config_path, home.as_deref());
    let loaded = micwm_config::load(config_path);
    let names_from = loaded.clone().unwrap_or_else(|_| micwm_config::default_config());
    let (keys, keys_note) = keys_from(loaded, &shown);
    Content {
        checker: launch::checker(&exe, launched.as_deref()),
        workspaces: keys::menu_bar_names(&names_from),
        keys,
        keys_note,
        config_path: config_path.to_owned(),
        config_display: shown,
        config: if config_path.exists() { ConfigFile::Present } else { ConfigFile::Missing },
        autostart: home.as_deref().map_or(micwm_macos::onboarding::Autostart::Missing, files::autostart),
    }
}

fn actions(config_path: PathBuf, marker: Option<PathBuf>, after: Box<dyn Fn()>) -> Actions {
    Actions {
        create_config: Box::new(move || files::create_config(&config_path)),
        closed: Box::new(move || {
            if let Some(marker) = &marker {
                if let Err(error) = files::write_marker(marker) {
                    log::warn(&format!("cannot write {}: {error}; the setup window shows again at the next start", marker.display()));
                }
            }
            after();
        }),
    }
}

/// Opens the window in this process (the menu's "Setup…"). Call on the main thread
/// while the app's run loop runs.
pub fn open() {
    let config = FileConfig::from_env();
    let marker = ServerPaths::for_current_user().ok().map(|paths| files::marker_path(&paths.state));
    let shown = window::show(content(config.path()), actions(config.path().to_owned(), marker, Box::new(|| {})));
    if let Err(error) = shown {
        log::warn(&format!("cannot open the setup window: {error}"));
    }
}

/// At daemon start: opens the window when [`files::should_show`] says so. Returns
/// whether it did, so the caller skips the system prompt.
pub fn first_run(paths: &ServerPaths, config_path: &Path, writes: Writes, trusted: bool) -> bool {
    let marker = files::marker_path(&paths.state);
    let state = files::FirstRun { marker: marker.exists(), trusted, config: config_path.exists(), writes };
    if !files::should_show(state) {
        return false;
    }
    let shown = window::show(content(config_path), actions(config_path.to_owned(), Some(marker), Box::new(|| {})));
    match shown {
        Ok(()) => { log::info("first start: showing the setup window"); true }
        Err(error) => { log::warn(&format!("cannot open the setup window: {error}")); false }
    }
}

/// `micwm onboarding`: in `micwm.app` when possible, else here. Returns what to print.
///
/// # Errors
///
/// When the window cannot be shown here either.
pub fn run_command() -> Result<String, String> {
    let exe = std::env::current_exe().unwrap_or_default();
    let launched = std::env::var_os("__CFBundleIdentifier");
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let note = match launch::plan(&exe, launched.as_deref(), home.as_deref(), Path::exists) {
        launch::Launch::Open(app) => match Process::new("/usr/bin/open").args(launch::open_args(&app)).status() {
            Ok(status) if status.success() => return Ok(format!("opened the setup window in {}", app.display())),
            Ok(status) => format!("`open {}` failed ({status}); showing it here", app.display()),
            Err(error) => format!("cannot run open: {error}; showing it here"),
        },
        launch::Launch::Here => String::new(),
    };
    run_here()?;
    Ok(note)
}

/// Shows the window in this process and runs the app until it closes.
fn run_here() -> Result<(), String> {
    let main_loop = MainLoop::new().map_err(|error| error.to_string())?;
    let waker = main_loop.waker();
    let config = FileConfig::from_env();
    let marker = ServerPaths::for_current_user().ok().map(|paths| files::marker_path(&paths.state));
    let stop: Box<dyn Fn()> = Box::new(move || waker.stop());
    window::show(content(config.path()), actions(config.path().to_owned(), marker, stop))
        .map_err(|error| error.to_string())?;
    main_loop.run(|| {});
    Ok(())
}
```

Split any function over the complexity limit (e.g. move the `open` match into `open_app(app) -> Result<String, String>`). An empty note prints nothing.

- [ ] **Step 3:** Pass tests + clippy. **Step 4:** Commit `Assemble onboarding content and add its entry points`.

### Task 8: CLI command

**Files:** Modify `crates/micwm/src/cli/args.rs` (Action::Onboarding, parse `"onboarding" => bare("onboarding", rest, Action::Onboarding)`, a USAGE line under Daemon: `  onboarding                       show the setup window`), `crates/micwm/src/cli/mod.rs` (seam `pub onboarding: &'a dyn Fn() -> Result<String, String>`, execute arm `Action::Onboarding => { let message = (context.seams.onboarding)().map_err(Failure::new)?; return print_lines(out, message); }`, add to the `Shape` match list), `crates/micwm/src/cli/tests.rs` (UNWIRED gets `onboarding: &no_onboarding`), `crates/micwm/src/wiring/mod.rs` (`onboarding: &crate::onboarding::run_command`).

The action carries where to run: `Action::Onboarding(Place)` with `enum Place { Auto, Here }`; `onboarding --here` gives `Here` (parse `onboarding` before `reject_options`, like `server`). The seam is `&'a dyn Fn(Place) -> Result<String, String>`, and `run_command(place)` skips `launch::plan` for `Place::Here`. USAGE: `  onboarding [--here]              show the setup window; --here: in this process`.

- [ ] **Step 1: Tests**: in `args.rs` tests, `parse(["onboarding"])` → `Action::Onboarding(Place::Auto)`, `onboarding --here` → `Place::Here`, `onboarding --x` → unknown option; `"onboarding x"` → usage error "`onboarding` takes no arguments". In `cli/tests.rs`: a wired seam returning `Ok("shown".into())` prints `shown\n` with exit 0; one returning `Err("no window")` exits 1 with `micwm: no window`.
- [ ] **Step 2:** FAIL → implement → pass.
- [ ] **Step 3:** Commit `Add micwm onboarding`.

### Task 9: Illustration geometry (pure)

**Files:** Create `crates/macos/src/onboarding/art.rs`.

- [ ] **Step 1: Tests**

```rust
    #[test]
    fn tiles_cover_the_screen_without_overlap_at_every_phase() {
        let screen = Box2 { x: 0.0, y: 0.0, w: 200.0, h: 120.0 };
        for step in 0..=20 {
            let tiles = tiles(screen, f64::from(step) / 20.0, 4.0);
            for (i, a) in tiles.iter().enumerate() {
                assert!(a.rect.w >= 0.0 && a.rect.h >= 0.0);
                for b in &tiles[i + 1..] { assert!(!a.rect.overlaps(&b.rect), "{step}: {a:?} {b:?}"); }
            }
        }
    }

    #[test]
    fn the_new_window_takes_half_of_the_focused_one_at_the_end() {
        let screen = Box2 { x: 0.0, y: 0.0, w: 200.0, h: 120.0 };
        let start = tiles(screen, 0.0, 4.0);
        let end = tiles(screen, 1.0, 4.0);
        assert_eq!(start.len(), 3);
        assert_eq!(end.len(), 4);
        assert!(end.iter().any(|t| t.focused));
    }

    #[test]
    fn the_pill_moves_from_the_first_to_the_second_name() {
        let slots = [Box2 { x: 0.0, y: 0.0, w: 18.0, h: 16.0 }, Box2 { x: 24.0, y: 0.0, w: 18.0, h: 16.0 }];
        assert_eq!(pill(&slots, 0.0), slots[0]);
        assert_eq!(pill(&slots, 1.0), slots[1]);
        assert!((pill(&slots, 0.5).x - 12.0).abs() < 1e-9);
    }

    #[test]
    fn easing_is_monotone_from_zero_to_one() {
        let mut last = 0.0;
        for step in 0..=100 { let v = ease(f64::from(step) / 100.0); assert!(v >= last); last = v; }
        assert!((ease(1.0) - 1.0).abs() < 1e-12);
    }
```

- [ ] **Step 2: Implement**

```rust
//! Where the shapes of the illustrations go, for an animation phase from 0 to 1.
//! No drawing here; `ffi::onboarding` paints these boxes.

/// A rectangle in the illustration's own points, origin at the top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box2 { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

impl Box2 {
    fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.w - 1e-9 && other.x < self.x + self.w - 1e-9
            && self.y < other.y + other.h - 1e-9 && other.y < self.y + self.h - 1e-9
    }
    fn lerp(a: Self, b: Self, t: f64) -> Self {
        Self { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, w: a.w + (b.w - a.w) * t, h: a.h + (b.h - a.h) * t }
    }
}

/// One window in the tiling picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile { pub rect: Box2, pub focused: bool }

/// Ease in and out.
#[must_use]
pub fn ease(t: f64) -> f64 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// Step 1: a large window left, two stacked right (the lower one focused); as `phase`
/// goes to 1 a new window grows out of the focused one's right half.
#[must_use]
pub fn tiles(screen: Box2, phase: f64, gap: f64) -> Vec<Tile> {
    let t = ease(phase);
    let left_w = (screen.w - gap) * 0.55;
    let right_x = screen.x + left_w + gap;
    let right_w = screen.w - left_w - gap;
    let half_h = (screen.h - gap) / 2.0;
    let lower_y = screen.y + half_h + gap;
    let mut out = vec![
        Tile { rect: Box2 { x: screen.x, y: screen.y, w: left_w, h: screen.h }, focused: false },
        Tile { rect: Box2 { x: right_x, y: screen.y, w: right_w, h: half_h }, focused: false },
    ];
    let full = Box2 { x: right_x, y: lower_y, w: right_w, h: half_h };
    let kept = Box2 { x: right_x, y: lower_y, w: (right_w - gap) / 2.0, h: half_h };
    out.push(Tile { rect: Box2::lerp(full, kept, t), focused: t < 0.5 });
    if t > 0.0 {
        let new_full = Box2 { x: kept.x + kept.w + gap, y: lower_y, w: right_w - kept.w - gap, h: half_h };
        let new_start = Box2 { x: right_x + right_w, y: lower_y, w: 0.0, h: half_h };
        out.push(Tile { rect: Box2::lerp(new_start, new_full, t), focused: t >= 0.5 });
    }
    out
}

/// Step 2: the pill between the first two name slots.
#[must_use]
pub fn pill(slots: &[Box2], phase: f64) -> Box2 {
    let (Some(first), Some(second)) = (slots.first(), slots.get(1)) else {
        return slots.first().copied().unwrap_or(Box2 { x: 0.0, y: 0.0, w: 0.0, h: 0.0 });
    };
    Box2::lerp(*first, *second, ease(phase))
}
```

Note the shrinking tile and the growing tile never overlap: the shrinking one's right edge is `right_x + lerp(right_w, kept.w)`, the new one's left edge is `lerp(right_x+right_w, kept.x+kept.w+gap)`; the gap between them is `(1-t)·0 + t·gap ≥ 0`. The test confirms it.

- [ ] **Step 3:** Pass. Add `art` to the "What is pure" list in `crates/macos/src/lib.rs` docs (`onboarding::art`). **Step 4:** Commit `Add the onboarding illustration geometry`.

### Task 10: Cargo features and FFI layer

**Files:** Modify `crates/macos/Cargo.toml`, `crates/macos/src/ffi/mod.rs`; create `crates/macos/src/ffi/onboarding.rs`.

- [ ] **Step 1:** Add to `objc2-app-kit` features: `"NSAnimationContext"`, `"NSAppearance"`, `"NSLayoutConstraint"`, `"NSPasteboard"`, `"NSScrollView"`, `"NSClipView"`, `"NSStackView"`, `"NSText"`, `"NSTextField"`, `"NSVisualEffectView"`, `"NSWindow"`, `"NSProgressIndicator"`, `"NSCell"`, `"NSButtonCell"`, `"NSTrackingArea"`. To `objc2-foundation`: `"NSTimer"`, `"NSURL"`, `"NSDate"`, `"NSRunLoop"`. Build; add any feature the compiler asks for.
- [ ] **Step 2: Write `ffi/onboarding.rs`** with these safe wrappers (every `unsafe` block has a `// SAFETY:` comment, as in `ffi/appkit.rs`):
  - `ActionTarget` (`define_class!`, name `MicwmOnboardingTarget`, ivar `RefCell<Option<Rc<dyn Fn(isize)>>>`, method `clicked:` reading `sender.tag()` from an `NSControl`). `pub fn wire(control: &NSControl, target: &ActionTarget, tag: isize)` calls the unsafe `setTarget`/`setAction(sel!(clicked:))` and `setTag`.
  - `Ticker`: `pub fn every(interval: f64, tick: impl Fn() + 'static) -> Ticker`, built with `NSTimer::scheduledTimerWithTimeInterval_repeats_block` and an `RcBlock`; `Drop` calls `invalidate()`. Add it to the run loop in `NSRunLoopCommonModes` so it ticks while a window is dragged.
  - `Canvas`: a `define_class!` `NSView` subclass (`MicwmOnboardingCanvas`) whose `drawRect:` calls an `Rc<dyn Fn(&Painter)>` ivar, with `isFlipped` returning `true` (top-left origin, matching `art::Box2`). `Painter` offers `fill(rect, radius, Role)`, `stroke(rect, radius, Role, width)`, `text(&str, point, size, weight, Role)`, `spinner(center, radius, phase)` and `check(center, radius)`; `Role` is `Label | Secondary | Tertiary | Separator | Fill | Green | Background`, mapped to `NSColor::labelColor()` etc. inside `performAsCurrentDrawingAppearance` of the view's `effectiveAppearance`, so colors follow light and dark.
  - `PillButton`: a `Canvas`-based view with `mouseDown:`/`mouseUp:` that calls a handler, drawn as a filled `Label`-role rounded rect with `Background`-role text (primary) or as a bordered one (secondary); disabled state at 35% alpha.
  - Helpers: `open_url(&str) -> bool` (`NSURL::URLWithString` + `NSWorkspace::openURL`), `reveal(&Path)` (`activateFileViewerSelectingURLs`), `copy(&str)` (`NSPasteboard::generalPasteboard`, `clearContents`, `setString_forType` with `NSPasteboardTypeString`), `activate_app(mtm)`.
- [ ] **Step 3:** `cargo clippy -p micwm-macos --all-targets -- -D warnings` clean. **Step 4:** Commit `Add the AppKit pieces of the onboarding window`.

### Task 11: The window and its pages

**Files:** Create `crates/macos/src/onboarding/style.rs`, `window.rs`, `pages.rs`; replace the stub `show` in `onboarding/mod.rs`.

- [ ] **Step 1: `style.rs`**: `WIDTH = 560.0`, `HEIGHT = 420.0`, `INSET = 28.0`, `ART_HEIGHT = 120.0`, `TITLE_SIZE = 22.0`, `BODY_SIZE = 13.0`, `TITLE_GAP = 8.0`, `BODY_GAP = 16.0`, `CARD_RADIUS = 10.0`, `CARD_GAP = 8.0`, `ROW_HEIGHT = 30.0`, `CAP_HEIGHT = 18.0`, `CAP_RADIUS = 4.0`, `FOOTER_INSET = 20.0`, `DOT = 5.0`, `DOT_ACTIVE = 16.0`, `DOT_GAP = 6.0`, `BUTTON = (84.0, 30.0)`, `BUTTON_RADIUS = 7.0`, `TICK = 1.0 / 30.0`, `POLL_EVERY_TICKS = 15` (0.5 s).
- [ ] **Step 2: `window.rs`**: a `thread_local!` `OPEN: RefCell<Option<Rc<Onboarding>>>`; `show` returns early after `makeKeyAndOrderFront` + `activate_app` when one is open. Builds an `NSWindow` (style `Titled | Closable | FullSizeContentView`, `titlebarAppearsTransparent`, `titleVisibility = Hidden`, `movableByWindowBackground`, `releasedWhenClosed = false`, centered) whose content view is an `NSVisualEffectView` (material `WindowBackground`, blending `BehindWindow`, state `FollowsWindowActiveState`). Holds: current step (`enum Step { Tiling, Workspaces, Permission, Keys, Config }` with `next`/`index`), the page container, the footer (dots canvas, "Later" text button, primary `PillButton`), a `Ticker` at `TICK` that advances the animation phase, redraws the art canvas of the visible page, and every `POLL_EVERY_TICKS` calls `ffi::ax::is_trusted()`; when it changes it updates step 3 (ring → check, "Allowed" in green, help line hidden, Continue enabled). Page switches cross-fade (`NSAnimationContext::runAnimationGroup`, 0.2 s, `animator().setAlphaValue`). The window's `windowWillClose` (observe `NSWindowWillCloseNotification` with a block on `NSNotificationCenter`) drops the ticker, runs `actions.closed` once, and clears `OPEN`. Return/Enter presses the primary button (`keyEquivalent` on a hidden `NSButton` wired to the same tag, or handle `keyDown:` in the canvas).
- [ ] **Step 3: `pages.rs`**: one `fn` per step returning an `NSView` of `WIDTH × (HEIGHT − footer)`, laid out with frames (no Auto Layout needed at a fixed size):
  - Tiling: `Canvas` drawing `art::tiles` (phase loops: 0 for 0.8 s, rises over 0.7 s, holds 1.5 s, falls back), screen outline `Separator`, tiles `Fill`, focused tile `Label`.
  - Workspaces: a menu bar strip (`Fill`, radius 6) with two dimmed SF Symbols-like dots, the names from `content.workspaces` drawn as text, the pill from `art::pill` drawn under the current name in `Label` with the name in `Background` color; caption "your menu bar".
  - Permission: art (window outline + lock drawn from rects/arcs), title, body, card row (spinner/check, `checker` name: `micwm.app` or "<host> (this terminal)", status line, "Open System Settings" bordered `PillButton`), help line with "Show in Finder" (hidden when the checker is a `Host`; for `Host` the status line reads "Checking <host>, not micwm.app").
  - Keys: rows of `KeyRow` drawn in a `Canvas` inside an `NSScrollView` when more than eight; caps are `stroke` rects with a 2 pt bottom edge and centered `text`; `KeyPart::Text` in `Secondary`; the note under it.
  - Config: three cards per the spec; "Reveal"/"Create from defaults" swaps after a successful create (error text in `systemRed` under the card on failure); "Copy" → "Copied" for 1.5 s via a one-shot `Ticker` cancelled by drop; autostart card with check or "Not set up" + `scripts/install.sh --yes` + Copy.
  - Footer: "Continue" (step 3: disabled until trusted; "Later" visible only on step 3) and "Done" on step 5, which closes the window.
  - "Open System Settings": first click `ffi::ax::request_trust()`, every click `open_url(PRIVACY_ACCESSIBILITY)` falling back to `open_url(PRIVACY)`; constants `PRIVACY_ACCESSIBILITY = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"`, `PRIVACY = "x-apple.systempreferences:com.apple.preference.security"`.
- [ ] **Step 4:** Keep each function ≤100 lines and complexity ≤8 (one builder per card/row). `cargo clippy --all-targets --all-features -- -D warnings`.
- [ ] **Step 5: Look at it.** `cargo build && target/debug/micwm onboarding --here`. `--here` keeps the window in this process (without it, the plan would `open` the user's installed `~/Applications/micwm.app`, an older build). The checker is then the terminal. Nothing talks to the daemon. Set `MICWM_STATE=$SCRATCH/state.json` so the marker goes to the scratchpad. Screenshot each step in light and dark, compare with the mockups, fix spacing.
- [ ] **Step 6:** Commit `Draw the onboarding window`.

### Task 12: Daemon first-run hook

**Files:** Modify `crates/micwm/src/wiring/mod.rs` (only `run_server` and the `Seams`).

- [ ] **Step 1:** Replace `report_permission(backend.trusted(), options.writes);` with

```rust
    let trusted = backend.trusted();
    if !crate::onboarding::first_run(&paths, config.path(), options.writes, trusted) {
        report_permission(trusted, options.writes);
    }
```

The window is created before `MainLoop::run`, which starts `NSApplication`; it appears when the loop runs. The grant watcher (`watch_for_grant`) stays as is, so the daemon starts working on the grant whether or not the window is open.

- [ ] **Step 2:** Test with the dry-run integration tests already in `server/tests.rs` (`cargo test -p micwm`): a dry run never shows the window (`should_show` is false for `DryRun`), so those tests still pass unchanged.
- [ ] **Step 3:** Commit `Show the setup window at the daemon's first start`.

### Task 13: README and final checks

- [ ] **Step 1:** README: a "Setup window" subsection under "First run": what it shows, `micwm onboarding`, that the daemon opens it once when the permission or `init.lua` is missing, the marker file and how to see it again (`micwm onboarding`, or delete `~/.local/state/micwm/onboarded`). Add `onboarding` to the command list in section e.
- [ ] **Step 2:** `cargo fmt --all --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --workspace && cargo deny check` — all pass; paste the summary lines in the final report.
- [ ] **Step 3:** Commit `Document the setup window`.
