//! The model of micwm: a pure state machine with no macOS dependency, no I/O, and no
//! threads.
//!
//! # Data flow
//!
//! The daemon owns one [`World`]. Everything that happens becomes an [`Input`]; the
//! daemon calls [`World::apply`] on its main thread and carries out the returned
//! [`Effect`]s through a [`Platform`]. `apply` never waits on anything.
//!
//! ```
//! use micwm_core::{
//!     Config, Effect, Input, MonitorInfo, Pid, Rect, WindowId, WindowInfo, WindowKind, World,
//! };
//!
//! let primary = MonitorInfo::primary(Rect::new(0, 0, 1440, 900));
//! let mut world = World::new(Config::default(), primary);
//! let info = WindowInfo {
//!     id: WindowId(7),
//!     pid: Pid(123),
//!     app_id: "com.apple.Terminal".to_owned(),
//!     title: "zsh".to_owned(),
//!     frame: Rect::new(50, 50, 600, 400),
//!     kind: WindowKind::Tiled,
//! };
//! let effects = world.apply(Input::WindowAppeared(info))?;
//! assert!(effects.contains(&Effect::SetFrame {
//!     window: WindowId(7),
//!     frame: Rect::new(8, 8, 1424, 884),
//! }));
//! world.apply(Input::Command("workspace 2".parse()?))?;
//! assert_eq!(world.restore_frames()[&WindowId(7)], Rect::new(8, 8, 1424, 884));
//! # Ok::<(), micwm_core::Error>(())
//! ```
//!
//! # Inputs
//!
//! | [`Input`] | Meaning |
//! |---|---|
//! | `WindowAppeared(WindowInfo)` | A window exists. New windows get the rules applied, join a workspace next to its focused window, and take that workspace's focus: the workspace a rule names, else the one shown on the monitor the window opened on. A new window on a workspace shown on another monitor than the focused one gets the focus when the system reported it as focused before it was described. For a known window the description is updated; an ignored window whose kind changed joins the layout. |
//! | `WindowGone(WindowId)` | The window is gone for certain (never send this for a timeout). Dropped while locked. Focus goes to the window of the workspace that had it before, else a neighbor in layout order. |
//! | `WindowFocused(WindowId)` | The system focused a window. Its workspace becomes the focused one: a hidden workspace is shown on its monitor, and that monitor gets the focus. A window on another workspace than the focused one is not followed when the report repeats the previous one, is the first after a `Focus` effect for another window, or is the first after the focused workspace lost its last window (see [Focus](#focus)). |
//! | `NativeStateChanged { id, state }` | Fullscreen and minimized windows leave the layout and are inserted again, next to the focused window, when they return to `Normal`. A minimized window hands the focus on like a closed one. |
//! | `FrameObserved { id, frame }` | The real frame. It is recorded. A tiled window on screen that is larger than requested gets that size as its minimum and the layout makes room (see [Minimum sizes](#minimum-sizes)); one that is smaller is not asked again. The frame of a new tiled window that its app put elsewhere is requested again instead (see [New windows](#new-windows)). A floating window on screen keeps the observed frame as its place while that frame is on the monitor of its workspace. No frame report moves a window to another workspace. |
//! | `WindowSettled { id, by }` | A window that appeared a moment ago is settled, because of the time or because the user moved or resized it. From now on its frame is not requested again because of a frame report. With `SettledBy::Time` a tiled window on screen that is elsewhere now gets one last request. Dropped for a window that is settled already. See [New windows](#new-windows). |
//! | `PointerReleased` | The left mouse button was released: a drag, if there was one, is over. Each tiled or floating window of a shown workspace whose last frame report shows it where the user put it, with its center on another monitor, joins the workspace shown there; it takes the focus along when it had it, and else leaves focus and zoom there alone. A report from a place the window was parked at, or with the position of the frame last requested or of one of the four requests before it, does not show the user's doing, and neither does any report from before the last frame request for the window or the last `MonitorsChanged`. |
//! | `MonitorsChanged(Vec<MonitorInfo>)` | The connected monitors, all of them: sent at start and whenever displays, the Dock, or the menu bar change. A monitor that stays keeps the workspace it shows; a new one shows the workspace it showed when it was last connected, else another workspace at home there, else a new empty one named with the lowest unused number. Workspaces of a monitor that is gone are hidden on the primary monitor until it returns. Layouts fill the usable area of their monitor again and parked windows move to the new parking places. The focus stays with the focused workspace on whichever monitor shows it now, and goes to the primary monitor when that workspace is hidden now; a change of the focused workspace or window comes with `WorkspaceChanged`, `WindowFocused`, and a `Focus` effect, as after `workspace <name>`. A monitor listed twice counts as listed first. An empty list is dropped. |
//! | `Sweep(Vec<WindowInfo>)` | Full reconcile: unknown windows appear, missing ones are removed (not while locked), and every frame that is off is written again. Each window gets at most one `SetFrame`, its final one, however many windows the sweep adds. Frames in a sweep teach no minimum sizes. Send `WindowFocused` for the frontmost window afterwards. |
//! | `LockChanged(LockState)` | While locked, `WindowGone` and `Sweep` remove nothing. |
//! | `Command(Command)` | A parsed command; see the grammar below. |
//! | `ConfigLoaded(Config)` | Replaces the config. Gaps apply at once; rules apply to new windows; a mode that no longer exists falls back to `default`. |
//!
//! Inputs about unknown windows are dropped without error. Only commands can fail, and
//! a failed command changes nothing.
//!
//! # Effects
//!
//! `apply` returns effects in this order: [`Effect::SetFrame`] for windows of the
//! workspaces that are shown, `SetFrame` for windows being parked, at most one
//! [`Effect::Focus`], at most one [`Effect::Close`], at most one [`Effect::Exec`], at
//! most one [`Effect::ToggleShortcuts`], at most one [`Effect::OpenSettings`], then
//! [`Effect::Publish`] events.
//! A `SetFrame` is emitted when the frame differs from the last one requested for that
//! window. The same frame is requested again only by `retile`, by a `Sweep` that finds
//! the window elsewhere, for a window that returns to the layout, and for a new window
//! that its app put elsewhere.
//!
//! The model follows focus optimistically: a new window takes the focus of its
//! workspace without a `Focus` effect, because macOS focuses new windows itself, and
//! `WindowFocused` corrects the model when it did not. `Focus` is emitted when a command
//! moves focus, when a workspace is shown, when the focused window goes away, and when
//! a change of the monitors leaves another workspace focused.
//!
//! [`World::revision`] grows by one for every `apply` that changed anything. Each
//! [`Event`] carries the revision after the change.
//!
//! # Focus
//!
//! When the focused window of the focused workspace goes away (`WindowGone`, or
//! minimized, which includes its app being hidden), the window of that workspace
//! that had the focus most recently gets it, else its neighbor in layout order, and a
//! `Focus` effect follows. When no window is left the workspace stays visible and
//! empty, and the next `WindowFocused` naming a window on another workspace is the
//! system's own pick (often another window of the same app): it is dropped and
//! recorded, so its repeats are dropped too. Any other report, a later one, or one
//! after a workspace switch is followed as usual, so Cmd-Tab to an app on another
//! workspace still shows it.
//!
//! These rules, and the one that a report repeating the last one is not followed to
//! another workspace, also hold for a window on a workspace shown on another monitor.
//! After `focus-monitor` to an empty monitor the window that keeps the keyboard is
//! reported again on every sweep, and following those reports would take the focus
//! off the empty monitor at once. A click on that window, which the system does not
//! report as a change, therefore brings the focus back only after another report or
//! a command.
//!
//! # Minimum sizes
//!
//! A tiled window of a shown workspace (not zoomed) that reports a frame larger
//! than requested on an axis has that length as its minimum. Within a split, a child
//! then gets at least the minimum of its windows (summed with the gaps along the
//! split, the largest across it) and its sibling the rest; the stored ratio does not
//! change, so the user's split returns when the constraint goes away. When the
//! minimums of both children do not fit, the ratio decides and windows overlap. A
//! report at most the requested length and below the minimum clears it on that axis.
//! A report whose length an earlier request of the window asked for is a late answer
//! and teaches nothing. A minimum that grows lays out again at once, which writes only
//! frames that changed; one that shrinks takes effect with the next input that is
//! none of `FrameObserved`, `WindowSettled` and `PointerReleased`, so frame reports alone
//! never go back and forth. Minimums go with the window when it leaves the model.
//!
//! # New windows
//!
//! Some apps place a window themselves just after opening it, for example where it was
//! when it was last closed. A window that joins the layout with a `WindowAppeared` is
//! therefore *new* until its `WindowSettled`. A window first known from a `Sweep` or a
//! snapshot is settled from the start.
//!
//! While a tiled window of a shown workspace is new, zoomed or not, its frame is
//! requested again when a report shows that its app put it elsewhere:
//!
//! - at another position than requested, or
//! - at any other frame, once the window has reported exactly the requested one.
//!
//! Such a report teaches no minimum size. A window that answers at the requested
//! position with another size has refused that size: it is treated like any other.
//! Reports from a parking place do not count, and neither do reports with the position
//! of an earlier request while the window has not taken the last one: they may be late.
//!
//! Frame reports lead to at most three repeated requests per window. After that its
//! reports are treated like those of any other window. `WindowSettled` with
//! `SettledBy::Time` leads to at most one more, by the same two conditions for the frame
//! the window has then. With `SettledBy::User` nothing is requested, so a window the
//! user drags stays where it was dropped until `retile` or the next layout change.
//!
//! # Snapshots
//!
//! [`World::snapshot`] returns a serde-serialisable [`Snapshot`] of workspaces with
//! their home monitor, layout trees, floating windows, focus, and zoom; the focused and
//! the previous workspace; what each monitor shows; and per window its workspace, kind,
//! floating frame with the display it was chosen on, and minimum. [`World::restore`] rebuilds that arrangement for the
//! windows present and the monitors connected now; see its docs for the rules.
//!
//! # Workspaces and parking
//!
//! Workspaces are virtual and created on demand by name; `1` exists from the start and
//! none is ever deleted. There is one set of workspaces for all monitors.
//!
//! - Every workspace has a *home*: the monitor it belongs to. A workspace created by
//!   name is at home on the focused monitor; `move-workspace-to-monitor` changes the
//!   home.
//! - The *host* of a workspace is the monitor it is laid out and parked on: its home
//!   while that monitor is connected, else the primary monitor.
//! - Every connected monitor shows exactly one workspace, one that it hosts, and no
//!   workspace is shown on two monitors. [`World::monitors`] lists them.
//! - One monitor has the focus ([`World::focused_monitor`]). The workspace it shows is
//!   the focused workspace, and the focused window of that workspace is
//!   [`World::focused_window`]. Commands that name no workspace act on it.
//!
//! The windows of a shown workspace fill the usable area of its host. The windows of
//! every other workspace are parked for their host, keeping the size they have on
//! screen, at the first of these places ([`monitor::park_frame`]):
//!
//! 1. the top-left corner of the window one point inside the bottom-right corner of the
//!    host's usable area, when the window then meets no other monitor;
//! 2. else its top-right corner one point inside the bottom-left corner of that area,
//!    under the same test;
//! 3. else its top-left corner one point inside the bottom-right corner of the monitor
//!    that reaches furthest right, then furthest down, beyond which no monitor lies.
//!
//! A report from a parking place is recognised by the window: it remembers the
//! positions of the last four different frames requested to park it, so a late
//! report is known for what it is after the monitors changed and whatever size the
//! window has by then. Only for a window this world never parked do the places the
//! monitors park at now decide; one found there floats centered on that monitor.
//!
//! [`World::restore_frames`] gives the on-screen frame of every parked window; the
//! daemon persists it and writes those frames when it quits.
//!
//! # Floating windows
//!
//! A floating window has a place: a frame, kept together with the frame of the
//! display it was chosen on. The place is where the window appeared, where `float`
//! centered it, or where the user last left it on the monitor of its workspace.
//!
//! - On that display the window is at the frame as it is, also partly off screen. A
//!   Dock or menu bar that changes the usable area does not move it.
//! - On another display, and once the display moved or changed size, the window
//!   keeps its distance from the top-left corner of the display, and is then moved,
//!   and shrunk when it must be, to lie inside the usable area of the monitor that
//!   hosts its workspace.
//!
//! So a floating window is on screen on the monitor of its workspace after
//! `move-to-monitor`, `move-to-workspace`, `move-workspace-to-monitor`, a monitor that
//! went, a new arrangement or resolution, and a restore. The place itself changes only
//! when the user moves the window, so a monitor that returns gets its floating
//! windows back exactly where they were. The on-screen frame of a window that left the
//! layout while it was parked is kept the same way.
//!
//! # Zoom
//!
//! `zoom` is display-only: the focused tiled window gets the whole area inside the
//! gaps, the tree is untouched, and the other windows keep their tiled frames
//! underneath. Zoom ends when `zoom` runs again, when focus moves to another window, or
//! when the window leaves the layout.
//!
//! # Command grammar
//!
//! [`Command`] implements [`FromStr`](std::str::FromStr) and
//! [`Display`](std::fmt::Display); both use this text, which is the same in key
//! bindings, on the CLI, and on the socket. Words are separated by whitespace.
//!
//! ```text
//! command   = "focus" (direction | "next" | "prev" | target)
//!           | "move" direction
//!           | "swap" target
//!           | "resize" direction percent
//!           | "zoom" | "float" | "close" | "retile"
//!           | "split" direction
//!           | "workspace" (name | "back")
//!           | "move-to-workspace" ("--follow" name | name ["--follow"])
//!           | "move-app" bundle-id name
//!           | "focus-monitor" monitor
//!           | "move-to-monitor" monitor
//!           | "move-workspace-to-monitor" monitor
//!           | "layout" ("bsp" | "niri")
//!           | "mode" name
//!           | "shortcuts"
//!           | "settings"
//!           | "exec" shell-line
//! direction = "left" | "right" | "up" | "down"
//! monitor   = direction | "next" | "prev"
//! percent   = whole number, -100..100, not 0
//! target    = "focused" | "window:" id | "workspace:" id | "#" position | name
//! name      = one word without ":", not starting with "#", not "focused"
//! bundle-id = one word, compared without case
//! shell-line = the rest of the text, trimmed; never empty
//! ```
//!
//! | Command | Behavior |
//! |---|---|
//! | `focus <direction>` | Nearest tiled window of the focused workspace by frame geometry; floating windows are never the target. Without one, the monitor on that side gets the focus: the nearest tiled window of the workspace it shows is focused, else the focused window of that workspace, else nothing on an empty one. Without a monitor there either, nothing happens; with no focused window that fails with [`Error::NoFocusedWindow`]. |
//! | `focus next` / `prev` | Layout order (tiled, then floating), wrapping. |
//! | `focus <target>` | Focuses a window anywhere, showing its workspace on its monitor. |
//! | `move <direction>` | Exchanges the focused tiled window with its neighbor across the nearest split. |
//! | `swap <target>` | Exchanges the focused tiled window with another tiled window, also across workspaces. |
//! | `resize <direction> <percent>` | Moves the focused window's edge toward the direction by a percentage of the parent split. A window without a split on that side moves its opposite edge the same way. Ratios stay within 10%..90%. |
//! | `zoom` | Toggles zoom of the focused tiled window. |
//! | `float` | Toggles the focused window between tiled and floating. A window that starts to float is centered in the usable area of its monitor inside the gaps, 60% wide and 70% tall, never below its known minimum. |
//! | `split <direction>` | The next window inserted goes on that side of its anchor. |
//! | `workspace <name>` | Shows the workspace on its monitor and focuses that monitor; one already shown on another monitor only gets the focus. A new name creates the workspace on the focused monitor. |
//! | `workspace back` | Shows the workspace that had the focus before the current one, on its monitor; repeated, it toggles between the two. Without one it does nothing. `back` is reserved here: a workspace named `back` (a rule can create one) is not shown by `workspace back`; focusing one of its windows shows it, and `move-to-workspace back` still sends windows there. |
//! | `move-to-workspace <name>` | Sends the focused window there without following it. On a workspace shown on another monitor the window is on screen at once. |
//! | `move-to-workspace <name> --follow` | Sends the focused window there, shows that workspace, and keeps the window focused. The flag may come before the name. |
//! | `move-app <bundle-id> <name>` | Sends every tiled, floating and minimized window of the app there, creating the workspace when a window moves. Ignored windows and windows in native fullscreen stay. An app without windows is not an error. |
//! | `focus-monitor <direction>` / `next` / `prev` | Focuses a monitor and the focused window of the workspace it shows; an empty one is focused too. A direction means the nearest monitor that lies wholly on that side and shares some stretch of that edge; of two equally near, the one that shares more of it. `next` and `prev` go through the monitors from left to right, then top to bottom, and wrap around. Without a monitor there, and with one monitor, nothing happens. |
//! | `move-to-monitor <direction>` / `next` / `prev` | Sends the focused window to the workspace shown on that monitor; the focus goes with it. Without a monitor there nothing happens, with or without a focused window; with one, it fails with [`Error::NoFocusedWindow`] when no window has the focus. |
//! | `move-workspace-to-monitor <direction>` / `next` / `prev` | Shows the focused workspace on that monitor, which becomes its home and gets the focus. The workspace that monitor showed is hidden there. The monitor left behind shows the previous workspace when it hosts it, else the oldest workspace it hosts, else a new empty one named with the lowest unused number. Without a monitor there nothing happens. |
//! | `layout bsp` / `niri` | Sets the layout of the focused workspace. `niri` fails with [`Error::UnsupportedLayout`] in v1. |
//! | `close` | Emits [`Effect::Close`]; the window leaves the model on `WindowGone`. |
//! | `retile` | Requests the layout frame of every tiled window of the focused workspace again and forgets their learned minimum sizes, so windows moved or resized with the mouse go back. Floating windows and hidden workspaces are left alone. |
//! | `mode <name>` | Switches the binding mode; unknown names fail with [`Error::UnknownMode`]. |
//! | `shortcuts` | Emits [`Effect::ToggleShortcuts`]; the world does not change. |
//! | `settings` | Emits [`Effect::OpenSettings`]; the world does not change. |
//! | `exec <shell command>` | Emits [`Effect::Exec`] with the rest of the line; the world does not change. |
//!
//! Targets are described at [`Target`]. Queries (`ls`, `inspect`, `whoami`) are not
//! commands; the daemon answers them from the read API: [`World::windows`],
//! [`World::workspaces`], [`World::monitors`], [`World::focused_monitor`],
//! [`World::focused_window`], [`World::mode`],
//! [`World::revision`], [`World::resolve`], [`World::window_of_pid`].
//!
//! # Geometry
//!
//! [`Rect`] uses whole screen points with a top-left origin, the Accessibility
//! coordinate space. The platform crate rounds what it reads.
//!
//! # Keys
//!
//! [`KeyChord`] parses text such as `alt-shift-h`. [`Key::all`] lists every key name
//! the platform crate must map to a keycode.

#![forbid(unsafe_code)]

pub mod command;
pub mod config;
pub mod error;
pub mod event;
pub mod geometry;
pub mod ids;
pub mod key;
pub mod layout;
pub mod monitor;
pub mod platform;
pub mod snapshot;
pub mod target;
#[cfg(test)]
mod testing;
pub mod window;
pub mod world;

pub use crate::command::{Command, FocusTarget, MonitorTarget, Percent};
pub use crate::config::{
    BorderColor, BorderStyle, Config, DEFAULT_MODE, Rule, Settings, UpdateCheck,
};
pub use crate::error::{Error, ParseError};
pub use crate::event::{Effect, Event, EventKind, Input, LockState, SettledBy};
pub use crate::geometry::{Direction, Orientation, Ratio, RatioOutOfRange, Rect, Size};
pub use crate::ids::{Pid, Revision, WindowId, WorkspaceId};
pub use crate::key::{Key, KeyChord, Modifier, Modifiers};
pub use crate::layout::{BspEngine, LayoutCommand, LayoutEngine, LayoutKind, LayoutTree};
pub use crate::monitor::{MonitorId, MonitorInfo};
pub use crate::platform::{Platform, PlatformError};
pub use crate::snapshot::{
    MonitorSnapshot, SNAPSHOT_VERSION, Snapshot, SnapshotError, WindowSnapshot, WorkspaceSnapshot,
};
pub use crate::target::{ObjectId, Resolved, Target};
pub use crate::window::{NativeState, WindowInfo, WindowKind, WindowState};
pub use crate::world::{FIRST_WORKSPACE, Monitor, WindowView, WorkspaceView, World};
