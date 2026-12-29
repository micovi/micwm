# micwm-core API

Reference for the crates built on `micwm-core`, a pure state machine without macOS
dependency, I/O, or threads. Everything below is re-exported from the crate root.

## Flow

`let effects = world.apply(input)?;` is the only way to change a `World`, and it never
waits. Effect order: `SetFrame` for the workspaces that are shown (in workspace ID
order), `SetFrame` for windows being parked, at most one `Focus`, at most one `Close`,
at most one `Exec`, at most one `ToggleShortcuts`, then `Publish`. The revision grows by
one per `apply` that changed anything. Only `Input::Command` can fail, and a failed
command changes nothing. Inputs about unknown windows are dropped.

## Types

```rust
struct WindowId(pub u32);      // CGWindowID, prints "window:<id>"
struct WorkspaceId(pub u32);   // prints "workspace:<id>"
struct Pid(pub i32);           struct Revision(pub u64);
struct Rect { x: i32, y: i32, w: i32, h: i32 }   // points, top-left origin (AX space)
struct Size { w: i32, h: i32 }                    // minimum sizes; Size::new, along, is_zero
enum Direction { Left, Right, Up, Down }          // FromStr + Display
enum WindowKind { Tiled, Floating, Ignored }      // platform classification
enum NativeState { Normal, Fullscreen, Minimized }   enum LockState { Unlocked, Locked }
enum WindowState { Tiled, Floating, Fullscreen, Minimized, Ignored }
enum LayoutKind { Bsp, Niri }                     // Niri has no engine in v1
struct WindowInfo { id, pid, app_id: String, title: String, frame: Rect, kind: WindowKind }
struct MonitorId(pub String);  // the display UUID as text; Display, Ord
struct MonitorInfo { id: MonitorId, name: String, frame: Rect, usable: Rect, primary: bool }
// frame: the whole display; usable: without menu bar and Dock. Both in AX space.
// MonitorInfo::primary(usable) builds a primary monitor for tests and examples.
struct Monitor { info: MonitorInfo, visible: WorkspaceId }   // a connected monitor
enum MonitorTarget { Direction(Direction), Next, Prev }      // FromStr + Display
struct KeyChord { modifiers: Modifiers, key: Key }  // FromStr: "alt-shift-h"
// Key::all() lists every key name for the platform's keycode table.
```

## Input and Effect

```rust
enum Input {
    WindowAppeared(WindowInfo),   // new window, or update of a known one
    WindowGone(WindowId),         // certain removal only; dropped while locked
    WindowFocused(WindowId),      // native focus; shows the window's workspace on its
                                  // monitor and focuses that monitor
    NativeStateChanged { id: WindowId, state: NativeState },
    FrameObserved { id: WindowId, frame: Rect },   // recorded; may teach a minimum size;
                                  // never moves a window to another workspace
    WindowSettled { id: WindowId, by: SettledBy }, // a window that appeared a moment ago
                                  // is settled: its frame is not asked for again
    PointerReleased,              // the left mouse button was released: a window dragged
                                  // to another monitor joins its workspace
    MonitorsChanged(Vec<MonitorInfo>),  // every connected monitor; an empty list is
                                  // dropped, a monitor listed twice counts once
    Sweep(Vec<WindowInfo>),       // full reconcile; missing windows are removed
    LockChanged(LockState),
    Command(Command),
    ConfigLoaded(Config),
}
enum SettledBy { Time, User }     // open long enough; moved or resized with the mouse
enum Effect {
    SetFrame { window: WindowId, frame: Rect },
    Focus(WindowId),
    Close(WindowId),              // model drops the window on WindowGone
    Exec(String),                 // run with /bin/sh -c, without waiting
    ToggleShortcuts,
    Publish(Event),
}
struct Event { revision: Revision, kind: EventKind }
enum EventKind {
    WindowAdded { window, workspace },   WindowRemoved { window, workspace },
    WindowFocused { window, workspace }, WorkspaceChanged { workspace, name },
    ModeChanged { mode },                LayoutChanged { workspace, layout },
    MonitorsChanged,                     // after Input::MonitorsChanged changed the list
}
```

`Sweep` must list windows of apps that timed out (last known description); send
`WindowFocused` for the frontmost window after it. A new window takes its workspace's
focus in the model without a `Focus` effect. Ignored windows get no effects or events;
send `WindowAppeared` again when their classification changes.

`WindowFocused` for a window on another workspace than the focused one makes its
workspace the focused one (a hidden workspace is shown on its monitor; a workspace shown
on another monitor only gets the focus), except when it
repeats the previous report (the system keeps the focus on a parked window after a
switch to an empty workspace), when it is the first report after a `Focus` effect and
names another window (it was sent before the request), or when it is the first report
after the focused workspace lost its last window (below). The exceptions also hold for
a window on a workspace shown on another monitor: after `focus-monitor` to an empty
monitor, the window that keeps the keyboard is reported again on every sweep and must
not take the focus back. A `WindowAppeared` that puts a new window on a hidden
workspace ends with a `Focus` effect for the focused one. A new window that joins a
workspace shown on another monitor than the focused one gets the focus when its
`WindowFocused` arrived before its `WindowAppeared`.

A new window without a `workspace` rule joins the workspace shown on the monitor it
opens on: the monitor holding the center of its frame, else the one sharing the largest
area with it, else the primary one.

An app may move a window just after opening it. While a new window is settling, a tiled
one that its app put at another place, or changed after it had taken its frame, is asked
for that frame again, at most four times. The platform ends this with `WindowSettled`: by `Time` one
second after the window appeared, or after an ignored window became tiled or floating,
following its current frame; by `User` as soon as the user moves or resizes it with the
mouse, before the `FrameObserved` with the frame the user gave it. From then on the
window stays where it reports itself until `retile` or the next layout change.

A window changes monitors by the mouse only on `PointerReleased`, which the platform
sends when the left mouse button is released anywhere. Every tiled or floating window
of a shown workspace whose last `FrameObserved` shows it where the user put it, with
its center on another monitor, then joins the workspace shown there. The focus goes
along when the window had it; else the window joins without taking focus or zoom from
a window there (alone on the focused workspace, it gets the focus with a `Focus`
effect). A floating window stays where it was dropped. A frame report does not show
the user's doing when it comes from a place the window was parked at, or has the
position of the current or one of the last four earlier requests; and what a window
reported before the last frame request for it, or before the last `MonitorsChanged`,
no longer counts. Frames the system writes while displays change therefore move no
window to another workspace.

A `Sweep` that adds many windows at once (the first one at start) gives each window at
most one `SetFrame`, with its final frame.

## Focus when the focused window goes away

When the focused window of the focused workspace goes away (`WindowGone`, or
`NativeStateChanged` to `Minimized`, which the platform also sends for windows of a
hidden app):

- If the workspace still has windows, the one that had the focus most recently gets
  it (else the neighbor in layout order: the window before it, else after it), and the
  `apply` ends with `Focus` for it.
- If none is left, the workspace stays visible and empty, with no `Focus`. macOS then
  focuses a window of its own choosing, often another window of the same app on a
  hidden workspace. The first `WindowFocused` after that, if it names a window on a
  hidden workspace, is dropped and recorded as the native focus, so its repeats (on
  sweeps, on app activation) are dropped too. The expectation ends with that first
  report, whatever it names, and with any workspace switch. A later report of another
  window, such as the user's Cmd-Tab to an app on another workspace, shows that
  workspace as usual.

This is the same mechanism as the two older exceptions (one expected answer per
report, kept in `World`), not a separate filter.

## Minimum sizes

A `FrameObserved` for a tiled window of a shown workspace (not zoomed, not from a
place the window was parked at) is compared, per axis, with the last frame requested for it:

- larger than requested: that length becomes the window's minimum on that axis;
- at most the requested length and below the known minimum: the minimum is cleared;
- equal to the length of one of the window's last four earlier requests (but not the
  current one): a late answer to that request, ignored.

Layout honours minimums: within a split a child gets at least its subtree's minimum
(sum along the split plus gaps, maximum across it) and the sibling the rest; stored
ratios do not change. If both children's minimums cannot fit, the ratio decides and
windows overlap. A minimum that grows relays out in the same `apply` (`SetFrame` only
for frames that changed); one that shrinks takes effect at the next input that is none of
`FrameObserved`, `WindowSettled` and `PointerReleased`. Frame reports alone therefore
only ever grow minimums, which bounds the exchange with an app that keeps answering
larger. Smaller-than-requested windows are left as they are and not asked again.
Floating and parked windows behave as before. Minimums belong to the window and go
when it leaves the model; sweeps do not teach them.

The daemon needs nothing new: it must keep sending `FrameObserved` with the frame it
reads back after each write, as it does.

## Snapshots

```rust
const SNAPSHOT_VERSION: u32 = 1;
#[derive(Serialize, Deserialize)] struct Snapshot {
    version: u32, workspaces: Vec<WorkspaceSnapshot>, visible: String,   // the focused one
    previous: Option<String>, windows: Vec<WindowSnapshot>,
    #[serde(default)] monitors: Vec<MonitorSnapshot>,
}
struct WorkspaceSnapshot { name, layout: LayoutKind, tree: Option<LayoutTree>,
    floating: Vec<WindowId>, focused: Option<WindowId>, zoomed: Option<WindowId>,
    #[serde(default)] home: Option<String> }   // monitor ID; None: the primary monitor
struct MonitorSnapshot { id: String, visible: String }   // monitor ID, workspace name
struct WindowSnapshot { id, pid, app_id, workspace: String, kind: WindowKind,
    floating_frame: Rect, minimum: Size,
    #[serde(default)] floating_display: Option<Rect> }   // the display floating_frame
                                  // was chosen on; None: the host at the restore
enum LayoutTree { Window(WindowId), Split { orientation, ratio: Ratio, first, second } }
enum SnapshotError { UnsupportedVersion(u32), Malformed(String) }
impl Snapshot { fn validate(&self) -> Result<(), SnapshotError>; }
impl World {
    fn snapshot(&self) -> Snapshot;
    fn restore(&mut self, snapshot: &Snapshot, present: &[WindowInfo])
        -> Result<Vec<Effect>, SnapshotError>;
}
```

Daemon use: after every `apply` that changed the revision, save `world.snapshot()`
(e.g. `serde_json`) next to `restore_frames()`. At start, build `World::new(config,
primary)`, apply `Input::MonitorsChanged`, list the windows with `Platform::sweep()`, and if a saved snapshot exists
call `world.restore(&snapshot, &windows)` instead of applying `Input::Sweep(windows)`;
carry out the returned effects, then send `WindowFocused` for the frontmost window as
after a sweep. On `Err` (or no file), log it and apply `Input::Sweep(windows)` instead;
the world is untouched by a failed restore.

`restore` rules: windows match by `WindowId` and also by pid and app ID (IDs are reused
after app restarts); a matched window returns to its workspace, place, kind, floating
frame, and minimum. A window of the snapshot that is missing is dropped and its split
collapses (empty workspaces are kept). Present windows not matched join like new
windows (rules apply). A window that was minimized or fullscreen at the snapshot comes
back in its workspace's layout; the platform reports its native state again. Effects:
`SetFrame` for every window whose present frame differs (parked windows to the corner),
`Publish` for new windows, no `Focus`. Workspace IDs are renumbered in snapshot order
(creation order, so usually the same). Ignored windows are not in snapshots. Ratios
serialize as thousandths; one outside 100..=900 fails to deserialize.

Monitors in a snapshot: `home` is the ID of each workspace's home monitor, and
`monitors` lists what each monitor shows, the connected ones first and then the ones
that are gone with what they showed last. No monitor and no workspace is listed twice:
a monitor that is gone is left out when its workspace is listed already (shown on a
connected monitor, or remembered for its home monitor), and gets a workspace like a
new monitor when it connects after a restart. `validate` rejects a monitor listed
twice, a workspace listed for two monitors, and a `visible` that names no workspace.
The version is still 1; a file without the two fields parses.

`floating_frame` is where the window floats on the display whose frame is
`floating_display`. On any other display, or once that one moved or changed size, the
window keeps its distance from the display's top-left corner and is moved inside the
usable area of its host (see Floating windows). A file without `floating_display`
takes the frame as chosen on the monitor that hosts the workspace at the restore.

`restore` and monitors, for the monitors connected at the call (apply
`MonitorsChanged` first):

- A workspace keeps its home, connected or not; without one in the file its home is the
  primary monitor. It is laid out in the area of its host.
- A connected monitor shows the workspace listed for it. One that is not listed shows
  the snapshot's `visible` workspace when it hosts it. Otherwise, or when the listed
  workspace is hosted elsewhere now, it shows another workspace it hosts, else a new
  empty one, by the rules of `MonitorsChanged`.
- What is listed for a monitor that is not connected is remembered and shown when it
  connects.
- The monitor showing the `visible` workspace has the focus. When that workspace is
  hidden because its home is not connected, the primary monitor has it and keeps
  showing its own workspace. `previous` is dropped when it names the workspace that
  has the focus then.

So a file without the fields restores every workspace on the primary monitor with
`visible` shown there, and every other monitor gets a new empty workspace.

## World

```rust
impl World {
    fn new(config: Config, primary: MonitorInfo) -> World;  // one monitor showing
                                                     // workspace "1"
    fn apply(&mut self, input: Input) -> Result<Vec<Effect>, Error>;
    fn restore_frames(&self) -> BTreeMap<WindowId, Rect>;  // on-screen frame per parked
                                                     // window, on its host monitor
    fn snapshot(&self) -> Snapshot;                  // see Snapshots
    fn restore(&mut self, snapshot: &Snapshot, present: &[WindowInfo])
        -> Result<Vec<Effect>, SnapshotError>;
    fn windows(&self) -> Vec<WindowView>;            // window(id) -> Option<WindowView>
    fn workspaces(&self) -> Vec<WorkspaceView>;      // workspace_by_id(id) -> Option<..>
    fn layout_frames(&self, workspace: WorkspaceId) -> Vec<(WindowId, Rect)>;
    fn focused_window(&self) -> Option<WindowId>;
    fn monitors(&self) -> &[Monitor];                // connected, in platform order
    fn focused_monitor(&self) -> &Monitor;           // its `visible` is the focused workspace
    fn mode(&self) -> &str;                          // also revision(), lock(), config()
    fn binding(&self, chord: &KeyChord) -> Option<&Command>;   // current mode
    fn window_of_pid(&self, pid: Pid) -> Option<WindowId>;     // for whoami
    fn resolve_window(&self, target: &Target) -> Resolved<WindowId>;
    fn resolve_workspace(&self, target: &Target) -> Resolved<WorkspaceId>;
    fn resolve(&self, target: &Target) -> Resolved<ObjectId>;  // for inspect
}
struct WindowView { id, pid, app_id, title, frame, workspace, state, focused: bool }
struct WorkspaceView { id, name, monitor: MonitorId, layout, visible: bool, focused, tiled,
    floating, zoomed }   // monitor: its host; visible: shown on some monitor
enum Resolved<T> { One(T), None, Several(Vec<T>) }  // .one(&target) -> Result<T, Error>
```

At start the daemon builds the world from the primary monitor and then applies
`Input::MonitorsChanged(platform.monitors()?)`; it applies that input again whenever
displays, the Dock, or the menu bar change. The monitor functions in `monitor`
(`primary`, `containing`, `holding_center`, `neighbor`, `ordered`, `park_frame`) take
a slice of anything that is `AsRef<MonitorInfo>`: `&[MonitorInfo]` or `&[Monitor]`.

## Monitors and workspaces

There is one set of workspaces. Every workspace has a home monitor: the focused monitor
when it was created by name, the monitor it was made for when a monitor needed one, or
the target of `move-workspace-to-monitor`. Its host is its home while that monitor is
connected, else the primary monitor. Every connected monitor shows exactly one
workspace, always one it hosts, and no workspace is shown twice. One monitor has the
focus; the workspace it shows is the focused workspace.

`MonitorsChanged`: a monitor that stays keeps its workspace. A new one shows what it
showed when last connected (if that workspace is hosted there), else the previous
workspace when hosted there, else the oldest workspace hosted there, else a new empty
workspace named with the lowest unused number. The workspaces of a monitor that is gone
stay at home there and are hidden on the primary monitor (`workspace <name>` can show
them there); they return when it reconnects. A monitor listed twice counts as listed
first. Publishes `EventKind::MonitorsChanged`.

The focus after `MonitorsChanged` is on the monitor that shows the workspace that had
it, so it follows a workspace back to a monitor that returns. When that workspace is
hidden now (its monitor is gone, or another monitor became the primary one and hosts
it), the primary monitor has the focus; a monitor that went and came back while it had
the focus therefore leaves the focus on the primary one. When the focused workspace or
window is another one afterwards, the `apply` publishes `WorkspaceChanged` and
`WindowFocused` before `MonitorsChanged` and ends with a `Focus` effect, and the
workspace that had the focus is the previous one for `workspace back`. The previous
workspace is never the focused one.

Windows of a shown workspace fill the `usable` area of its host. Windows of the other
workspaces are parked for their host with their on-screen size (`monitor::park_frame`),
at the first of:

1. `(usable.right() - 1, usable.bottom() - 1)`, when the window then meets no other
   monitor's `frame`;
2. `(usable.x + 1 - w, usable.bottom() - 1)`, under the same test;
3. `(frame.right() - 1, frame.bottom() - 1)` of the monitor with the greatest right
   edge, then the greatest bottom edge.

`park_frame` returns `None` for an index that is not in the list. A window remembers
the positions of the last four different frames requested to park it, and a
`FrameObserved` from one of them counts as a report from a parking place whatever the
monitors are now and whatever size it carries. For a window this world never parked,
the places the monitors park at now decide.

The daemon persists `restore_frames()` and writes those frames at quit. A window
that left the layout while parked (minimized, app hidden) stays in `restore_frames()`.

## Floating windows

A floating window has a place: a frame and the frame of the display it was chosen on.
The place is set when the window appears (where it is, on the display it is on), by
`float` (centered on the host), and by a `FrameObserved` or `Sweep` that shows the
window, while its workspace is shown, at a frame that is on the host monitor, not at
a place it was parked at, and not the frame last requested. A dragged window that
joins another monitor's workspace on `PointerReleased` has its place where it was
dropped.

Where the window is asked to be: on the display of its place, the frame as it is. On
any other host, or once that display moved or changed size, the frame at the same
distance from the display's top-left corner, moved into the host's `usable` area and
shrunk to it where it is larger. A change of `usable` alone (Dock, menu bar) moves
nothing. Since only the user changes the place, a floating window whose monitor went
is on screen on the primary monitor meanwhile and back exactly where it was when the
monitor returns. The frame `restore_frames()` gives for a window that left the layout
while parked is kept and computed the same way.

## Config

```rust
struct Config { settings, bindings: BTreeMap<String, BTreeMap<KeyChord, Command>>, rules }
enum UpdateCheck { Daily, Manual }
struct Settings { gaps: u32, default_layout: LayoutKind, update_check: UpdateCheck,
                  border: Option<BorderStyle>, hud: bool }
struct Rule { app: String, float: Option<bool>, workspace: Option<String> }
const DEFAULT_MODE: &str = "default";
impl Config { fn bind(&mut self, mode, chord, command); fn has_mode(&self, mode) -> bool;
              fn modes(&self) -> Vec<&str>; fn binding(&self, mode, chord) -> Option<&Command>; }
```

The defaults are 8, `Bsp`, `Daily`, no border and `hud` on. The daemon handles update scheduling.
`default` exists even without an entry. Rules match the bundle ID without case.

## Layout engines

`LayoutEngine` gained three provided methods (no change needed in implementors):
`frames_with_minimums(available, gaps, &BTreeMap<WindowId, Size>)` (default: ignores
minimums), `tree() -> Option<LayoutTree>` and `set_tree(Option<&LayoutTree>,
available, gaps)` (default: a chain of the windows in layout order). `BspEngine`
implements all three. `Rect::split_at_least(orientation, ratio, gap, (min_first,
min_second))` is the split with minimums. `Ratio` implements `TryFrom<u16>` (error
`RatioOutOfRange`) and `From<Ratio> for u16`. `Rect`, `Size`, `WindowId`, `Pid`,
`Orientation`, `Ratio`, `LayoutKind`, `WindowKind` implement serde.

## Platform

```rust
trait Platform {
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError>;
    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError>;
    fn close(&mut self, window: WindowId) -> Result<(), PlatformError>;
    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError>;
    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError>;   // all displays
}
enum PlatformError { TimedOut, NoSuchWindow(WindowId), NotTrusted, Failed(String) }
```

## Command grammar

`Command: FromStr<Err = ParseError> + Display`; one text for bindings, CLI, and socket.

```text
command   = "focus" (direction | "next" | "prev" | target)
          | "move" direction | "swap" target | "resize" direction percent
          | "zoom" | "float" | "close" | "split" direction
          | "workspace" (name | "back")
          | "move-to-workspace" ("--follow" name | name ["--follow"])
          | "move-app" bundle-id name
          | "focus-monitor" monitor | "move-to-monitor" monitor
          | "move-workspace-to-monitor" monitor
          | "layout" ("bsp" | "niri") | "mode" name | "retile" | "shortcuts" | "settings"
          | "exec" shell-line
direction = "left" | "right" | "up" | "down"
monitor   = direction | "next" | "prev"
percent   = whole number, -100..100, not 0
target    = "focused" | "window:" id | "workspace:" id | "#" position | name
name      = one word without ":", not starting with "#", not "focused"
```

A name matches a workspace name, or for windows the app ID, its last part (`finder`),
or the exact title. `#n` counts from 1 in layout order (workspaces: creation order).

`workspace <name>` shows the workspace on its host monitor and focuses that monitor; for
one already shown on another monitor only the focus moves and no frame is written. A new
name creates the workspace at home on the focused monitor.

`workspace back` shows the workspace that had the focus before the current one, on its
monitor (any switch counts, also one made by native focus or to another monitor); repeated, it toggles between the two; without one it
does nothing and is not an error. The word is reserved there: a workspace literally
named `back` (a rule can create one) is not shown by `workspace back`; focusing one of
its windows shows it, and `move-to-workspace back` still sends windows to it.
`move-to-workspace <name> --follow` sends the focused window, shows that workspace, and
keeps the window focused (`Focus` effect); without the flag the user stays, and a window
sent to a workspace shown on another monitor is on screen there at once. Other words
starting with `--` are rejected there.

`move-app <bundle-id> <name>` sends every tiled, floating and minimized window of an
app to a workspace. The bundle ID is compared without case. Ignored windows and windows
in native fullscreen stay where they are.

The monitor commands take a direction, `next`, or `prev`, seen from the focused monitor.
A direction means the nearest monitor whose frame lies wholly beyond that edge and
shares some stretch of it; of two equally near, the one that shares more. `next` and `prev` go through the monitors
ordered by the `x`, then the `y` of their frames, and wrap around. With no monitor there
(always so with one monitor) the command does nothing and succeeds.

- `focus-monitor`: that monitor gets the focus, with a `Focus` effect for the focused
  window of the workspace it shows, if it has one.
- `move-to-monitor`: the focused window joins the workspace shown there, next to its
  focused window, and the focus goes with it (`Focus` effect). With a monitor there and
  no focused window it fails with `Error::NoFocusedWindow`.
- `move-workspace-to-monitor`: the focused workspace is shown on that monitor, which
  becomes its home and gets the focus. The workspace that monitor showed is hidden and
  parked there. The monitor left behind shows the previous workspace when it hosts it,
  else the oldest workspace it hosts, else a new empty one named with the lowest unused
  number.

`focus <direction>` picks the nearest tiled window of the focused workspace by frame
geometry (never a floating one). Without one it goes to the monitor on that side: the
nearest tiled window of the workspace shown there by the same geometry, else that
workspace's focused window, else the empty workspace itself, which then has the focus.
Without a monitor on that side nothing happens, and with no focused window that is
`Error::NoFocusedWindow`. `move` stays inside the workspace: it exchanges with the neighbor across
the nearest split; `resize` moves the focused window's edge toward the direction (its
opposite edge when no split is on that side), within 10%..90%; `zoom` is display-only
and ends when focus moves; `layout niri` fails with `Error::UnsupportedLayout`.

## Errors

`Error`: `Parse(ParseError)`, `UnknownTarget`, `AmbiguousTarget { target, matches }`,
`UnknownMode`, `NoFocusedWindow`, `NotTiled`, `NotArranged`, `NotFocusable`,
`UnsupportedLayout`. Every `ParseError` variant carries the offending text;
`ParseError::InvalidMonitorTarget` is a word that is not a direction, `next`, or `prev`.

`micwm-ipc` (JSON lines; `Request`, `Response`, `Reply`, `Event`, views, `encode`,
`decode`, `socket_path`) is documented in its own crate docs; it does not use this crate.
