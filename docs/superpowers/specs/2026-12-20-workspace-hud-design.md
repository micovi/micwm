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
of the screen (so above a visible Dock). It is a capsule 80 pt high: its corner radius
is half its height, and the pills in it are capsules 56 pt high, 12 pt from its edge.

What it is on depends on the system:

- macOS 26 and later: Liquid Glass. The strip is an `NSGlassEffectView` and the
  visible workspace's pill a second one above it, tinted with the pill's colour, both
  in one `NSGlassEffectContainerView`. Nothing is painted under the pills. Names,
  counts and `+N` are drawn in AppKit's label colours (`labelColor`,
  `secondaryLabelColor`), and letter tiles and chips are a trace of the label colour,
  so all of them are dark on light glass and light on dark glass. The window has no
  shadow of its own and is 20 pt larger than the strip on every side, so that the
  shadow the glass draws is not cut off.
- Older systems, where the class `NSGlassEffectView` does not exist: a blurred
  background (`NSVisualEffectView`) with a wash of paper and a thin edge, and colours
  from the existing `Role` palette. The window has the system's shadow.

Which of the two is decided once, when the strip is made, by looking the glass classes
up by name. Both are light or dark with the system.

Inside, one pill per workspace, in workspace order:

- The workspace name on the left, 17 pt, then one icon per app, 36 pt, in layout order
  (tiled windows first, then floating), each app once.
- An app with more than one window on that workspace carries a small count on the
  corner of its icon.
- The app of the workspace's focused window has a dot under its icon.
- The visible workspace's pill has the colour of the focus border: the `color` of the
  `border` setting, and the system's accent colour when no border is set. On glass it
  is glass tinted with that colour, with a thin wash of the colour over it so that the
  hue holds whatever is behind; without glass it is filled. The other pills have no
  fill, and their icons are dimmed.
- What is drawn on the visible pill follows how light its colour is. On a light one
  (yellow, orange, white) the name, the focus dot, `+N` and letter tiles are dark; on
  any other they are white, as on the system's blue. "Light" means white ink would
  have less than 3 to 1 contrast: a WCAG relative luminance above 0.3. The system's
  accent colour is resolved to sRGB at each draw and judged the same way.
- An app whose icon cannot be found is drawn as a letter tile, as in the settings
  window.
- A pill is never narrower than it is high: a short name alone, as on an empty visible
  workspace, sits in the middle of a circle.

Which workspaces: the ones the menu bar item lists, in the same order. That is every
workspace with a tiled or floating window, plus the visible workspace even when it is
empty; numbered workspaces first, then named ones. Minimized, fullscreen and ignored
windows do not count.

When there is too much to fit:

1. A pill shows at most 6 icons, then a `+N` chip.
2. If the strip is still wider than the screen minus 48 pt, icons shrink to 28 pt.
3. If it is still too wide, pills other than the visible one show only the name and the
   number of apps, the number on a small chip so that it does not read as part of the
   name. An empty workspace shows only its name.
4. If it is still too wide, pills are left out from the end, never the visible one, and
   a last `+N` chip says how many.

A name longer than 8 characters is cut: its first 8 characters, then an ellipsis.

## When it shows

The trigger is the set of modifiers shared by every binding of a `workspace <name>`
command in the default mode. With the default bindings that is `alt`. If the bindings
are `ctrl-alt-1` to `ctrl-alt-9`, both must be held. If the workspace bindings share no
modifier, or there are none, the HUD is off and one line in the log says why.

- Held: when exactly the trigger modifiers are down (no extra modifier), a 200 ms timer
  starts. When it ends with the modifiers still held, the strip fades in over 180 ms
  while it rises 10 pt into place, fast at first and slowing down.
- Released: the strip fades out over 100 ms while it sinks 6 pt. Every hide fades out
  this way.
- While shown, the strip is redrawn after every change to the world: a workspace
  switch, a window moved, opened or closed, a focus change.
- A key that is not a micwm binding, a mouse button press or a drag, while the
  modifiers are held: the strip fades out over the same 100 ms and does not come back
  until the modifiers are released. The same applies during the 200 ms wait, so
  typing `alt-t` or starting an `alt` drag never shows it.
- A micwm binding (`alt-3`, `alt-h`) leaves the strip up.
- An extra modifier added to the trigger (`alt` then `shift`) leaves the strip up, so
  `alt-shift-3` can be pressed while it shows; it does not start the timer on its own.
- The trigger pressed together with another modifier from the start (`alt-shift`)
  starts no timer. Dropping the extra modifier then starts it, unless a key or the
  pointer came in between: after `alt-shift-t` the strip stays away until `alt` is
  released, whichever of the two modifiers goes first.
- While the shortcuts overlay is open, the strip does not appear.

The window never takes focus, ignores the mouse (clicks pass through), and sits above
all windows, including native fullscreen ones.

## Setting

`hud`, a boolean, on by default.

- `settings.json`: `"hud": false`.
- `init.lua`: `m.set { hud = false }`, which locks the switch in the window like the
  other settings.
- Settings window: a switch on the General page, "Workspace strip", with the hint
  "Shows workspaces while the modifier is held".

## How it works

### Watching the keyboard

micwm's hotkeys go through Carbon `RegisterEventHotKey`, which does not report a
modifier held alone. A global `NSEvent` monitor, next to the existing `observe_clicks`,
watches `flagsChanged`, `keyDown`, mouse-down and mouse-dragged events in other apps
and reports each as plain data. The public entry point is
`micwm_macos::watch_input(handler) -> Option<InputMonitor>`; it watches until the
monitor it returns is dropped, and returns `None` when no monitor can be installed.

```rust
pub enum Watched {
    Modifiers(Modifiers),
    Key,
    Pointer,
}
```

A key that Carbon delivers as a hotkey never reaches the monitor, so every `Key` the
monitor reports is a key micwm does not bind.

The monitor is installed only while the strip can show: `Wanted` is `On`. The seam is
`Desktop::watch_keyboard(&mut self, on: bool)`; the daemon calls it when that changes
and with `false` when it stops. With `hud` off, or with workspace bindings that share
no modifier, nothing is watched. The real desktop owns the monitor, installs it on
`true` and drops it on `false`.

The monitor does not see events while a micwm window (settings, setup) is the active
one. A hold that starts there does not call the strip up. A release there would be
missed, which is what the level check is for.

### The level check

`Desktop::modifiers_held(&self) -> Option<Modifiers>` reads what is held from the
keyboard's state (`NSEvent.modifierFlags`, the class method), whichever app is active.
`None` means the platform cannot tell, and then nothing below happens.

- When the 200 ms timer of the current hold ends, the daemon first feeds the machine
  `Modifiers(held)` and then `Expired(g)`. A release the monitor missed (a hotkey
  opened the settings window during the wait) so returns the machine to idle and the
  strip does not show.
- While the strip shows, a check runs every 200 ms: showing the strip starts a timer
  with a new generation `w`, and its end does the same (`Modifiers(held)`, then
  `Expired(w)`), which hides the strip when the trigger is no longer held and starts
  the next check when it is.
- The end of any other timer is stale. The daemon asks the machine first
  (`awaits(generation)`) and does not read the keyboard for a stale one, so a stale
  timer can neither show the strip nor start a hold the monitor did not see.

### Pure parts, in `crates/micwm/src/hud/`

- `trigger`: `fn trigger(config: &Config) -> Option<Modifiers>`, the shared modifiers
  described above.
- `machine`: the state machine. `feed` returns a generation when a timer has to start.

  | State | Input | Next | Returns |
  | --- | --- | --- | --- |
  | `Idle`, `Chorded` | `Modifiers` equal to the trigger | `Armed(g)` | `g` |
  | `Idle`, `Chorded` | `Modifiers` with the trigger and more | `Chorded` | nothing |
  | `Armed(g)` | `Expired(g)` | `Shown(w)` | `w` |
  | `Shown(w)` | `Expired(w)` | `Shown(w')` | `w'` |
  | `Armed(g)`, `Shown(w)` | `Expired` of another generation | unchanged | nothing |
  | `Chorded`, `Armed`, `Shown` | `Key` or `Pointer` | `Suppressed` | nothing |
  | any | `Modifiers` without the full trigger | `Idle` | nothing |
  | `Armed`, `Shown`, `Suppressed` | `Modifiers` with the trigger and more | unchanged | nothing |

  `Chorded` is the trigger held together with another modifier before any timer
  started, as at the start of `alt-shift-t`. Without it the key of such a chord would
  be forgotten, and releasing `shift` before `alt` would then start the timer.

  `g` and `w` come from one counter, so the two kinds of timer cannot be confused:
  `g` is the 200 ms wait before the strip shows, `w` is the check of a strip on screen
  (see "The level check" above). `awaits(generation)` says whether a generation is the
  current `g` or `w`.

  Everything else leaves the state as it is. Turning the setting off, or a reload that
  changes the trigger, resets the machine to `Idle`.
- `gate`: the monitor reports every key and every mouse move in every app. The gate
  passes each `Modifiers` report on, and only the first `Key` or `Pointer` after one,
  and only while a modifier is held. The machine cannot tell the difference (a
  property test compares a machine fed everything with one fed through the gate),
  and the daemon's queue stays quiet while typing.

### The daemon's side, in `crates/micwm/src/daemon/hud.rs`

- `fn strip(world: &World) -> Strip`. `Strip` holds one `Pill` per workspace (name,
  whether it is the visible one, and its apps: bundle ID, window count, whether it
  has the focus) and `accent`, the colour of the visible pill, taken from the `border`
  setting.
- `Wanted`, what the config says about the strip: `Off` (the `hud` setting is off),
  `Unshared` (the setting is on and the workspace bindings share no modifier, or there
  are none) or `On(Modifiers)`. The daemon remembers the last one, so the log line for
  `Unshared` is written once per change and not for a strip the user turned off.

### Drawing, in `crates/macos/src/hud/`

- `layout`: pure. Given a `Strip` and the screen width it returns the size of the strip
  and the place of every pill, name, icon and `+N` chip, and of the number of apps of a
  compact pill, applying the fitting steps.
- The window: borderless, non-activating, mouse-transparent, drawn with the existing
  `Canvas` and `Painter`. It knows only `Strip`.
- `examples/hud.rs --snapshot <dir>` renders the strip to PNG files off screen, light
  and dark: a usual strip, many workspaces, a crowded pill with `+N`, each fitting
  step, an empty visible workspace, a long name, a border colour of the user's own,
  and a light border colour, which has dark ink on the visible pill. Glass cannot be
  rendered off screen, so a flat grey panel stands in for it and the visible pill is
  filled; the ink, the sizes and the spacing are the real ones. Two of the cases are
  also drawn as on a system without glass (`paper-*.png`).

### Wiring

- `Desktop::show_hud(&mut self, strip: Option<&Strip>)`, empty by default; `Some`
  fades a hidden strip in and redraws a shown one at once, `None` fades it out. Fades
  are numbered, and only the end of the fade started last does anything: after a fade
  in it puts the window at its exact frame, after a fade out it takes the window off
  the screen. So a show during a fade out wins, and hiding twice does no harm. A strip
  caught in a fade out rises from where it is. A strip redrawn while it rises ends
  the move, since its size may have changed.
  `Desktop::hud_timer(&mut self, generation: u64)`
  starts a thread that sleeps 200 ms and sends `DaemonInput::HudExpired(generation)`,
  as the shortcuts overlay does. `FakePlatform` records both.
- `Desktop::watch_keyboard` and `Desktop::modifiers_held`, described above.
  `FakePlatform` records the first and answers the second with a value a test sets.
- `DaemonInput::Watched(Watched)` from the monitor, through the gate.
- The daemon feeds the machine and starts the timer when `feed` returns a generation,
  for the wait and for each check alike.
- After every input, as for the menu bar item and the focus border, the daemon works
  out what should be on screen: the `Strip` when the machine is in `Shown` and the
  shortcuts overlay is closed, nothing otherwise. When that differs from what is on
  screen it calls `show_hud`. This also redraws the strip after any change.
- After every input it also works out `Wanted` from the config and, when it changed,
  gives the machine the new trigger (`None` for `Off` and `Unshared`) and starts or
  stops watching the keyboard, so a reload takes effect at once. A trigger that stayed the same is not set again, because
  setting one takes the strip down.

## Failures

- The monitor cannot be installed: the HUD is off, one line in the log for each
  attempt (one per time the strip is turned on), everything else works.
- No shared modifier among the workspace bindings: the HUD is off, one line in the log.
- An icon is missing: a letter tile.

## First thing to check

Whether a global monitor receives `flagsChanged` and `keyDown` with the Accessibility
permission micwm already has, without asking for Input Monitoring. The plan starts with
an example, `examples/watch.rs`, run once by hand; it also checks that a key
registered as a hotkey does not reach the monitor. If a new permission would be needed,
the modifier state is polled with `CGEventSourceFlagsState` while the monitor keeps
watching the mouse, and the rule about other keys is dropped from this version.

## Tests

- `trigger`: default bindings, two shared modifiers, no shared modifier, no workspace
  bindings.
- `machine`: every row of the table, a stale `Expired`, and property tests whose runs
  end the timer started last, so they reach the shown strip: after `Modifiers`
  without the trigger the state is `Idle`; the strip shows only with the trigger
  held; a key or the pointer with the trigger held keeps it away until release.
- `gate`: one `Key` per `Modifiers` report, nothing without a modifier, and the
  property that it loses nothing the machine needs.
- `light`: a table of colours on both sides of the limit.
- `strip`: empty workspaces left out, the visible empty one kept, an app with several
  windows counted once, the focused app marked.
- `layout`: each fitting step, `+N`, nothing outside the strip, and a property test
  that the strip never exceeds the width it was given.
- Daemon, with `FakePlatform`: shown after the timer, not shown when a key arrives
  first, hidden on a key, redrawn after a workspace switch, off when the setting is
  off, off when the monitor is missing; a missed release caught at the end of the
  wait and at a check, one check outstanding at a time, a stale check ignored; the
  keyboard watched only while the strip can show.
- Settings: `hud` round-trips through `settings.json`, and `init.lua` locks it.
- Snapshots, inspected by eye.

## Documentation

README and `site/docs.html`: a short section on the HUD and the `hud` setting;
`examples/init.lua`: a commented `m.set { hud = false }` line.
