# micwm design

Date: 2026-12-14
Status: implemented (milestones 1–5 plus follow-ups); see "As built" at the end

## Goal

A lean, minimalist tiling window manager for macOS. It takes the small core of
AeroSpace, the pure layout engines of OmniWM, and the control surface of the Rex
terminal: a daemon that owns all state, driven by a thin CLI with stable IDs and JSON
output.

## Decisions

| Topic | Decision |
|---|---|
| Language | Rust only, `objc2` for platform bindings |
| Process model | One binary: daemon (`micwm server run`) and CLI client |
| Layouts | Binary split (v1), Niri-style scrolling columns (after v1), chosen per workspace |
| Workspaces | Virtual; inactive windows parked off-screen |
| Monitors | One monitor in v1; the model keeps a monitor type |
| Hotkeys | In the daemon, Carbon `RegisterEventHotKey`, with modes |
| Config | `~/.config/micwm/init.lua`, evaluated at start and reload only |
| Event model | Incremental per app, full sweep as a safety net |
| Private APIs | `_AXUIElementGetWindow` only |
| Permissions | Accessibility only; SIP stays enabled |
| UI | A menu bar item showing the workspaces; a focus border later |

## Non-goals for v1

- Native macOS Spaces control.
- Multi-monitor commands.
- Lua callbacks at runtime.
- `exec` in bindings or any process spawning.
- Bar, launcher, overview, animations, gestures.
- Embedded shell syntax in commands.
- Restoring layout for windows of an app that restarted.
- SkyLight/CGS private symbols.

## Architecture

### Crates

| Crate | Role | Depends on |
|---|---|---|
| `core` | Model (workspaces, trees), layout engines, commands, target resolution | no macOS crates |
| `ipc` | Protocol types (requests, responses, events) shared by daemon and CLI | `serde` |
| `macos` | AX, observers, window classification, frame writes, parking, Carbon hotkeys | `objc2`, `core` |
| `config` | `init.lua` evaluation in a sandboxed Lua state | `mlua`, `core` |
| `micwm` | The binary: daemon, CLI, wiring | all of the above |

The menu bar item lives in `macos`; a separate `ui` crate is no longer planned.

The binary ships inside a signed `.app` bundle with a stable identity, so the
Accessibility grant survives rebuilds.

### Data flow

There is one writer.

1. Inputs are of three kinds: AX events from an app, commands (from hotkeys or the
   socket), and system notifications (app launch and termination, wake, unlock).
2. All inputs go into one queue consumed by the main thread, the only thread that
   mutates state.
3. `core` takes an input and returns effects: frames to write, focus requests, events
   to publish. `core` makes no system calls.
4. Effects are sent to the thread of the target app. Every mutation increments a
   revision number. A pending frame write for a window is dropped when a newer
   revision produces another write for the same window.

Commands never wait on AX. They mutate the tree in memory, compute rects, and
dispatch writes.

### Threads

- Main: run loop, hotkeys, system notifications, state.
- One per app: all AX calls for that app, with a 1 s messaging timeout. A hung app
  delays only its own windows.
- One for the socket.

No async runtime; standard library threads and channels.

## Data model

### Hierarchy

Monitor → workspace → window. A workspace has one tiled layout (the tree of its
engine) and a list of floating windows.

### Identity

- Typed IDs that stay fixed for the life of the object: `window:<id>`,
  `workspace:<id>`.
- Workspaces also have a mutable name (`1`, `web`, `code`).
- One target resolver accepts an ID, a name, a position, or `focused`, and returns one
  of: exactly one match, no match, several matches.

### Window states

`tiled`, `floating`, `fullscreen` (native macOS), `minimized`, `ignored` (popup).
Windows in the last three states leave the tree and return to their previous place
when the state ends.

### Layout engine interface

A pure interface with three operations:

- insert a window next to an anchor,
- remove a window,
- apply a command (focus, move, swap, resize).

The output is always a map from window to rect for a given available rect.

**Binary split (v1).** A node is a window or a split with an orientation and a ratio.
A new window splits the focused window along its longer side; `split <direction>`
overrides the orientation of the next insertion. Resize changes the ratio of one edge.
Zoom is display-only and leaves the tree untouched.

**Niri (after v1).** A list of columns with proportional widths, and a scroll position
stored separately from the column list. Columns outside the screen are parked the same
way as windows of inactive workspaces.

### Window classification

- Subrole other than standard window, or no fullscreen button → `floating`.
- Window layer other than 0, or no window buttons → `ignored`.
- Per-app exceptions live in a data table, not in code. Users add rules in `init.lua`.
- Ignored windows are re-evaluated on later events, since a popup can become a real
  window.
- Window titles are not used for classification; they can be empty at startup.

### Frame writes

- Order: size, position, size.
- `AXEnhancedUserInterface` is turned off around writes and restored after.
- After a write the real frame is read back.
- The daemon never sends AX requests to its own pid.

### Parking

Windows of inactive workspaces move to the bottom-right corner of the monitor with
1 px visible. The real position before parking is saved to disk on every change. On
quit, on signals, and at the next start after a crash, windows are moved back on
screen.

### Daemon restart

While apps keep running, windows are matched again by pid and window ID, so the layout
survives a restart of the daemon. Windows of an app that restarted are treated as new.

## Control surface

### Protocol

- Unix socket in the user's runtime directory, mode `0600`, plus a check of the peer
  UID.
- One JSON message per line.
- Every mutating response carries the new revision.

### Commands (v1)

Hotkeys, CLI, and socket share one command set.

| Group | Commands |
|---|---|
| Focus | `focus left/right/up/down`, `focus next/prev`, `focus <target>` |
| Arrange | `move <direction>`, `swap <target>`, `resize <direction> <percent>`, `zoom`, `float`, `split <direction>` |
| Workspace | `workspace <name>`, `move-to-workspace <name>`, `layout bsp/niri` |
| Window | `close` |
| Mode | `mode <name>` |
| Query | `ls` (windows, workspaces), `inspect <target>`, `whoami` |
| Automation | `events` (JSON stream), `sync` (full reconcile), `reload` |
| Server | `server run/status/stop` |
| Debug | `debug dump-window` (AX attributes as a JSON fixture) |

All commands accept `--json`.

`whoami` finds the window of the calling process by walking parent pids until it
reaches an app with a known window.

### Events

Window added, window removed, window focused, workspace changed, mode changed, layout
changed. Each event carries the relevant IDs and the revision.

### Config

`~/.config/micwm/init.lua`, evaluated at start and on `reload`. The daemon never calls
into Lua while running.

```lua
local m = require("micwm")

m.set { gaps = 8, default_layout = "bsp" }

m.bind("alt-h", "focus left")
m.bind("alt-shift-h", "move left")
for i = 1, 9 do
  m.bind("alt-" .. i, "workspace " .. i)
  m.bind("alt-shift-" .. i, "move-to-workspace " .. i)
end

m.mode("resize", function()
  m.bind("h", "resize left 5")
  m.bind("escape", "mode default")
end)

m.rule { app = "com.apple.finder", float = true }
m.rule { app = "com.spotify.client", workspace = "media" }
```

- The value of a binding is the exact text of a CLI command.
- A config with errors does not replace the active config. `reload` returns the error
  with its line and the daemon keeps the previous config.
- At start with an invalid config the daemon uses the built-in defaults and reports
  the error in `server status`.

### Hotkeys

Registered with Carbon `RegisterEventHotKey` through a raw `extern "C"` declaration.
No event tap and no Input Monitoring permission. All bindings of all modes are
registered; a mode switch activates the bindings of that mode.

## Error handling

| Situation | Behavior |
|---|---|
| Hung app | AX call times out after 1 s. Its windows stay in the model and are retried on the next event. A timeout never removes a window. |
| Window refuses the size | The frame read back after the write is accepted as is. No retry loop. The rest of the layout is not rearranged in v1. |
| Lost AX notifications | A full sweep runs at start, on wake, on unlock, on `sync`, and on a click after which a known window no longer answers. |
| Locked screen | While locked, no window is removed from the model, even if macOS reports it gone. |
| Daemon quit or signal | A handler moves parked windows back on screen. |
| Daemon crash | The next start moves windows back using the state saved on disk. |
| No Accessibility permission | The daemon starts, reports the missing permission in `server status`, and touches no window. |
| Invalid config | See Config. |

## Testing

- **`core`:** unit tests plus property tests (`proptest`) on each engine. Invariants
  after any sequence of commands: rects do not overlap, they cover the available area,
  and every tiled window appears exactly once.
- **Window classification:** JSON fixtures of AX attributes captured from real apps
  with `micwm debug dump-window`, each with its expected verdict.
- **`macos`:** the AX layer sits behind an interface. The daemon is tested against a
  fake implementation that simulates timeouts, refused sizes, and lost notifications.
- **Protocol:** round-trip serialization tests for every message.
- **Config:** tests for valid configs, each error kind, and reload keeping the old
  config on failure.
- **Manual:** a short checklist run on a real machine at each milestone.

Every handled error path listed above gets a test that triggers it.

## Milestones

Each one is usable on its own.

1. `core` with the binary split engine and its tests.
2. Daemon that detects windows and tiles them on one workspace; CLI with `ls`,
   `focus`, `move`, `resize`.
3. Virtual workspaces with parking and restore.
4. `init.lua`, hotkeys, modes.
5. `events`, `whoami`, per-app rules, signed `.app`.
6. Niri engine.
7. `ui` crate with a focus border.

## Dependencies

| Dependency | Why |
|---|---|
| `objc2` and its framework crates | Bindings to AppKit, Application Services (AX), Core Foundation, Core Graphics |
| `mlua` with vendored Lua | Evaluating `init.lua` |
| `serde`, `serde_json` | Protocol and fixtures |
| `proptest` (dev) | Property tests for the engines |

Versions are pinned exactly and looked up at the time each crate is added.

## Risks

- The `objc2` framework crates have had no release since 2025-10-04 and predate the
  macOS 27 SDK. Mitigation: the platform surface is small, limited to one crate, and
  missing symbols can be declared by hand.
- Window classification needs per-app exceptions that only show up in use. Mitigation:
  the fixture workflow turns each report into a test.
- Parking leaves a 1 px sliver and makes Mission Control show small windows. Accepted
  for v1.
- OmniWM is GPL-2.0-only. Its ideas inform this design; none of its code is copied.

## Research sources

- AeroSpace, `nikitabobko/AeroSpace` at `a35cf19`: tree model, refresh model, window
  heuristics, parking, issue #1615 on the cost of full refresh.
- OmniWM, `OmniNull/OmniWM` at `6809f78`: pure layout engines returning a frame map,
  single state writer, sequence-stamped plans, viewport state separate from columns.
- Rex CLI 0.1.0-preview.25: typed stable IDs, one target resolver, anchor-relative
  verbs, ratio resize, display-only zoom, `whoami`, JSON events.
- Rust window managers on macOS 27: rift, paneru, glide.

## As built (2026-12-15)

This section records where the implementation differs from the design above, and
what was added after the first version. Where they disagree, this section wins.

### Differences from the design

- **Config crate.** `init.lua` loading is its own crate, `micwm-config`, so `mlua`
  stays out of the rest. The Lua state has no `os`, `io`, `debug`, or C modules, and
  a config is stopped after 50 million instructions or 64 MiB.
- **Hotkeys.** Only the active mode's chords are registered; a mode switch replaces
  the set. The design registered all modes and switched between them.
- **Restart.** The arrangement survives a daemon restart through `layout.json`
  (`World::snapshot` / `World::restore`), matching windows by id, pid, and bundle id.
  Windows that were minimized or fullscreen at the time come back as normal windows.
- **Fullscreen and minimized windows** rejoin the layout next to the focused window,
  not at their exact previous place.
- **Classification** is decided when a window first appears; only `ignored` windows
  are reconsidered later.
- **Directional focus** moves between tiled windows only. Floating windows are
  reached with `focus next/prev` or `focus <target>`.

### Added after the first version

- **Menu bar item.** The visible workspace in a filled pill, the other workspaces in
  use as dimmed text, the mode as a dimmed word after them. Drawn as a template
  image. Clicking a workspace switches to it.
- **Lettered workspaces.** Any name works; bindings for letters go in `init.lua`.
- **Minimum sizes.** A tiled window that refuses its size keeps that size as a
  minimum, and its sibling in the split gets the rest. The user's ratio is kept and
  comes back when the constraint goes away.
- **Commands.** `workspace back` (bound to `alt-tab` by default),
  `move-to-workspace <name> --follow`, and `server start`.
- **Focus on close.** Closing the focused window focuses the most recently used
  window left on that workspace. Closing the last one keeps the empty workspace on
  screen.
- **Quiet start.** The backend delivers the windows it finds at start in one sweep, so
  they are placed once.
- **Diagnostics.** `server status -v` and the log name recent Accessibility failures
  by bundle id, call, and error code. `debug windows` gives a reason per failure.
- **Autostart.** `scripts/bundle.sh` builds and signs `micwm.app`. The launch agent
  (`RunAtLoad`, restarted after a crash by `KeepAlive { SuccessfulExit = false }`) is
  managed by the binary itself: `micwm service install|uninstall|status`, run from
  inside the app, stops a daemon outside launchd, writes the plist atomically, and
  boots the agent out and in with the wait and retries launchd needs. The setup
  window's "Turn on" and the menu's "Start at Login" do the same from inside the
  daemon, but only write or remove the plist, which launchd reads at the next login;
  booting out their own agent would stop them. `scripts/install.sh --yes` copies the
  app to `~/Applications` and runs its `service install`; `scripts/uninstall.sh
  --yes` runs `service uninstall`. The decisions (plist text, the steps, the retry
  policy) are pure; `launchctl` and the socket sit behind a `Host` trait.
- **Opening the app.** Without arguments and without a terminal on stdin, `micwm.app`
  offers to move itself to Applications when it runs from a disk image or App
  Translocation (`ditto` to a staging copy, quarantine removed, swapped into place,
  opened), opens the setup window when the daemon runs, starts the launch agent when
  it is installed, and otherwise runs the daemon in its own process.
- **Socket path.** The socket lives in the per-user temp dir from
  `confstr(_CS_DARWIN_USER_TEMP_DIR)`, so a daemon started by launchd and a CLI
  started from a shell agree on it.

### Still open

- Niri engine (milestone 6) and the focus border (milestone 7).
- A tiled window enlarged with the mouse has that size learned as its minimum until
  it is made smaller again, or until `retile` (`alt-shift-r`) forgets it. A window
  moved with the mouse stays where it was dropped until `retile` or the next layout
  change.
