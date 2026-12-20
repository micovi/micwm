# Settings panel

A settings window for micwm, drawn in the style of the setup window, with an optional
page that assigns apps to workspaces by drag and drop.

The workspace overlay shown while the workspace modifier is held is a separate spec.

## Goals

- Change the common settings without editing Lua: gaps, focus border, update check,
  start at login, telemetry.
- Assign an app to a workspace by dragging its icon; the assignment is remembered.
  The feature is off by default.
- `init.lua` keeps working unchanged and keeps the last word.

## Not in this spec

- Editing key bindings in the window. Keys are shown read-only.
- Learning placements automatically from where windows are moved.
- The hold-modifier workspace overlay.

## The settings file

`~/.config/micwm/settings.json`, next to `init.lua` (same `XDG_CONFIG_HOME` rule). The
window writes it; it can also be edited by hand or by a script, followed by
`micwm reload`.

```json
{
  "version": 1,
  "gaps": 8,
  "default_layout": "bsp",
  "update_check": "daily",
  "border": { "width": 3, "radius": 10, "color": "accent" },
  "app_workspaces": {
    "enabled": false,
    "apps": { "com.spotify.client": "9" }
  }
}
```

- `version` is required and must be `1`.
- Every other key is optional. A missing key means the built-in default.
- `null` for `gaps`, `default_layout` or `update_check` means the same as leaving the
  key out.
- `gaps` is a whole number from 0; `default_layout` is `"bsp"` or `"niri"`;
  `update_check` is `"daily"` or `"manual"`.
- `border: null` or no `border` key means no border. Its fields have the ranges
  `init.lua` accepts: width 1-20, radius 0-40, color `"accent"` or `"#rrggbb"`.
- `app_workspaces.apps` maps a bundle ID (compared without case) to a workspace name.
- An unknown key, a wrong type, a value out of range, or another `version` is an error.
- Telemetry choices and the login item stay where they are today (the state directory
  and the LaunchAgent). The window calls the existing functions.

## Loading and precedence

Order: built-in defaults, then `settings.json`, then `init.lua`.

- Settings in `settings.json` replace defaults. `m.set` in `init.lua` replaces both.
- With `app_workspaces.enabled` true, each entry of `apps` becomes a
  `Rule { app, float: None, workspace: Some(name) }`, placed before the rules of
  `init.lua`. Later rules win, so `m.rule` in `init.lua` wins.
- With `enabled` false the entries stay in the file and produce no rules.
- A missing `settings.json` is not an error.
- An invalid `settings.json` fails the load in the same way an invalid `init.lua`
  does: the error is reported the same way and the previous configuration stays
  active.

Loading also returns what `init.lua` set, so the window can show it as locked:

```rust
pub struct Loaded {
    pub config: Config,
    pub locked: Locked,
}

pub struct Locked {
    /// Settings that `m.set` assigned.
    pub settings: BTreeSet<SettingKey>,
    /// Lower-cased bundle IDs with an `m.rule` that names a workspace.
    pub apps: BTreeSet<String>,
}

pub enum SettingKey { Gaps, DefaultLayout, UpdateCheck, Border }
```

## Applying a change

There is no Save button.

1. The window changes its in-memory `SettingsFile`.
2. It writes the file atomically: a temporary file in the same directory, then rename.
3. It triggers the daemon's existing reload.

Sliders write on mouse up. If the write fails, the window shows the error in a red
banner and puts the previous value back.

If `settings.json` is invalid when the window opens, or when a change is about to be
written, the window does not write over it. It shows the error, stops reacting, and
offers a "Reset settings" button, which writes a file with only `version`. If the file
can be read by the time the button is pressed, the button writes nothing and the
window shows the file's values.

## Assigning an app

Dropping an app on a workspace:

1. Sets `app_workspaces.apps[bundle] = workspace` and applies the change as above.
2. Runs `move-app <bundle> <workspace>` once, so the app's open windows go there now.

Removing an app deletes its entry. Its windows stay where they are.

### `move-app`

A new command in `micwm-core`:

```
move-app <bundle-id> <workspace>
```

It moves every tiled, floating and minimized window of the app to the workspace,
keeping each window's tiled or floating state. Ignored windows and windows in native
fullscreen stay. Focus follows the same rule as `move-to-workspace`. An app
with no windows is not an error. It is available from the command line and in
bindings like every other command.

## The window

720 x 460 points, fixed size, one instance. It runs in the daemon process and uses the
canvas, painter, palette and fonts of the setup window.

Opened by the `settings` command: from the command line (`micwm settings`), from
"Settings…" in the menu bar menu, or from a key binding. A second call brings the open
window to the front.

The files, the login item and the telemetry choices can change while the window is
open. Each time the window becomes the key window, and on a second call, it reads all
of them again and shows the result. An app that was selected and is no longer where it
was is deselected.

Layout: a 168-point sidebar on a scene (sky over meadow) with the pages as raised
buttons and the version at the bottom; the page to its right, with a title whose last
word is in the serif italic accent style.

### General

- Gaps: a slider from 0 to 48 points. The file accepts any whole number from 0; a
  larger one is shown at the slider's end.
- Default layout: a choice between `bsp` and `niri`.
- Focus border: a toggle; when on, sliders for width and radius and swatches for the
  color: accent and the palette's tomato, amber, leaf and mint; a color from
  `settings.json` that is none of these is shown as a sixth swatch. There is no hex
  field: a text field needs a native control and a delegate that nothing else in the
  app has.
- Start at login: a toggle that installs or removes the LaunchAgent.
- Telemetry: the two existing choices.

A setting in `Locked.settings` is drawn dimmed with the note "set in init.lua" and does
not react.

### Workspaces

The advanced page.

- A toggle for `app_workspaces.enabled` beside the subtitle.
- A 3 x 3 grid of cards for workspaces 1-9, each showing its number and the icons of
  the apps assigned to it. Every other workspace the configuration names follows as
  more rows, each once, with or without apps; the grid scrolls. These are the names
  used by an assignment, by a rule, and by a key binding in any mode: the workspace
  of `workspace <name>`, `move-to-workspace <name>` (with or without `--follow`) and
  `move-app <bundle-id> <name>`. The window's `Snapshot` carries the names from the
  bindings, read from the same loaded configuration as the locks; with an `init.lua`
  that cannot be used they are the names of the built-in keys.
- The order after 9 is the menu bar's: names that are numbers by value, then the
  other names without regard to case, and what is still equal by the exact text.
- A "+ New workspace" button sits at the right of the hint line under the tray,
  always in view whatever the grid's scroll; the hint text ends before it. It is no
  card: nine workspaces fit without scrolling. A click opens a sheet on the window
  with a text field, "Add" and "Cancel". The typed text, without the spaces around
  it, is taken when the configuration would take it as a workspace name
  (`micwm_core::target::is_name`) and no card has exactly that name; names differ by
  case, as workspaces do. A refused name (nothing typed, a space inside, a leading
  `#`, a `:`, `focused`, a name that exists) opens the sheet again with the text
  that was typed and the reason in place of the explanation, until a name is taken
  or the sheet is cancelled.
- An added workspace has no app, so nothing is written to `settings.json`. Its card
  lives in the window's state: it stays through page rebuilds and through the
  re-read when the window comes to the front, and goes when the window closes. Once
  an app is dropped on it the assignment is saved as usual, names the workspace, and
  the window forgets that it was added: if the app is unassigned later, the card
  goes like that of any other named workspace, unless a binding or a rule names it.
  While the last added card has no app and no binding names it, the hint line says
  "Drop an app on <name> to keep it." when nothing is selected or dragged. The grid
  scrolls to show a card that was just added.
- The button is not a drop target, and it is dimmed and does not react while the
  toggle is off or `settings.json` cannot be read.
- A tray under the grid with the running apps that have no assignment, at most 11 of
  them, and a "+" that opens a file panel at `/Applications` to pick any app.
- An app in `Locked.apps` is shown on the workspace its rule names, with a lock, and
  cannot be dragged. On a card the apps that can be moved come first, then the locked
  ones.
- A card has four icon slots. With more than four apps it shows three and a "+N" chip
  in the last slot, N being the apps not shown. A click on the chip shows the next
  three, and after the last page the first again. The chip works with the toggle off
  too, and a drop on it is a drop on its card.
- An assigned app that is not installed is shown as a tile with a letter. There is no
  tooltip: the hint line under the grid shows its name while it is selected or
  dragged.
- With the toggle off, the grid is dimmed and takes no drops.

Dragging:

- Mouse down on an icon, then moving more than 4 points, starts a drag. A ghost of the
  icon follows the pointer.
- The card under the pointer is the target and is drawn with a dashed accent outline.
- Releasing on a card assigns. Releasing elsewhere removes the assignment when the
  icon came from a card, and does nothing when it came from the tray.
- Escape cancels.

Keyboard: a click selects an icon; 1-9 assigns it to that workspace; Delete removes
its assignment; Escape clears the selection. Workspaces with other names have no
key: an app gets there by dragging.

The interaction is a state machine:

```rust
enum Drag {
    Idle,
    Pressed { app: AppId, from: Origin, at: Point },
    Dragging { app: AppId, from: Origin, pointer: Point, target: Option<WorkspaceName> },
    Selected { app: AppId, from: Origin },
}
```

### Keys

The key list of the setup window, read-only, with an "Open init.lua" button.

### Updates

The current version, the daily or manual choice (`update_check`), and "Check now".

## Code

- `crates/config/src/settings_file.rs`: `SettingsFile` (serde), `load`, `save`
  (atomic), and applying it to a `Config`. `load_pair` in `lib.rs` loads both files
  and returns `Loaded`; `load` and `load_str` stay for `init.lua` alone.
  `Context` records which keys `m.set` assigned and which apps `m.rule` sent to a
  workspace.
- `crates/core`: the `move-app` command, its parser entry, and its `World` method.
- `crates/macos/src/settings/`: `mod.rs` (the model: `Content`, `Change`, `Actions`),
  `board.rs` (which app sits where, pure), `layout.rs` (rectangles and hit-testing,
  pure), `drag.rs` (the state machine, pure), and
  `pages/{general,workspaces,keys,updates}.rs`.
- `crates/micwm/src/settings/mod.rs`: builds the window's content from the two files
  and carries out a change: write `settings.json`, reload, `move-app`.
- `crates/macos/src/ffi/`: the canvas gains `on_drag` (mouse dragged) and `on_move`
  (mouse moved); the painter gains drawing an app's icon from `NSWorkspace`; a
  `settings` window module beside the onboarding one.
- `crates/macos/src/menu_bar.rs`: the "Settings…" item.
- `crates/core` and `crates/micwm`: the `settings` command, which reaches the window
  through the seam `Desktop::show_settings`.
- `crates/macos/examples/settings.rs`: opens the window on sample data.
- `README.md` and the docs site: the settings window, `settings.json`, `move-app`.

No new dependencies.

## Tests

- Property test: `save` then `load` returns the same `SettingsFile`.
- Precedence: defaults, `settings.json`, `m.set`; rules from `apps` come before
  `m.rule`; `enabled: false` produces no rules; `Locked` lists what `init.lua` set.
- Each error path: invalid JSON, unknown key, wrong type, out-of-range border, unknown
  version, a write to a directory that cannot be written.
- A missing `settings.json` loads the defaults.
- `move-app` in `world/tests`: tiled and floating windows, an app with no windows, the
  target being the shown workspace, and the existing invariants.
- `layout.rs`: which card or icon a point hits, with and without scrolling; the button
  that adds a workspace at any scroll offset, that it takes no drop, and that it is
  no card.
- `board.rs`: the order of the cards; every refused name, and a property test that a
  name is taken exactly when `is_name` takes it and no card has it.
- `crates/micwm/src/settings`: the workspaces the bindings name, in every mode, with
  a broken `init.lua` and with a broken `settings.json`.
- `drag.rs`: every transition, including the 4-point threshold, Escape, release on a
  card, release outside from a card and from the tray, and a locked app.
