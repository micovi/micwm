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
//! use micwm_core::{Config, Effect, Input, Pid, Rect, WindowId, WindowInfo, WindowKind, World};
//!
//! let mut world = World::new(Config::default(), Rect::new(0, 0, 1440, 900));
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
//! | `WindowAppeared(WindowInfo)` | A window exists. New windows get the rules applied, join a workspace next to its focused window, and take that workspace's focus. For a known window the description is updated; an ignored window whose kind changed joins the layout. |
//! | `WindowGone(WindowId)` | The window is gone for certain (never send this for a timeout). Dropped while locked. Focus goes to a neighbor. |
//! | `WindowFocused(WindowId)` | The system focused a window. A window on a hidden workspace makes that workspace visible, unless the report repeats the previous one or is the first after a `Focus` effect for another window. |
//! | `NativeStateChanged { id, state }` | Fullscreen and minimized windows leave the layout and are inserted again, next to the focused window, when they return to `Normal`. |
//! | `FrameObserved { id, frame }` | The real frame. It is recorded. A tiled window that did not take its frame is not asked again; a visible floating window keeps the observed frame. |
//! | `ScreenChanged(Rect)` | The usable area (visible frame) of the monitor changed. |
//! | `Sweep(Vec<WindowInfo>)` | Full reconcile: unknown windows appear, missing ones are removed (not while locked), and every frame that is off is written again. Send `WindowFocused` for the frontmost window afterwards. |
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
//! visible workspace, `SetFrame` for windows being parked, at most one
//! [`Effect::Focus`], at most one [`Effect::Close`], then [`Effect::Publish`] events.
//! A `SetFrame` is emitted only when the frame differs from the last one requested for
//! that window.
//!
//! The model follows focus optimistically: a new window takes the focus of its
//! workspace without a `Focus` effect, because macOS focuses new windows itself, and
//! `WindowFocused` corrects the model when it did not. `Focus` is emitted when a command
//! moves focus, when a workspace is shown, and when the focused window goes away.
//!
//! [`World::revision`] grows by one for every `apply` that changed anything. Each
//! [`Event`] carries the revision after the change.
//!
//! # Workspaces and parking
//!
//! Workspaces are virtual and created on demand by name; `1` exists from the start and
//! none is ever deleted. The visible workspace is the focused one. Windows of the other
//! workspaces are parked: moved so their top-left corner is one point inside the
//! bottom-right corner of the screen, keeping the size they have on screen.
//! [`World::restore_frames`] gives the on-screen frame of every parked window; the
//! daemon persists it and writes those frames when it quits.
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
//!           | "zoom" | "float" | "close"
//!           | "split" direction
//!           | "workspace" name
//!           | "move-to-workspace" name
//!           | "layout" ("bsp" | "niri")
//!           | "mode" name
//! direction = "left" | "right" | "up" | "down"
//! percent   = whole number, -100..100, not 0
//! target    = "focused" | "window:" id | "workspace:" id | "#" position | name
//! name      = one word without ":", not starting with "#", not "focused"
//! ```
//!
//! | Command | Behavior |
//! |---|---|
//! | `focus <direction>` | Nearest tiled window of the visible workspace by frame geometry; floating windows are never the target. No neighbor: nothing happens. |
//! | `focus next` / `prev` | Layout order (tiled, then floating), wrapping. |
//! | `focus <target>` | Focuses a window anywhere, showing its workspace. |
//! | `move <direction>` | Exchanges the focused tiled window with its neighbor across the nearest split. |
//! | `swap <target>` | Exchanges the focused tiled window with another tiled window, also across workspaces. |
//! | `resize <direction> <percent>` | Moves the focused window's edge toward the direction by a percentage of the parent split. A window without a split on that side moves its opposite edge the same way. Ratios stay within 10%..90%. |
//! | `zoom` | Toggles zoom of the focused tiled window. |
//! | `float` | Toggles the focused window between tiled and floating. |
//! | `split <direction>` | The next window inserted goes on that side of its anchor. |
//! | `workspace <name>` | Shows the workspace, creating it when needed. |
//! | `move-to-workspace <name>` | Sends the focused window there without following it. |
//! | `layout bsp` / `niri` | Sets the layout of the visible workspace. `niri` fails with [`Error::UnsupportedLayout`] in v1. |
//! | `close` | Emits [`Effect::Close`]; the window leaves the model on `WindowGone`. |
//! | `mode <name>` | Switches the binding mode; unknown names fail with [`Error::UnknownMode`]. |
//!
//! Targets are described at [`Target`]. Queries (`ls`, `inspect`, `whoami`) are not
//! commands; the daemon answers them from the read API: [`World::windows`],
//! [`World::workspaces`], [`World::focused_window`], [`World::mode`],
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
pub mod platform;
pub mod snapshot;
pub mod target;
#[cfg(test)]
mod testing;
pub mod window;
pub mod world;

pub use crate::command::{Command, FocusTarget, Percent};
pub use crate::config::{Config, DEFAULT_MODE, Rule, Settings};
pub use crate::error::{Error, ParseError};
pub use crate::event::{Effect, Event, EventKind, Input, LockState};
pub use crate::geometry::{Direction, Orientation, Ratio, RatioOutOfRange, Rect, Size};
pub use crate::ids::{Pid, Revision, WindowId, WorkspaceId};
pub use crate::key::{Key, KeyChord, Modifier, Modifiers};
pub use crate::layout::{BspEngine, LayoutCommand, LayoutEngine, LayoutKind, LayoutTree};
pub use crate::platform::{Platform, PlatformError};
pub use crate::snapshot::{
    SNAPSHOT_VERSION, Snapshot, SnapshotError, WindowSnapshot, WorkspaceSnapshot,
};
pub use crate::target::{ObjectId, Resolved, Target};
pub use crate::window::{NativeState, WindowInfo, WindowKind, WindowState};
pub use crate::world::{FIRST_WORKSPACE, Monitor, WindowView, WorkspaceView, World};
