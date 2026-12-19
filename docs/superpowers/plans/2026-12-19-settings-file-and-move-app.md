# Settings File and `move-app` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The daemon reads `~/.config/micwm/settings.json` under `init.lua`, and a new `move-app <bundle-id> <workspace>` command moves every window of an app.

**Architecture:** `micwm-config` gains a `SettingsFile` (serde, atomic save) that becomes the base the Lua config is evaluated over, and reports what `init.lua` set as `Locked`. `micwm-core` gains the `move-app` command. The daemon's `FileConfig` loads both files. No window yet: this plan is part 1 of 2 for `docs/superpowers/specs/2026-12-19-settings-panel-design.md`; the settings window is part 2 and builds on the types defined here.

**Tech Stack:** Rust 1.98, `serde`/`serde_json` (already workspace dependencies), `mlua`, `proptest`, `thiserror`.

**Conventions that apply to every task:**

- Run from the repo root on branch `settings-panel`.
- After each task: `cargo fmt`, then `cargo clippy --all-targets --all-features -- -D warnings`, then `prek run` before the commit. Clippy runs with `pedantic`; no `unwrap` outside tests, no wildcard `_ =>` arm on an enum.
- Commit subjects: imperative, at most 72 characters.

## File Structure

| File | Responsibility |
|---|---|
| `crates/core/src/command.rs` | `Command::MoveApp`, its text form and parser |
| `crates/core/src/world/command.rs` | `World::move_app` |
| `crates/core/src/world/tests/workspaces.rs` | behaviour tests of `move-app` |
| `crates/core/src/world/tests/invariants.rs` | `move-app` in the random command stream |
| `crates/config/src/settings_file.rs` (new) | `SettingsFile`, JSON form, validation, `load`, atomic `save`, `over` |
| `crates/config/src/locked.rs` (new) | `Loaded`, `Locked`, `SettingKey` |
| `crates/config/src/context.rs`, `module.rs` | start from a base config; record what `m.set` and `m.rule` set |
| `crates/config/src/lib.rs` | `load_over`, `load_pair`, `LoadError`, `settings_path` |
| `crates/config/src/tests/settings.rs` (new) | tests of all of the above |
| `crates/micwm/src/wiring/config.rs` | `FileConfig` loads the pair |
| `README.md`, `docs/core-api.md`, `crates/core/src/lib.rs`, `crates/micwm/src/cli/args.rs` | documentation of `move-app` and `settings.json` |

---

### Task 1: Parse and print `move-app`

**Files:**
- Modify: `crates/core/src/command.rs`
- Modify: `crates/core/src/world/command.rs` (a temporary arm so the crate compiles)
- Test: `crates/core/src/command/tests.rs`

- [ ] **Step 1: Write the failing tests**

Append to `crates/core/src/command/tests.rs`, above the `fn command() -> impl Strategy` helper:

```rust
#[test]
fn move_app_takes_a_bundle_id_and_a_workspace() {
    let moved = Command::MoveApp {
        app: name("com.spotify.client"),
        workspace: name("9"),
    };
    assert_eq!(parse("move-app com.spotify.client 9"), Ok(moved.clone()));
    assert_eq!(moved.to_string(), "move-app com.spotify.client 9");
    assert_eq!(
        parse("move-app"),
        Err(ParseError::MissingArgument {
            command: "move-app",
            argument: "a bundle ID",
        })
    );
    assert_eq!(
        parse("move-app com.spotify.client"),
        Err(ParseError::MissingArgument {
            command: "move-app",
            argument: "a name",
        })
    );
    assert_eq!(
        parse("move-app a b c"),
        Err(ParseError::UnexpectedArgument(name("c")))
    );
    assert_eq!(
        parse("move-app a focused"),
        Err(ParseError::InvalidName(name("focused")))
    );
}
```

In the same file, add this arm to the `prop_oneof!` of `fn command()`, after the `MoveToWorkspaceFollow` arm:

```rust
        (word(), word()).prop_map(|(app, workspace)| Command::MoveApp { app, workspace }),
```

- [ ] **Step 2: Run the tests to see them fail**

Run: `cargo test -p micwm-core command::tests`
Expected: does not compile, `no variant named MoveApp`.

- [ ] **Step 3: Add the variant, its text and its parser**

In `crates/core/src/command.rs`, add to `enum Command` after `MoveToWorkspaceFollow`:

```rust
    /// `move-app <bundle-id> <workspace>`: send every window of an app to a
    /// workspace. The bundle ID is compared without case.
    MoveApp {
        /// The bundle ID of the app.
        app: String,
        /// The workspace name.
        workspace: String,
    },
```

In `impl fmt::Display for Command`, after the `MoveToWorkspaceFollow` arm:

```rust
            Self::MoveApp { app, workspace } => write!(f, "move-app {app} {workspace}"),
```

In `impl<'a> Arguments<'a>`, after `move_to_workspace`:

```rust
    /// A bundle ID and a workspace name.
    fn move_app(&mut self) -> Result<Command, ParseError> {
        let app = self.next("a bundle ID")?.to_owned();
        let workspace = self.name()?;
        Ok(Command::MoveApp { app, workspace })
    }
```

Change `NAMES` to 15 entries, with `"move-app"` after `"move-to-workspace"`:

```rust
const NAMES: [&str; 15] = [
    "focus",
    "move",
    "swap",
    "resize",
    "zoom",
    "float",
    "split",
    "workspace",
    "move-to-workspace",
    "move-app",
    "layout",
    "close",
    "retile",
    "mode",
    "shortcuts",
];
```

In `fn parse`, after the `"move-to-workspace"` arm:

```rust
        "move-app" => arguments.move_app()?,
```

In `crates/core/src/world/command.rs`, in `World::run`, after the `MoveToWorkspaceFollow` arm (Task 2 replaces the body):

```rust
            Command::MoveApp { app, workspace } => {
                self.move_app(&app, &workspace, out);
                Ok(())
            }
```

and at the end of `impl World` in that file, a stub so the crate compiles:

```rust
    /// `move-app`: sends every window of an app to a workspace.
    fn move_app(&mut self, _app: &str, _workspace: &str, _out: &mut Out) {}
```

- [ ] **Step 4: Run the tests to see them pass**

Run: `cargo test -p micwm-core command::tests`
Expected: PASS, including `display_round_trips`.

- [ ] **Step 5: Commit**

```bash
cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && prek run
git add crates/core/src/command.rs crates/core/src/command/tests.rs crates/core/src/world/command.rs
git commit -m "Parse the move-app command"
```

---

### Task 2: Move an app's windows in the world

**Files:**
- Modify: `crates/core/src/world/command.rs`
- Test: `crates/core/src/world/tests/workspaces.rs`, `crates/core/src/world/tests/invariants.rs`

Rules the code implements:

- Tiled, floating and minimized windows of the app move. Ignored windows and windows in native fullscreen stay.
- A window keeps its tiled or floating state.
- Nothing happens, and no workspace is created, when no window has to move.
- The visible workspace gets a `Focus` effect when its focus changed: its focused window left, or a window arrived.

- [ ] **Step 1: Write the failing tests**

Append to `crates/core/src/world/tests/workspaces.rs`:

```rust
fn app_window(id: u32, app: &str, kind: WindowKind) -> Input {
    Input::WindowAppeared(crate::testing::info(id, app, kind))
}

fn workspace_named(world: &World, name: &str) -> WorkspaceView {
    let mut found = None;
    for workspace in world.workspaces() {
        if workspace.name == name {
            found = Some(workspace);
        }
    }
    found.unwrap()
}

#[test]
fn move_app_sends_every_window_of_the_app_and_keeps_its_state() {
    let mut world = world();
    for (window, app, kind) in [
        (1, "com.example.editor", WindowKind::Tiled),
        (2, "com.example.other", WindowKind::Tiled),
        (3, "com.example.editor", WindowKind::Floating),
    ] {
        world.apply(app_window(window, app, kind)).unwrap();
    }
    let effects = run(&mut world, "move-app COM.Example.Editor web");
    let web = workspace_named(&world, "web");
    assert_eq!(web.tiled, vec![id(1)]);
    assert_eq!(web.floating, vec![id(3)]);
    assert!(!web.visible);
    assert_eq!(tiled(&world, 1), vec![2]);
    assert_eq!(state(&world, 1), WindowState::Tiled);
    assert_eq!(state(&world, 3), WindowState::Floating);
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(focus_effect(&effects), Some(2));
}

#[test]
fn move_app_without_windows_changes_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "move-app com.example.none web"), vec![]);
    assert_eq!(world.revision(), revision);
    assert_eq!(world.workspaces().len(), 1);
}

#[test]
fn move_app_to_the_workspace_the_windows_are_on_changes_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "move-app com.example.app1 1"), vec![]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn move_app_to_the_visible_workspace_tiles_and_focuses_the_window() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    world
        .apply(app_window(2, "com.example.editor", WindowKind::Tiled))
        .unwrap();
    run(&mut world, "workspace 1");
    let effects = run(&mut world, "move-app com.example.editor 1");
    assert_eq!(tiled(&world, 1), vec![1, 2]);
    assert_eq!(tiled(&world, 2), Vec::<u32>::new());
    assert_eq!(focus_effect(&effects), Some(2));
}

#[test]
fn move_app_leaves_ignored_windows_and_takes_minimized_ones() {
    let mut world = world();
    world
        .apply(app_window(1, "com.example.editor", WindowKind::Ignored))
        .unwrap();
    assert_eq!(run(&mut world, "move-app com.example.editor web"), vec![]);

    world
        .apply(app_window(2, "com.example.editor", WindowKind::Tiled))
        .unwrap();
    world
        .apply(Input::NativeStateChanged {
            id: id(2),
            state: NativeState::Minimized,
        })
        .unwrap();
    let effects = run(&mut world, "move-app com.example.editor web");
    let web = workspace_named(&world, "web");
    assert_eq!(world.window(id(2)).unwrap().workspace, web.id);
    assert_eq!(world.window(id(1)).unwrap().workspace, WorkspaceId(1));
    assert_eq!(focus_effect(&effects), None);
}
```

In `crates/core/src/world/tests/invariants.rs`, in `fn command_text()`, add this as the first arm of the final `prop_oneof!` (the one whose first arm is `3 => direction.clone().prop_map(|d| format!("focus {d}"))`):

```rust
        2 => (0u32..3, name.clone())
            .prop_map(|(app, name)| format!("move-app com.example.app{app} {name}")),
```

- [ ] **Step 2: Run the tests to see them fail**

Run: `cargo test -p micwm-core move_app`
Expected: `move_app_sends_every_window_of_the_app_and_keeps_its_state`, `move_app_to_the_visible_workspace_tiles_and_focuses_the_window` and `move_app_leaves_ignored_windows_and_takes_minimized_ones` FAIL (the stub does nothing); the two "changes nothing" tests pass.

- [ ] **Step 3: Implement `move_app`**

Replace the stub in `crates/core/src/world/command.rs` with:

```rust
    /// `move-app`: sends every tiled, floating and minimized window of an app to a
    /// workspace. Ignored windows and windows in native fullscreen stay. Nothing
    /// changes, and no workspace is created, when no window has to move.
    fn move_app(&mut self, app: &str, name: &str, out: &mut Out) {
        let mut target = None;
        for workspace in self.workspaces.values() {
            if workspace.name == name {
                target = Some(workspace.id);
            }
        }
        let mut moving = Vec::new();
        for (id, window) in &self.windows {
            if !window.info.app_id.eq_ignore_ascii_case(app) || Some(window.workspace) == target
            {
                continue;
            }
            match window.state() {
                WindowState::Tiled | WindowState::Floating => {
                    moving.push((*id, window.workspace, Arranged::Yes));
                }
                WindowState::Minimized => moving.push((*id, window.workspace, Arranged::No)),
                WindowState::Fullscreen | WindowState::Ignored => {}
            }
        }
        if moving.is_empty() {
            return;
        }
        let to = self.ensure_workspace(name, out);
        let visible = self.monitor.visible;
        self.assume_native_focus();
        let mut refocus = false;
        for (id, from, arranged) in moving {
            if let Some(workspace) = self.workspaces.get_mut(&from) {
                let had_focus = workspace.detach(id);
                refocus |= had_focus && from == visible;
            }
            if let Some(window) = self.windows.get_mut(&id) {
                window.workspace = to;
            }
            self.attach(id);
            refocus |= to == visible && arranged == Arranged::Yes;
        }
        out.touch();
        if refocus {
            self.focus_moved(visible, Request::Ours, out);
        }
    }
```

Add next to the other private enums at the bottom of the same file (where `Follow` and `Step` are defined):

```rust
/// Whether a window is in a workspace's lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arranged {
    Yes,
    No,
}
```

- [ ] **Step 4: Run the tests to see them pass**

Run: `cargo test -p micwm-core`
Expected: PASS, including the property tests in `world::tests::invariants`, which now issue `move-app`. If an invariant test fails, the printed input sequence ends in a `move-app` command: fix `move_app`, do not change the invariant.

- [ ] **Step 5: Commit**

```bash
cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && prek run
git add crates/core
git commit -m "Move every window of an app with move-app"
```

---

### Task 3: Document `move-app`

**Files:**
- Modify: `crates/core/src/lib.rs` (grammar near line 131, table near line 157)
- Modify: `docs/core-api.md` (grammar near line 241)
- Modify: `crates/micwm/src/cli/args.rs` (`USAGE`)
- Modify: `README.md` (`## Command line`)
- Modify: `docs/superpowers/specs/2026-12-19-settings-panel-design.md`

- [ ] **Step 1: Grammar and table in `crates/core/src/lib.rs`**

After the `move-to-workspace` grammar line add:

```rust
//!           | "move-app" bundle-id name
```

After the `name      = ...` grammar line add:

```rust
//! bundle-id = one word, compared without case
```

After the `move-to-workspace <name> --follow` table row add:

```rust
//! | `move-app <bundle-id> <name>` | Sends every tiled, floating and minimized window of the app there, creating the workspace when a window moves. Ignored windows and windows in native fullscreen stay. An app without windows is not an error. |
```

- [ ] **Step 2: Grammar in `docs/core-api.md`**

After the `move-to-workspace` grammar line add:

```text
          | "move-app" bundle-id name
```

and after the paragraph that ends with "keeps the window focused." add:

```markdown
`move-app <bundle-id> <name>` sends every tiled, floating and minimized window of an
app to a workspace. The bundle ID is compared without case. Ignored windows and windows
in native fullscreen stay where they are.
```

- [ ] **Step 3: `USAGE` in `crates/micwm/src/cli/args.rs`**

After the two `move-to-workspace` lines add:

```text
  move-app <bundle-id> <name>      send every window of an app to a workspace
```

- [ ] **Step 4: `README.md`**

In the `## Command line` example block, after the `micwm move-to-workspace web --follow` line add:

```sh
micwm move-app com.spotify.client 9 # send every Spotify window to workspace 9
```

- [ ] **Step 5: The spec**

In `docs/superpowers/specs/2026-12-19-settings-panel-design.md`, replace the sentence "It moves every managed window of the app to the workspace, keeping each window's tiled or floating state." with:

```markdown
It moves every tiled, floating and minimized window of the app to the workspace,
keeping each window's tiled or floating state. Ignored windows and windows in native
fullscreen stay.
```

- [ ] **Step 6: Check and commit**

Run: `cargo test -p micwm cli && cargo doc -p micwm-core --no-deps`
Expected: PASS, no doc warnings.

```bash
git add crates/core/src/lib.rs docs/core-api.md crates/micwm/src/cli/args.rs README.md docs/superpowers/specs/2026-12-19-settings-panel-design.md
git commit -m "Document move-app"
```

---

### Task 4: `SettingsFile` and its JSON form

**Files:**
- Modify: `crates/config/Cargo.toml`
- Create: `crates/config/src/settings_file.rs`
- Modify: `crates/config/src/module.rs` (make `border_color` crate-visible)
- Modify: `crates/config/src/lib.rs`
- Create: `crates/config/src/tests/settings.rs`
- Modify: `crates/config/src/tests/mod.rs`

- [ ] **Step 1: Dependencies**

In `crates/config/Cargo.toml`:

```toml
[dependencies]
micwm-core.workspace = true
mlua = { version = "=0.12.3", default-features = false, features = ["lua54", "vendored"] }
serde.workspace = true
serde_json.workspace = true
thiserror.workspace = true

[dev-dependencies]
proptest.workspace = true
```

- [ ] **Step 2: Write the failing tests**

Create `crates/config/src/tests/settings.rs`:

```rust
//! `settings.json`: its JSON form, saving, and its place under `init.lua`.

use std::collections::BTreeMap;

use micwm_core::{BorderColor, BorderStyle, LayoutKind, UpdateCheck};

use crate::{AppWorkspaces, SettingsErrorKind, SettingsFile};

fn parse(text: &str) -> Result<SettingsFile, SettingsErrorKind> {
    SettingsFile::from_json(text)
}

fn invalid(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn a_file_with_only_a_version_is_the_defaults() {
    assert_eq!(parse(r#"{ "version": 1 }"#), Ok(SettingsFile::default()));
}

#[test]
fn every_key_is_read() {
    let text = r##"{
        "version": 1,
        "gaps": 12,
        "default_layout": "niri",
        "update_check": "manual",
        "border": { "width": 4, "radius": 20, "color": "#FF8800" },
        "app_workspaces": {
            "enabled": true,
            "apps": { "com.Spotify.client": "9", "com.apple.Safari": "web" }
        }
    }"##;
    let apps = BTreeMap::from([
        ("com.apple.safari".to_owned(), "web".to_owned()),
        ("com.spotify.client".to_owned(), "9".to_owned()),
    ]);
    let expected = SettingsFile {
        gaps: Some(12),
        default_layout: Some(LayoutKind::Niri),
        update_check: Some(UpdateCheck::Manual),
        border: Some(BorderStyle {
            width: 4,
            radius: 20,
            color: BorderColor::Rgb {
                red: 255,
                green: 136,
                blue: 0,
            },
        }),
        app_workspaces: AppWorkspaces {
            enabled: true,
            apps,
        },
    };
    assert_eq!(parse(text), Ok(expected));
}

#[test]
fn a_null_border_and_an_empty_border_differ() {
    let none = parse(r#"{ "version": 1, "border": null }"#).unwrap();
    assert_eq!(none.border, None);
    let default = parse(r#"{ "version": 1, "border": {} }"#).unwrap();
    assert_eq!(default.border, Some(BorderStyle::default()));
}

#[test]
fn each_mistake_is_an_error_that_names_it() {
    let cases = [
        ("{", "EOF"),
        (r#"{ "gaps": 8 }"#, "version"),
        (r#"{ "version": 2 }"#, "version 2 is not supported"),
        (r#"{ "version": 1, "gap": 8 }"#, "unknown field `gap`"),
        (r#"{ "version": 1, "gaps": "8" }"#, "invalid type"),
        (r#"{ "version": 1, "gaps": -1 }"#, "invalid value"),
        (r#"{ "version": 1, "default_layout": "grid" }"#, "`default_layout` is `grid`"),
        (r#"{ "version": 1, "update_check": "hourly" }"#, "`update_check` is `hourly`"),
        (r#"{ "version": 1, "border": { "width": 0 } }"#, "`border.width` is `0`"),
        (r#"{ "version": 1, "border": { "width": 21 } }"#, "`border.width` is `21`"),
        (r#"{ "version": 1, "border": { "radius": 41 } }"#, "`border.radius` is `41`"),
        (r#"{ "version": 1, "border": { "color": "red" } }"#, "`border.color` is `red`"),
        (r#"{ "version": 1, "border": { "colour": "accent" } }"#, "unknown field `colour`"),
        (
            r#"{ "version": 1, "app_workspaces": { "apps": { "": "1" } } }"#,
            "a bundle ID",
        ),
        (
            r#"{ "version": 1, "app_workspaces": { "apps": { "a.b": "focused" } } }"#,
            "the workspace of `a.b` is `focused`",
        ),
        (
            r#"{ "version": 1, "app_workspaces": { "apps": { "a.B": "1", "A.b": "2" } } }"#,
            "`a.b` is listed twice",
        ),
    ];
    for (text, detail) in cases {
        let message = invalid(text);
        assert!(message.contains(detail), "{text}: {message}");
    }
}

#[test]
fn printing_then_parsing_returns_the_same_settings() {
    let file = SettingsFile {
        gaps: Some(0),
        default_layout: Some(LayoutKind::Bsp),
        update_check: Some(UpdateCheck::Daily),
        border: Some(BorderStyle::default()),
        app_workspaces: AppWorkspaces {
            enabled: false,
            apps: BTreeMap::from([("com.apple.finder".to_owned(), "1".to_owned())]),
        },
    };
    let text = file.to_json().unwrap();
    assert!(text.starts_with("{\n  \"version\": 1,"), "{text}");
    assert!(text.ends_with("}\n"), "{text}");
    assert_eq!(parse(&text), Ok(file));
    assert_eq!(
        SettingsFile::default().to_json().unwrap(),
        "{\n  \"version\": 1\n}\n"
    );
}
```

Add to `crates/config/src/tests/mod.rs`, in the `mod` list:

```rust
mod settings;
```

- [ ] **Step 3: Run the tests to see them fail**

Run: `cargo test -p micwm-config settings`
Expected: does not compile, `SettingsFile` is not found.

- [ ] **Step 4: Implement**

In `crates/config/src/module.rs` change `fn border_color` to `pub(crate) fn border_color` (body unchanged).

Create `crates/config/src/settings_file.rs`:

```rust
//! `settings.json`: settings as data, written by the settings window.
//!
//! The file is the base `init.lua` is evaluated over. See [`crate::load_pair`].

use std::collections::BTreeMap;
use std::io;

use micwm_core::target::is_name;
use micwm_core::{BorderColor, BorderStyle, Config, LayoutKind, Rule, UpdateCheck};
use serde::{Deserialize, Serialize};

use crate::module::border_color;

/// The only `version` this crate reads and writes.
pub const SETTINGS_VERSION: u32 = 1;

/// The file's name, next to `init.lua`.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

const WORKSPACE_NAME: &str =
    "a workspace name (one word without `:`, not `focused`, no leading `#`)";

/// The settings of one `settings.json`. A `None` means the key is absent and the
/// built-in default applies; `border: None` also means no border.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsFile {
    /// Points around the screen edge and between tiled windows.
    pub gaps: Option<u32>,
    /// The layout of new workspaces.
    pub default_layout: Option<LayoutKind>,
    /// The background release-check policy.
    pub update_check: Option<UpdateCheck>,
    /// The ring around the focused window.
    pub border: Option<BorderStyle>,
    /// Apps assigned to workspaces.
    pub app_workspaces: AppWorkspaces,
}

/// Apps assigned to workspaces, and whether the assignments apply.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppWorkspaces {
    /// Whether the assignments become rules.
    pub enabled: bool,
    /// The workspace name of each app, by lower-cased bundle ID.
    pub apps: BTreeMap<String, String>,
}

/// Why a `settings.json` could not be read or written, and which file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {kind}")]
pub struct SettingsError {
    /// The file.
    pub path: String,
    /// What went wrong.
    pub kind: SettingsErrorKind,
}

impl SettingsError {
    /// Whether the file does not exist.
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        if let SettingsErrorKind::Read { kind, .. } = &self.kind {
            *kind == io::ErrorKind::NotFound
        } else {
            false
        }
    }
}

/// What went wrong with a `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsErrorKind {
    /// The file could not be read.
    #[error("cannot read the file: {message}")]
    Read {
        /// The kind of I/O error.
        kind: io::ErrorKind,
        /// The message of the I/O error.
        message: String,
    },
    /// The file could not be written.
    #[error("cannot write the file: {message}")]
    Write {
        /// The message of the I/O error.
        message: String,
    },
    /// The text is not JSON of the expected shape: a syntax error, an unknown key, a
    /// missing `version`, or a value of the wrong type.
    #[error("{0}")]
    Json(String),
    /// The file has a `version` this crate does not read.
    #[error("version {0} is not supported; this micwm reads version {SETTINGS_VERSION}")]
    Version(u32),
    /// A value has the right type and is not acceptable.
    #[error("{what} is `{value}`, expected {expected}")]
    Invalid {
        /// The key, in words.
        what: String,
        /// The value as text.
        value: String,
        /// What is accepted, in words.
        expected: &'static str,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gaps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update_check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    border: Option<RawBorder>,
    #[serde(default, skip_serializing_if = "RawApps::is_default")]
    app_workspaces: RawApps,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBorder {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radius: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApps {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    apps: BTreeMap<String, String>,
}

impl RawApps {
    fn is_default(&self) -> bool {
        !self.enabled && self.apps.is_empty()
    }
}

fn invalid(what: &str, value: &str, expected: &'static str) -> SettingsErrorKind {
    SettingsErrorKind::Invalid {
        what: what.to_owned(),
        value: value.to_owned(),
        expected,
    }
}

fn update_check(text: &str) -> Result<UpdateCheck, SettingsErrorKind> {
    match text {
        "daily" => Ok(UpdateCheck::Daily),
        "manual" => Ok(UpdateCheck::Manual),
        other => Err(invalid("`update_check`", other, "\"daily\" or \"manual\"")),
    }
}

const fn update_check_name(check: UpdateCheck) -> &'static str {
    match check {
        UpdateCheck::Daily => "daily",
        UpdateCheck::Manual => "manual",
    }
}

fn ranged(
    value: Option<u32>,
    default: u32,
    range: &std::ops::RangeInclusive<u32>,
    names: (&str, &'static str),
) -> Result<u32, SettingsErrorKind> {
    let value = value.unwrap_or(default);
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(invalid(names.0, &value.to_string(), names.1))
    }
}

fn border(raw: RawBorder) -> Result<BorderStyle, SettingsErrorKind> {
    let default = BorderStyle::default();
    let color = match raw.color {
        Some(text) => border_color(&text)
            .ok_or_else(|| invalid("`border.color`", &text, "\"accent\" or \"#rrggbb\""))?,
        None => default.color,
    };
    Ok(BorderStyle {
        width: ranged(
            raw.width,
            default.width,
            &BorderStyle::WIDTHS,
            ("`border.width`", "1 to 20"),
        )?,
        radius: ranged(
            raw.radius,
            default.radius,
            &BorderStyle::RADII,
            ("`border.radius`", "0 to 40"),
        )?,
        color,
    })
}

fn color_text(color: BorderColor) -> String {
    match color {
        BorderColor::Accent => "accent".to_owned(),
        BorderColor::Rgb { red, green, blue } => format!("#{red:02x}{green:02x}{blue:02x}"),
    }
}

fn apps(raw: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, SettingsErrorKind> {
    let mut apps = BTreeMap::new();
    for (app, workspace) in raw {
        if app.is_empty() {
            return Err(invalid("a key of `app_workspaces.apps`", &app, "a bundle ID"));
        }
        if !is_name(&workspace) {
            let what = format!("the workspace of `{app}`");
            return Err(invalid(&what, &workspace, WORKSPACE_NAME));
        }
        let app = app.to_ascii_lowercase();
        if apps.insert(app.clone(), workspace).is_some() {
            let message = format!("`{app}` is listed twice in `app_workspaces.apps`");
            return Err(SettingsErrorKind::Json(message));
        }
    }
    Ok(apps)
}

impl SettingsFile {
    /// Reads the text of a `settings.json`.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Json`] for text that is not JSON, an unknown key, a missing
    /// `version`, a value of the wrong type, and an app listed twice;
    /// [`SettingsErrorKind::Version`] for another version;
    /// [`SettingsErrorKind::Invalid`] for a value out of range.
    pub fn from_json(text: &str) -> Result<Self, SettingsErrorKind> {
        let raw: Raw = serde_json::from_str(text)
            .map_err(|error| SettingsErrorKind::Json(error.to_string()))?;
        if raw.version != SETTINGS_VERSION {
            return Err(SettingsErrorKind::Version(raw.version));
        }
        let default_layout = match raw.default_layout {
            Some(text) => Some(
                text.parse::<LayoutKind>()
                    .map_err(|_| invalid("`default_layout`", &text, "\"bsp\" or \"niri\""))?,
            ),
            None => None,
        };
        let update_check = match raw.update_check {
            Some(text) => Some(update_check(&text)?),
            None => None,
        };
        let border = match raw.border {
            Some(raw) => Some(border(raw)?),
            None => None,
        };
        Ok(Self {
            gaps: raw.gaps,
            default_layout,
            update_check,
            border,
            app_workspaces: AppWorkspaces {
                enabled: raw.app_workspaces.enabled,
                apps: apps(raw.app_workspaces.apps)?,
            },
        })
    }

    /// The text of the file: indented JSON that ends with a newline.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Json`] when serialization fails.
    pub fn to_json(&self) -> Result<String, SettingsErrorKind> {
        let raw = Raw {
            version: SETTINGS_VERSION,
            gaps: self.gaps,
            default_layout: self.default_layout.map(|kind| kind.to_string()),
            update_check: self
                .update_check
                .map(|check| update_check_name(check).to_owned()),
            border: self.border.map(|style| RawBorder {
                width: Some(style.width),
                radius: Some(style.radius),
                color: Some(color_text(style.color)),
            }),
            app_workspaces: RawApps {
                enabled: self.app_workspaces.enabled,
                apps: self.app_workspaces.apps.clone(),
            },
        };
        let mut text = serde_json::to_string_pretty(&raw)
            .map_err(|error| SettingsErrorKind::Json(error.to_string()))?;
        text.push('\n');
        Ok(text)
    }

    /// The rules the assignments stand for: none unless they are enabled.
    #[must_use]
    pub fn rules(&self) -> Vec<Rule> {
        let mut rules = Vec::new();
        if self.app_workspaces.enabled {
            for (app, workspace) in &self.app_workspaces.apps {
                rules.push(Rule {
                    app: app.clone(),
                    float: None,
                    workspace: Some(workspace.clone()),
                });
            }
        }
        rules
    }

    /// `config` with this file's settings in place of its own and this file's rules
    /// before its own.
    #[must_use]
    pub fn over(&self, mut config: Config) -> Config {
        if let Some(gaps) = self.gaps {
            config.settings.gaps = gaps;
        }
        if let Some(layout) = self.default_layout {
            config.settings.default_layout = layout;
        }
        if let Some(check) = self.update_check {
            config.settings.update_check = check;
        }
        config.settings.border = self.border;
        let mut rules = self.rules();
        rules.append(&mut config.rules);
        config.rules = rules;
        config
    }
}
```

Note on `"border": null` and `"border": {}`: serde reads `null` and an absent key as `None`, and `{}` as `Some(RawBorder { all None })`, which `border` turns into `BorderStyle::default()`.

In `crates/config/src/lib.rs`, add `mod settings_file;` to the `mod` list and, after the `pub use crate::error::...` line:

```rust
pub use crate::settings_file::{
    AppWorkspaces, SETTINGS_FILE_NAME, SETTINGS_VERSION, SettingsError, SettingsErrorKind,
    SettingsFile,
};
```

- [ ] **Step 5: Run the tests to see them pass**

Run: `cargo test -p micwm-config settings`
Expected: PASS. If a case of `each_mistake_is_an_error_that_names_it` fails only because `serde_json` words a message differently (`EOF`, `invalid type`, `invalid value`), print the message and put serde's actual wording in the test's `detail`; the other details come from this crate and must match as written.

- [ ] **Step 6: Commit**

```bash
cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && prek run
git add Cargo.lock crates/config
git commit -m "Read and print settings.json"
```

---

### Task 5: Load and save the file

**Files:**
- Modify: `crates/config/src/settings_file.rs`
- Test: `crates/config/src/tests/settings.rs`

- [ ] **Step 1: Write the failing tests**

Append to `crates/config/src/tests/settings.rs`:

```rust
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, process};

use micwm_core::target::is_name;
use proptest::prelude::*;

use crate::SettingsError;

/// A directory that is removed when dropped.
pub(super) struct TempDir(pub(super) PathBuf);

impl TempDir {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "micwm-config-test-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_missing_file_is_not_found() {
    let dir = TempDir::new();
    let error = SettingsFile::load(&dir.0.join("settings.json")).unwrap_err();
    assert!(error.is_not_found(), "{error}");
}

#[test]
fn a_broken_file_names_its_path() {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    fs::write(&path, r#"{ "version": 3 }"#).unwrap();
    let error = SettingsFile::load(&path).unwrap_err();
    assert!(!error.is_not_found());
    assert_eq!(
        error,
        SettingsError {
            path: path.display().to_string(),
            kind: SettingsErrorKind::Version(3),
        }
    );
    assert!(
        error
            .to_string()
            .starts_with(&format!("{}: version 3", path.display()))
    );
}

#[test]
fn saving_creates_the_directory_and_leaves_no_temporary_file() {
    let dir = TempDir::new();
    let folder = dir.0.join("micwm");
    let path = folder.join("settings.json");
    let file = SettingsFile {
        gaps: Some(4),
        ..SettingsFile::default()
    };
    file.save(&path).unwrap();
    assert_eq!(SettingsFile::load(&path), Ok(file));
    let mut names = Vec::new();
    for entry in fs::read_dir(&folder).unwrap() {
        names.push(entry.unwrap().file_name());
    }
    assert_eq!(names, vec!["settings.json"]);
}

#[test]
fn a_failed_save_says_why_and_keeps_the_old_file() {
    let dir = TempDir::new();
    // A regular file where the directory should be.
    let blocker = dir.0.join("blocker");
    fs::write(&blocker, "x").unwrap();
    let error = SettingsFile::default()
        .save(&blocker.join("settings.json"))
        .unwrap_err();
    let SettingsErrorKind::Write { .. } = error.kind else {
        panic!("not a write error: {error}");
    };
    assert!(error.to_string().contains("cannot write the file"));
    assert_eq!(fs::read_to_string(&blocker).unwrap(), "x");
}

fn settings_file() -> impl Strategy<Value = SettingsFile> {
    let layout = prop::sample::select(vec![LayoutKind::Bsp, LayoutKind::Niri]);
    let check = prop::sample::select(vec![UpdateCheck::Daily, UpdateCheck::Manual]);
    let color = prop_oneof![
        Just(BorderColor::Accent),
        any::<(u8, u8, u8)>().prop_map(|(red, green, blue)| BorderColor::Rgb { red, green, blue }),
    ];
    let border = (1u32..=20, 0u32..=40, color).prop_map(|(width, radius, color)| BorderStyle {
        width,
        radius,
        color,
    });
    let workspace = "[a-z0-9]{1,8}".prop_filter("a workspace name", |name| is_name(name));
    let apps = prop::collection::btree_map("[a-z][a-z0-9.]{0,20}", workspace, 0..5);
    (
        prop::option::of(any::<u32>()),
        prop::option::of(layout),
        prop::option::of(check),
        prop::option::of(border),
        any::<bool>(),
        apps,
    )
        .prop_map(
            |(gaps, default_layout, update_check, border, enabled, apps)| SettingsFile {
                gaps,
                default_layout,
                update_check,
                border,
                app_workspaces: AppWorkspaces { enabled, apps },
            },
        )
}

proptest! {
    #[test]
    fn saving_then_loading_returns_the_same_settings(file in settings_file()) {
        let dir = TempDir::new();
        let path = dir.0.join("settings.json");
        file.save(&path).unwrap();
        prop_assert_eq!(SettingsFile::load(&path), Ok(file));
    }
}
```

- [ ] **Step 2: Run the tests to see them fail**

Run: `cargo test -p micwm-config settings`
Expected: does not compile, no `load` or `save` on `SettingsFile`.

- [ ] **Step 3: Implement `load` and `save`**

In `crates/config/src/settings_file.rs` add to the imports:

```rust
use std::fs;
use std::path::Path;
use std::process;
```

and add to `impl SettingsFile`:

```rust
    /// Reads the file at `path`.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Read`] when the file cannot be read (see
    /// [`SettingsError::is_not_found`]), otherwise as [`SettingsFile::from_json`].
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        let fail = |kind| SettingsError {
            path: path.display().to_string(),
            kind,
        };
        let text = fs::read_to_string(path).map_err(|error| {
            fail(SettingsErrorKind::Read {
                kind: error.kind(),
                message: error.to_string(),
            })
        })?;
        Self::from_json(&text).map_err(fail)
    }

    /// Writes the file at `path`, creating its directory. The text goes to a temporary
    /// file in the same directory that is then renamed, so a reader sees the old file
    /// or the new one and never a part of it.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Write`] when the directory or the file cannot be written;
    /// the file at `path` is then as it was.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let fail = |kind| SettingsError {
            path: path.display().to_string(),
            kind,
        };
        let text = self.to_json().map_err(fail)?;
        let temporary = path.with_extension(format!("json.tmp-{}", process::id()));
        let written = write_then_rename(path, &temporary, &text);
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written.map_err(|error| {
            fail(SettingsErrorKind::Write {
                message: error.to_string(),
            })
        })
    }
```

and, outside the `impl`:

```rust
fn write_then_rename(path: &Path, temporary: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(temporary, text)?;
    fs::rename(temporary, path)
}
```

- [ ] **Step 4: Run the tests to see them pass**

Run: `cargo test -p micwm-config settings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && prek run
git add crates/config
git commit -m "Load settings.json and save it atomically"
```

---

### Task 6: Evaluate `init.lua` over the file and report what it locks

**Files:**
- Create: `crates/config/src/locked.rs`
- Modify: `crates/config/src/context.rs`, `crates/config/src/module.rs`, `crates/config/src/lib.rs`
- Test: `crates/config/src/tests/settings.rs`

- [ ] **Step 1: Write the failing tests**

Append to `crates/config/src/tests/settings.rs`:

```rust
use std::collections::BTreeSet;

use micwm_core::Rule;

use crate::{Loaded, Locked, SettingKey, default_config, load_over, load_pair, settings_path};

fn assigned() -> SettingsFile {
    SettingsFile {
        gaps: Some(20),
        default_layout: Some(LayoutKind::Niri),
        update_check: Some(UpdateCheck::Manual),
        border: Some(BorderStyle::default()),
        app_workspaces: AppWorkspaces {
            enabled: true,
            apps: BTreeMap::from([("com.spotify.client".to_owned(), "9".to_owned())]),
        },
    }
}

fn over(file: &SettingsFile, lua: &str) -> Loaded {
    load_over(file, &format!("local m = require('micwm')\n{lua}"), "test.lua").unwrap()
}

fn rule(app: &str, workspace: &str) -> Rule {
    Rule {
        app: app.to_owned(),
        float: None,
        workspace: Some(workspace.to_owned()),
    }
}

#[test]
fn the_file_replaces_the_defaults_and_locks_nothing() {
    let loaded = over(&assigned(), "");
    assert_eq!(loaded.config.settings.gaps, 20);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    assert_eq!(loaded.config.settings.update_check, UpdateCheck::Manual);
    assert_eq!(loaded.config.settings.border, Some(BorderStyle::default()));
    assert_eq!(loaded.config.rules, vec![rule("com.spotify.client", "9")]);
    assert_eq!(loaded.locked, Locked::default());
}

#[test]
fn init_lua_wins_and_locks_what_it_sets() {
    let lua = "m.set { gaps = 2, border = false }\n\
               m.rule { app = 'com.Spotify.client', workspace = 'media' }\n\
               m.rule { app = 'com.apple.finder', float = true }";
    let loaded = over(&assigned(), lua);
    assert_eq!(loaded.config.settings.gaps, 2);
    assert_eq!(loaded.config.settings.border, None);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    // Later rules win, so the rule of init.lua decides.
    assert_eq!(loaded.config.rules[0], rule("com.spotify.client", "9"));
    assert_eq!(loaded.config.rules[1], rule("com.Spotify.client", "media"));
    assert_eq!(
        loaded.locked,
        Locked {
            settings: BTreeSet::from([SettingKey::Gaps, SettingKey::Border]),
            apps: BTreeSet::from(["com.spotify.client".to_owned()]),
        }
    );
}

#[test]
fn every_set_field_has_its_key() {
    let lua = "m.set { gaps = 1, default_layout = 'bsp', update_check = 'daily', border = true }";
    let keys = [
        SettingKey::Gaps,
        SettingKey::DefaultLayout,
        SettingKey::UpdateCheck,
        SettingKey::Border,
    ];
    assert_eq!(
        over(&SettingsFile::default(), lua).locked.settings,
        BTreeSet::from(keys)
    );
}

#[test]
fn disabled_assignments_stay_in_the_file_and_make_no_rules() {
    let mut file = assigned();
    file.app_workspaces.enabled = false;
    assert!(over(&file, "").config.rules.is_empty());
    assert_eq!(file.app_workspaces.apps.len(), 1);
}

#[test]
fn the_pair_loads_with_either_file_missing() {
    let dir = TempDir::new();
    let init = dir.0.join("init.lua");
    let settings = settings_path(&init);
    assert_eq!(settings, dir.0.join("settings.json"));

    // Neither file: the built-in defaults.
    let loaded = load_pair(&init, &settings).unwrap();
    assert_eq!(loaded.config, default_config());
    assert_eq!(loaded.locked, Locked::default());

    // Only settings.json: the built-in keys with the file's settings, nothing locked.
    assigned().save(&settings).unwrap();
    let loaded = load_pair(&init, &settings).unwrap();
    assert_eq!(loaded.config.settings.gaps, 20);
    assert_eq!(loaded.config.bindings, default_config().bindings);
    assert_eq!(loaded.config.rules, vec![rule("com.spotify.client", "9")]);
    assert_eq!(loaded.locked, Locked::default());

    // Both: init.lua over the file.
    fs::write(&init, "require('micwm').set { gaps = 3 }\n").unwrap();
    let loaded = load_pair(&init, &settings).unwrap();
    assert_eq!(loaded.config.settings.gaps, 3);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    assert_eq!(loaded.locked.settings, BTreeSet::from([SettingKey::Gaps]));

    // Only init.lua.
    fs::remove_file(&settings).unwrap();
    assert_eq!(load_pair(&init, &settings).unwrap().config.settings.gaps, 3);
}

#[test]
fn the_pair_fails_on_a_broken_file_of_either_kind() {
    let dir = TempDir::new();
    let init = dir.0.join("init.lua");
    let settings = settings_path(&init);
    fs::write(&settings, "{").unwrap();
    let message = load_pair(&init, &settings).unwrap_err().to_string();
    assert!(message.starts_with(&settings.display().to_string()), "{message}");

    fs::remove_file(&settings).unwrap();
    fs::write(&init, "require('micwm').bind('alt-q', 'clsoe')\n").unwrap();
    let message = load_pair(&init, &settings).unwrap_err().to_string();
    assert!(message.starts_with(&format!("{}:1: ", init.display())), "{message}");

    // A directory exists and cannot be read as a file.
    let message = load_pair(&dir.0, &settings).unwrap_err().to_string();
    assert!(message.contains("cannot read the file"), "{message}");
}
```

- [ ] **Step 2: Run the tests to see them fail**

Run: `cargo test -p micwm-config settings`
Expected: does not compile, `Loaded`, `load_over`, `load_pair`, `settings_path` are not found.

- [ ] **Step 3: `Loaded`, `Locked`, `SettingKey`**

Create `crates/config/src/locked.rs`:

```rust
//! What a load returns besides the config: what `init.lua` set by itself.

use std::collections::BTreeSet;

use micwm_core::Config;

/// A setting that both `settings.json` and `m.set` can assign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingKey {
    /// `gaps`.
    Gaps,
    /// `default_layout`.
    DefaultLayout,
    /// `update_check`.
    UpdateCheck,
    /// `border`.
    Border,
}

/// What `init.lua` set, and `settings.json` therefore cannot change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Locked {
    /// The settings an `m.set` call assigned.
    pub settings: BTreeSet<SettingKey>,
    /// The lower-cased bundle IDs of the apps an `m.rule` call sent to a workspace.
    pub apps: BTreeSet<String>,
}

/// A loaded configuration and what `init.lua` locked in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// The configuration.
    pub config: Config,
    /// What `init.lua` set.
    pub locked: Locked,
}
```

- [ ] **Step 4: Start the builder from a base and record locks**

In `crates/config/src/context.rs`:

Add `use crate::locked::{Loaded, Locked};` and add a field to `Builder`:

```rust
    /// What the config set by itself so far.
    pub(crate) locked: Locked,
```

Replace `Context::new` with:

```rust
    /// A load that starts from `base`.
    pub(crate) fn new(chunk: &str, base: Config) -> Self {
        let builder = Builder {
            config: base,
            ..Builder::default()
        };
        Self {
            chunk: chunk.to_owned(),
            builder: RefCell::new(builder),
        }
    }
```

Replace `finish` with:

```rust
    /// Ends the load: checks what can only be known at the end of the file and hands
    /// out the config with what the file locked.
    pub(crate) fn finish(&self) -> Result<Loaded, ConfigError> {
        let builder = self.builder.take();
        for (mode, line) in builder.mode_targets {
            if !builder.config.has_mode(&mode) {
                return Err(self.config_error(line, ErrorKind::UnknownMode(mode)));
            }
        }
        Ok(Loaded {
            config: builder.config,
            locked: builder.locked,
        })
    }
```

In `crates/config/src/module.rs`:

Add `use crate::locked::SettingKey;`. Replace `fn set` with:

```rust
fn set(reader: &Reader, argument: &Value) -> mlua::Result<()> {
    let mut settings = reader.ctx.builder.borrow().config.settings.clone();
    let mut keys = Vec::new();
    for (field, value) in reader.fields(argument, "set", SET_FIELDS)? {
        let what = format!("`{field}` in `set`");
        if field == "gaps" {
            let number = reader.integer(&value, &what)?;
            let expected = "a whole number from 0 to 4294967295";
            settings.gaps = u32::try_from(number)
                .map_err(|_| reader.invalid(&what, &number.to_string(), expected))?;
            keys.push(SettingKey::Gaps);
        } else if field == "border" {
            settings.border = border(reader, &value)?;
            keys.push(SettingKey::Border);
        } else if field == "update_check" {
            let text = reader.string(&value, &what)?;
            settings.update_check = match text.as_str() {
                "daily" => UpdateCheck::Daily,
                "manual" => UpdateCheck::Manual,
                other => return Err(reader.invalid(&what, other, "\"daily\" or \"manual\"")),
            };
            keys.push(SettingKey::UpdateCheck);
        } else {
            let text = reader.string(&value, &what)?;
            settings.default_layout = text
                .parse::<LayoutKind>()
                .map_err(|_| reader.invalid(&what, &text, "\"bsp\" or \"niri\""))?;
            keys.push(SettingKey::DefaultLayout);
        }
    }
    let mut builder = reader.ctx.builder.borrow_mut();
    builder.config.settings = settings;
    builder.locked.settings.extend(keys);
    Ok(())
}
```

At the end of `fn rule`, replace the last two statements (`reader.ctx.builder.borrow_mut().config.rules.push(rule); Ok(())`) with:

```rust
    let mut builder = reader.ctx.builder.borrow_mut();
    if rule.workspace.is_some() {
        builder.locked.apps.insert(rule.app.to_ascii_lowercase());
    }
    builder.config.rules.push(rule);
    Ok(())
```

- [ ] **Step 5: `load_over`, `load_pair`, `settings_path`**

In `crates/config/src/lib.rs`:

Add `mod locked;` to the `mod` list, `use std::io;` to the imports, and after the existing `pub use` lines:

```rust
pub use crate::locked::{Loaded, Locked, SettingKey};
```

Replace `load` and `load_str` with:

```rust
/// Loads the config file at `path`, without a `settings.json`.
///
/// # Errors
///
/// [`ErrorKind::Read`] when the file cannot be read (see
/// [`ConfigError::is_not_found`]), otherwise as [`load_str`].
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let chunk_name = path.display().to_string();
    match fs::read_to_string(path) {
        Ok(source) => load_str(&source, &chunk_name),
        Err(error) => Err(read_error(chunk_name, &error)),
    }
}

fn read_error(chunk: String, error: &io::Error) -> ConfigError {
    ConfigError {
        chunk,
        line: None,
        kind: ErrorKind::Read {
            kind: error.kind(),
            message: error.to_string(),
        },
    }
}

/// Evaluates `source` as a config. `chunk_name` names it in errors.
///
/// # Errors
///
/// A [`ConfigError`] for Lua syntax and runtime errors, for anything the `micwm`
/// module rejects, and for a config that exceeds the instruction or memory limit.
pub fn load_str(source: &str, chunk_name: &str) -> Result<Config, ConfigError> {
    load_over(&SettingsFile::default(), source, chunk_name).map(|loaded| loaded.config)
}

/// Evaluates `source` over the settings and rules of `file`: `m.set` replaces the
/// file's settings, and the file's rules come before those of `m.rule`, which win.
///
/// # Errors
///
/// As [`load_str`].
pub fn load_over(
    file: &SettingsFile,
    source: &str,
    chunk_name: &str,
) -> Result<Loaded, ConfigError> {
    let ctx = Rc::new(Context::new(chunk_name, file.over(Config::default())));
    evaluate(source, &ctx).map_err(|error| convert::from_lua(chunk_name, &error))?;
    ctx.finish()
}

/// Why [`load_pair`] failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// `init.lua` has an error.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// `settings.json` has an error.
    #[error(transparent)]
    Settings(#[from] SettingsError),
}

/// Loads `settings.json` and `init.lua` together: the built-in defaults, then the
/// settings file, then `init.lua`. Either file may be missing. Without `init.lua` the
/// built-in keys are used and nothing is locked.
///
/// # Errors
///
/// [`LoadError::Settings`] for a settings file that exists and cannot be used,
/// [`LoadError::Config`] for an `init.lua` that exists and cannot be used.
pub fn load_pair(init_lua: &Path, settings: &Path) -> Result<Loaded, LoadError> {
    let file = match SettingsFile::load(settings) {
        Ok(file) => file,
        Err(error) if error.is_not_found() => SettingsFile::default(),
        Err(error) => return Err(error.into()),
    };
    let chunk_name = init_lua.display().to_string();
    match fs::read_to_string(init_lua) {
        Ok(source) => Ok(load_over(&file, &source, &chunk_name)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Loaded {
            config: file.over(default_config()),
            locked: Locked::default(),
        }),
        Err(error) => Err(read_error(chunk_name, &error).into()),
    }
}

/// The `settings.json` that belongs to an `init.lua`: the file next to it.
#[must_use]
pub fn settings_path(init_lua: &Path) -> PathBuf {
    init_lua.with_file_name(SETTINGS_FILE_NAME)
}
```

Add to the crate docs at the top of `lib.rs`, before `# Validation`:

```rust
//! # `settings.json`
//!
//! [`load_pair`] reads a [`SettingsFile`] next to `init.lua` first. Its settings
//! replace the built-in defaults and `m.set` replaces them in turn; its app
//! assignments become rules that come before those of `m.rule`. [`Loaded::locked`]
//! says what `init.lua` set, for a user interface that edits the file.
//!
```

- [ ] **Step 6: Run the tests to see them pass**

Run: `cargo test -p micwm-config`
Expected: PASS, the old tests included (`load_str` behaves as before: `SettingsFile::default().over(Config::default())` is `Config::default()`).

- [ ] **Step 7: Commit**

```bash
cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && prek run
git add crates/config
git commit -m "Evaluate init.lua over settings.json"
```

---

### Task 7: The daemon loads the pair

**Files:**
- Modify: `crates/micwm/src/wiring/config.rs`

- [ ] **Step 1: Write the failing tests**

Add to the `tests` module of `crates/micwm/src/wiring/config.rs`:

```rust
    #[test]
    fn settings_json_next_to_the_config_is_read_under_it() {
        let dir = TempDir::new();
        let path = dir.path().join("init.lua");
        let source = FileConfig::at(Some(path.clone().into_os_string()));
        assert_eq!(source.settings_path(), dir.path().join("settings.json"));

        fs::write(source.settings_path(), r#"{ "version": 1, "gaps": 20 }"#).unwrap();
        let config = source.load().unwrap();
        assert_eq!(config.settings.gaps, 20);
        assert_eq!(config.bindings, micwm_config::default_config().bindings);

        fs::write(&path, "require('micwm').set { gaps = 3 }\n").unwrap();
        assert_eq!(source.load().unwrap().settings.gaps, 3);
    }

    #[test]
    fn a_broken_settings_json_is_an_error_that_names_it() {
        let dir = TempDir::new();
        let path = dir.path().join("init.lua");
        let source = FileConfig::at(Some(path.into_os_string()));
        fs::write(source.settings_path(), r#"{ "version": 1, "gap": 20 }"#).unwrap();
        let error = source.load().unwrap_err();
        let settings = source.settings_path().display().to_string();
        assert!(error.starts_with(&settings), "{error}");
        assert!(error.contains("unknown field `gap`"), "{error}");
        assert_eq!(source.fallback(), micwm_config::default_config());
    }
```

- [ ] **Step 2: Run the tests to see them fail**

Run: `cargo test -p micwm wiring::config`
Expected: does not compile, no method `settings_path`.

- [ ] **Step 3: Implement**

In `crates/micwm/src/wiring/config.rs`:

Replace the module doc line with:

```rust
//! `init.lua` and `settings.json` as the daemon's [`ConfigSource`].
```

Replace the doc comment of `FileConfig` with:

```rust
/// Loads one `init.lua` over the `settings.json` next to it. A file that does not
/// exist means the built-in defaults; a file with errors is an error, and the daemon
/// then keeps what it has (the built-in defaults at start).
```

Add to `impl FileConfig`:

```rust
    /// The settings file that is loaded under the config.
    #[must_use]
    pub fn settings_path(&self) -> PathBuf {
        micwm_config::settings_path(&self.path)
    }
```

Replace `ConfigSource::load`:

```rust
    fn load(&self) -> Result<Config, String> {
        match micwm_config::load_pair(&self.path, &self.settings_path()) {
            Ok(loaded) => Ok(loaded.config),
            Err(error) => Err(error.to_string()),
        }
    }
```

- [ ] **Step 4: Run the tests to see them pass**

Run: `cargo test -p micwm wiring::config`
Expected: PASS, the four existing tests included.

- [ ] **Step 5: Run everything**

Run: `cargo test --workspace`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
cargo fmt && cargo clippy --all-targets --all-features -- -D warnings && prek run
git add crates/micwm/src/wiring/config.rs
git commit -m "Load settings.json in the daemon"
```

---

### Task 8: Document `settings.json`

**Files:**
- Modify: `README.md` (`## Configuration`)

- [ ] **Step 1: Add the section**

In `README.md`, directly before `### Focus border`, add:

````markdown
### settings.json

`~/.config/micwm/settings.json`, next to `init.lua`, holds settings as data. The
settings window writes it; it can also be edited by hand, followed by `micwm reload`.

```json
{
  "version": 1,
  "gaps": 8,
  "default_layout": "bsp",
  "update_check": "daily",
  "border": { "width": 3, "radius": 16, "color": "accent" },
  "app_workspaces": {
    "enabled": true,
    "apps": { "com.spotify.client": "9" }
  }
}
```

- `version` is required. Every other key is optional and has the meaning and the
  ranges of the same field of `m.set`. `"border": null` or no `border` means no border.
- With `app_workspaces.enabled`, each app's new windows open on its workspace, like
  `m.rule { app = ..., workspace = ... }`. With it off the list is kept and unused.
- `init.lua` has the last word: a field given to `m.set` replaces the one of
  `settings.json`, and an `m.rule` for an app wins over its entry in `apps`.
- An unknown key, a wrong type or a value out of range is reported like an error in
  `init.lua`, and the configuration in use stays.
````

- [ ] **Step 2: Commit**

```bash
prek run
git add README.md
git commit -m "Describe settings.json"
```

---

## Manual check

With a build running (see "Trying a build safely" in `README.md`):

1. Write `{ "version": 1, "gaps": 30 }` to `~/.config/micwm/settings.json`, run `micwm reload`: the gaps grow, unless `init.lua` has `gaps` in `m.set`.
2. Add `"gap": 1` to the file, run `micwm reload`: the command reports the error with the file's path, the menu shows it below Reload, and the gaps stay.
3. Open two windows of one app, run `micwm move-app <its bundle id> 5`: both leave; `micwm workspace 5` shows them tiled.
