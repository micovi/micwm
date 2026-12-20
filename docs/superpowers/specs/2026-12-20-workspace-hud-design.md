# Workspace HUD

A strip at the bottom of the screen that shows the workspaces and their apps while the
workspace modifier is held.

## Goals

- See which workspaces are in use and what is on each, without switching to them.
- Appear only while navigating: hold the modifier, look, release.
- Stay out of the way of everything else the modifier is used for.

## Not in this spec

- Clicking or dragging in the strip. It is display only.
- Window thumbnails or window titles.
- A configurable trigger key. The trigger follows the workspace bindings.
- More than one screen. micwm manages one.

## What it shows

A floating strip, centred horizontally, 24 pt above the bottom edge of the usable area
of the screen (so above a visible Dock). Translucent blurred background, rounded
corners, colours from the existing `Role` palette, light or dark with the system.

Inside, one pill per workspace, in workspace order:

- The workspace name on the left, then one icon per app, 28 pt, in layout order (tiled
  windows first, then floating), each app once.
- An app with more than one window on that workspace carries a small count on the
  corner of its icon.
- The app of the workspace's focused window has a dot under its icon.
- The visible workspace's pill is filled with the accent colour, the one the focus
  border uses. The other pills are dimmed.
- An app whose icon cannot be found is drawn as a letter tile, as in the settings
  window.

Which workspaces: every workspace that has at least one tiled, floating or minimized
window, plus the visible workspace even when it is empty. Ignored windows do not count.

When there is too much to fit:

1. A pill shows at most 6 icons, then a `+N` chip.
2. If the strip is still wider than the screen minus 48 pt, icons shrink to 22 pt.
3. If it is still too wide, pills other than the visible one show only the name and the
   number of apps.

## When it shows

The trigger is the set of modifiers shared by every binding of a `workspace <name>`
command in the default mode. With the default bindings that is `alt`. If the bindings
are `ctrl-alt-1` to `ctrl-alt-9`, both must be held. If the workspace bindings share no
modifier, or there are none, the HUD is off and one line in the log says why.

- Held: when exactly the trigger modifiers are down (no extra modifier), a 200 ms timer
  starts. When it ends with the modifiers still held, the strip fades in over 120 ms.
- Released: the strip fades out over 80 ms.
- While shown, the strip is redrawn after every change to the world: a workspace
  switch, a window moved, opened or closed, a focus change.
- A key that is not a micwm binding, a mouse button press or a drag, while the
  modifiers are held: the strip disappears at once, without a fade, and does not come
  back until the modifiers are released. The same applies during the 200 ms wait, so
  typing `alt-t` or starting an `alt` drag never shows it.
- A micwm binding (`alt-3`, `alt-h`) leaves the strip up.
- An extra modifier added to the trigger (`alt` then `shift`) leaves the strip up, so
  `alt-shift-3` can be pressed while it shows; it does not start the timer on its own.
- While the shortcuts overlay is open, the strip does not appear.

The window never takes focus, ignores the mouse (clicks pass through), and sits above
all windows, including native fullscreen ones.

## Setting

`hud`, a boolean, on by default.

- `settings.json`: `"hud": false`.
- `init.lua`: `m.set { hud = false }`, which locks the switch in the window like the
  other settings.
- Settings window: a switch on the General page, "Show workspaces while the modifier is
  held".

## How it works

### Watching the keyboard

micwm's hotkeys go through Carbon `RegisterEventHotKey`, which does not report a
modifier held alone. A global `NSEvent` monitor, next to the existing `observe_clicks`,
watches `flagsChanged`, `keyDown`, mouse-down and mouse-dragged events in other apps
and reports each as plain data:

```rust
pub enum Watched {
    Modifiers(Modifiers),
    Key,
    Pointer,
}
```

A key that Carbon delivers as a hotkey never reaches the monitor, so every `Key` the
monitor reports is a key micwm does not bind.

The monitor does not see events while a micwm window (settings, setup) is the active
one. The strip does not appear over those windows. If the modifiers are released
during that time, the next `Modifiers` report without the full trigger returns the
machine to idle.

### Pure parts, in `crates/micwm/src/hud/`

- `trigger`: `fn trigger(config: &Config) -> Option<Modifiers>`, the shared modifiers
  described above.
- `machine`: the state machine.

  | State | Input | Next | Output |
  | --- | --- | --- | --- |
  | `Idle` | `Modifiers` equal to the trigger | `Armed(generation)` | `Arm(generation)` |
  | `Armed(g)` | `Expired(g)` | `Shown` | `Show` |
  | `Armed(g)` | `Expired` of another generation | `Armed(g)` | nothing |
  | `Armed`, `Shown` | `Key` or `Pointer` | `Suppressed` | `Hide` |
  | `Armed`, `Shown`, `Suppressed` | `Modifiers` without the full trigger | `Idle` | `Hide` |
  | `Shown` | `WorldChanged` | `Shown` | `Refresh` |
  | `Shown`, `Armed` | `Modifiers` with the trigger and more | unchanged | nothing |

  Everything else leaves the state as it is and outputs nothing. `Hide` from a state
  that shows nothing is harmless. Turning the setting off, or a reload that changes
  the trigger, resets the machine to `Idle` with `Hide`.
- `view`: `fn strip(world: &World) -> Strip`, where `Strip` holds one `Pill` per
  workspace: name, whether it is the visible one, and its apps (bundle ID, window
  count, whether it has the focus).

### Drawing, in `crates/macos/src/hud/`

- `layout`: pure. Given a `Strip` and the screen width it returns the size of the strip
  and the rectangle of every pill, icon, count and `+N` chip, applying the three
  fitting steps.
- The window: borderless, non-activating, mouse-transparent, drawn with the existing
  `Canvas` and `Painter`. It knows only `Strip`.
- `examples/hud.rs --snapshot <dir>` renders the strip to PNG files off screen, light
  and dark: a usual strip, many workspaces, a crowded pill with `+N`, each fitting
  step, an empty visible workspace.

### Wiring

- `Desktop::show_hud(&mut self, strip: Option<&Strip>)`, empty by default; `Some`
  shows or redraws, `None` hides. `FakePlatform` records the calls.
- `DaemonInput::Watched(Watched)` from the monitor and
  `DaemonInput::HudExpired(u64)` from the timer thread, which sleeps 200 ms and sends
  its generation, as `ShortcutsExpired` does.
- The daemon feeds the machine. On `Arm` it starts the timer; on `Show` and `Refresh`
  it builds the `Strip` and calls `show_hud(Some)`; on `Hide` it calls `show_hud(None)`.
  After any input that changed the world it feeds `WorldChanged`.
- On start and on every reload it recomputes the trigger and reads the `hud` setting.

## Failures

- The monitor cannot be installed: the HUD is off, one line in the log, everything else
  works.
- No shared modifier among the workspace bindings: the HUD is off, one line in the log.
- An icon is missing: a letter tile.

## First thing to check

Whether a global monitor receives `flagsChanged` and `keyDown` with the Accessibility
permission micwm already has, without asking for Input Monitoring. The plan starts with
a probe in `examples/probe.rs`, run once by hand. If a new permission would be needed,
the modifier state is polled with `CGEventSourceFlagsState` while the monitor keeps
watching the mouse, and the rule about other keys is dropped from this version.

## Tests

- `trigger`: default bindings, two shared modifiers, no shared modifier, no workspace
  bindings.
- `machine`: every row of the table, a stale `Expired`, and a property test: whatever
  the inputs, after `Modifiers` without the trigger the state is `Idle`.
- `view`: empty workspaces left out, the visible empty one kept, an app with several
  windows counted once, the focused app marked, ignored windows left out.
- `layout`: each fitting step, `+N`, nothing outside the strip, and a property test
  that the strip never exceeds the width it was given.
- Daemon, with `FakePlatform`: shown after the timer, not shown when a key arrives
  first, hidden on a key, redrawn after a workspace switch, off when the setting is
  off, off when the monitor is missing.
- Settings: `hud` round-trips through `settings.json`, and `init.lua` locks it.
- Snapshots, inspected by eye.

## Documentation

README and `site/docs.html`: a short section on the HUD and the `hud` setting;
`default_init.lua`: a commented `m.set { hud = false }` line.
