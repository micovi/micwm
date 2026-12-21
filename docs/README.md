# micwm reference

Start with the [interactive demo](https://wm.micovi.me/#play) or the
[installation guide](https://wm.micovi.me/docs.html#getting-started).

| I want to… | Read |
| --- | --- |
| Get started | [First launch](#install) · [Default keys](#default-keys) · [Command line](#command-line) |
| Customize micwm | [Lua](configuration.md) · [Settings](configuration.md#settings-window) · [Focus border](configuration.md#focus-border) |
| Organize windows | [Workspaces](workspaces.md#workspaces) · [Multiple displays](workspaces.md#monitors) |
| Manage the app | [Start at login](#autostart) · [Updates](troubleshooting.md#updates) · [Privacy](#privacy) |
| Solve a problem | [Restore windows](troubleshooting.md#restore-windows-and-release-shortcuts) · [Known limits](troubleshooting.md#known-limits) |
| Work on the code | [Development](development.md) · [Core API](core-api.md) · [Releases](releasing.md) |

## Install

[Download micwm](https://wm.micovi.me/#setup) for Apple Silicon or
[build from source](development.md#building-from-source) on either Apple Silicon or Intel.
If you open the app from a disk image, [move it to Applications](#opening-micwmapp)
when prompted. Setup walks you through Accessibility, shortcuts and starting at login.

### The command line

Homebrew puts `micwm` on your `PATH`. If you installed the DMG in `/Applications`,
run these commands in Terminal to check that micwm is running.

```sh
export PATH="/Applications/micwm.app/Contents/MacOS:$PATH"
micwm server status
```

### The Accessibility permission

macOS gives the permission to the app a process belongs to:

- Started from a shell, that app is **your terminal** (Terminal, Ghostty, iTerm, ...).
- Started as `micwm.app`, it is **micwm**.

Grant it in System Settings > Privacy & Security > Accessibility. On macOS 27 the pane
may be named "Device Control and Data Access".

Only `micwm server run` (without `--dry-run`) ever shows the system prompt. Without the
permission the daemon starts, says how to grant it, touches no window, and begins to
work once the permission is there. If nothing happens after the grant, choose
**Restart micwm** in the menu bar.

The permission belongs to one signed app. Keep a single copy of `micwm.app`: a second
one (for example in both `/Applications` and `~/Applications`) needs its own grant, and
the login service runs only the copy it was installed from.

### Setup window

A small window in five steps: what micwm does, workspaces and the menu bar item, the
Accessibility permission, your keys (read from `init.lua`), and where the config is.
The permission row checks once every half second and turns green by itself once the
permission is there; "Open System Settings" asks macOS once (so micwm appears in the
list) and opens the pane.

- `micwm onboarding` opens it in `micwm.app` (the bundle the binary is in, else
  `~/Applications/micwm.app`), so the permission it shows is the app's.
  `micwm onboarding --here` opens it in the current process instead; the permission
  shown is then your terminal's.
- `micwm server run` opens it once by itself when the permission or `init.lua` is
  missing, instead of the system prompt. Closing it writes
  `~/.local/state/micwm/onboarded` (next to the state file); delete that file to see it
  at the next start again. A dry run never opens it.
- Opening `micwm.app` while the daemon runs opens it too.

The last step's "Starts at login" card has a "Turn on" button that installs the
LaunchAgent (see [Autostart](#autostart)); a failure shows in red on the card. Below
it, two checkboxes choose what telemetry may send (see [Privacy](#privacy)).

## Default keys

| Key | Command |
|---|---|
| `alt-h` `alt-j` `alt-k` `alt-l` | `focus left` / `down` / `up` / `right` |
| `alt-shift-h` `j` `k` `l` | `move left` / `down` / `up` / `right` |
| `alt-1` ... `alt-9` | `workspace 1` ... `workspace 9` |
| `alt-shift-1` ... `alt-shift-9` | `move-to-workspace 1` ... `9` |
| `alt-tab` | `workspace back` (the workspace shown before; again to return) |
| `alt-f` | `zoom` (show the focused window alone; ends when focus moves) |
| `alt-shift-space` | `float` (take the window out of the layout and center it, or put it back) |
| `alt-shift-r` | `retile` (put windows moved or resized with the mouse back in place) |
| `alt-r` | `mode resize` |
| `alt-shift-/` (⌥⇧?) | `shortcuts` (every key binding, at the right edge of the screen) |
| in resize mode: `h` `j` `k` `l` | `resize left` / `down` / `up` / `right` by 5% |
| in resize mode: `escape` | `mode default` |

The commands that work across displays (`focus-monitor`, `move-to-monitor`,
`move-workspace-to-monitor`) have no default keys; see [Monitors](workspaces.md#monitors) for
bindings to add.

While micwm runs, these chords do not reach other apps. In resize mode that includes
the plain keys `h`, `j`, `k`, `l`, and `escape`, until you press `escape`.

`alt-tab` does not touch macOS's own app switcher, which is `cmd-tab`. Some apps use
`alt-tab` themselves (terminals that send it to the shell, editors, remote desktop
clients); while micwm runs they no longer get it. Rebind it in `init.lua` if that is in
the way. These are the built-in defaults: if you already have your own
`~/.config/micwm/init.lua`, it gets `alt-tab` only once you add
`m.bind("alt-tab", "workspace back")` to it.

## Command line

First, [add micwm to your PATH](#the-command-line) if you installed the DMG.
Window commands also work as binding values. Administration commands such as
`update install` are available only from the CLI or menu.

```sh
micwm focus left
micwm move right
micwm resize left 5
micwm workspace web                 # workspaces are created on first use
micwm workspace back                # the workspace shown before; again to return
micwm move-to-workspace web         # send the focused window, stay here
micwm move-to-workspace web --follow    # send it and go along
micwm move-app com.spotify.client 9 # send every Spotify window to workspace 9
micwm focus-monitor right           # the display on that side; also next, prev
micwm move-to-monitor next          # send the focused window there and go along
micwm move-workspace-to-monitor left    # show the focused workspace there
micwm focus finder                  # by app name, window:<id>, #<position>, focused
micwm close
micwm retile                        # put windows moved by hand back in place
micwm exec open -a Notes            # run a shell command (see Running commands)
micwm shortcuts                     # show or hide the key binding overlay
micwm settings                      # open the settings window

micwm ls                            # windows, then workspaces, then the
                                    # monitors when there are several
micwm ls --json                     # the daemon's answer as one JSON line
micwm inspect focused
micwm whoami                        # the window this shell runs in
micwm events                        # one line per event until Ctrl-C
micwm events --json

micwm server status                 # permission, config errors, hotkeys, AX errors
micwm server status -v              # also lists the recent failed AX calls
micwm sync                          # read the displays and all windows again
micwm reload                        # load init.lua again
micwm server stop
micwm onboarding                    # the setup window
micwm service status                # the LaunchAgent (see Autostart)
micwm telemetry status              # what may be sent (see Privacy)
micwm telemetry usage off           # or on; crashes on|off likewise
micwm --help
```

`--json` works with every command. Errors go to stderr with exit code 1.

## Autostart

launchd starts the daemon at login through the LaunchAgent
`~/Library/LaunchAgents/dev.micovi.micwm.plist`. There are three ways to install it,
all of which end in the same code:

- **The setup window:** "Turn on" on its last step.
- **The menu bar menu:** **Start at Login**.
- **The command line**, run as the binary inside the app:

  ```sh
  /Applications/micwm.app/Contents/MacOS/micwm service install
  micwm service status          # installed? loaded? the daemon's pid
  micwm service uninstall       # unload and remove the plist; app, config, logs stay
  ```

`service install` refuses to run outside `micwm.app` (the agent must run the app, which
holds the Accessibility permission) and from a disk image or a copy macOS translocated.
It stops a daemon that runs outside launchd (only one daemon can hold the socket),
writes the plist, unloads an older agent and waits until launchd has let go of it, and
loads the new one, so the daemon starts at once. `--json` prints the resulting state.

The setup window and the menu work inside the running daemon, so they only write or
remove the plist: launchd reads it at the next login. Unloading the agent from inside
its own daemon would stop it, and loading it would start a second daemon. Until the
next login a daemon you opened by hand is not restarted after a crash; quit it and
open `micwm.app` again to hand over to launchd at once.

### Opening micwm.app

Opened from the Finder or with `open` (no arguments, no terminal on stdin), the app
decides what to do:

1. From a disk image or a translocated copy it asks "Move micwm to Applications?".
   **Move to Applications** copies it with `ditto` to where a `micwm.app` already is,
   else to `/Applications` when you may write there, else to `~/Applications`; an older
   copy is replaced only after the copy worked. It removes the quarantine attribute
   from the copy (or macOS would translocate it again) and opens it. **Quit** quits.
2. When the daemon runs, it opens the setup window.
3. When the LaunchAgent is installed, it starts it, as `micwm server start` does.
4. Otherwise it becomes the daemon, as `micwm server run`; the first start shows the
   setup window.

`micwm` typed in a terminal without arguments still prints the usage hint.

## Privacy

The official signed app sends anonymous events to [Aptabase](https://aptabase.com)
(EU region), so we can see how many people run micwm, on which versions, and what
breaks. The app also checks GitHub for [updates](troubleshooting.md#updates).

| Event | When | Extra data | Setting |
|---|---|---|---|
| `first_run` | the first start with usage sharing on | none | usage, on by default |
| `active` | at most once a day while micwm runs | none | usage |
| `updated` | the first start on a new version | the previous version | usage |
| `crash` | the start after micwm crashed | source file and line, the panic message (at most 180 characters, paths removed), the version | crash reports, off by default |
| `update_failed` | an update install failed | the stage, the reason (at most 180 characters, paths removed) | crash reports |

Every event also carries the micwm version, the macOS version, your language code
(such as `en`), the architecture (`arm64`), and a random number that is new for every
request. Never sent: window titles, app names or bundle IDs, keys you press, commands,
your config, file paths, your user name, or anything that identifies you or your Mac
across requests. Aptabase counts users with a daily-rotating hash it computes on its
side.

Turn it off, or crash reports on, any of these ways:

- `micwm telemetry usage off`, `micwm telemetry crashes on`; `micwm telemetry status`
  shows the choices. No restart needed: the daemon reads the file before every send.
- **Share Anonymous Usage** and **Send Crash Reports** in the menu bar menu.
- The two checkboxes on the last step of the setup window.
- `DO_NOT_TRACK=1` (any non-empty value but `0`) or `MICWM_TELEMETRY=0` in the
  daemon's environment turns everything off, whatever the choices say.

The choices are kept in `~/.local/state/micwm/telemetry.json`. A crash leaves
`crash.json` next to it; the next start sends it when crash reports are on and
deletes it either way. Dry runs, builds from source (they have no Aptabase key) and
copies that are not the official signed app send nothing.
