# micwm

A small tiling window manager for macOS, written in Rust.

- One binary: a daemon (`micwm server run`) that owns all state, and a command line
  client that talks to it over a Unix socket.
- Binary split tiling on one monitor, with virtual workspaces. Windows of workspaces
  that are not shown are parked in the bottom-right corner of the screen with one
  pixel visible. Native macOS Spaces are not touched.
- Global hotkeys with modes, configured in `~/.config/micwm/init.lua`.
- Needs the Accessibility permission and nothing else. SIP stays enabled.

Status: version 0.1.0 has **never been run against real windows**. Everything is
tested against a fake window system; see [Not yet verified](#not-yet-verified) and use
the first-run steps below in order.

## Build

Requires Rust 1.98 or later and macOS on Apple Silicon or Intel.

```sh
cargo build --release          # target/release/micwm
scripts/bundle.sh              # also builds dist/micwm.app
```

`scripts/bundle.sh` signs the bundle with the identity in `MICWM_SIGN_IDENTITY`, or ad
hoc when the variable is unset. macOS ties the Accessibility permission of an ad hoc
signed app to one exact build, so the permission is lost on every rebuild. Sign with a
certificate (a self-signed code signing certificate from Keychain Access is enough) to
keep it:

```sh
MICWM_SIGN_IDENTITY="my signing certificate" scripts/bundle.sh
```

The examples below assume `micwm` is on your `PATH`, for example:

```sh
alias micwm="$PWD/target/release/micwm"
```

## The Accessibility permission

macOS gives the permission to the app a process belongs to:

- Started from a shell, that app is **your terminal** (Terminal, Ghostty, iTerm, ...).
- Started as `micwm.app`, it is **micwm**.

Grant it in System Settings > Privacy & Security > Accessibility. On macOS 27 the pane
may be named "Device Control and Data Access".

Only `micwm server run` (without `--dry-run`) ever shows the system prompt. Without the
permission the daemon starts, says how to grant it, touches no window, and begins to
work once the permission is there. If nothing happens after the grant, stop it with
Ctrl-C and start it again.

## First run

Do these in order. Each step risks a little more than the one before.

### a. Look at how windows classify (changes nothing, needs no daemon)

```sh
micwm debug windows
```

```text
ID           PID   KIND      NATIVE  FRAME             APP
window:5121  412   tiled     normal  1280x775+0+25     com.apple.Safari
window:88    977   floating  normal  480x320+200+200   com.apple.systempreferences
```

`tiled` windows will get a place in the layout, `floating` ones are left where they
are, `ignored` ones are never touched. If a normal app window shows as `floating` or
`ignored`, or a popup shows as `tiled`, save its attributes so the rule can be fixed:

```sh
micwm debug dump-window --pid <PID>     # the focused window of that app
sleep 3; micwm debug dump-window        # the focused window of the frontmost app
```

### b. Watch what it would do (moves nothing, registers no hotkeys)

```sh
micwm server run --dry-run -v
```

The daemon reads the real windows and runs the whole pipeline, but every frame write,
focus change, and close is only logged (`dry run: would set frame of window:5121 to
...`). In a second terminal, try commands and watch the log:

```sh
micwm ls
micwm workspace 2
micwm workspace 1
micwm server stop
```

Check that the frames it would set look sensible for your screen. A dry run keeps its
own state file (`state.json.dry-run`) and never asks for the permission.

### c. Run it for real, in a terminal

```sh
micwm server run --no-hotkeys -v      # first: commands from the CLI only
micwm server run -v                   # then: with hotkeys
```

Keep the terminal visible. Ctrl-C puts every parked window back and exits.

Once it works, `open dist/micwm.app` starts the daemon without a terminal (the app has
no Dock icon and no window; stop it with `micwm server stop`). The app needs its own
Accessibility grant.

### d. Default keys

| Key | Command |
|---|---|
| `alt-h` `alt-j` `alt-k` `alt-l` | `focus left` / `down` / `up` / `right` |
| `alt-shift-h` `j` `k` `l` | `move left` / `down` / `up` / `right` |
| `alt-1` ... `alt-9` | `workspace 1` ... `workspace 9` |
| `alt-shift-1` ... `alt-shift-9` | `move-to-workspace 1` ... `9` |
| `alt-f` | `zoom` (show the focused window alone; ends when focus moves) |
| `alt-shift-space` | `float` (take the window out of, or back into, the layout) |
| `alt-r` | `mode resize` |
| in resize mode: `h` `j` `k` `l` | `resize left` / `down` / `up` / `right` by 5% |
| in resize mode: `escape` | `mode default` |

While micwm runs, these chords do not reach other apps. In resize mode that includes
the plain keys `h`, `j`, `k`, `l`, and `escape`, until you press `escape`.

### e. Command line

Every binding value is a CLI command, and the other way round.

```sh
micwm focus left
micwm move right
micwm resize left 5
micwm workspace web                 # workspaces are created on first use
micwm move-to-workspace web
micwm focus finder                  # by app name, window:<id>, #<position>, focused
micwm close

micwm ls                            # windows, then workspaces
micwm ls --json                     # the daemon's answer as one JSON line
micwm inspect focused
micwm whoami                        # the window this shell runs in
micwm events                        # one line per event until Ctrl-C
micwm events --json

micwm server status                 # permission, config errors, hotkeys, AX errors
micwm sync                          # read the screen and all windows again
micwm reload                        # load init.lua again
micwm server stop
micwm --help
```

`--json` works with every command. Errors go to stderr with exit code 1.

## If something goes wrong

Windows of hidden workspaces sit in the bottom-right corner with one pixel visible. To
get them back:

1. `micwm server stop`, or Ctrl-C in the daemon's terminal, or `kill <pid>` (SIGTERM).
   All three write every parked window back to its on-screen frame and wait for the
   apps to carry that out before the process exits. Closing the daemon's terminal
   (SIGHUP) does the same. Frames an app did not confirm within three seconds stay
   in the state file and are written again at the next start.
2. If the daemon crashed or was killed with `kill -9`: the on-screen frame of every
   parked window is saved in `~/.local/state/micwm/state.json` each time it changes.
   Start the daemon again (`micwm server run --no-hotkeys`); it writes those frames
   back before it does anything else, and tries again after its first window scan.
   Then stop it.
3. If that does not help: the window is still listed in Mission Control and in the
   app's Window menu. Window > Move & Resize > Fill (or Window > Zoom) brings it back.

If hotkeys get in the way, `micwm server stop` from any terminal releases them. If the
daemon does not answer, `pkill -TERM -x micwm` does the same.

## Configuration

`~/.config/micwm/init.lua` (or `$XDG_CONFIG_HOME/micwm/init.lua`), Lua 5.4, evaluated at
start and on `micwm reload` only.

- No file: the built-in defaults, which are [`examples/init.lua`](examples/init.lua).
  Copy that file to start your own.
- A file with errors at start: the built-in defaults are used and `micwm server status`
  shows the error with its line.
- A file with errors on `micwm reload`: the command fails with the error and the
  running config stays.

```lua
local m = require("micwm")

m.set { gaps = 8, default_layout = "bsp" }
m.bind("alt-h", "focus left")
m.mode("resize", function()
  m.bind("h", "resize left 5")
  m.bind("escape", "mode default")
end)
m.rule { app = "com.apple.finder", float = true }
m.rule { app = "com.spotify.client", workspace = "media" }
```

The Lua state is sandboxed: no `os`, `io`, `debug`, or `package`.

Environment variables, honoured by the daemon and the client:

| Variable | Replaces |
|---|---|
| `MICWM_SOCKET` | `$TMPDIR/micwm-<uid>.sock` |
| `MICWM_STATE` | `~/.local/state/micwm/state.json` |
| `MICWM_CONFIG` | `~/.config/micwm/init.lua` |

They make a second, separate instance possible, for example a dry run next to nothing
else: `MICWM_SOCKET=/tmp/m.sock MICWM_STATE=/tmp/m.json micwm server run --dry-run`.
Two instances that both move windows would fight; do not run two real ones.

## Workspaces

A workspace exists as soon as it is named in a command; nothing has to be declared.
Names can be numbers, letters, or words: `workspace 3`, `workspace C`, `workspace web`.
The default keys cover `1` to `9`. Lettered ones need bindings in `init.lua`:

```lua
for _, name in ipairs({ "C", "S", "T" }) do
  local key = string.lower(name)
  m.bind("alt-" .. key, "workspace " .. name)
  m.bind("alt-shift-" .. key, "move-to-workspace " .. name)
end
```

A chord can be bound once per mode, so a letter the default keymap already uses
(`h`, `j`, `k`, `l`, `f`, `r`) needs its other binding moved first.

While the daemon runs, the menu bar shows the workspaces in use. The visible one sits
in a filled pill, the others are dimmed text next to it. A workspace without windows is
listed only while it is the visible one. Numbers come first, then names in alphabetical
order. A mode other than the default follows as a dimmed word, for example `resize`.
The item follows the menu bar's light or dark appearance.

## Known limits

- One monitor: the primary screen. Other screens are not supported; what happens to
  windows on them is untested. Tiled windows on them are moved to the primary screen,
  and with a screen to the right of or below the primary one, parked windows show on
  that screen instead of being hidden.
- The parking corner is the corner of the usable area, so with the Dock at the bottom
  a parked window shows as a one-point strip beside the Dock.
- A window keeps the classification (tiled or floating) it got when it was first
  seen; only an ignored window is classified again. Use `float` to change it.
- Layout: binary split only. `layout niri` is refused.
- A window that refuses its size (fixed-size or with a minimum size) keeps the size it
  chose; the rest of the layout is not rearranged around it, so it can overlap.
- Parked windows leave a one-pixel sliver in the corner and appear small in Mission
  Control.
- Bound chords are taken from every app while the daemon runs (`alt-h` no longer types
  a character). A chord another app already holds is not registered; `micwm server
  status` names it.
- Native fullscreen and minimized windows leave the layout and return when that ends.
- After the daemon restarts, windows are matched by process and window ID, but the
  arrangement and workspaces of the previous run are not restored: every window is
  tiled again on workspace 1.
- No bar, no focus border, no animations, no `exec` in bindings.
- `micwm sync` answers at once; the window list follows within two seconds.

## Not yet verified

The daemon logic, the layout engine, the protocol, and the config loader are covered by
tests, and the real binary's main loop, socket, signals, reload, and shutdown were run
in a dry run without the Accessibility permission. Nothing below has ever run against
real windows:

- All Accessibility code: listing and classifying windows of real apps, per-app
  observers, the one-second timeout, the private `_AXUIElementGetWindow` on macOS 27.
- Frame writes (size, position, size, with `AXEnhancedUserInterface` turned off around
  them) and whether macOS accepts the parking position or clamps it.
- Focus (raise, then activate the app) and close (press the close button).
- Carbon hotkeys arriving in the main loop on macOS 27.
- The permission prompt, and the daemon noticing a grant without a restart.
- Lock, unlock, wake, app launch and termination, and screen change notifications.
- Native tabs, native fullscreen, minimized and hidden apps.
- Putting windows back at quit and waiting for the apps (`flush`).
- `micwm.app` started with `open` (it runs the daemon when started without arguments).
- Focus reports that arrive late. The model ignores a report that repeats the last
  one (macOS keeps the focus on a parked window while an empty workspace is shown)
  and the first report after its own focus request when it names another window. Two
  workspace switches within a fraction of a second may still flip back and forth
  once, and closing the last window of a workspace follows the focus macOS picks,
  which can be a window on another workspace.
- A window that a rule sends to a hidden workspace: it is parked and the focus is
  handed back to the visible workspace; whether macOS reports the new window's focus
  again afterwards, which would show its workspace, is not known.

## Manual test checklist

Ordered by risk. Run the daemon with `-v` in a visible terminal, and after each step
look at `micwm server status` (`ax errors`, `hotkeys`) and the log.

1. **Hotkeys arrive.** `micwm server run --dry-run -v` registers none, so use
   `micwm server run -v` with one or two normal windows open. Press `alt-h`: the log
   shows `hotkey <n>: focus left`. `micwm server status` shows `hotkeys ok` or the
   chords that were refused.
2. **Frame writes on normal windows.** Open two Safari or Terminal windows. They split
   the screen with 8-point gaps and no overlap. `alt-shift-l` exchanges them;
   `alt-r`, `h`, `escape` resizes.
3. **Fixed-size windows.** Open System Settings (cannot be resized freely) and
   Calculator. Check with `micwm debug windows` how each classifies. A window that is
   tiled and refuses its size keeps its own size, and the log shows no loop of writes
   to it.
4. **Parking and restore.** `alt-2`: the windows vanish to the bottom-right corner.
   `alt-1`: they come back to the same frames. Check
   `cat ~/.local/state/micwm/state.json` while on workspace 2, then Ctrl-C there: the
   windows return and the file is gone.
5. **Crash recovery.** On workspace 2 run `kill -9 <pid>`. Windows stay parked. Start
   the daemon again: they return.
6. **Native tabs.** In Finder or Terminal open a second tab (`cmd-t`), switch tabs,
   drag a tab out into its own window. Expected: one tile per visible window, no tile
   for a background tab.
7. **Native fullscreen.** Put a window into fullscreen (green button) and back. It
   leaves the layout, the others fill the space, and it returns to the layout after.
8. **Focus commands.** `alt-h/j/k/l` between three windows of different apps; the
   right window is raised and takes keyboard input. `micwm focus finder`.
9. **Lock and unlock.** Lock the screen (`ctrl-cmd-q`), unlock. No window was dropped
   (`micwm ls` before and after), and the layout is unchanged.
10. **A hung app.** `kill -STOP <pid of an app>`, then `alt-2` and `alt-1`. Other
    windows move at once; `ax errors` counts timeouts; nothing is removed from
    `micwm ls`. `kill -CONT <pid>`, then `micwm sync`: the window is placed again.
11. **Dock show and hide.** Toggle Dock hiding (`alt-cmd-d`). The layout takes the new
    usable area; if not, `micwm sync` does it.

When a window is classified wrongly, send the output of
`micwm debug dump-window --pid <PID>`: it is the fixture format of
`crates/macos/fixtures/`.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check
```

`cargo test` starts the real binary a few times as
`micwm server run --dry-run --no-hotkeys` on a socket in a temp directory. It moves no
window, registers no hotkey, and never asks for the permission.

Layout: `crates/core` (model and layout, no macOS code), `crates/ipc` (protocol),
`crates/macos` (Accessibility, hotkeys, main loop), `crates/config` (`init.lua`),
`crates/micwm` (daemon, CLI, wiring). The design is in
`docs/superpowers/specs/2026-12-14-micwm-design.md`.
