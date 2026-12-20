# micwm-core API

Reference for the crates built on `micwm-core`, a pure state machine without macOS
dependency, I/O, or threads. Everything below is re-exported from the crate root.

## Flow

`let effects = world.apply(input)?;` is the only way to change a `World`, and it never
waits. Effect order: `SetFrame` for the visible workspace, `SetFrame` for windows being
parked, at most one `Focus`, at most one `Close`, then `Publish`. The revision grows by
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
struct KeyChord { modifiers: Modifiers, key: Key }  // FromStr: "alt-shift-h"
// Key::all() lists every key name for the platform's keycode table.
```

## Input and Effect

```rust
enum Input {
    WindowAppeared(WindowInfo),   // new window, or update of a known one
    WindowGone(WindowId),         // certain removal only; dropped while locked
    WindowFocused(WindowId),      // native focus; shows the window's workspace
    NativeStateChanged { id: WindowId, state: NativeState },
    FrameObserved { id: WindowId, frame: Rect },   // recorded; may teach a minimum size
    ScreenChanged(Rect),          // usable area (visible frame)
    Sweep(Vec<WindowInfo>),       // full reconcile; missing windows are removed
    LockChanged(LockState),
    Command(Command),
    ConfigLoaded(Config),
}
enum Effect {
    SetFrame { window: WindowId, frame: Rect },
    Focus(WindowId),
    Close(WindowId),              // model drops the window on WindowGone
    Publish(Event),
}
struct Event { revision: Revision, kind: EventKind }
enum EventKind {
    WindowAdded { window, workspace },   WindowRemoved { window, workspace },
    WindowFocused { window, workspace }, WorkspaceChanged { workspace, name },
    ModeChanged { mode },                LayoutChanged { workspace, layout },
}
```

`Sweep` must list windows of apps that timed out (last known description); send
`WindowFocused` for the frontmost window after it. A new window takes its workspace's
focus in the model without a `Focus` effect. Ignored windows get no effects or events;
send `WindowAppeared` again when their classification changes.

`WindowFocused` for a window on a hidden workspace shows that workspace, except when it
repeats the previous report (the system keeps the focus on a parked window after a
switch to an empty workspace), when it is the first report after a `Focus` effect and
names another window (it was sent before the request), or when it is the first report
after the visible workspace lost its last window (below). A `WindowAppeared` that puts
a new window on a hidden workspace ends with a `Focus` effect for the visible one.

A `Sweep` that adds many windows at once (the first one at start) gives each window at
most one `SetFrame`, with its final frame.

## Focus when the focused window goes away

When the focused window of the visible workspace goes away (`WindowGone`, or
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

A `FrameObserved` for a tiled window of the visible workspace (not zoomed, not at the
parking corner) is compared, per axis, with the last frame requested for it:

- larger than requested: that length becomes the window's minimum on that axis;
- at most the requested length and below the known minimum: the minimum is cleared;
- equal to the length of one of the window's last four earlier requests (but not the
  current one): a late answer to that request, ignored.

Layout honours minimums: within a split a child gets at least its subtree's minimum
(sum along the split plus gaps, maximum across it) and the sibling the rest; stored
ratios do not change. If both children's minimums cannot fit, the ratio decides and
windows overlap. A minimum that grows relays out in the same `apply` (`SetFrame` only
for frames that changed, never the same frame twice in a row); one that shrinks takes
effect at the next input that is not `FrameObserved`. Frame reports alone therefore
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
    version: u32, workspaces: Vec<WorkspaceSnapshot>, visible: String,
    previous: Option<String>, windows: Vec<WindowSnapshot>,
}
struct WorkspaceSnapshot { name, layout: LayoutKind, tree: Option<LayoutTree>,
    floating: Vec<WindowId>, focused: Option<WindowId>, zoomed: Option<WindowId> }
struct WindowSnapshot { id, pid, app_id, workspace: String, kind: WindowKind,
    floating_frame: Rect, minimum: Size }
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
screen)`, list the windows with `Platform::sweep()`, and if a saved snapshot exists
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

## World

```rust
impl World {
    fn new(config: Config, screen: Rect) -> World;   // one workspace "1", visible
    fn apply(&mut self, input: Input) -> Result<Vec<Effect>, Error>;
    fn restore_frames(&self) -> BTreeMap<WindowId, Rect>;  // on-screen frame per parked window
    fn snapshot(&self) -> Snapshot;                  // see Snapshots
    fn restore(&mut self, snapshot: &Snapshot, present: &[WindowInfo])
        -> Result<Vec<Effect>, SnapshotError>;
    fn windows(&self) -> Vec<WindowView>;            // window(id) -> Option<WindowView>
    fn workspaces(&self) -> Vec<WorkspaceView>;      // workspace_by_id(id) -> Option<..>
    fn layout_frames(&self, workspace: WorkspaceId) -> Vec<(WindowId, Rect)>;
    fn focused_window(&self) -> Option<WindowId>;
    fn monitor(&self) -> Monitor;                    // { screen, visible }
    fn mode(&self) -> &str;                          // also revision(), lock(), config()
    fn binding(&self, chord: &KeyChord) -> Option<&Command>;   // current mode
    fn window_of_pid(&self, pid: Pid) -> Option<WindowId>;     // for whoami
    fn resolve_window(&self, target: &Target) -> Resolved<WindowId>;
    fn resolve_workspace(&self, target: &Target) -> Resolved<WorkspaceId>;
    fn resolve(&self, target: &Target) -> Resolved<ObjectId>;  // for inspect
}
struct WindowView { id, pid, app_id, title, frame, workspace, state, focused: bool }
struct WorkspaceView { id, name, layout, visible: bool, focused, tiled, floating, zoomed }
enum Resolved<T> { One(T), None, Several(Vec<T>) }  // .one(&target) -> Result<T, Error>
```

Parked windows sit at `(screen.right() - 1, screen.bottom() - 1)` with their on-screen
size. The daemon persists `restore_frames()` and writes those frames at quit. A window
that left the layout while parked (minimized, app hidden) stays in `restore_frames()`.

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
    fn screen(&self) -> Result<Rect, PlatformError>;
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
          | "layout" ("bsp" | "niri") | "mode" name
direction = "left" | "right" | "up" | "down"
percent   = whole number, -100..100, not 0
target    = "focused" | "window:" id | "workspace:" id | "#" position | name
name      = one word without ":", not starting with "#", not "focused"
```

A name matches a workspace name, or for windows the app ID, its last part (`finder`),
or the exact title. `#n` counts from 1 in layout order (workspaces: creation order).

`workspace back` shows the workspace visible before the current one (any switch counts,
also one made by native focus); repeated, it toggles between the two; without one it
does nothing and is not an error. The word is reserved there: a workspace literally
named `back` (a rule can create one) is not shown by `workspace back`; focusing one of
its windows shows it, and `move-to-workspace back` still sends windows to it.
`move-to-workspace <name> --follow` sends the focused window, shows that workspace, and
keeps the window focused (`Focus` effect); without the flag the user stays. Other words
starting with `--` are rejected there.

`move-app <bundle-id> <name>` sends every tiled, floating and minimized window of an
app to a workspace. The bundle ID is compared without case. Ignored windows and windows
in native fullscreen stay where they are.

`focus <direction>` picks the nearest tiled window by frame geometry (never a floating
one); `move` exchanges with the neighbor across
the nearest split; `resize` moves the focused window's edge toward the direction (its
opposite edge when no split is on that side), within 10%..90%; `zoom` is display-only
and ends when focus moves; `layout niri` fails with `Error::UnsupportedLayout`.

## Errors

`Error`: `Parse(ParseError)`, `UnknownTarget`, `AmbiguousTarget { target, matches }`,
`UnknownMode`, `NoFocusedWindow`, `NotTiled`, `NotArranged`, `NotFocusable`,
`UnsupportedLayout`. Every `ParseError` variant carries the offending text.

`micwm-ipc` (JSON lines; `Request`, `Response`, `Reply`, `Event`, views, `encode`,
`decode`, `socket_path`) is documented in its own crate docs; it does not use this crate.
