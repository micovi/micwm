# Multiple Monitors Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** micwm manages every connected display: each workspace belongs to one monitor, each monitor shows one workspace, and windows stay on their display.

**Architecture:** `micwm-core` gets a pure `monitor` module (identity, geometry, parking) and `World` holds a list of monitors instead of one. The platform reports the full monitor list through `Platform::monitors()` and `Input::MonitorsChanged`. Daemon, IPC, and menu bar read the new views.

**Tech Stack:** Rust workspace (`core`, `config`, `ipc`, `macos`, `micwm`), `objc2` 0.6.5 / `objc2-app-kit` 0.3.2, `proptest`, `serde`.

**Spec:** `docs/superpowers/specs/2026-12-19-multi-monitor-design.md`

**Work in:** `~/dev/micovi/micwm.multi-monitor` (branch `multi-monitor`).

**Checks before every commit:**

```bash
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo test -p <crate touched>
```

Project lints forbid wildcard matches and `matches!`: every `match` on `Input`, `Effect`, `EventKind`, `Command` lists each variant. When a task adds a variant, the compiler names every `match` to extend; extend them all in that task.

---

## Vocabulary used in every task

| Term | Meaning | Code |
| --- | --- | --- |
| home | The monitor a workspace belongs to. | `Workspace::home: MonitorId` |
| host | The monitor a workspace is laid out and parked on now: its home when connected, else the primary monitor. | `World::host(WorkspaceId) -> usize` |
| shown | Visible on some monitor. | `World::is_shown(WorkspaceId) -> bool` |
| current | The workspace shown on the focused monitor. Replaces every use of `self.monitor.visible` that means "the focused workspace". | `World::current() -> WorkspaceId` |

## File structure

| File | Change | Responsibility |
| --- | --- | --- |
| `crates/core/src/monitor.rs` | create | `MonitorId`, `MonitorInfo`, pure geometry: `containing`, `neighbor`, `ordered`, `park_frame` |
| `crates/core/src/monitor/tests.rs` | create | unit and property tests for the above |
| `crates/core/src/command.rs` | modify | `MonitorTarget`, three commands, parsing, display |
| `crates/core/src/event.rs` | modify | `Input::MonitorsChanged`, `EventKind::MonitorsChanged`; `ScreenChanged` removed |
| `crates/core/src/platform.rs` | modify | `Platform::monitors()` replaces `screen()` |
| `crates/core/src/world/mod.rs` | modify | `Monitor`, monitor list, `host`/`is_shown`/`current`, `show` |
| `crates/core/src/world/monitors.rs` | create | `monitors_changed`, visible assignment, the three monitor commands |
| `crates/core/src/world/{apply,park,command,query,restore,workspace}.rs` | modify | use the monitor of the workspace in question |
| `crates/core/src/world/tests/monitors.rs` | create | behaviour tests with two and three monitors |
| `crates/core/src/snapshot.rs` | modify | `home`, `monitors` |
| `crates/macos/src/ffi/display.rs` | create | display UUID lookup |
| `crates/macos/src/ffi/appkit.rs`, `backend.rs`, `probe.rs` | modify | `monitors()` replaces `primary_screen`/`screen_rect` |
| `crates/ipc/src/view.rs`, `event.rs` | modify | `MonitorView`, `WorkspaceView::monitor`, event |
| `crates/micwm/src/daemon/*`, `cli/output.rs`, `seams.rs`, `wiring/*`, `dry_run.rs`, `testing.rs` | modify | plumbing, `ls`, menu bar groups |
| `README.md`, `docs/core-api.md`, `crates/core/src/lib.rs` docs | modify | describe what the code does now |

---

### Task 1: Hardware probe (run by the user, two displays needed)

The spec lists three facts to check before the parking rule and the UUID identity are relied on. This task adds a probe subcommand; a person with two displays runs it.

**Files:**
- Create: `crates/macos/src/ffi/display.rs`
- Modify: `crates/macos/src/ffi/mod.rs` (add `pub mod display;`), `crates/macos/Cargo.toml`, `crates/macos/examples/probe.rs`

- [ ] **Step 1: Enable `CFUUID`**

In `crates/macos/Cargo.toml`, add `"CFUUID",` after `"CFString",` in the `objc2-core-foundation` feature list. `CGDisplayCreateUUIDFromDisplayID` is not bound by the pinned `objc2-core-graphics` 0.3.2 (checked in the registry source), so it is declared by hand; no new dependency.

- [ ] **Step 2: Write `crates/macos/src/ffi/display.rs`**

```rust
//! Stable identity of displays.

use objc2_core_foundation::{CFRetained, CFUUID};

#[link(name = "ColorSync", kind = "framework")]
unsafe extern "C" {
    /// Returns a +1 `CFUUID`, or null for a display that has none.
    fn CGDisplayCreateUUIDFromDisplayID(display: u32) -> *mut CFUUID;
}

/// The UUID of a display as text, the same across reconnects. `None` when macOS has
/// no UUID for it.
#[must_use]
pub fn uuid(display: u32) -> Option<String> {
    // SAFETY: the function takes any display ID and returns null or an owned UUID.
    let raw = unsafe { CGDisplayCreateUUIDFromDisplayID(display) };
    let raw = std::ptr::NonNull::new(raw)?;
    // SAFETY: the pointer is non-null and owned by us (Create rule).
    let uuid = unsafe { CFRetained::from_raw(raw) };
    let text = CFUUID::new_string(None, Some(&uuid))?;
    Some(text.to_string())
}
```

If `CFUUID::new_string` is not the generated name, run
`rg -n "CFUUIDCreateString" ~/.cargo/registry/src/*/objc2-core-foundation-0.3.2/src/generated/CFUUID.rs`
and use the method it is bound to.

- [ ] **Step 3: Add `displays` to the probe example**

In `crates/macos/examples/probe.rs`, next to the existing `screen` output (line 109), add a `displays` argument that prints, for every `NSScreen`: index, `localizedName`, display number (`deviceDescription` key `NSScreenNumber`), `display::uuid`, `frame`, `visibleFrame` (both converted with `cocoa_to_ax(rect, primary_frame.h)`), and `backingScaleFactor`. Add a `park <window-id> <x> <y>` argument that writes that position with the backend's `set_frame` keeping the window's size, sleeps 500 ms, and prints the frame read back.

- [ ] **Step 4: Build**

Run: `cargo build -p micwm-macos --example probe`
Expected: builds without warnings.

- [ ] **Step 5: Commit**

```bash
git add crates/macos
git commit -m "Print displays and park a window from the probe"
```

- [ ] **Step 6: Manual check (user)**

With two displays, for each of: side by side, stacked; "Displays have separate Spaces" on, then off (log out between):

1. `cargo run -p micwm-macos --example probe -- displays`, unplug, replug, run again, sleep, wake, run again. **Expected:** the same UUID per display each time.
2. Pick a window on each display. `probe -- park <id> <usable.right-1> <usable.bottom-1>` of its own display, where no other display touches that corner. **Expected:** nothing of it shows on the other display, and the frame read back is the one written.
3. Same on the display whose bottom-right corner touches the other display, with `<usable.x + 1 - width> <usable.bottom-1>`. **Expected:** as in 2.
4. On displays with different scale factors, `park` a window to a point in the middle of the other display. **Expected:** read back equals written.

Record the results in the PR description. If 2 or 3 fails, stop and revise the parking rule in the spec before Task 3.

---

### Task 2: `monitor` module: identity and geometry

**Files:**
- Create: `crates/core/src/monitor.rs`, `crates/core/src/monitor/tests.rs`
- Modify: `crates/core/src/lib.rs` (`pub mod monitor;`, re-export `MonitorId`, `MonitorInfo`)

- [ ] **Step 1: Write the failing tests** in `crates/core/src/monitor/tests.rs`

```rust
use proptest::prelude::*;

use super::*;
use crate::geometry::{Direction, Rect, Size};

fn mon(id: &str, frame: Rect) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary: false,
    }
}

/// A at the origin, B to its right, C below A.
fn three() -> Vec<MonitorInfo> {
    vec![
        mon("a", Rect::new(0, 0, 1000, 600)),
        mon("b", Rect::new(1000, 0, 800, 600)),
        mon("c", Rect::new(0, 600, 1000, 500)),
    ]
}

#[test]
fn a_rect_is_on_the_monitor_that_holds_its_center() {
    let monitors = three();
    assert_eq!(containing(&monitors, Rect::new(900, 100, 400, 300)), 1);
    assert_eq!(containing(&monitors, Rect::new(100, 500, 400, 300)), 2);
}

#[test]
fn a_rect_with_its_center_nowhere_is_on_the_monitor_it_overlaps_most() {
    let monitors = three();
    // One point of it is on B; the center is below B.
    assert_eq!(containing(&monitors, Rect::new(1799, 599, 400, 300)), 1);
}

#[test]
fn a_rect_that_touches_no_monitor_is_on_the_primary_one() {
    let mut monitors = three();
    monitors[2].primary = true;
    assert_eq!(containing(&monitors, Rect::new(5000, 5000, 10, 10)), 2);
}

#[test]
fn neighbors_follow_the_arrangement() {
    let monitors = three();
    assert_eq!(neighbor(&monitors, 0, Direction::Right), Some(1));
    assert_eq!(neighbor(&monitors, 0, Direction::Down), Some(2));
    assert_eq!(neighbor(&monitors, 0, Direction::Left), None);
    assert_eq!(neighbor(&monitors, 1, Direction::Left), Some(0));
    assert_eq!(neighbor(&monitors, 2, Direction::Up), Some(0));
    // B and C share no edge span: no neighbor.
    assert_eq!(neighbor(&monitors, 1, Direction::Down), None);
}

#[test]
fn order_is_left_to_right_then_top_to_bottom() {
    assert_eq!(ordered(&three()), vec![0, 2, 1]);
}

#[test]
fn a_lone_monitor_parks_in_its_bottom_right_corner() {
    let monitors = vec![mon("a", Rect::new(0, 0, 1000, 600))];
    assert_eq!(
        park_frame(&monitors, 0, Size::new(400, 300)),
        Rect::new(999, 599, 400, 300)
    );
}

#[test]
fn a_monitor_with_a_neighbor_on_the_right_parks_bottom_left() {
    let monitors = vec![
        mon("a", Rect::new(0, 0, 1000, 600)),
        mon("b", Rect::new(1000, 0, 800, 600)),
    ];
    assert_eq!(
        park_frame(&monitors, 0, Size::new(400, 300)),
        Rect::new(-399, 599, 400, 300)
    );
    assert_eq!(
        park_frame(&monitors, 1, Size::new(400, 300)),
        Rect::new(1799, 599, 400, 300)
    );
}

#[test]
fn a_monitor_with_both_bottom_corners_taken_parks_on_the_outermost_one() {
    // B is between A and C, and D lies below all three.
    let monitors = vec![
        mon("a", Rect::new(0, 0, 1000, 600)),
        mon("b", Rect::new(1000, 0, 1000, 600)),
        mon("c", Rect::new(2000, 0, 1000, 600)),
        mon("d", Rect::new(0, 600, 3000, 600)),
    ];
    assert_eq!(
        park_frame(&monitors, 1, Size::new(400, 300)),
        Rect::new(2999, 1199, 400, 300)
    );
}

/// Up to four monitors in a row or column grid, none overlapping.
fn arrangement() -> impl Strategy<Value = Vec<MonitorInfo>> {
    prop::collection::btree_set((0i32..3, 0i32..3), 1..=4).prop_map(|cells| {
        cells
            .into_iter()
            .enumerate()
            .map(|(index, (col, row))| {
                mon(
                    &format!("m{index}"),
                    Rect::new(col * 1000, row * 700, 1000, 700),
                )
            })
            .collect()
    })
}

proptest! {
    #[test]
    fn a_parked_frame_meets_at_most_one_monitor(
        monitors in arrangement(),
        pick in 0usize..4,
        w in 1i32..3000,
        h in 1i32..3000,
    ) {
        let index = pick % monitors.len();
        let parked = park_frame(&monitors, index, Size::new(w, h));
        let met = monitors.iter().filter(|m| m.frame.intersects(parked)).count();
        prop_assert_eq!(met, 1);
    }

    #[test]
    fn containing_names_a_monitor(monitors in arrangement(), x in -500i32..4000, y in -500i32..3000) {
        prop_assert!(containing(&monitors, Rect::new(x, y, 300, 200)) < monitors.len());
    }
}
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm-core monitor::`
Expected: compile error, `monitor` not found.

- [ ] **Step 3: Write `crates/core/src/monitor.rs`**

```rust
//! Monitors: identity, and the geometry that decides where things go.

use std::fmt;

use crate::geometry::{Direction, Orientation, Rect, Size};

/// The stable identity of a display: its UUID as text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MonitorId(pub String);

impl fmt::Display for MonitorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One connected display, in Accessibility coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// The identity.
    pub id: MonitorId,
    /// The name macOS shows for it.
    pub name: String,
    /// The whole display.
    pub frame: Rect,
    /// The display without menu bar and Dock; layouts fill this.
    pub usable: Rect,
    /// Whether this is the primary display. With none marked, the first one counts.
    pub primary: bool,
}

impl MonitorInfo {
    /// A primary monitor whose frame is its usable area, for tests and examples.
    #[must_use]
    pub fn primary(usable: Rect) -> Self {
        Self {
            id: MonitorId("primary".to_owned()),
            name: "primary".to_owned(),
            frame: usable,
            usable,
            primary: true,
        }
    }
}

/// The index of the primary monitor: the one marked, else the first. 0 for an empty
/// list.
#[must_use]
pub fn primary(monitors: &[MonitorInfo]) -> usize {
    monitors.iter().position(|m| m.primary).unwrap_or(0)
}

fn overlap(a: Rect, b: Rect) -> i64 {
    let w = a.right().min(b.right()).saturating_sub(a.x.max(b.x)).max(0);
    let h = a.bottom().min(b.bottom()).saturating_sub(a.y.max(b.y)).max(0);
    i64::from(w) * i64::from(h)
}

/// The index of the monitor a rectangle is on: the one holding its center, else the
/// one sharing the largest area with it, else the primary one.
#[must_use]
pub fn containing(monitors: &[MonitorInfo], rect: Rect) -> usize {
    let center = Rect::new(
        rect.x.saturating_add(rect.w / 2),
        rect.y.saturating_add(rect.h / 2),
        1,
        1,
    );
    if let Some(index) = monitors.iter().position(|m| m.frame.intersects(center)) {
        return index;
    }
    let mut best = (0, primary(monitors));
    for (index, monitor) in monitors.iter().enumerate() {
        let shared = overlap(monitor.frame, rect);
        if shared > best.0 {
            best = (shared, index);
        }
    }
    best.1
}

/// The monitor on one side of another: it must lie wholly beyond that edge and share
/// some span of it. The largest shared span wins, then the nearest.
#[must_use]
pub fn neighbor(monitors: &[MonitorInfo], from: usize, direction: Direction) -> Option<usize> {
    let origin = monitors.get(from)?.frame;
    let along = direction.orientation();
    let across = match along {
        Orientation::Horizontal => Orientation::Vertical,
        Orientation::Vertical => Orientation::Horizontal,
    };
    let (start, end) = origin.span(along);
    let (across_start, across_end) = origin.span(across);
    let mut best: Option<((i32, i32), usize)> = None;
    for (index, monitor) in monitors.iter().enumerate() {
        if index == from {
            continue;
        }
        let (other_start, other_end) = monitor.frame.span(along);
        let distance = if direction.is_forward() {
            other_start.saturating_sub(end)
        } else {
            start.saturating_sub(other_end)
        };
        let (other_across_start, other_across_end) = monitor.frame.span(across);
        let shared = across_end
            .min(other_across_end)
            .saturating_sub(across_start.max(other_across_start));
        if distance < 0 || shared <= 0 {
            continue;
        }
        // Larger shared span first, then smaller distance.
        let score = (shared.saturating_neg(), distance);
        if best.is_none_or(|(lowest, _)| score < lowest) {
            best = Some((score, index));
        }
    }
    best.map(|(_, index)| index)
}

/// The indexes of the monitors from left to right, then top to bottom.
#[must_use]
pub fn ordered(monitors: &[MonitorInfo]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..monitors.len()).collect();
    order.sort_by_key(|index| {
        let frame = monitors[*index].frame;
        (frame.x, frame.y)
    });
    order
}

/// Where a window of `size` is parked for the monitor at `index`: one point of it on
/// screen and the rest where no display is.
///
/// 1. The bottom-right corner of the monitor's usable area, the window extending right
///    and down, when that meets no other monitor.
/// 2. Else the bottom-left corner, the window extending left and down, under the same
///    test.
/// 3. Else the bottom-right corner of the frame of the monitor with the greatest right
///    edge, then the greatest bottom edge. Nothing lies beyond that corner.
#[must_use]
pub fn park_frame(monitors: &[MonitorInfo], index: usize, size: Size) -> Rect {
    let Some(monitor) = monitors.get(index) else {
        return Rect::new(0, 0, size.w, size.h);
    };
    let usable = monitor.usable;
    let free = |rect: Rect| {
        monitors
            .iter()
            .enumerate()
            .all(|(other, m)| other == index || !m.frame.intersects(rect))
    };
    let y = usable.bottom().saturating_sub(1);
    let right = Rect::new(usable.right().saturating_sub(1), y, size.w, size.h);
    if free(right) {
        return right;
    }
    let left = Rect::new(
        usable.x.saturating_add(1).saturating_sub(size.w),
        y,
        size.w,
        size.h,
    );
    if free(left) {
        return left;
    }
    let mut outer = monitor.frame;
    for other in monitors {
        if (other.frame.right(), other.frame.bottom()) > (outer.right(), outer.bottom()) {
            outer = other.frame;
        }
    }
    Rect::new(
        outer.right().saturating_sub(1),
        outer.bottom().saturating_sub(1),
        size.w,
        size.h,
    )
}

#[cfg(test)]
mod tests;
```

`monitors[*index]` in `ordered`: if clippy's `indexing_slicing` is on, use `monitors.get(*index).map_or((0, 0), |m| (m.frame.x, m.frame.y))`.

In `crates/core/src/lib.rs` add `pub mod monitor;` after `pub mod layout;` and
`pub use crate::monitor::{MonitorId, MonitorInfo};` in the re-exports.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p micwm-core monitor::`
Expected: 10 passed.

- [ ] **Step 5: Commit**

```bash
git add crates/core/src/monitor.rs crates/core/src/monitor crates/core/src/lib.rs
git commit -m "Add monitor identity, neighbors, and parking geometry"
```

---

### Task 3: The world holds a list of monitors

One monitor still, but through the new types. No behaviour change: every existing test passes after mechanical edits.

**Files:**
- Modify: `crates/core/src/world/{mod,apply,park,command,query,restore,workspace}.rs`, `crates/core/src/event.rs`, `crates/core/src/platform.rs`, `crates/core/src/lib.rs`, every file under `crates/core/src/world/tests/`
- Create: `crates/core/src/world/monitors.rs`

- [ ] **Step 1: Change the test helpers first** (`crates/core/src/world/tests/mod.rs`)

```rust
use crate::monitor::{MonitorId, MonitorInfo};

fn world() -> World {
    World::new(config(), MonitorInfo::primary(SCREEN))
}

/// The usable area of the only monitor.
fn screen_of(world: &World) -> Rect {
    world.focused_monitor().info.usable
}

/// The workspace on the focused monitor.
fn current(world: &World) -> WorkspaceId {
    world.focused_monitor().visible
}

fn monitors_changed(list: Vec<MonitorInfo>) -> Input {
    Input::MonitorsChanged(list)
}
```

In all test files replace: `world.monitor().visible` → `current(&world)`; `world.monitor().screen` → `screen_of(&world)`; `World::new(x, SCREEN)` → `World::new(x, MonitorInfo::primary(SCREEN))`; `Input::ScreenChanged(rect)` → `monitors_changed(vec![MonitorInfo::primary(rect)])`. In `invariants.rs` the `screen` strategy becomes
`screen.prop_map(|rect| Input::MonitorsChanged(vec![MonitorInfo::primary(rect)]))`.

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm-core`
Expected: compile errors naming `MonitorInfo`, `focused_monitor`, `MonitorsChanged`.

- [ ] **Step 3: Events and platform**

`crates/core/src/event.rs`: replace the `ScreenChanged(Rect)` variant with

```rust
    /// The connected monitors, all of them. Sent at start and whenever displays, the
    /// Dock, or the menu bar change. An empty list is dropped: macOS reports none for
    /// a moment while displays reconfigure.
    MonitorsChanged(Vec<MonitorInfo>),
```

and add to `EventKind`:

```rust
    /// Monitors were connected, disconnected, or changed shape.
    MonitorsChanged,
```

`crates/core/src/platform.rs`: replace `fn screen` with

```rust
    /// Every connected monitor, for
    /// [`Input::MonitorsChanged`](crate::Input::MonitorsChanged).
    ///
    /// # Errors
    ///
    /// A [`PlatformError`] when the displays cannot be read.
    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError>;
```

Its test fake returns `Ok(vec![MonitorInfo::primary(Rect::new(0, 0, 800, 600))])`, and the test builds the world with `World::new(Config::default(), MonitorInfo::primary(Rect::new(0, 0, 800, 600)))`.

- [ ] **Step 4: `world/mod.rs`**

Replace `Monitor` and the `monitor` field:

```rust
/// A connected monitor and the workspace it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// What the platform reported.
    pub info: MonitorInfo,
    /// The workspace shown on it.
    pub visible: WorkspaceId,
}
```

```rust
    /// The connected monitors, in platform order. Never empty.
    monitors: Vec<Monitor>,
    /// The monitor that has the focus.
    focused: MonitorId,
    /// What each monitor that is gone was showing.
    last_visible: BTreeMap<MonitorId, WorkspaceId>,
```

`World::new(config: Config, primary: MonitorInfo)`: `Workspace::new(first, FIRST_WORKSPACE.to_owned(), layout, primary.id.clone())`, `focused: primary.id.clone()`, `monitors: vec![Monitor { info: primary, visible: first }]`, `last_visible: BTreeMap::new()`. Docs: "Builds a world with one monitor showing one empty workspace named [`FIRST_WORKSPACE`]. Send [`Input::MonitorsChanged`] for the full list."

Add `mod monitors;` and these helpers to `impl World` in `mod.rs`:

```rust
    fn infos(&self) -> Vec<MonitorInfo> {
        self.monitors.iter().map(|m| m.info.clone()).collect()
    }

    /// The index of the focused monitor.
    fn focused_index(&self) -> usize {
        self.monitors
            .iter()
            .position(|m| m.info.id == self.focused)
            .unwrap_or(0)
    }

    /// The workspace shown on the focused monitor.
    fn current(&self) -> WorkspaceId {
        self.monitors
            .get(self.focused_index())
            .map_or(WorkspaceId(1), |m| m.visible)
    }

    fn is_shown(&self, workspace: WorkspaceId) -> bool {
        self.monitors.iter().any(|m| m.visible == workspace)
    }

    /// The index of the monitor a workspace is laid out and parked on: its home when
    /// connected, else the primary one.
    fn host(&self, workspace: WorkspaceId) -> usize {
        let home = self.workspace(workspace).map(|ws| &ws.home);
        self.monitors
            .iter()
            .position(|m| Some(&m.info.id) == home)
            .unwrap_or_else(|| crate::monitor::primary(&self.infos()))
    }

    /// The usable area a workspace is laid out in.
    fn area_of(&self, workspace: WorkspaceId) -> Rect {
        self.monitors
            .get(self.host(workspace))
            .map_or(Rect::new(0, 0, 0, 0), |m| m.info.usable)
    }

    /// Whether a frame sits where some monitor parks a window of its size.
    fn is_park_position(&self, frame: Rect) -> bool {
        let infos = self.infos();
        let size = Size::new(frame.w, frame.h);
        (0..infos.len()).any(|index| {
            let parked = crate::monitor::park_frame(&infos, index, size);
            (parked.x, parked.y) == (frame.x, frame.y)
        })
    }
```

`show`:

```rust
    /// Makes a workspace visible on its host monitor and focuses that monitor.
    fn show(&mut self, id: WorkspaceId, out: &mut Out) {
        if self.current() == id {
            return;
        }
        let Some(workspace) = self.workspace(id) else {
            return;
        };
        let name = workspace.name.clone();
        let host = self.host(id);
        self.previous = Some(self.current());
        if let Some(monitor) = self.monitors.get_mut(host) {
            monitor.visible = id;
            self.focused = monitor.info.id.clone();
        }
        if self.echo == Echo::Emptied {
            self.echo = Echo::Nothing;
        }
        out.publish(EventKind::WorkspaceChanged { workspace: id, name });
    }
```

Other edits in `mod.rs`:
- `apply`: in both matches replace `Input::ScreenChanged(_)` / `(screen)` with `Input::MonitorsChanged(_)` / `Input::MonitorsChanged(list) => self.monitors_changed(list, &mut out)`.
- `ensure_workspace`: `Workspace::new(id, name.to_owned(), layout, self.focused.clone())`.
- `attach`: `let screen = self.area_of(window.workspace);` (read `window.workspace` into a local before the mutable borrow).
- `focus_moved`: `if workspace != self.current() { return; }`.

`crates/core/src/world/workspace.rs`: add `pub(super) home: MonitorId` (doc: "The monitor this workspace belongs to.") and a fourth parameter `home: MonitorId` to `Workspace::new`.

- [ ] **Step 5: `world/monitors.rs`, single-monitor part**

```rust
//! Monitors connecting, disconnecting, and changing shape, and the commands that
//! move between them.

use std::collections::BTreeSet;

use super::workspace::Workspace;
use super::{Monitor, Out, World};
use crate::event::EventKind;
use crate::ids::WorkspaceId;
use crate::monitor::{MonitorId, MonitorInfo};

impl World {
    pub(super) fn monitors_changed(&mut self, list: Vec<MonitorInfo>, out: &mut Out) {
        if list.is_empty() || list == self.infos() {
            return;
        }
        let mut wanted = Vec::new();
        for info in &list {
            let kept = self.monitors.iter().find(|m| m.info.id == info.id);
            wanted.push(
                kept.map(|m| m.visible)
                    .or_else(|| self.last_visible.remove(&info.id)),
            );
        }
        for monitor in &self.monitors {
            if !list.iter().any(|info| info.id == monitor.info.id) {
                self.last_visible
                    .insert(monitor.info.id.clone(), monitor.visible);
            }
        }
        let placeholder = self.current();
        self.monitors = list
            .into_iter()
            .map(|info| Monitor { info, visible: placeholder })
            .collect();
        if !self.monitors.iter().any(|m| m.info.id == self.focused) {
            let primary = crate::monitor::primary(&self.infos());
            if let Some(monitor) = self.monitors.get(primary) {
                self.focused = monitor.info.id.clone();
            }
        }
        self.assign_visible(&wanted, out);
        out.publish(EventKind::MonitorsChanged);
    }

    /// Gives every monitor a workspace to show: the wanted one when it exists, is
    /// hosted there, and no earlier monitor took it; else a fallback.
    pub(super) fn assign_visible(&mut self, wanted: &[Option<WorkspaceId>], out: &mut Out) {
        let mut taken = BTreeSet::new();
        for index in 0..self.monitors.len() {
            let want = wanted.get(index).copied().flatten().filter(|id| {
                self.workspaces.contains_key(id) && self.host(*id) == index && !taken.contains(id)
            });
            let visible = match want {
                Some(id) => id,
                None => self.fallback_for(index, &taken, out),
            };
            taken.insert(visible);
            if let Some(monitor) = self.monitors.get_mut(index) {
                monitor.visible = visible;
            }
        }
    }

    /// A workspace for a monitor that has none to show: the previous workspace when it
    /// is hosted there, else the oldest hosted there, else a new empty one named with
    /// the lowest unused number.
    pub(super) fn fallback_for(
        &mut self,
        index: usize,
        taken: &BTreeSet<WorkspaceId>,
        out: &mut Out,
    ) -> WorkspaceId {
        let fits = |world: &Self, id: WorkspaceId| world.host(id) == index && !taken.contains(&id);
        if let Some(previous) = self.previous.filter(|id| fits(self, *id)) {
            return previous;
        }
        let ids: Vec<WorkspaceId> = self.workspaces.keys().copied().collect();
        for id in ids {
            if fits(self, id) {
                return id;
            }
        }
        let home = self
            .monitors
            .get(index)
            .map_or_else(|| self.focused.clone(), |m| m.info.id.clone());
        self.new_numbered_workspace(home, out)
    }

    fn new_numbered_workspace(&mut self, home: MonitorId, out: &mut Out) -> WorkspaceId {
        let mut number = 1u32;
        while self
            .workspaces
            .values()
            .any(|ws| ws.name == number.to_string())
        {
            number = number.saturating_add(1);
        }
        let id = WorkspaceId(self.next_workspace);
        self.next_workspace = self.next_workspace.saturating_add(1);
        let layout = self.config.settings.default_layout;
        self.workspaces
            .insert(id, Workspace::new(id, number.to_string(), layout, home));
        out.touch();
        id
    }
}
```

Note the bug this order avoids: `fallback_for` calls `self.host`, which reads `self.monitors`, so the new list is installed before `assign_visible` runs.

- [ ] **Step 6: Replace every `self.monitor.*` read**

| File:line (before) | Before | After |
| --- | --- | --- |
| `apply.rs:30` | `window.workspace != self.monitor.visible` | `!self.is_shown(window.workspace)` |
| `apply.rs:37` | `(frame.x, frame.y) != self.park_corner()` | `!self.is_park_position(frame)` |
| `apply.rs:40` | `self.monitor.screen` | `self.infos().get(crate::monitor::containing(&self.infos(), frame)).map_or(frame, \|m\| m.usable)` — hoist `let infos = self.infos();` |
| `apply.rs:96` | `None => self.monitor.visible` | `None => self.current()` (Task 5 changes this) |
| `apply.rs:185` | `workspace == self.monitor.visible` | `workspace == self.current()` |
| `apply.rs:214` | `workspace != self.monitor.visible` | `workspace != self.current()` |
| `apply.rs:232` | `self.monitor.visible == workspace` | `self.current() == workspace` |
| `apply.rs:274` | `window.workspace == self.monitor.visible` | `self.is_shown(window.workspace)` |
| `apply.rs:317-326` | `corner`, `visible`, `zoomed` of visible | `let parked = self.is_park_position(frame);` `let shown = self.windows.get(&id).is_some_and(\|w\| self.is_shown(w.workspace));` `let zoomed = self.windows.get(&id).and_then(\|w\| self.workspace(w.workspace)).and_then(\|ws\| ws.zoomed);` then `on_screen = state == Tiled && shown && zoomed != Some(id) && !parked` |
| `apply.rs:361-373` | `corner`, `visible` | `let parked = self.is_park_position(frame);` `let shown = …is_shown…;` `floating = state == Floating && shown;` `if floating && !parked` |
| `apply.rs:379-384` | `screen_changed` | delete |
| `park.rs:14-20` | `park_corner` | delete |
| `park.rs:36` | `self.monitor.screen` | `self.area_of(workspace.id)` |
| `park.rs:48-66` | `desired_frames` | see below |
| `park.rs:73` | `self.monitor.visible` | `self.current()` |
| `park.rs:117` | `workspace.id != self.monitor.visible` | `!self.is_shown(workspace.id)` |
| `command.rs:64` | `id != self.monitor.visible` | `id != self.current()` |
| `command.rs:121,141,178,190,223,239,269,298` | `self.monitor.visible` | `self.current()` (bind to a local where a mutable borrow follows) |
| `command.rs:125,236,297` | `self.monitor.screen` | `self.area_of(self.current())` |
| `command.rs:166` | `self.monitor.visible != workspace` | `self.current() != workspace` |
| `query.rs:108` | `workspace.id == self.monitor.visible` | `self.is_shown(workspace.id)` |
| `query.rs:119,225,246` | `self.monitor.visible` | `self.current()` |
| `query.rs:139-140` | visible and park corner | `self.is_shown(window.workspace) && !self.is_park_position(frame)` |
| `query.rs:144-148` | `monitor()` | see below |
| `restore.rs:53` | `self.monitor.visible` | `self.current()` |
| `restore.rs:94,138` | `self.monitor.screen` | Task 7 rewrites `restore`; until then `self.area_of(self.current())` |
| `restore.rs:113` | `self.monitor.visible = …` | `let shown = …; if let Some(m) = self.monitors.get_mut(0) { m.visible = shown; }` (Task 7 rewrites) |

`park.rs` `desired_frames`:

```rust
    fn desired_frames(&self) -> Vec<(WindowId, Rect)> {
        let infos = self.infos();
        let mut shown = Vec::new();
        let mut parked = Vec::new();
        for workspace in self.workspaces.values() {
            let frames = self.on_screen_frames(workspace);
            if self.is_shown(workspace.id) {
                shown.extend(frames);
            } else {
                let host = self.host(workspace.id);
                parked.extend(frames.into_iter().map(|(id, frame)| {
                    let size = Size::new(frame.w, frame.h);
                    (id, crate::monitor::park_frame(&infos, host, size))
                }));
            }
        }
        shown.extend(parked);
        shown
    }
```

`query.rs`: replace `monitor()` with

```rust
    /// The connected monitors, in platform order, with the workspace each shows.
    #[must_use]
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    /// The monitor that has the focus.
    ///
    /// # Panics
    ///
    /// Never: a world always has a monitor.
    #[must_use]
    pub fn focused_monitor(&self) -> &Monitor {
        &self.monitors[self.focused_index()]
    }
```

(If `indexing_slicing` is denied, store nothing new: return `self.monitors.get(self.focused_index()).or(self.monitors.first()).expect(...)` with an `#[expect(clippy::expect_used, reason = "the monitor list is never empty")]`.) Add `pub monitor: MonitorId` to core `WorkspaceView` ("The monitor the workspace is on now.") filled with `self.monitors.get(self.host(workspace.id)).map_or_else(|| self.focused.clone(), |m| m.info.id.clone())`.

`invariants.rs`: `check_workspace` uses `world.area_of(workspace.id)`; `check` replaces the visible test with the block below and computes `expected` for hidden workspaces with `crate::monitor::park_frame(&world.infos(), world.host(workspace.id), Size::new(frame.w, frame.h))`, `hidden = !world.is_shown(workspace.id)`.

```rust
    if world.monitors.is_empty() {
        return Err("no monitor".to_owned());
    }
    if !world.monitors.iter().any(|m| m.info.id == world.focused) {
        return Err("the focused monitor is not connected".to_owned());
    }
    let mut shown = std::collections::BTreeSet::new();
    for (index, monitor) in world.monitors.iter().enumerate() {
        if !world.workspaces.contains_key(&monitor.visible) {
            return Err(format!("{} shows an unknown workspace", monitor.info.id));
        }
        if world.host(monitor.visible) != index {
            return Err(format!("{} shows a workspace hosted elsewhere", monitor.info.id));
        }
        if !shown.insert(monitor.visible) {
            return Err(format!("{} is shown twice", monitor.visible));
        }
    }
```

- [ ] **Step 7: Run everything**

Run: `cargo test -p micwm-core`
Expected: every test that passed on `main` passes. `screen_change_moves_parked_windows_to_the_new_corner` and `screen_change_lays_out_again` pass through `MonitorsChanged`; in the latter, the second identical `MonitorsChanged` still yields `vec![]`.

- [ ] **Step 8: Commit**

```bash
git add crates/core
git commit -m "Hold a list of monitors in the world"
```

---

### Task 4: Connecting and disconnecting

**Files:**
- Create: `crates/core/src/world/tests/monitors.rs` (add `mod monitors;` to `tests/mod.rs`)
- Modify: `crates/core/src/world/tests/invariants.rs`

- [ ] **Step 1: Write the failing tests**

```rust
use super::*;

const A: Rect = Rect::new(0, 0, 1000, 600);
const B: Rect = Rect::new(1000, 0, 800, 600);

fn mon(id: &str, frame: Rect, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary,
    }
}

fn a() -> MonitorInfo {
    mon("a", A, true)
}

fn b() -> MonitorInfo {
    mon("b", B, false)
}

/// Monitor A with tiled windows 1 and 2 on workspace 1, monitor B to its right.
pub(super) fn two() -> World {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    world
}

fn shown_on(world: &World, monitor: &str) -> String {
    let monitor = world
        .monitors()
        .iter()
        .find(|m| m.info.id.0 == monitor)
        .unwrap();
    world.workspace_by_id(monitor.visible).unwrap().name
}

fn appear_at(id: u32, frame: Rect) -> Input {
    Input::WindowAppeared(WindowInfo {
        frame,
        ..info(id, &format!("com.example.app{id}"), WindowKind::Tiled)
    })
}

#[test]
fn a_second_monitor_gets_the_lowest_unused_number() {
    let world = two();
    assert_eq!(shown_on(&world, "a"), "1");
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(world.focused_monitor().info.id.0, "a");
}

#[test]
fn an_empty_monitor_list_is_dropped() {
    let mut world = two();
    assert_eq!(world.apply(monitors_changed(vec![])).unwrap(), vec![]);
    assert_eq!(world.monitors().len(), 2);
}

#[test]
fn disconnecting_parks_its_workspace_on_the_primary_monitor() {
    let mut world = two();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    let effects = world.apply(monitors_changed(vec![a()])).unwrap();
    // Window 3 filled B; alone, A parks in its bottom-right corner.
    assert_eq!(set_frames(&effects), vec![(3, Rect::new(999, 599, 800, 600))]);
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn reconnecting_brings_its_workspace_back() {
    let mut world = two();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    let before = world.workspaces();
    world.apply(monitors_changed(vec![a()])).unwrap();
    let effects = world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(set_frames(&effects), vec![(3, B)]);
    assert_eq!(world.workspaces(), before);
}

#[test]
fn losing_the_focused_monitor_moves_the_focus_to_the_primary_one() {
    let mut world = two();
    run(&mut world, "workspace 2");
    assert_eq!(world.focused_monitor().info.id.0, "b");
    world.apply(monitors_changed(vec![a()])).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn a_guest_workspace_can_be_shown_on_the_primary_monitor_and_goes_home_later() {
    let mut world = two();
    world.apply(monitors_changed(vec![a()])).unwrap();
    run(&mut world, "workspace 2");
    assert_eq!(shown_on(&world, "a"), "2");
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(shown_on(&world, "b"), "2");
    assert_eq!(shown_on(&world, "a"), "1");
}

#[test]
fn hidden_workspaces_park_on_their_own_monitor() {
    let mut world = two();
    // With B on its right, A parks bottom-left: x = 0 + 1 - width.
    let effects = run(&mut world, "workspace 3");
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(-499, 599, 500, 600)),
            (2, Rect::new(-499, 599, 500, 600)),
        ]
    );
}

#[test]
fn a_switch_on_one_monitor_writes_nothing_on_the_other() {
    let mut world = two();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    run(&mut world, "workspace 1");
    let effects = run(&mut world, "workspace 3");
    assert!(set_frames(&effects).iter().all(|(id, _)| *id != 3));
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p micwm-core world::tests::monitors`
Expected: `disconnecting…`, `reconnecting…`, `a_switch…` fail (window 3 opens on workspace 1 until Task 5); the rest pass on Task 3's code. If `a_guest_workspace…` fails, the fault is in `assign_visible`: a kept monitor's `visible` whose host moved away must fall back.

- [ ] **Step 3: Extend the property tests** (`invariants.rs`)

Replace the `screen` strategy in `input()` with a monitor list strategy, and keep its weight at 1:

```rust
fn monitor_list() -> impl Strategy<Value = Vec<MonitorInfo>> {
    let ids = prop::sample::subsequence(vec!["a", "b", "c"], 0..=3);
    (ids, 0usize..3, 600i32..2000, 400i32..1200).prop_map(|(ids, primary, w, h)| {
        let count = ids.len().max(1);
        ids.into_iter()
            .enumerate()
            .map(|(index, id)| {
                let frame = Rect::new(i32::try_from(index).unwrap() * w, 0, w, h);
                MonitorInfo {
                    id: MonitorId(id.to_owned()),
                    name: id.to_owned(),
                    frame,
                    usable: Rect::new(frame.x, 25, w, h - 25),
                    primary: index == primary % count,
                }
            })
            .collect()
    })
}
```

`1 => monitor_list().prop_map(Input::MonitorsChanged),` (an empty list is generated on purpose).

Add:

```rust
proptest! {
    #[test]
    fn unplug_and_replug_changes_nothing(inputs in prop::collection::vec(input(), 0..40)) {
        let mut world = world();
        for input in inputs {
            let _ = world.apply(input);
        }
        let before = (world.windows(), world.workspaces(), world.monitors().to_vec());
        let all = world.infos();
        let primary = crate::monitor::primary(&all);
        world.apply(Input::MonitorsChanged(vec![all[primary].clone()])).unwrap();
        check(&world).map_err(TestCaseError::fail)?;
        world.apply(Input::MonitorsChanged(all)).unwrap();
        check(&world).map_err(TestCaseError::fail)?;
        let after = (world.windows(), world.workspaces(), world.monitors().to_vec());
        prop_assert_eq!(before.1, after.1);
        prop_assert_eq!(before.2, after.2);
        prop_assert_eq!(before.0.len(), after.0.len());
    }
}
```

- [ ] **Step 4: Run**

Run: `cargo test -p micwm-core world::tests::invariants`
Expected: PASS. A failure prints a minimal input sequence; fix `monitors_changed`/`assign_visible`, never the test. Known trap: `unplug_and_replug` needs `last_visible` to hold what each gone monitor showed; when the focused monitor is the one unplugged, the focus does not return on replug, which the assertion on `monitors()` (it carries `visible`, not focus) allows.

- [ ] **Step 5: Commit**

```bash
git add crates/core
git commit -m "Test monitors connecting and disconnecting"
```

---

### Task 5: Windows join and follow their monitor

**Files:**
- Modify: `crates/core/src/world/apply.rs`
- Test: `crates/core/src/world/tests/monitors.rs`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_new_window_joins_the_workspace_of_the_monitor_it_opens_on() {
    let mut world = two();
    let effects = world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    assert_eq!(set_frames(&effects), vec![(3, B)]);
    assert_eq!(tiled(&world, 2), vec![3]);
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn a_rule_still_decides_the_workspace() {
    let mut config = config();
    config.rules.push(crate::config::Rule {
        app: "com.example.app3".to_owned(),
        float: None,
        workspace: Some("1".to_owned()),
    });
    let mut world = World::new(config, a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    assert_eq!(tiled(&world, 1), vec![3]);
}

#[test]
fn a_window_dragged_to_another_monitor_joins_its_workspace() {
    let mut world = two();
    let effects = world
        .apply(Input::FrameObserved { id: id(2), frame: Rect::new(1200, 50, 500, 600) })
        .unwrap();
    assert_eq!(tiled(&world, 1), vec![1]);
    assert_eq!(tiled(&world, 2), vec![2]);
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
}

#[test]
fn a_report_from_the_parking_place_moves_no_window() {
    let mut world = two();
    run(&mut world, "workspace 3");
    let parked = Rect::new(-499, 599, 500, 600);
    assert_eq!(
        world.apply(Input::FrameObserved { id: id(1), frame: parked }).unwrap(),
        vec![]
    );
    assert_eq!(tiled(&world, 1), vec![1, 2]);
}

#[test]
fn focusing_a_window_on_the_other_monitor_focuses_that_monitor() {
    let mut world = two();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    world.apply(Input::WindowFocused(id(1))).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "a");
    let effects = world.apply(Input::WindowFocused(id(3))).unwrap();
    assert_eq!(world.focused_monitor().info.id.0, "b");
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(shown_on(&world, "a"), "1");
}
```

- [ ] **Step 2: Run to see them fail**

Run: `cargo test -p micwm-core world::tests::monitors`
Expected: the first and third fail (window 3 lands on workspace 1; window 2 stays).

- [ ] **Step 3: Implement**

`classify`, the `None` arm:

```rust
            None => {
                let infos = self.infos();
                let index = crate::monitor::containing(&infos, info.frame);
                self.monitors.get(index).map_or_else(|| self.current(), |m| m.visible)
            }
```

A window found at a parking place (left by a crash) has one point on the monitor that parked it, so `containing` falls through to the overlap rule and picks that monitor.

`frame_observed` gains a third step:

```rust
    pub(super) fn frame_observed(&mut self, id: WindowId, frame: Rect, out: &mut Out) {
        self.learn_minimum(id, frame, out);
        self.record_frame(id, frame, out);
        self.follow_drag(id, frame, out);
    }

    /// A window on screen whose center the user moved onto another monitor joins the
    /// workspace shown there. Reports from a parking place are late ones and move
    /// nothing; hidden windows are never re-assigned from their frame.
    fn follow_drag(&mut self, id: WindowId, frame: Rect, out: &mut Out) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let from = window.workspace;
        if !window.state().is_arranged()
            || !self.is_shown(from)
            || self.is_park_position(frame)
            || window.requested == Some(frame)
        {
            return;
        }
        let infos = self.infos();
        let index = crate::monitor::containing(&infos, frame);
        let Some(to) = self.monitors.get(index).map(|m| m.visible) else {
            return;
        };
        if index == self.host(from) || to == from {
            return;
        }
        self.send_window(id, from, to);
        out.touch();
        self.focus_moved(to, Request::Native, out);
    }
```

`send_window` is extracted from `move_to_workspace` in `command.rs` and used by both:

```rust
    /// Moves a window between workspaces and focuses it on the new one.
    pub(super) fn send_window(&mut self, id: WindowId, from: WorkspaceId, to: WorkspaceId) {
        if let Some(workspace) = self.workspaces.get_mut(&from) {
            workspace.detach(id);
        }
        if let Some(window) = self.windows.get_mut(&id) {
            window.workspace = to;
        }
        self.attach(id);
        if let Some(workspace) = self.workspaces.get_mut(&to) {
            workspace.set_focus(Some(id));
        }
    }
```

`window.requested == Some(frame)` guards against our own writes: `record_frame` sets `requested` to the observed frame only for floating windows, so for a floating window dragged across, compare against the value read before `record_frame`: read `let asked = self.windows.get(&id).and_then(|w| w.requested);` at the top of `frame_observed` and pass it to `follow_drag` in place of `window.requested`.

- [ ] **Step 4: Run**

Run: `cargo test -p micwm-core`
Expected: all pass, Task 4's three pending tests included.

- [ ] **Step 5: Commit**

```bash
git add crates/core
git commit -m "Put windows on the workspace of their monitor"
```

---

### Task 6: Monitor commands and focus across monitors

**Files:**
- Modify: `crates/core/src/command.rs`, `crates/core/src/command/tests.rs`, `crates/core/src/world/command.rs`, `crates/core/src/world/monitors.rs`, `crates/core/src/lib.rs` (re-export `MonitorTarget`, grammar docs)
- Test: `crates/core/src/world/tests/monitors.rs`

- [ ] **Step 1: Write the failing parser tests** (`command/tests.rs`)

```rust
#[test]
fn monitor_commands_parse_and_print() {
    for text in [
        "focus-monitor left",
        "focus-monitor next",
        "move-to-monitor prev",
        "move-to-monitor down",
        "move-workspace-to-monitor right",
    ] {
        assert_eq!(text.parse::<Command>().unwrap().to_string(), text);
    }
    assert_eq!(
        "focus-monitor".parse::<Command>(),
        Err(ParseError::MissingArgument {
            command: "focus-monitor",
            argument: "a direction, `next`, or `prev`",
        })
    );
    assert_eq!(
        "focus-monitor sideways".parse::<Command>(),
        Err(ParseError::InvalidMonitorTarget("sideways".to_owned()))
    );
}
```

Add the three commands to the `command()` proptest strategy in the same file so `display_round_trips` covers them.

- [ ] **Step 2: Run** `cargo test -p micwm-core command::` — Expected: compile error.

- [ ] **Step 3: Implement parsing** (`command.rs`)

```rust
/// Which monitor a monitor command means, from the focused one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonitorTarget {
    /// The monitor on that side.
    Direction(Direction),
    /// The next monitor from left to right, then top to bottom, wrapping.
    Next,
    /// The previous one in that order, wrapping.
    Prev,
}

impl fmt::Display for MonitorTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direction(direction) => write!(f, "{direction}"),
            Self::Next => f.write_str("next"),
            Self::Prev => f.write_str("prev"),
        }
    }
}

impl FromStr for MonitorTarget {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Ok(direction) = s.parse() {
            return Ok(Self::Direction(direction));
        }
        match s {
            "next" => Ok(Self::Next),
            "prev" => Ok(Self::Prev),
            other => Err(ParseError::InvalidMonitorTarget(other.to_owned())),
        }
    }
}
```

`Command` variants, after `MoveToWorkspaceFollow`:

```rust
    /// `focus-monitor <direction>|next|prev`: focus a monitor and its focused window.
    FocusMonitor(MonitorTarget),
    /// `move-to-monitor <direction>|next|prev`: send the focused window to the
    /// workspace shown on a monitor; the focus follows it.
    MoveToMonitor(MonitorTarget),
    /// `move-workspace-to-monitor <direction>|next|prev`: move the focused workspace
    /// to a monitor, show it there, and make that monitor its home.
    MoveWorkspaceToMonitor(MonitorTarget),
```

`Display`: `write!(f, "focus-monitor {target}")` and likewise. `Arguments`:

```rust
    fn monitor(&mut self) -> Result<MonitorTarget, ParseError> {
        self.next("a direction, `next`, or `prev`")?.parse()
    }
```

`parse`: `"focus-monitor" => Command::FocusMonitor(arguments.monitor()?)`, and the other two. `NAMES` becomes `[&str; 17]` with the three names after `"move-to-workspace"`. `crates/core/src/error.rs`: add to `ParseError`

```rust
    /// Not a direction, `next`, or `prev`.
    #[error("`{0}` is not a direction, `next`, or `prev`")]
    InvalidMonitorTarget(String),
```

Shell completions, the `shortcuts` overlay labels, and `crates/config` tests that list every command: `rg -n "move-to-workspace" crates site README.md` names each place; add the three commands wherever the list is exhaustive.

- [ ] **Step 4: Write the failing world tests** (`tests/monitors.rs`)

```rust
fn c() -> MonitorInfo {
    mon("c", Rect::new(1800, 0, 800, 600), false)
}

#[test]
fn focus_monitor_focuses_the_window_there() {
    let mut world = two();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    world.apply(Input::WindowFocused(id(1))).unwrap();
    let effects = run(&mut world, "focus-monitor right");
    assert_eq!(focus_effect(&effects), Some(3));
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
}

#[test]
fn focus_monitor_reaches_an_empty_monitor() {
    let mut world = two();
    let effects = run(&mut world, "focus-monitor next");
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    world.apply(appear(4, WindowKind::Tiled)).unwrap();
}

#[test]
fn monitor_commands_do_nothing_without_a_monitor_there() {
    let mut world = two();
    for text in ["focus-monitor left", "move-to-monitor up", "move-workspace-to-monitor down"] {
        assert_eq!(run(&mut world, text), vec![]);
    }
    let mut alone = world_with(2);
    for text in ["focus-monitor next", "move-to-monitor next", "move-workspace-to-monitor prev"] {
        assert_eq!(run(&mut alone, text), vec![]);
    }
}

#[test]
fn next_and_prev_wrap() {
    let mut world = two();
    world.apply(monitors_changed(vec![a(), b(), c()])).unwrap();
    for expected in ["b", "c", "a", "c"] {
        let text = if expected == "c" && world.focused_monitor().info.id.0 == "a" {
            "focus-monitor prev"
        } else {
            "focus-monitor next"
        };
        run(&mut world, text);
        assert_eq!(world.focused_monitor().info.id.0, expected);
    }
}

#[test]
fn move_to_monitor_takes_the_focus_along() {
    let mut world = two();
    let effects = run(&mut world, "move-to-monitor right");
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(world.focused_monitor().info.id.0, "b");
}

#[test]
fn move_to_monitor_needs_a_focused_window() {
    let mut world = World::new(config(), a());
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(fail(&mut world, "move-to-monitor right"), Error::NoFocusedWindow);
}

#[test]
fn move_workspace_to_monitor_changes_its_home() {
    let mut world = two();
    let effects = run(&mut world, "move-workspace-to-monitor right");
    // 500x600 halves of A become 400x600 halves of B.
    assert_eq!(
        set_frames(&effects),
        vec![(1, Rect::new(1000, 0, 400, 600)), (2, Rect::new(1400, 0, 400, 600))]
    );
    assert_eq!(shown_on(&world, "b"), "1");
    // B's old workspace 2 is hidden on B; A got a new empty workspace.
    assert_eq!(shown_on(&world, "a"), "3");
    assert_eq!(world.focused_monitor().info.id.0, "b");
    // The home moved: after an unplug and replug it returns to B.
    world.apply(monitors_changed(vec![a()])).unwrap();
    world.apply(monitors_changed(vec![a(), b()])).unwrap();
    assert_eq!(shown_on(&world, "b"), "1");
}

#[test]
fn focus_in_a_direction_crosses_to_the_next_monitor() {
    let mut world = two();
    world.apply(appear_at(3, Rect::new(1100, 100, 400, 300))).unwrap();
    world.apply(Input::WindowFocused(id(2))).unwrap();
    let effects = run(&mut world, "focus right");
    assert_eq!(focus_effect(&effects), Some(3));
    let effects = run(&mut world, "focus left");
    assert_eq!(focus_effect(&effects), Some(2));
}

#[test]
fn focus_in_a_direction_reaches_an_empty_monitor() {
    let mut world = two();
    run(&mut world, "focus right");
    assert_eq!(world.focused_monitor().info.id.0, "b");
}

#[test]
fn workspace_names_a_workspace_on_any_monitor() {
    let mut world = two();
    let effects = run(&mut world, "workspace 2");
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(world.focused_monitor().info.id.0, "b");
    run(&mut world, "workspace back");
    assert_eq!(world.focused_monitor().info.id.0, "a");
    run(&mut world, "workspace 9");
    assert_eq!(shown_on(&world, "a"), "9");
}

#[test]
fn move_to_workspace_shown_elsewhere_puts_the_window_on_screen_there() {
    let mut world = two();
    let effects = run(&mut world, "move-to-workspace 2");
    assert_eq!(set_frames(&effects), vec![(1, A), (2, B)]);
    assert_eq!(world.focused_monitor().info.id.0, "a");
    assert_eq!(focus_effect(&effects), Some(1));
}
```

Add the three commands with `left|right|next|prev` to `command_text()` in `invariants.rs`.

- [ ] **Step 5: Run** `cargo test -p micwm-core world::tests::monitors` — Expected: the new tests fail (commands not run).

- [ ] **Step 6: Implement** in `world/monitors.rs`

```rust
    /// The index of the monitor a target means, `None` when there is none.
    fn monitor_toward(&self, target: MonitorTarget) -> Option<usize> {
        let infos = self.infos();
        let from = self.focused_index();
        let found = match target {
            MonitorTarget::Direction(direction) => crate::monitor::neighbor(&infos, from, direction),
            MonitorTarget::Next | MonitorTarget::Prev => {
                let order = crate::monitor::ordered(&infos);
                let at = order.iter().position(|index| *index == from)?;
                let step = match target {
                    MonitorTarget::Next => 1,
                    MonitorTarget::Prev => order.len().saturating_sub(1),
                    MonitorTarget::Direction(_) => 0,
                };
                order.get((at + step) % order.len()).copied()
            }
        };
        found.filter(|index| *index != from)
    }

    pub(super) fn focus_monitor(&mut self, target: MonitorTarget, out: &mut Out) {
        let Some(visible) = self.visible_toward(target) else {
            return;
        };
        self.switch_to(visible, out);
    }

    fn visible_toward(&self, target: MonitorTarget) -> Option<WorkspaceId> {
        let index = self.monitor_toward(target)?;
        self.monitors.get(index).map(|m| m.visible)
    }

    pub(super) fn move_to_monitor(
        &mut self,
        target: MonitorTarget,
        out: &mut Out,
    ) -> Result<(), Error> {
        let id = self.focused_window().ok_or(Error::NoFocusedWindow)?;
        let Some(to) = self.visible_toward(target) else {
            return Ok(());
        };
        let from = self.current();
        self.assume_native_focus();
        self.send_window(id, from, to);
        out.touch();
        self.show(to, out);
        self.focus_moved(to, Request::Ours, out);
        Ok(())
    }

    pub(super) fn move_workspace_to_monitor(&mut self, target: MonitorTarget, out: &mut Out) {
        let Some(to) = self.monitor_toward(target) else {
            return;
        };
        let from = self.focused_index();
        let moved = self.current();
        let Some(home) = self.monitors.get(to).map(|m| m.info.id.clone()) else {
            return;
        };
        self.assume_native_focus();
        if let Some(workspace) = self.workspaces.get_mut(&moved) {
            workspace.home = home.clone();
        }
        if let Some(monitor) = self.monitors.get_mut(to) {
            monitor.visible = moved;
        }
        let taken = self.monitors.iter().map(|m| m.visible).collect();
        let fallback = self.fallback_for(from, &taken, out);
        if let Some(monitor) = self.monitors.get_mut(from) {
            monitor.visible = fallback;
        }
        self.focused = home;
        out.touch();
        self.focus_moved(moved, Request::Ours, out);
    }
```

`taken` is collected while `from` still shows `moved`; `fallback_for` rejects it anyway because its host is now `to`.

`world/command.rs`:
- `run`: three arms calling the functions above (`FocusMonitor` and `MoveWorkspaceToMonitor` return `Ok(())`).
- `switch_to` becomes `pub(super)`.
- `move_to_workspace` uses `send_window`; in the `Follow::Stay` arm the existing `self.focus_moved(from, Request::Ours, out)` stays.
- `neighbor` returns a new enum so a direction can end on a monitor:

```rust
/// What `focus <direction>` found.
enum Reach {
    Window(WindowId),
    /// An empty workspace on the next monitor.
    Workspace(WorkspaceId),
    Nothing,
}
```

```rust
    fn neighbor(&self, direction: Direction) -> Result<Reach, Error> {
        let here = self.current();
        let focused = self.focused_window();
        let frames = self.tree_frames_of(here);
        let own = focused.and_then(|id| {
            let window = self.windows.get(&id)?;
            let floats = self.workspace(here)?.floating.contains(&id);
            Some(if floats { window.floating_frame } else { window.info.frame })
        });
        let origin = focused.and_then(|id| frames.get(&id).copied()).or(own);
        if let (Some(origin), Some(focused)) = (origin, focused)
            && let Some(found) = nearest(origin, direction, &frames, focused)
        {
            return Ok(Reach::Window(found));
        }
        let Some(there) = self.visible_toward(MonitorTarget::Direction(direction)) else {
            return focused.map(|_| Reach::Nothing).ok_or(Error::NoFocusedWindow);
        };
        let frames = self.tree_frames_of(there);
        let across = origin.and_then(|origin| {
            // Any window of the workspace counts as a candidate: skip none.
            nearest(origin, direction, &frames, WindowId(u32::MAX))
        });
        let window = across.or_else(|| self.workspace(there).and_then(|ws| ws.focused));
        Ok(window.map_or(Reach::Workspace(there), Reach::Window))
    }

    fn tree_frames_of(&self, workspace: WorkspaceId) -> BTreeMap<WindowId, Rect> {
        let minimums = self.minimums();
        self.workspace(workspace).map_or_else(BTreeMap::new, |ws| {
            ws.tree_frames(self.area_of(workspace), self.gaps(), &minimums)
        })
    }
```

`focus` matches on it: `Reach::Window(id) => self.focus_window(id, out)`, `Reach::Workspace(id) => self.switch_to(id, out)`, `Reach::Nothing => {}`; `Next`/`Prev`/`Target` keep their `Option<WindowId>` path. The existing behaviour "`focus <direction>` on an empty workspace with one monitor fails with `NoFocusedWindow`" is kept by the `ok_or` above; with a monitor on that side it now succeeds. Check `u32::MAX` is not a reachable `WindowId` in tests; if `nearest`'s `skip` is awkward, give it `Option<WindowId>` and update its one other caller.

Docs: in `crates/core/src/lib.rs` add the three commands to the grammar block and table, replace the `ScreenChanged` row with `MonitorsChanged(Vec<MonitorInfo>)`, and rewrite "Workspaces and parking" to describe home, host, and the three parking rules. Mirror in `docs/core-api.md`.

- [ ] **Step 7: Run** `cargo test -p micwm-core` — Expected: all pass, doc test included (its `World::new` takes `MonitorInfo::primary(Rect::new(0, 0, 1440, 900))`).

- [ ] **Step 8: Commit**

```bash
git add crates docs/core-api.md
git commit -m "Add monitor commands and focus across monitors"
```

---

### Task 7: Snapshot

**Files:**
- Modify: `crates/core/src/snapshot.rs`, `crates/core/src/world/restore.rs`, `crates/core/src/world/tests/snapshot.rs`

- [ ] **Step 1: Write the failing tests** (`tests/snapshot.rs`)

```rust
use super::monitors::two;

fn fresh_two() -> World {
    let mut world = World::new(config(), mon("a", A, true));
    world
        .apply(monitors_changed(vec![mon("a", A, true), mon("b", B, false)]))
        .unwrap();
    world
}

fn present(world: &World) -> Vec<WindowInfo> {
    world.windows().iter().map(|view| WindowInfo {
        id: view.id,
        pid: view.pid,
        app_id: view.app_id.clone(),
        title: view.title.clone(),
        frame: view.frame,
        kind: WindowKind::Tiled,
    }).collect()
}

#[test]
fn monitors_and_homes_survive_a_restart() {
    let mut world = two();
    run(&mut world, "move-to-monitor right");
    let snapshot = world.snapshot();
    assert_eq!(snapshot.workspaces[1].home.as_deref(), Some("b"));
    let mut back = fresh_two();
    back.restore(&snapshot, &present(&world)).unwrap();
    assert_eq!(back.workspaces(), world.workspaces());
    assert_eq!(back.monitors(), world.monitors());
    assert_eq!(back.focused_monitor().info.id.0, "b");
}

#[test]
fn a_file_without_monitors_restores_on_the_primary_monitor() {
    let world = world_with(2);
    let mut json = serde_json::to_value(world.snapshot()).unwrap();
    json.as_object_mut().unwrap().remove("monitors");
    for workspace in json["workspaces"].as_array_mut().unwrap() {
        workspace.as_object_mut().unwrap().remove("home");
    }
    let snapshot: Snapshot = serde_json::from_value(json).unwrap();
    let mut back = fresh_two();
    back.restore(&snapshot, &present(&world)).unwrap();
    assert_eq!(tiled(&back, 1), vec![1, 2]);
    assert_eq!(back.focused_monitor().info.id.0, "a");
    assert_eq!(back.monitors().len(), 2);
}

#[test]
fn a_home_that_is_not_connected_waits_on_the_primary_monitor() {
    let mut world = two();
    run(&mut world, "move-to-monitor right");
    let snapshot = world.snapshot();
    let mut back = World::new(config(), mon("a", A, true));
    let effects = back.restore(&snapshot, &present(&world)).unwrap();
    // Window 2 belongs to B's workspace: parked on A.
    assert!(set_frames(&effects).contains(&(2, Rect::new(999, 599, 800, 600))));
    back.apply(monitors_changed(vec![mon("a", A, true), mon("b", B, false)])).unwrap();
    assert_eq!(back.monitors(), world.monitors());
}

#[test]
fn a_snapshot_that_shows_a_workspace_twice_is_malformed() {
    let mut snapshot = two().snapshot();
    snapshot.monitors[1].visible = snapshot.monitors[0].visible.clone();
    let mut back = fresh_two();
    assert!(matches!(
        back.restore(&snapshot, &[]),
        Err(SnapshotError::Malformed(_))
    ));
}

#[test]
fn a_snapshot_that_names_a_monitor_twice_is_malformed() {
    let mut snapshot = two().snapshot();
    snapshot.monitors[1].id = snapshot.monitors[0].id.clone();
    let mut back = fresh_two();
    assert!(matches!(
        back.restore(&snapshot, &[]),
        Err(SnapshotError::Malformed(_))
    ));
}
```

`mon`, `A`, `B` move from `tests/monitors.rs` to `tests/mod.rs` so both files use them. The project forbids `matches!`: write these two assertions as `let Err(SnapshotError::Malformed(_)) = back.restore(&snapshot, &[]) else { panic!("accepted") };`. If `serde_json` is not a dev-dependency of `micwm-core`, check how the existing snapshot round-trip test serialises and use the same crate.

Update the existing proptest at `tests/snapshot.rs:299`: build `back` with `World::new(world.config().clone(), primary_info)` then `back.apply(Input::MonitorsChanged(world.infos()))`, and compare `back.monitors()` with `world.monitors()`.

- [ ] **Step 2: Run** `cargo test -p micwm-core world::tests::snapshot` — Expected: compile error (`home`, `monitors`).

- [ ] **Step 3: Implement**

`snapshot.rs`:

```rust
/// What one monitor of a [`Snapshot`] was showing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorSnapshot {
    /// The monitor's ID.
    pub id: String,
    /// The name of the workspace shown on it.
    pub visible: String,
}
```

`Snapshot`: `#[serde(default)] pub monitors: Vec<MonitorSnapshot>` — "Every monitor known when the snapshot was taken, connected or not. Empty in files written before monitors were saved." `WorkspaceSnapshot`: `#[serde(default)] pub home: Option<String>` — "The ID of its home monitor; `None` means the primary monitor." `visible` doc becomes "The name of the focused workspace." `validate()` adds: duplicate `monitors[].id` → `Malformed("monitor <id> is listed twice")`; duplicate `monitors[].visible` → `Malformed("workspace <name> is shown on two monitors")`; a `visible` naming no workspace → `Malformed`. Export `MonitorSnapshot` from `lib.rs`.

`World::snapshot`: `home: Some(workspace.home.0.clone())`; `monitors`: connected monitors as `(id, name_of(visible))`, then `last_visible` entries.

`World::restore`, replacing the `screen`/`visible` parts:

1. `let primary_id = ` ID of the primary connected monitor.
2. Homes: `saved.home.clone().map_or_else(|| primary_id.clone(), MonitorId)`.
3. `restored_workspace` takes `home: MonitorId` and `area: Rect`, where `area` is the usable area of the connected monitor with that ID, else of the primary one. Build workspaces with these.
4. `self.last_visible` = snapshot monitors that are not connected, mapped through `ids`.
5. `wanted[index]` = the snapshot entry for each connected monitor mapped through `ids`; for the host monitor of `snapshot.visible`, `wanted` is that workspace.
6. `self.focused` = ID of the host monitor of `snapshot.visible` (else primary); then `self.assign_visible(&wanted, &mut out)`.
7. `place_out_of_layout` uses `self.area_of(window.workspace)` per window.

- [ ] **Step 4: Run** `cargo test -p micwm-core` — Expected: all pass.

- [ ] **Step 5: Commit**

```bash
git add crates/core
git commit -m "Save and restore monitors with the arrangement"
```

---

### Task 8: macOS reports every monitor

**Files:**
- Modify: `crates/macos/src/ffi/appkit.rs`, `crates/macos/src/backend.rs`, `crates/macos/src/probe.rs`, `crates/macos/src/geometry.rs`, `crates/macos/src/gate.rs`, `crates/macos/src/lib.rs`, `crates/macos/examples/probe.rs`

- [ ] **Step 1: Write the failing test** (`geometry.rs` tests)

```rust
    #[test]
    fn a_screen_left_of_and_above_the_primary_one_has_negative_coordinates() {
        // Primary 1440x900. A 1920x1080 screen to its left, bottoms aligned: in
        // NSScreen space it starts at (-1920, 0).
        let frame = FloatRect { x: -1920.0, y: 0.0, w: 1920.0, h: 1080.0 };
        assert_eq!(cocoa_to_ax(frame, 900.0), Rect::new(-1920, -180, 1920, 1080));
    }
```

Run: `cargo test -p micwm-macos geometry::` — Expected: PASS already (it pins the conversion every monitor now relies on). If it fails, fix `cocoa_to_ax` before going on.

- [ ] **Step 2: `ffi/appkit.rs`** — replace `primary_screen` with

```rust
/// One `NSScreen`, in `NSScreen` coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenInfo {
    /// The `CGDirectDisplayID`.
    pub display: u32,
    /// `localizedName`.
    pub name: String,
    /// `frame`.
    pub frame: FloatRect,
    /// `visibleFrame`: without menu bar and Dock.
    pub visible: FloatRect,
}

/// Every screen. The first is the primary one: its bottom-left corner is the
/// `NSScreen` origin and its top-left corner the Accessibility origin. A screen
/// without a display number is skipped.
#[must_use]
pub fn screens(mtm: MainThreadMarker) -> Vec<ScreenInfo> {
    let convert = |rect: objc2_foundation::NSRect| FloatRect {
        x: rect.origin.x,
        y: rect.origin.y,
        w: rect.size.width,
        h: rect.size.height,
    };
    let mut found = Vec::new();
    for screen in NSScreen::screens(mtm) {
        let description = screen.deviceDescription();
        let key = objc2_foundation::ns_string!("NSScreenNumber");
        let Some(number) = description.objectForKey(key) else {
            continue;
        };
        let Ok(number) = number.downcast::<objc2_foundation::NSNumber>() else {
            continue;
        };
        found.push(ScreenInfo {
            display: number.unsignedIntValue(),
            name: screen.localizedName().to_string(),
            frame: convert(screen.frame()),
            visible: convert(screen.visibleFrame()),
        });
    }
    found
}
```

Add `"NSValue"` to the `objc2-foundation` features if `NSNumber` is not enabled (`cargo build -p micwm-macos` names the missing feature). `border.rs:194` and `shortcuts.rs:51,66` call `NSScreen::screens` themselves and keep working; Task 10 touches the shortcuts one.

- [ ] **Step 3: `backend.rs`** — replace `screen_rect`, `screen_frame_rect`, `Backend::screen_frame`, and the `Platform::screen` impl with

```rust
/// Every connected monitor in Accessibility coordinates. Main thread only. A screen
/// macOS gives no UUID is skipped.
pub fn monitor_list() -> Option<Vec<MonitorInfo>> {
    let mtm = appkit::main_thread()?;
    let screens = appkit::screens(mtm);
    let primary_height = screens.first()?.frame.h;
    let mut monitors = Vec::new();
    for (index, screen) in screens.iter().enumerate() {
        let Some(uuid) = crate::ffi::display::uuid(screen.display) else {
            continue;
        };
        monitors.push(MonitorInfo {
            id: MonitorId(uuid),
            name: screen.name.clone(),
            frame: cocoa_to_ax(screen.frame, primary_height),
            usable: cocoa_to_ax(screen.visible, primary_height),
            primary: index == 0,
        });
    }
    Some(monitors)
}
```

```rust
    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        crate::probe::monitors()
    }
```

`probe.rs`: `pub fn monitors() -> Result<Vec<MonitorInfo>, PlatformError>` returning `Failed("the displays cannot be read")` for `None` or an empty list; delete `screen()` and `screen_frame()`. The signal handler:

```rust
        Signal::ScreenParametersChanged => {
            if let Some(list) = monitor_list() {
                shared.sink.send(Input::MonitorsChanged(list));
            }
        }
```

`gate.rs:65`: `Input::MonitorsChanged(_)` in place of `Input::ScreenChanged(_)`; rename the test at line 189 to `monitor_and_lock_changes_pass_a_holding_gate`. `lib.rs` docs lines 20 and 53: `backend.monitors()?`, `MonitorsChanged`. Callers of the removed `screen_frame` (`rg -n "screen_frame" crates`): take the `frame` of the primary entry of `monitors()`. `examples/probe.rs`: print `backend.monitors()`.

- [ ] **Step 4: Build and test** `cargo test -p micwm-macos && cargo build -p micwm-macos --examples` — Expected: pass, no warnings.

- [ ] **Step 5: Manual check** `cargo run -p micwm-macos --example probe` — Expected: one line per display, the primary one with `frame` at `0,0`, `usable` shorter by the menu bar (and Dock).

- [ ] **Step 6: Commit**

```bash
git add crates/macos
git commit -m "Report every display to the model"
```

---

### Task 9: Daemon, IPC, and CLI

**Files:**
- Modify: `crates/ipc/src/{view,event,message,tests}.rs`, `crates/micwm/src/daemon/{mod,effects,convert}.rs`, `crates/micwm/src/cli/output.rs`, `crates/micwm/src/{dry_run,testing,layout_file}.rs`, `crates/micwm/src/wiring/desktop.rs`, `crates/micwm/src/daemon/hotkeys.rs`, `crates/micwm/src/daemon/tests/*`

- [ ] **Step 1: Write the failing tests**

`crates/ipc/src/tests.rs`:

```rust
#[test]
fn a_monitor_view_round_trips() {
    let view = MonitorView {
        id: "37D8832A-2D66-02CA-B9F7-8F30A301B230".to_owned(),
        name: "Studio Display".to_owned(),
        usable: Frame { x: 0, y: 25, w: 2560, h: 1415 },
        workspace: "1".to_owned(),
        focused: true,
    };
    let text = serde_json::to_string(&view).unwrap();
    assert_eq!(serde_json::from_str::<MonitorView>(&text).unwrap(), view);
}
```

Use the frame type `view.rs` already defines (line 5) under its real name. `crates/micwm/src/cli/output.rs` tests: extend `sample_workspace()` with `monitor: "Built-in".to_owned()`, expect a `monitor   Built-in` line in `workspace(&view)` after `visible`, and add

```rust
    #[test]
    fn monitors_are_listed_with_their_workspace() {
        let text = monitors(&[MonitorView {
            id: "A".to_owned(),
            name: "Built-in".to_owned(),
            usable: Frame { x: 0, y: 25, w: 1440, h: 875 },
            workspace: "1".to_owned(),
            focused: true,
        }]);
        assert!(text.contains("Built-in"));
        assert!(text.contains("1440x875+0+25"));
        assert!(text.contains("yes"));
    }
```

Daemon test (`crates/micwm/src/daemon/tests/`, next to the existing workspace tests), with the fake's new `set_monitors`:

```rust
#[test]
fn a_switch_on_one_monitor_leaves_the_other_alone() {
    let mut daemon = daemon_with_monitors(vec![left(), right()]);
    daemon.appear(window(1, on(left())));
    daemon.appear(window(2, on(right())));
    daemon.take_calls();
    daemon.command("workspace 3");
    assert!(daemon.take_calls().iter().all(|call| !call.contains("window:2")));
}

#[test]
fn an_unreadable_display_list_keeps_the_last_one() {
    let mut daemon = daemon_with_monitors(vec![left(), right()]);
    daemon.fail_monitors();
    daemon.reread_monitors();
    assert_eq!(daemon.world().monitors().len(), 2);
}
```

Write `daemon_with_monitors`, `left`, `right`, `on`, `fail_monitors` with the helpers that file already has (`rg -n "fn daemon|fn window|take_calls" crates/micwm/src/daemon/tests crates/micwm/src/testing.rs`); `left()` = `MonitorInfo` `"left"` at `0,0 1000x600` primary, `right()` = `"right"` at `1000,0 800x600`.

- [ ] **Step 2: Run** `cargo test -p micwm-ipc -p micwm` — Expected: compile errors.

- [ ] **Step 3: IPC**

`view.rs`:

```rust
/// One connected monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorView {
    /// The display UUID.
    pub id: String,
    /// The name macOS shows for it.
    pub name: String,
    /// The area layouts fill.
    pub usable: Frame,
    /// The name of the workspace shown on it.
    pub workspace: String,
    /// Whether it has the focus.
    pub focused: bool,
}
```

`WorkspaceView`: `pub monitor: String` ("The name of the monitor the workspace is on now."). `Listing` gains `pub monitors: Vec<MonitorView>`. `event.rs`: `EventKind::MonitorsChanged`, serialised as `monitors-changed` like its siblings. These are new required fields: client and daemon ship in one binary, so no serde default.

- [ ] **Step 4: Daemon**

- `daemon/mod.rs:128-138`: read `platform.monitors()`; on error or an empty list log `cannot read the displays: {error}` and use `vec![MonitorInfo::primary(FALLBACK_SCREEN)]`. Build `World::new(loaded, first)` with the primary entry (`micwm_core::monitor::primary`), then apply `Input::MonitorsChanged(list)` before the first sweep or restore.
- `daemon/effects.rs:54-59`: rename to `reread_monitors`; `Ok(list) => self.apply_logged(Input::MonitorsChanged(list))`, `Err(error) => log::warn(&format!("cannot read the displays: {error}"))`. Update its callers.
- `daemon/convert.rs`: `monitor(world, &Monitor) -> micwm_ipc::MonitorView`; `workspace()` takes the monitor name, looked up by `view.monitor` in `world.monitors()`. The listing handler fills `monitors`.
- Every `match` on `EventKind`/`Input`/`Command` the compiler names gets the new variants. `Command`s need no daemon code: they go through `World::apply`.
- `dry_run.rs:48`, `wiring/desktop.rs:164`, `testing.rs:218`: `fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError>`. The fake in `testing.rs` holds `monitors: Result<Vec<MonitorInfo>, PlatformError>` (default one `MonitorInfo::primary(SCREEN)`) with `set_monitors`/`fail_monitors`.
- `layout_file.rs:89`, `daemon/hotkeys.rs:151,192,241`: `World::new(config, MonitorInfo::primary(SCREEN))`.

- [ ] **Step 5: CLI** (`cli/output.rs`)

`workspace()`: add `("monitor", view.monitor.clone())` after `visible`. The workspaces table of `ls` gains a `MONITOR` column after `VISIBLE`. New `pub fn monitors(views: &[MonitorView]) -> String` rendering a table `NAME  WORKSPACE  FOCUSED  AREA  ID` with the table helper the windows listing uses; `ls` prints it after the workspaces when there is more than one monitor. `micwm ls --json` carries `monitors` through `Listing`.

- [ ] **Step 6: Run** `cargo test --workspace` — Expected: all pass.

- [ ] **Step 7: Commit**

```bash
git add crates
git commit -m "Carry monitors through the daemon, IPC, and ls"
```

---

### Task 10: Menu bar and overlays

**Files:**
- Modify: `crates/micwm/src/seams.rs`, `crates/micwm/src/daemon/indicator.rs`, `crates/micwm/src/wiring/{desktop,menu}.rs`, `crates/macos/src/menu_bar.rs`, `crates/macos/src/ffi/shortcuts.rs`, `crates/macos/examples/menu_bar_preview.rs`

- [ ] **Step 1: Write the failing tests**

`seams.rs` (the text form is documented at line 103 as `1 [2] C (resize)`):

```rust
    #[test]
    fn monitors_are_separated_and_the_focused_one_is_bracketed() {
        let indicator = Indicator {
            workspaces: vec![
                workspace("1", true, 0, true),
                workspace("3", false, 0, false),
                workspace("2", true, 1, false),
            ],
            mode: None,
        };
        assert_eq!(indicator.to_string(), "[1] 3 | (2)");
    }
```

with `workspace(name, visible, monitor, focused)` building an `IndicatorWorkspace` with empty `apps`. `daemon/indicator.rs`:

```rust
    #[test]
    fn workspaces_are_grouped_by_monitor_from_left_to_right() {
        let mut world = World::new(Config::default(), monitor("b", 1000, false));
        world
            .apply(Input::MonitorsChanged(vec![monitor("b", 1000, false), monitor("a", 0, true)]))
            .unwrap();
        let indicator = of(&world);
        let groups: Vec<usize> = indicator.workspaces.iter().map(|w| w.monitor).collect();
        assert_eq!(groups, vec![0, 1]);
        assert_eq!(indicator.workspaces[0].name, "2");
    }
```

(`monitor(id, x, primary)` = `MonitorInfo` with frame `x,0 1000x600`; `of` is whatever line 11's function is called.)

- [ ] **Step 2: Run** `cargo test -p micwm seams:: indicator::` — Expected: compile errors.

- [ ] **Step 3: Implement**

`IndicatorWorkspace` gains

```rust
    /// The position of its monitor from left to right, then top to bottom.
    pub monitor: usize,
    /// Whether it is the workspace with the focus.
    pub focused: bool,
```

`Display for Indicator`: ` | ` between workspaces of different `monitor`; a visible workspace prints `[name]` when `focused`, `(name)` otherwise. With one monitor the text is unchanged.

`daemon/indicator.rs`: position = index of the workspace's monitor in `micwm_core::monitor::ordered(&infos)`; sort by `(monitor, by_name)`; `focused` = `view.id == world.focused_monitor().visible`. Line 17's filter stays (`visible` now means shown on any monitor).

`wiring/desktop.rs:68-80`: chip style per workspace — `focused` → filled (today's visible style), `visible && !focused` → a new outlined style, else plain; a thin separator item between monitor groups. `crates/macos/src/menu_bar.rs`: add the outlined chip style next to the filled one (same rounded rect, stroked with the text colour at 1 pt, no fill) and a separator segment (4 pt gap, 1 pt vertical line at 30% of the text colour). `wiring/menu.rs:125-145`: a separator item between monitor groups; the check mark stays on every visible workspace. Add an outlined chip and a separator to `examples/menu_bar_preview.rs`.

`ffi/shortcuts.rs:51,66`: the panel takes the usable area of the focused monitor. Add `area: Rect` to the show call (`Desktop::toggle_shortcuts`, filled from `world.focused_monitor().info.usable` in the daemon's `ToggleShortcuts` handler) and convert it to Cocoa with the primary screen's height in place of `screens.firstObject().visibleFrame()`.

The focus border (`ffi/border.rs:194`) already converts with the primary screen and takes any frame: no change. Confirm with the manual check below.

- [ ] **Step 4: Run** `cargo test --workspace` then `cargo run -p micwm-macos --example menu_bar_preview` — Expected: tests pass; the preview shows a filled chip, an outlined chip, and a separator.

- [ ] **Step 5: Commit**

```bash
git add crates
git commit -m "Group the menu bar item by monitor"
```

---

### Task 11: Documentation and the two-display check

**Files:**
- Modify: `README.md`, `site/docs.html`, `docs/superpowers/specs/2026-12-19-multi-monitor-design.md`

- [ ] **Step 1: README**

- Line 7: "Binary split tiling on every connected display, with virtual workspaces. Each workspace belongs to one display; windows of workspaces that are not shown are parked in a corner of their display with one point visible."
- Key table and CLI examples: add `focus-monitor`, `move-to-monitor`, `move-workspace-to-monitor`, with an `init.lua` snippet (`m.bind("alt-ctrl-l", "focus-monitor right")`, …). No default bindings are added.
- New section "Monitors" after "Workspaces", from the spec's Behaviour section: home monitor, where new workspaces and windows go, the three commands, connect and disconnect.
- Limitations (lines 380-385): delete the "One monitor" item; the parking item names the three corner rules. Keep: `move <direction>` stays inside a workspace; workspaces cannot be pinned from `init.lua`.
- Manual check list (after step 12): add

```markdown
13. **Two displays.** Put one window on each display. `alt-2`, `alt-1`: each window is
    still on its display. While on workspace 2, look at both displays: no sliver of a
    parked window on the other display.
14. **Unplug and replug.** Unplug the second display: its windows are parked, `micwm
    ls` shows its workspace on the remaining monitor. Replug: they are back where
    they were.
15. **Crash with two displays.** `kill -9 <pid>` on workspace 2, start again, `micwm
    server stop`: every window is on the display it was on.
16. **Monitor commands.** `micwm focus-monitor next`, `micwm move-to-monitor next`,
    `micwm move-workspace-to-monitor next` each do what the Monitors section says.
```

Mirror the command and Monitors text in `site/docs.html`.

- [ ] **Step 2: Bring the spec in line with the code**

In the spec's `micwm-core` section: "`World::new` takes the primary monitor; the daemon then sends `MonitorsChanged` with the full list. An empty list is dropped without error, like inputs about unknown windows." Replace the first row of the Errors table with "`MonitorsChanged` with an empty list — Dropped; the model keeps the last list."

- [ ] **Step 3: Full check**

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check
prek run --all-files
```

Expected: all clean.

- [ ] **Step 4: Manual check (user, two displays)**

Run README steps 1-16 with `cargo run -p micwm -- server start`. Any failure is a bug to fix with a failing test first.

- [ ] **Step 5: Commit**

```bash
git add README.md site docs
git commit -m "Describe multiple monitors"
```
