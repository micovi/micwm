# micwm onboarding

Status: design agreed 2026-12-15

## Goal

A first-run window that explains micwm in five short steps and gets the Accessibility
permission granted, in the manner of Raycast's first-run window and of how the Rex
terminal asks for and live-checks the permission. Native AppKit, no web view, no new
dependency. Follows the system's light or dark appearance.

## Shape

One window, about 560 × 420 pt, transparent title bar (traffic lights only), content on
a vibrancy background. One step per screen: an illustration on top, a title, one or two
lines of secondary text, the step's controls, and a bottom bar with step dots on the
left and the primary button on the right. Monochrome; the only accent is system green
for a granted state. Illustrations are drawn natively from rounded rectangles, so they
stay sharp, follow the appearance, and can be animated. The texts are in English, like
the rest of micwm.

High-fidelity reference mockups (light and dark) are produced separately and kept
outside the repo; the implementation matches their spacing and type scale.

## Steps

1. **What it does.** A screen with three tiled windows, one emphasized; a new window
   slides in and takes half of the focused one. "Windows that arrange themselves" /
   "Every new window splits the space of the focused one. No dragging, no overlap."
2. **Workspaces and the menu bar.** A slice of the menu bar with the micwm item: a
   filled pill and dimmed names, built from the real names in the config (the first
   workspace filled). The pill moves between two names. "Workspaces, without Spaces" /
   "Each workspace is its own set of windows. The menu bar shows them; the filled one
   is on screen. Click one to switch."
3. **Accessibility.** "Allow micwm to move windows" / "macOS asks once. micwm needs
   nothing else." A row: a spinner ring, the app name, "Waiting for permission…", and
   the button "Open System Settings". Under it: "Not in the list? Click + and choose
   micwm.app", with "Show in Finder" for the running app bundle. "Continue" is disabled
   until the permission is there; "Later" skips the step. Once granted, the ring
   becomes a green check and the row says "Allowed", without any click.
4. **Your keys.** The bindings of the `default` mode, read from the config and grouped
   (see below), as rows of label and keycaps, with "Read from <path>" under them.
5. **Make it yours.** Rows for the config file, `micwm reload`, and autostart. "Done"
   closes the window.

## Permission check

- A timer on the main thread calls `AXIsProcessTrusted` (never prompting) every 0.5 s
  while step 3 is visible and updates the row.
- "Open System Settings": on the first click it calls the prompting
  `AXIsProcessTrustedWithOptions`, so macOS adds micwm to the list and shows its dialog;
  on every click it opens
  `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility`. If
  that URL does not open, it opens `x-apple.systempreferences:com.apple.preference.security`.
  On macOS 27 the pane may be named "Device Control and Data Access"; the help text
  names both.
- The answer of `AXIsProcessTrusted` is about the app the process belongs to. The
  window therefore runs as `micwm.app` whenever it can (see Entry points). When it runs
  in another process (a terminal), the row names that and says the check is about the
  terminal.

## Keys

A pure function turns the `default` mode's bindings into rows, in this order:

| Rows | Built from |
|---|---|
| Focus | `focus left/down/up/right` sharing the same modifiers: one row, modifiers then the four keys |
| Move window | `move <direction>`, the same way |
| Workspace | `workspace <name>` sharing one modifier set: runs of consecutive digits collapse to `1–9`, then other names in order |
| Send to workspace | `move-to-workspace <name>`, the same way (`--follow` ones get their own row) |
| Previous workspace | `workspace back` |
| Zoom, Float | `zoom`, `float` |
| A mode | `mode <name>`: its key, then "then" and the mode's keys grouped the same way, then its key back to `default` |
| Everything else | one row each, the command text as the label |

Directions that are not all four, or bound with different modifiers, fall back to one
row each. Nothing bound is left out. More than eight rows scroll.

Key names become symbols: `alt` ⌥, `shift` ⇧, `cmd` ⌘, `ctrl` ⌃, `left` `down` `up`
`right` ← ↓ ↑ →, `tab` ⇥, `space` Space, `escape` esc, `return` ↩, letters upper case,
other names as written.

The config is loaded with `micwm_config::load` from the path the daemon uses
(`MICWM_CONFIG`, else `~/.config/micwm/init.lua`). No file: the built-in defaults. A file
with errors: the defaults, and a line "init.lua has an error on line N; showing the
defaults".

## Config and autostart (step 5)

- **Config.** File present: "Reveal" selects it in Finder. File missing: "Create from
  defaults" creates the directory and writes `DEFAULT_INIT_LUA` with `create_new`, so it
  never overwrites; the row then shows "Reveal". A failed write shows the error in the
  row.
- **After editing.** `micwm reload`, with "Copy" (shows "Copied" for 1.5 s).
- **Starts at login.** A check when `~/Library/LaunchAgents/dev.micovi.micwm.plist`
  exists. Otherwise "Not set up" and a "Turn on" button that installs the agent
  (`micwm service install`; inside the daemon only the plist, for the next login). A
  failure shows in red on the card; success flips it to the check.

## Entry points

- **`micwm onboarding`.** Opens the window always, whatever the marker says. It runs
  `open -n <micwm.app> --args onboarding` so the window belongs to `micwm.app`; the app
  is the bundle the running binary sits in, else `~/Applications/micwm.app`. Started
  inside `micwm.app` (or when no bundle is found, or `open` fails, with the reason on
  stderr), it shows the window in its own process with the accessory activation policy
  and exits when the window closes.
- **First daemon start.** `micwm server run` (not a dry run) shows the window on its
  main thread when the marker is missing and the permission or the config file is
  missing. In that case the daemon does not show the system prompt at start; the
  window's button does. Otherwise the daemon behaves as before.
- **Menu.** `micwm::onboarding::open()` builds the content from the current config and
  shows the window in the calling process, or brings an open one to the front. A
  "Setup…" menu item calls it on the main thread.

## Marker

An empty file `onboarded` next to the state file (`~/.local/state/micwm/onboarded`, or
the directory of `MICWM_STATE`). Written when the window closes, by "Done" or by the
close button. If it cannot be written, a warning goes to the log and the window shows
again at the next start.

`should_show(marker, trusted, config_exists, dry_run)` decides for the daemon: shown only
when not a dry run, no marker, and the permission or the config is missing.

## Code

| Where | What |
|---|---|
| `crates/macos/src/onboarding/` | The window: steps, illustrations, animations, the permission timer, buttons. Takes a plain content struct and callbacks. |
| `crates/macos/src/ffi/onboarding.rs` | The new `unsafe` code (window, views, timer, pasteboard, URLs). |
| `crates/micwm/src/onboarding/` | Pure: key rows, symbols, `should_show`, marker path, config creation, autostart check, content assembly. `open()` for the menu. |
| `crates/micwm/src/cli` | The `onboarding` command. |
| `crates/micwm/src/wiring/mod.rs` | A few lines: the first-start check and skipping the prompt. |

`crates/macos/src/menu_bar.rs`, `crates/macos/src/ffi/appkit.rs`, and
`crates/micwm/src/wiring/desktop.rs` are not touched. New `objc2-app-kit` and
`objc2-foundation` features are added to `crates/macos/Cargo.toml`; no new crate.

## Testing

Unit tests for the pure parts: grouping (arrows and `hjkl`, missing directions, mixed
modifiers, digit runs and letters, modes, leftovers, nothing lost), symbols, `should_show`
over all inputs, marker path with and without `MICWM_STATE`, config creation (creates,
refuses to overwrite, reports a write error), autostart check, and CLI parsing. A
property test that every binding of the `default` mode appears in exactly one row. The
window is checked by hand: `micwm onboarding` from the build, in light and dark, and
the permission row turning green when granted.

## Not in scope

- Localization.
- A "Setup…" menu item (the parallel menu work adds it; this provides the function).
