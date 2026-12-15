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
    FrameObserved { id: WindowId, frame: Rect },   // recorded, never retried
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
switch to an empty workspace) or when it is the first report after a `Focus` effect and
names another window (it was sent before the request). A `WindowAppeared` that puts a
new window on a hidden workspace ends with a `Focus` effect for the visible one.

## World

```rust
impl World {
    fn new(config: Config, screen: Rect) -> World;   // one workspace "1", visible
    fn apply(&mut self, input: Input) -> Result<Vec<Effect>, Error>;
    fn restore_frames(&self) -> BTreeMap<WindowId, Rect>;  // on-screen frame per parked window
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
struct Settings { gaps: u32, default_layout: LayoutKind }   // default: 8, Bsp
struct Rule { app: String, float: Option<bool>, workspace: Option<String> }
const DEFAULT_MODE: &str = "default";
impl Config { fn bind(&mut self, mode, chord, command); fn has_mode(&self, mode) -> bool;
              fn modes(&self) -> Vec<&str>; fn binding(&self, mode, chord) -> Option<&Command>; }
```

`default` exists even without an entry. Rules match the bundle ID without case.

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
          | "workspace" name | "move-to-workspace" name
          | "layout" ("bsp" | "niri") | "mode" name
direction = "left" | "right" | "up" | "down"
percent   = whole number, -100..100, not 0
target    = "focused" | "window:" id | "workspace:" id | "#" position | name
name      = one word without ":", not starting with "#", not "focused"
```

A name matches a workspace name, or for windows the app ID, its last part (`finder`),
or the exact title. `#n` counts from 1 in layout order (workspaces: creation order).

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
