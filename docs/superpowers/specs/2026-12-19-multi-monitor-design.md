# Multiple monitors

micwm manages every connected display. Each workspace belongs to one monitor and
each monitor shows one workspace, so a window stays on the display it was put on
across workspace switches, relayouts, and restarts.

## Problem

The model has one `Monitor` and the platform reports only the first `NSScreen`.
Every arranged window gets a frame inside the primary screen, so a window on a second
display is pulled to the primary one at the next layout or workspace switch. Parked
windows sit in the bottom-right corner of the primary screen and show on a display
to its right or below.

## Behaviour

- One set of workspaces, as today. Each workspace has a home monitor; each connected
  monitor shows exactly one workspace. One monitor has the focus: the one showing the
  workspace of the focused window, or the one last chosen by a command.
- At start, the primary monitor shows the first workspace and every other monitor gets
  a new workspace named with the lowest unused number. A monitor that connects later
  without workspaces of its own gets one the same way.
- `workspace <name>` shows an existing workspace on its home monitor and focuses that
  monitor. A new name creates the workspace on the focused monitor.
- `workspace back` shows the workspace that had the focus before, on its own monitor.
- `move-to-workspace <name>` sends the window to that workspace. When the workspace
  is visible on another monitor the window appears there at once.
- A new window joins the visible workspace of the monitor it opens on. A rule with
  `workspace = ...` still wins.
- A visible window dragged with the mouse so that its center is on another monitor
  joins that monitor's visible workspace.
- `focus <direction>` with no window in that direction moves to the nearest window of
  the monitor on that side, or focuses the empty monitor. `move <direction>` stays
  inside the workspace.
- A monitor's hidden workspaces are parked on that monitor.

### Commands

| Command | Effect |
| --- | --- |
| `focus-monitor <direction>\|next\|prev` | Focus the monitor on that side, and the focused window of its workspace. |
| `move-to-monitor <direction>\|next\|prev` | Send the focused window to the visible workspace of that monitor; the focus follows it. |
| `move-workspace-to-monitor <direction>\|next\|prev` | Move the visible workspace of the focused monitor to that monitor, make it visible there, and make that monitor its home. The source monitor shows its most recent other workspace, or a new empty one. |

`next` and `prev` go through the monitors from left to right, then top to bottom,
and wrap. A direction with no monitor on that side does nothing. With one monitor
all three commands do nothing.

### Connecting and disconnecting

- When a monitor disconnects, its workspaces move to the primary monitor as hidden
  workspaces and keep their home. The model remembers which one was visible there.
- When it reconnects, the workspaces whose home it is return to it and the remembered
  one is shown.
- When the primary monitor disconnects, macOS names another one primary and the same
  rule applies.
- A change of resolution, arrangement, Dock, or menu bar lays out every visible
  workspace again and moves parked windows to the new corners.

## Design

### `micwm-core`

- `MonitorId(String)`: the display UUID. `MonitorInfo { id, name, frame, usable,
  primary }`, with both rectangles in Accessibility coordinates. `frame` is the whole
  display, for adjacency and parking; `usable` is without menu bar and Dock, for
  layout.
- `World` holds `monitors: Vec<Monitor>` (connected, in platform order), `focused:
  MonitorId`, and `last_visible: BTreeMap<MonitorId, WorkspaceId>` for monitors that
  are gone. `Monitor { info: MonitorInfo, visible: WorkspaceId }`. `Workspace` gains
  `home: MonitorId`. `World::monitor()` becomes `monitors()` and `focused_monitor()`.
- A workspace is laid out in the `usable` rectangle of the monitor that shows it.
  Every place that reads `self.monitor.screen` or `self.monitor.visible` takes the
  monitor of the workspace or window in question instead.
- `Input::ScreenChanged(Rect)` is replaced by `Input::MonitorsChanged(Vec<MonitorInfo>)`
  and `Platform::screen()` by `Platform::monitors()`. `World::new` takes the list. An
  empty list is rejected with an error and the model is unchanged, since macOS
  reports none for a moment while displays reconfigure.
- The monitor of a window is the one containing the center of its frame, else the
  one sharing the largest area with it, else the primary one. Parked windows are
  never re-assigned from their frame.
- The neighbour of a monitor in a direction is the monitor whose frame lies on that
  side with the greatest overlap on the other axis, nearest first.
- Parking, in a new `world/park.rs` function `park_frame(monitor, size) -> Rect`,
  pure and tested on its own:
  1. bottom-right corner of the monitor's `usable` area, one point inside, when the
     parked rectangle meets no other monitor's `frame`;
  2. else bottom-left, with the window extending left and down, under the same test;
  3. else the bottom-right corner of the monitor with the greatest right edge, then
     the greatest bottom edge. No monitor lies beyond that corner, so it is always
     free.
- Invariants, checked by the existing invariant tests: every connected monitor shows
  exactly one workspace; no workspace is shown on two monitors; a shown workspace is
  on its home monitor; `focused` names a connected monitor.

### Snapshot

`WorkspaceSnapshot` gains `home: Option<String>` and `Snapshot` gains `monitors:
Vec<{ id, visible }>`, both with serde defaults; the version stays 1. A file without
them restores every workspace on the primary monitor, with `visible` shown there. A
home that names a monitor not connected now is kept, and the workspace waits on the
primary monitor. `visible` remains the focused workspace.

### `micwm-macos`

- `ffi::appkit::monitors(mtm)` replaces `primary_screen`: every `NSScreen`, its
  `frame` and `visibleFrame` converted to Accessibility coordinates with the height of
  the primary screen, its `localizedName`, and the UUID from `NSScreenNumber` through
  `CGDisplayCreateUUIDFromDisplayID`. A screen without a UUID is skipped and logged.
- `NSApplicationDidChangeScreenParametersNotification`, already observed, now sends
  `MonitorsChanged`. The existing coalescing keeps a burst of them to one input.
- The focus border and the menu bar item convert coordinates with the primary screen,
  as today. The shortcuts overlay opens on the focused monitor.

### `micwm` daemon, IPC, CLI

- `Command` gains `FocusMonitor`, `MoveToMonitor`, `MoveWorkspaceToMonitor`, each
  with a `MonitorTarget::{Direction(Direction), Next, Prev}` that has `FromStr` and
  `Display`.
- `WorkspaceView` gains `monitor` (the name) and `ls` prints a monitors section:
  name, ID, usable area, visible workspace, focus. A `monitors-changed` event joins
  the event stream.
- The menu bar item lists workspaces grouped by monitor, left to right, with a
  separator between groups. Each group has its visible workspace in a pill; the pill
  of the focused monitor is filled, the others outlined.
- The dry run and the test fake return a list of one monitor unless a test sets more.

## Errors

| Case | Result |
| --- | --- |
| `MonitorsChanged` with an empty list | Rejected; the model keeps the last list. |
| Monitor command with one monitor or no monitor on that side | No effect, reply `Done`. |
| Snapshot home names an unknown monitor | Kept; the workspace is hidden on the primary monitor. |
| Snapshot names a workspace visible on two monitors, or a monitor twice | `SnapshotError::Malformed`. |
| A screen has no UUID | Skipped with a warning; its windows count as on the nearest monitor. |

## Testing

- `core` unit tests with two and three fake monitors for each behaviour above, each
  command, and each error row.
- Property tests: after any sequence of inputs, commands, and monitor list changes
  the invariants hold; disconnecting and reconnecting a monitor with no other input
  between restores the arrangement; `park_frame` never meets another monitor's frame
  for any arrangement of up to four monitors; `MonitorTarget` and snapshot round
  trips.
- Daemon tests with the fake desktop: a workspace switch on one monitor writes no
  frame on the other; restart with the saved layout; a version 1 file without the new
  fields.
- README manual check gains a two-display section: window stays on its display
  across `alt-1`/`alt-2`, parking shows no sliver on the other display, unplug and
  replug, `kill -9` recovery.

## To verify on hardware before the plan is fixed

With `crates/macos/examples/probe.rs`, on two displays, side by side and stacked,
with "Displays have separate Spaces" on and off:

- A window parked by rule 1 or 2 shows nothing on the other display and stays where
  it was written.
- The display UUID is the same after unplug and replug and after sleep.
- Frame writes land where requested on a display with another scale factor.

## Out of scope

- A separate set of workspaces per monitor.
- Pinning a workspace to a monitor from `init.lua`.
- Dimming monitors without focus.
- `move <direction>` across monitors.
