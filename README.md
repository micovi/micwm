# micwm

A small tiling window manager for macOS, written in Rust.

- One binary: a daemon that owns all state, and a command line client that talks to
  it over a Unix socket.
- Binary split tiling on one monitor, with virtual workspaces. Windows of workspaces
  that are not shown are parked in the bottom-right corner of the screen with one
  pixel visible. Native macOS Spaces are not touched.
- Global hotkeys with modes, configured in `~/.config/micwm/init.lua`.
- Needs the Accessibility permission and nothing else. SIP stays enabled.

Website and docs: <https://micovi.github.io/micwm/>

## Install

Download the DMG from the [latest release](https://github.com/micovi/micwm/releases/latest)
(Apple Silicon), or use Homebrew:

```sh
brew tap micovi/tap
brew trust micovi/tap
brew install --cask micovi/tap/micwm
```

Open micwm. From the disk image it offers to move itself to Applications (see
[Opening micwm.app](#opening-micwmapp)), then it starts tiling and opens the setup
window, which walks you through the Accessibility permission, your keys, and starting
at login. Intel Macs: [build from source](#building-from-source).

### The command line

Homebrew puts `micwm` on your `PATH`. For the DMG, add the app's executable folder:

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

While micwm runs, these chords do not reach other apps. In resize mode that includes
the plain keys `h`, `j`, `k`, `l`, and `escape`, until you press `escape`.

`alt-tab` does not touch macOS's own app switcher, which is `cmd-tab`. Some apps use
`alt-tab` themselves (terminals that send it to the shell, editors, remote desktop
clients); while micwm runs they no longer get it. Rebind it in `init.lua` if that is in
the way. These are the built-in defaults: if you already have your own
`~/.config/micwm/init.lua`, it gets `alt-tab` only once you add
`m.bind("alt-tab", "workspace back")` to it.

## Command line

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
micwm focus finder                  # by app name, window:<id>, #<position>, focused
micwm close
micwm retile                        # put windows moved by hand back in place
micwm exec open -a Notes            # run a shell command (see Running commands)
micwm shortcuts                     # show or hide the key binding overlay
micwm settings                      # open the settings window

micwm ls                            # windows, then workspaces
micwm ls --json                     # the daemon's answer as one JSON line
micwm inspect focused
micwm whoami                        # the window this shell runs in
micwm events                        # one line per event until Ctrl-C
micwm events --json

micwm server status                 # permission, config errors, hotkeys, AX errors
micwm server status -v              # also lists the recent failed AX calls
micwm sync                          # read the screen and all windows again
micwm reload                        # load init.lua again
micwm server stop
micwm onboarding                    # the setup window
micwm service status                # the LaunchAgent (see Autostart)
micwm telemetry status              # what may be sent (see Privacy)
micwm telemetry usage off           # or on; crashes on|off likewise
micwm --help
```

`--json` works with every command. Errors go to stderr with exit code 1.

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

m.set { gaps = 8, default_layout = "bsp", update_check = "daily" }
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
| `MICWM_SOCKET` | `micwm-<uid>.sock` in the per-user temp dir (`getconf DARWIN_USER_TEMP_DIR`, the `$TMPDIR` of a login shell) |
| `MICWM_STATE` | `~/.local/state/micwm/state.json`; `layout.json`, `updates.json`, `telemetry.json` (the telemetry choices) and `crash.json` (a pending crash report) go in the same directory |
| `MICWM_CONFIG` | `~/.config/micwm/init.lua` |

`DO_NOT_TRACK` (any non-empty value but `0`) or `MICWM_TELEMETRY=0` in the daemon's
environment turns telemetry off (see [Privacy](#privacy)).

They make a second, separate instance possible, for example a dry run next to nothing
else: `MICWM_SOCKET=/tmp/m/d.sock MICWM_STATE=/tmp/m/state.json micwm server run
--dry-run`. Give each instance a directory of its own: the layout file is always
`layout.json` next to the state file, whatever the state file is called.
Two instances that both move windows would fight; do not run two real ones.

### Workspace strip

Hold the workspace modifier (alt with the built-in keys) for 200 ms and a strip fades
in at the bottom of the screen. Release the modifier and it fades out.

The strip has one pill per workspace: every workspace with a tiled or floating window,
plus the visible one even when it is empty, in the order of the menu bar item. A pill
shows the workspace name and the icon of each app on it. An app with several windows
there has their count on its icon, and the app of the workspace's focused window has a
dot under it. On macOS 26 and later the strip is a capsule of Liquid Glass and the
pill of the visible workspace is glass tinted with the focus border's colour (the
accent colour when no border is set); on older systems the strip is a blurred panel
and that pill is filled. Either way the pill has dark text when its colour is a
light one and white text otherwise, and the others are dimmed. When the
strip would be wider than the screen, icons shrink, then the other pills show only
their name and the number of apps, then pills are left out from the end with a `+N`.

It is there to look at: it takes no clicks and never takes the focus.

- A micwm key such as `alt-3` or `alt-h` leaves the strip up, and it follows what the
  key did.
- A key micwm does not bind, a click or a drag hides it until the modifier is released.
  The same holds during the 200 ms, so typing `alt-t` or dragging with alt held never
  shows it.
- The trigger is the modifier, or modifiers, that every `workspace <name>` binding of
  the default mode has: alt with the built-in keys, ctrl and alt together if you bind
  `ctrl-alt-1` to `ctrl-alt-9`. If those bindings share no modifier, or there are
  none, there is no strip, and the log says so.
- A key pressed with the modifier and another one, such as `alt-shift-t`, keeps it
  away too, whichever of the two is released first.
- It does not appear while the [shortcuts overlay](#shortcuts-overlay) is open, and
  holding the modifier while one of micwm's own windows (settings, setup) has the
  keyboard does not call it up: micwm sees no keys there. A strip that is up when such
  a window opens goes away within 200 ms of the release, because micwm checks the
  keyboard five times a second while the strip shows.

micwm watches modifiers, keys and clicks in other apps only for this strip, and only
while it can show. With `hud` off, or with workspace bindings that share no modifier,
nothing is watched.

To turn it off, use one of:

```lua
m.set { hud = false }   -- init.lua
```

```json
{ "version": 1, "hud": false }
```

The second is `settings.json`; the "Workspace strip" switch on the General page of the
settings window writes it for you.

### Settings window

A window for the common settings, so they can be changed without editing Lua. Open it
with `micwm settings`, with "Settings…" in the menu bar item's menu, or with a key of
your own:

```lua
m.bind("alt-comma", "settings")
```

Opening it again brings the open window to the front. Each time the window comes to
the front it reads `init.lua`, `settings.json`, the login item and the telemetry
choices again, so it shows what you changed elsewhere in the meantime. It has four
pages:

- **General:** the gaps, the default layout, the focus border (on or off, width,
  radius, and a colour from five swatches), the [workspace strip](#workspace-strip)
  (on or off), starting at login, and the two telemetry choices.
- **Workspaces:** which app opens on which workspace (see below).
- **Keys:** the keys of `init.lua`, read-only, with a button that opens the file.
- **Updates:** the running version, whether micwm looks for releases daily or only
  when asked, and "Check now".

There is no Save button. Each change is written to `settings.json` (next section) and
applied at once; a slider writes when you let go of it. If the file cannot be written,
the window says why in a red banner and the setting stays as it was.

`init.lua` keeps the last word. A setting given to `m.set` is dimmed in the window with
the note "set in init.lua" and does not react. To change it in the window, remove that
key from `m.set` in `init.lua` and run `micwm reload`.

If `settings.json` has an error, the window shows it and changes nothing but for one
button, "Reset settings", which replaces the file with an empty one. This also holds
when the file breaks while the window is open: the next change is not written, and the
window shows the error. If you have repaired the file in the meantime, "Reset settings"
leaves it alone and the window shows what it says.

**The Workspaces page** assigns apps to workspaces. The switch at the top turns the
whole feature on or off; while it is off the assignments are kept and apps open where
you are.

- Drag an app from the "Running" tray onto a workspace card. Its open windows go there
  now, and its new windows open there from now on. The tray shows up to 11 running
  apps that have no workspace yet; "+" picks any other app from `/Applications`.
- Drag an app from one card to another to move it. Drag it off the cards to remove its
  assignment; its windows stay where they are.
- Without dragging: click an app, then press 1 to 9 to assign it, ⌫ to remove it, or
  esc to cancel.
- An app that an `m.rule` in `init.lua` sends to a workspace is shown on that workspace
  with a lock and cannot be moved here. On a card, the apps you can move come first.
- A card with more than four apps shows three and a "+N" for the others. Click "+N" to
  see the next three; after the last ones the first come back.
- An assigned app that is not installed is shown as a tile with a letter; select it
  and the line under the cards shows its name.
- After the cards 1 to 9 come the other workspaces your configuration names: those of
  an assignment, of an `m.rule`, and of a key binding such as
  `m.bind("alt-c", "workspace C")`. Scroll to see them. Numbers come first, then
  names in alphabetical order.
- "New workspace", under the tray at the right, asks for a name and adds a card for
  it. A name is one word without `:`, not starting with `#`, and not `focused`; `c`
  and `C` are two workspaces. The new card is saved when you drop an app on it. A card
  without an app is gone when the window closes, unless a key binding names the
  workspace. The keys 1 to 9 do not reach a named workspace: drag the app there.

To look at the window without a daemon: `cargo run -p micwm-macos --example settings`
opens it on sample data and prints each change instead of writing it (stop it with
Ctrl-C), and `-- --snapshot <dir>` renders every page to PNG in light and dark.

### settings.json

`~/.config/micwm/settings.json`, next to `init.lua`, holds settings as data. The
[settings window](#settings-window) writes it. You can also edit it by hand or with a
script, then run `micwm reload`.

```json
{
  "version": 1,
  "gaps": 8,
  "default_layout": "bsp",
  "update_check": "daily",
  "border": { "width": 3, "radius": 16, "color": "accent" },
  "hud": true,
  "app_workspaces": {
    "enabled": true,
    "apps": { "com.spotify.client": "9" }
  }
}
```

- `version` is required and must be `1`. Every other key is optional and has the
  meaning and the ranges of the same field of `m.set`. `"border": null` or no `border`
  means no border.
- `null` for `gaps`, `default_layout` or `update_check` means the same as leaving the
  key out: the built-in default.
- `hud` is `true` or `false`: whether the [workspace strip](#workspace-strip) shows.
  It is on when the key is left out.
- Bundle IDs in `apps` are compared without case and written in lower case. The same
  bundle ID twice, in different case, is an error.
- With `app_workspaces.enabled`, each app's new windows open on its workspace, like
  `m.rule { app = ..., workspace = ... }`. With it off the list is kept and unused.
- `init.lua` has the last word: a setting given to `m.set` makes the same key of
  `settings.json` have no effect, and an `m.rule` for an app wins over its entry in
  `apps`. An `init.lua` copied from an older default file has the line
  `m.set { gaps = 8, default_layout = "bsp", update_check = "daily" }`; remove it, or
  the fields you want `settings.json` to decide.
- An unknown key, a wrong type or a value out of range is reported like an error in
  `init.lua`, and the configuration in use stays.

### Focus border

A ring around the focused window, off by default:

```lua
m.set { border = true }                                          -- accent colour, 3 points
m.set { border = { width = 4, radius = 20, color = "#ff8800" } }  -- any of the three
```

`width` is 1 to 20 points and the ring sits outside the window, in the gap, so keep
`gaps` at least as wide. `radius` (0 to 40, default 10) is the corner radius of the
windows it surrounds. `color` is `"accent"`, the accent colour from System Settings >
Appearance (followed when you change it), or `"#rrggbb"`. The ring shows around a tiled
or floating window of the visible workspace, zoomed ones included, and hides while
the screen is locked or the window is fullscreen. Windows in front of the focused one
cover it. It follows the frame the app reports, so it trails a window you drag.

### Shortcuts overlay

`shortcuts` shows every key binding in a panel at the right edge of the screen: the
`default` mode first, then each other mode, with the active one marked. It takes no
clicks and leaves the focus where it is. The same key, `escape` (unless the mode binds
it), or any other micwm key hides it; it also hides by itself after 10 seconds. The
built-in keys bind it to `alt-shift-slash` (⌥⇧?); with your own `init.lua`, add

```lua
m.bind("alt-shift-slash", "shortcuts")
```

To look at it without a daemon: `cargo run -p micwm --example shortcuts -- <dir>`.

### Running commands

`exec` runs the rest of the line with `/bin/sh -c` in your home folder and does not
wait for it:

```lua
m.bind("alt-return", "exec open -na Terminal")
m.bind("alt-shift-n", "exec open -a Notes")
```

The daemon started at login has launchd's short `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin`),
so use `open -a <App>` for apps and full paths for other tools, for example
`/opt/homebrew/bin/...`. A line that exits with an error is logged with its status and
the start of its stderr (see Show Logs). On the command line, the words after `exec`
are joined with spaces, like `ssh` does; quote the whole line to keep its quotes:

```sh
micwm exec 'open -a "Visual Studio Code"'
```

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

A click on the item opens its menu:

- The workspaces in the item, in the same order, the visible one checked. Choose one to
  show it.
- **Open Config** opens the config file the daemon loads (`MICWM_CONFIG` or
  `~/.config/micwm/init.lua`) in the app macOS uses for `.lua` files, or in the
  default text editor when there is none. A missing file is first created with the
  default config.
- **Reload Config** does what `micwm reload` does. When the file has an error, the
  first line of it shows, greyed out, below this item until a reload succeeds; the
  whole message is in the log and in `micwm server status`.
- **Show Logs** opens `~/Library/Logs/micwm/micwm.log` in Console. It is greyed out
  when that file does not exist (the daemon only ever ran in a terminal).
- **Start at Login** is checked while the LaunchAgent's plist exists. Choosing it
  writes or removes the plist; launchd reads it at the next login (see
  [Autostart](#autostart)).
- **Restart micwm** stops the daemon as `micwm server stop` does (parked windows go
  back on screen, the arrangement is saved) and starts it again. Under the
  LaunchAgent the daemon exits with status 1 and launchd starts it again; launchd
  waits up to 10 seconds when the daemon ran for less than that. Started any other
  way, the daemon runs its own binary again with the same arguments, in the same
  terminal or log file.
- **Quit micwm** is `micwm server stop`. launchd does not start it again until the
  next login or `micwm server start`.

The arrangement (workspaces, their layouts, which window is where, floating windows,
which workspace is shown) is saved in `~/.local/state/micwm/layout.json` after each
change and kept when the daemon stops. The next start restores it: windows that still
exist return to their workspace and place, and the windows of hidden workspaces are
parked again. A window is recognized by its window ID, process, and app, so after an
app restarts its windows count as new and are tiled on the visible workspace, like any
new window; windows that are gone are dropped. A layout file that cannot be read is
logged and ignored. Delete it, with the daemon stopped, to start from scratch.

## Updates

The signed Apple Silicon app checks GitHub for the latest stable release once
every 24 hours, including across restarts. A dot in the menu bar means a newer
version is available. Choose **Update to micwm …** to review it or **Check for
Updates…** for a fresh check. Background checks never open a window.

The update window shows the installed and available versions and a plain-text
preview of the release notes. Scroll in **What’s new** for longer notes or use
**View on GitHub** to read the full release. **Later** closes the window.
**Install and Restart** authorizes only the displayed version. You can reopen
the window from the menu to follow a download or verification in progress.

```sh
micwm update check
micwm update check --json
micwm update install
```

With `--json`, both commands return one final response, including on failure.
A check needs a public release. If the repository is private or no public release
exists yet, micwm reports that it cannot check. It never uses GitHub credentials.

To disable automatic checks, set `m.set { update_check = "manual" }` in
`init.lua` and run `micwm reload`. Use `"daily"` to resume. A startup config
error pauses automatic checks until the config loads successfully. A failed
reload keeps the previous setting. Dry runs and local development builds can
check manually.

For a Homebrew installation, use `brew upgrade --cask micovi/tap/micwm`.
For a direct installation, the app must be the official, user-owned
`micwm.app` in a writable directory. Run the CLI from that same app. If no
daemon is running, the updater tests the new version in isolation and leaves
the daemon stopped.

### If an update fails

micwm checks the ZIP checksum, signing identity, version and Gatekeeper assessment,
then tests startup before swapping bundles. It keeps the old app until the new one
responds correctly. If startup fails, it attempts to restore the previous version.
A running LaunchAgent restarts through launchd. Without an agent, micwm restarts
directly from its original path.

An interrupted update normally recovers on the next launch. If the new app cannot
launch and the installer is gone, keep both copies. With the daemon stopped, run
the retained executable using the installation directory and transaction ID
from the error or the log. For example, replace `<id>` in

```sh
"$HOME/Applications/.micwm.update/<id>/micwm.app/Contents/MacOS/micwm" update recover
```

Recovery checks the pending transaction, both directory identities and the
signature of the old copy before swapping back. It leaves the daemon stopped.
If recovery refuses, keep both copies and the transaction record for diagnosis.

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
   It then restores the saved layout (see [Workspaces](#workspaces)), which parks the
   windows of hidden workspaces again; `micwm server stop` puts everything on screen.
3. If that does not help: the window is still listed in Mission Control and in the
   app's Window menu. Window > Move & Resize > Fill (or Window > Zoom) brings it back.

If hotkeys get in the way, `micwm server stop` from any terminal releases them. If the
daemon does not answer, `pkill -TERM -x micwm` does the same.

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
- After a restart only windows with the same window ID, process, and app return to
  their place (see [Workspaces](#workspaces)); after a reboot or an app restart they
  are new windows.
- Choosing a workspace named `back` in the menu bar shows it, but `workspace back`
  typed or bound always means the previous workspace.
- No bar, no animations.
- `micwm sync` answers at once; the window list follows within two seconds.

Less tested so far: native tabs, fullscreen and minimized windows, lock, unlock and
wake, hung apps, focus reports that arrive late (two workspace switches within a
fraction of a second may flip back once; closing the last window of a workspace follows
the focus macOS picks), and a window that a rule sends to a hidden workspace. Reports
are welcome, with `micwm server status -v` and the log.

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
breaks. Nothing else leaves your Mac.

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

## Development

### Building from source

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

To use this build's CLI, put it on your `PATH`, for example:

```sh
alias micwm="$PWD/target/release/micwm"
```

### Trying a build safely

Do these in order. Each step risks a little more than the one before.

#### Look at how windows classify (changes nothing, needs no daemon)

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

#### Watch what it would do (moves nothing, registers no hotkeys)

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
own state and layout files (`state.json.dry-run`, `layout.json.dry-run`) and never
asks for the permission.

Only what touches windows is held back. The menu bar item and the settings window of a
dry run work for real: the window writes your real `settings.json` and telemetry
choices and can turn starting at login on or off, as the menu's items can.

#### Run it for real, in a terminal

```sh
micwm server run --no-hotkeys -v      # first: commands from the CLI only
micwm server run -v                   # then: with hotkeys
```

Keep the terminal visible. Ctrl-C puts every parked window back and exits.

Once it works, `open dist/micwm.app` starts the daemon without a terminal (the app has
no Dock icon and no window; stop it with `micwm server stop`). The app needs its own
Accessibility grant. To install it with a LaunchAgent, see
[Installing a build](#installing-a-build).

### Installing a build

`scripts/install.sh` copies `dist/micwm.app` to `~/Applications` and runs its
`micwm service install`. It is prepared, not run for you: without `--yes` it only
prints what it would do.

1. Build and sign the app with a real identity, so the Accessibility grant survives
   rebuilds. List the identities you have, then build with one of them:

   ```sh
   security find-identity -v -p codesigning
   MICWM_SIGN_IDENTITY="<name from the list>" scripts/bundle.sh
   ```

   A self-signed code signing certificate made in Keychain Access is enough.
2. Look at the plan, then install:

   ```sh
   scripts/install.sh          # prints the steps, changes nothing
   scripts/install.sh --yes    # copies the app to ~/Applications/micwm.app and
                               # runs its `micwm service install`
   ```

3. Grant Accessibility to `~/Applications/micwm.app` in System Settings > Privacy &
   Security > Accessibility (add it with `+` if it is not listed). The grant your
   terminal has does not carry over. The daemon starts working as soon as the grant is
   there.

The agent runs `micwm.app/Contents/MacOS/micwm server run` with `RunAtLoad` and
restarts it only after a crash (`KeepAlive` with `SuccessfulExit` false). It reads
`~/.config/micwm/init.lua` and `~/.local/state/micwm/` as a shell-started daemon does
(launchd sets no `XDG_*` variables; if your shell does, the two disagree), and the CLI
finds its socket in the same per-user temp dir.

```sh
tail -f ~/Library/Logs/micwm/micwm.log                 # the daemon's log
micwm server status                                     # is it running?
micwm server stop                                       # stop until the next login
micwm server start                                      # start it again now, through launchd
scripts/uninstall.sh          # prints the steps, changes nothing
scripts/uninstall.sh --yes    # runs `micwm service uninstall`; the app, config,
                              # logs, and layout stay
```

After rebuilding, run `scripts/install.sh --yes` again to copy the new app; with the
same signing identity the grant stays.

### Manual test checklist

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
5. **Crash recovery.** On workspace 2 run `kill -9 <pid>`. The windows of workspace 1
   stay parked. Start the daemon again: they are written back on screen, then parked
   again, because the saved layout has workspace 2 on screen; `alt-1` shows them.
   `micwm server stop` puts them all on screen.
6. **Layout across a restart.** Spread windows over workspaces 1 and 2, `micwm server
   stop`, start again: the same windows are on the same workspaces, in the same
   places. Close one window while stopped: its split is gone after the start.
7. **Native tabs.** In Finder or Terminal open a second tab (`cmd-t`), switch tabs,
   drag a tab out into its own window. Expected: one tile per visible window, no tile
   for a background tab.
8. **Native fullscreen.** Put a window into fullscreen (green button) and back. It
   leaves the layout, the others fill the space, and it returns to the layout after.
9. **Focus commands.** `alt-h/j/k/l` between three windows of different apps; the
   right window is raised and takes keyboard input. `micwm focus finder`.
10. **Lock and unlock.** Lock the screen (`ctrl-cmd-q`), unlock. No window was dropped
    (`micwm ls` before and after), and the layout is unchanged.
11. **A hung app.** `kill -STOP <pid of an app>`, then `alt-2` and `alt-1`. Other
    windows move at once; `ax errors` counts timeouts; nothing is removed from
    `micwm ls`. `kill -CONT <pid>`, then `micwm sync`: the window is placed again.
12. **Dock show and hide.** Toggle Dock hiding (`alt-cmd-d`). The layout takes the new
    usable area; if not, `micwm sync` does it.

When a window is classified wrongly, send the output of
`micwm debug dump-window --pid <PID>`: it is the fixture format of
`crates/macos/fixtures/`.

### Checks and previews

To preview the native update window without a daemon, network requests or changes
to an installation, render the sample states in light and dark mode.

```sh
cargo run -p micwm-macos --example update -- /tmp/micwm-update-previews
```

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

To look at the setup window without a daemon: `cargo run -p micwm-macos --example
onboarding`, or `-- --snapshot <dir>` to render every step to PNG in light and dark.
