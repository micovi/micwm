# Workspaces and displays

[Reference](README.md) · [Workspaces](#workspaces) · [Monitors](#monitors) · [Connecting and disconnecting](#connecting-and-disconnecting)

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
listed only while it is visible. Numbers come first, then names in alphabetical
order. A mode other than the default follows as a dimmed word, for example `resize`.
The item follows the menu bar's light or dark appearance.

With several displays the workspaces are grouped by display, from left to right, then
top to bottom, with a thin line between two groups. Each group has the workspace its
display shows in a pill: filled on the display with the focus, outlined on the others.

A click on the item opens its menu:

- The workspaces in the item, in the same order, the visible ones checked, with a
  separator between the workspaces of two displays. Choose one to show it on its
  display.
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
  [Autostart](README.md#autostart)).
- **Restart micwm** stops the daemon as `micwm server stop` does (parked windows go
  back on screen, the arrangement is saved) and starts it again. Under the
  LaunchAgent the daemon exits with status 1 and launchd starts it again; launchd
  waits up to 10 seconds when the daemon ran for less than that. Started any other
  way, the daemon runs its own binary again with the same arguments, in the same
  terminal or log file.
- **Quit micwm** is `micwm server stop`. launchd does not start it again until the
  next login or `micwm server start`.

The arrangement (workspaces, their layouts, the display each one belongs to, which
window is where, floating windows, which workspace each display shows) is saved in
`~/.local/state/micwm/layout.json` after each change and kept when the daemon stops.
The next start restores it: windows that still exist return to their workspace and
place, each workspace returns to its display, and the windows of hidden workspaces are
parked again. The workspaces of a display that is not connected at the start wait on
the primary display, as after a disconnect (see [Monitors](#monitors)). A window is
recognized by its window ID, process, and app, so after an app restarts its windows
count as new and are tiled on the workspace shown on the display they open on, like
any new window; windows that are gone are dropped. A layout file that cannot be read
is logged and ignored. Delete it, with the daemon stopped, to start from scratch.

## Monitors

micwm manages every connected display; commands and `micwm ls` call a display a
monitor. There is one set of workspaces for all displays. Each workspace belongs to
one display, its home, and each display shows exactly one workspace at a time. One
display has the focus: the one that shows the workspace of the focused window, or the
one a command chose last.

- At a start without a saved arrangement the primary display shows workspace `1`, and
  every other display gets a new empty workspace named with the lowest unused number.
  A display that connects later and has no workspace of its own gets one the same way.
- `workspace <name>` shows an existing workspace on its own display and focuses that
  display; nothing changes on the other displays. A name that is new creates the
  workspace on the focused display.
- `workspace back` shows the workspace that had the focus before, on its own display.
- `move-to-workspace <name>` sends the focused window to that workspace. When the
  workspace is shown on another display the window appears there at once. A name that
  is new creates the workspace on the focused display.
- A new window joins the workspace shown on the display it opens on. A rule with
  `workspace = ...` still decides first.
- A window dragged to another display joins the workspace shown there when the pointer
  is released, not during the drag. The display that holds the center of the window
  counts. The focus goes along when the window had it.
- `focus <direction>` with no window on that side of the workspace goes on to the
  display on that side: to its nearest tiled window, else to the window focused
  there, else to the empty display itself. `move <direction>` stays inside the
  workspace.
- The windows of a hidden workspace are parked on its own display (see
  [Known limits](troubleshooting.md#known-limits) for where).
- A floating window keeps its place relative to its display. On another display it
  sits at the same distance from the top-left corner, moved inside the usable area and
  made smaller when it does not fit.

Three commands work across displays. Each takes `left`, `right`, `up`, `down`,
`next`, or `prev`:

| Command | What it does |
|---|---|
| `focus-monitor <where>` | Focuses that display and the focused window of the workspace it shows. An empty display is focused too. |
| `move-to-monitor <where>` | Sends the focused window to the workspace shown on that display. The focus goes with it. |
| `move-workspace-to-monitor <where>` | Shows the focused workspace on that display, which becomes its home and gets the focus. The workspace that display showed is hidden there. The display left behind shows the workspace that had the focus before when that one belongs to it, else its oldest workspace, else a new empty one. |

A direction means the nearest display that lies wholly on that side of the focused one
and shares some stretch of that edge. `next` and `prev` go through the displays from
left to right, then top to bottom, and wrap around. With no display on that side, and
with one display, the three commands do nothing and report no error.
`move-to-monitor` with a display there and no focused window is an error.

They have no default keys. Bind them in `init.lua`, for example:

```lua
m.bind("alt-ctrl-h", "focus-monitor left")
m.bind("alt-ctrl-l", "focus-monitor right")
m.bind("alt-ctrl-shift-h", "move-to-monitor left")
m.bind("alt-ctrl-shift-l", "move-to-monitor right")
m.bind("alt-ctrl-n", "move-workspace-to-monitor next")
```

With more than one display `micwm ls` ends with the monitors, and the workspace table
names the display each workspace is on now. `micwm inspect <workspace>` has the same
name in its `monitor` line.

```text
ID           NAME  LAYOUT  TILED  FLOATING  VISIBLE  MONITOR
workspace:1  1     bsp     2      0         yes      Built-in
workspace:2  2     bsp     1      0         yes      Studio Display
workspace:3  web   bsp     1      0         no       Built-in

NAME            WORKSPACE  FOCUSED  AREA                 ID
Built-in        1          yes      1440x875+0+25        37D8832A-2D66-02CA-B9F7-8F30A301B230
Studio Display  2          no       2560x1415+1440+-540  5C1F0E9B-7A44-4D0E-9B1A-0F6D2C3E8A71
```

`AREA` is the part of the display that layouts fill, without the menu bar and the
Dock, as width x height + x + y from the top-left corner of the primary display. `ID`
is the display's UUID, which is how a display is recognized when it connects again.
`micwm events` prints `monitors_changed` whenever the list changes.

### Connecting and disconnecting

- When a display disconnects, its workspaces keep it as their home and wait, hidden,
  on the primary display. `workspace <name>` shows one of them there. Their floating
  windows are on screen on the primary display while their workspace is shown there.
- When it connects again, its workspaces return to it, the one it showed last is
  shown, and tiled and floating windows are back where they were.
- When the primary display disconnects, macOS makes another one primary and the same
  rules apply.
- A change of resolution, arrangement, Dock, or menu bar lays out every shown
  workspace again and moves parked windows to the new corners.
- The focus stays with the focused workspace, on whichever display shows it after the
  change. When the change hides that workspace, the primary display gets the focus.
  So a display that had the focus and disconnects leaves the focus on the primary
  display, also after it connects again.
