# Configuration

[Reference](README.md) · [Settings](#settings-window) · [Workspace strip](#workspace-strip) · [Focus border](#focus-border) · [Shortcuts](#shortcuts-overlay) · [Shell commands](#running-commands)

`~/.config/micwm/init.lua` (or `$XDG_CONFIG_HOME/micwm/init.lua`), Lua 5.4, evaluated at
start and on `micwm reload` only.

- No file: the built-in defaults, which are [`examples/init.lua`](../examples/init.lua).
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
environment turns telemetry off (see [Privacy](README.md#privacy)).

They make a second, separate instance possible, for example a dry run next to nothing
else: `MICWM_SOCKET=/tmp/m/d.sock MICWM_STATE=/tmp/m/state.json micwm server run
--dry-run`. Give each instance a directory of its own: the layout file is always
`layout.json` next to the state file, whatever the state file is called.
Two instances that both move windows would fight; do not run two real ones.

## Workspace strip

Hold the workspace modifier (alt with the built-in keys) for 200 ms and a strip fades
in at the bottom of the focused display. Release the modifier and it fades out.

The strip has one pill per workspace: every workspace with a tiled or floating window,
plus every visible one even when it is empty, in the order of the menu bar item. A pill
shows the workspace name and the icon of each app on it. An app with several windows
there has their count on its icon, and the app of the workspace's focused window has a
dot under it. On macOS 26 and later the strip is a capsule of Liquid Glass and the
pill of the focused workspace is glass tinted with the focus border's colour (the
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

## Settings window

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

## settings.json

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

## Focus border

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

## Shortcuts overlay

`shortcuts` shows every key binding in a panel at the right edge of the focused
display: the `default` mode first, then each other mode, with the active one marked. It takes no
clicks and leaves the focus where it is. The same key, `escape` (unless the mode binds
it), or any other micwm key hides it; it also hides by itself after 10 seconds. The
built-in keys bind it to `alt-shift-slash` (⌥⇧?); with your own `init.lua`, add

```lua
m.bind("alt-shift-slash", "shortcuts")
```

To look at it without a daemon: `cargo run -p micwm --example shortcuts -- <dir>`.

## Running commands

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
