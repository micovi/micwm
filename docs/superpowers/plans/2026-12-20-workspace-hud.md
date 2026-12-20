# Workspace HUD Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps
> use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show a strip of workspaces and their apps at the bottom of the screen while
the workspace modifier is held.

**Architecture:** A global `NSEvent` monitor reports modifier changes, keys and pointer
presses as plain data. A pure gate and a pure state machine in `crates/micwm/src/hud`
decide when the strip shows; the daemon compares what should be on screen with what is,
after every input, and calls a new `Desktop::show_hud` seam. `crates/macos/src/hud` lays
the strip out (pure) and draws it in the existing click-through `OverlayWindow`.

**Tech stack:** Rust 1.98, objc2 0.6 / objc2-app-kit 0.3 (no new crates), proptest.

**Spec:** `docs/superpowers/specs/2026-12-20-workspace-hud-design.md`. Read it first.

## Rules for every task

- Branch `settings-panel`. Each implementer works in its own worktree and starts with
  `git merge --ff-only <sha given in the brief>`.
- Never start the micwm daemon, not even as a dry run. Never run an example without
  `--snapshot` (it would open a window or install a monitor on the user's screen).
  Never touch `~/.config/micwm`.
- Before each commit: `cargo fmt`, `cargo clippy --all-targets --all-features -- -D
  warnings`, the tests of the crates touched, `prek run`.
- Lints that bite here: `#[allow]` is denied, use `#[expect(lint, reason = "...")]`;
  cognitive complexity 8; 100 lines per function; no wildcard match arms; no
  `matches!`; `let ... else` for early returns; `for` loops with accumulators, not
  iterator chains; every public item documented.
- Every error path gets a test. Commit subjects: imperative, 72 characters at most.
- Tools: `rg`, `fd`, `trash`. No `grep`, `find`, `rm -rf`.

## File map

| File | What it is |
| --- | --- |
| `crates/core/src/key.rs` | `Modifiers::includes`, `Modifiers::common` |
| `crates/core/src/config.rs` | `Settings::hud` |
| `crates/config/src/{locked,module,settings_file}.rs` | the `hud` setting in both files |
| `crates/macos/src/ffi/appkit.rs` | `observe_input`, `Watched`, `InputMonitor` |
| `crates/macos/examples/watch.rs` | the hand-run check of the monitor |
| `crates/macos/src/hud/mod.rs` | `Strip`, `Pill`, `PillApp`, `Hud` (the overlay) |
| `crates/macos/src/hud/layout.rs` | pure placement |
| `crates/macos/src/hud/draw.rs` | drawing a `Placed` strip |
| `crates/macos/examples/hud.rs` | `--snapshot <dir>` |
| `crates/macos/src/ffi/shortcuts.rs` | `OverlayWindow::show_at`, level, fade |
| `crates/macos/src/settings/**` | `Values::hud`, `Locks::hud`, `Change::Hud`, a row |
| `crates/micwm/src/hud/{mod,trigger,machine,gate}.rs` | pure decisions |
| `crates/micwm/src/daemon/hud.rs` | the daemon's side: feed, refresh, strip view |
| `crates/micwm/src/{seams,queue,testing,dry_run}.rs` | seam, inputs, fake |
| `crates/micwm/src/wiring/{desktop,mod}.rs` | the real desktop and the monitor |

---

### Task 1: The monitor and the hand-run check

**Files:**
- Modify: `crates/macos/src/ffi/appkit.rs` (next to `observe_clicks`)
- Modify: `crates/macos/src/lib.rs` (re-export)
- Create: `crates/macos/examples/watch.rs`

- [ ] **Step 1: Add the monitor**

In `appkit.rs`, after `observe_clicks`:

```rust
/// What a global monitor saw in another app. It carries no key code and no position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watched {
    /// The modifiers held changed; these are held now.
    Modifiers(Modifiers),
    /// A key went down that no hotkey took.
    Key,
    /// A mouse button went down, or the mouse moved with one held.
    Pointer,
}

/// A global monitor for modifiers, keys and the pointer. Dropping it removes it.
pub struct InputMonitor(Retained<AnyObject>);

impl Drop for InputMonitor {
    fn drop(&mut self) {
        // SAFETY: the object is the monitor `addGlobalMonitorForEvents` returned, and
        // it is removed exactly once.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

/// Calls `handler` on the main thread for each modifier change, key press, mouse press
/// and drag in another app. Key events arrive only with the Accessibility permission.
/// The events are copies and cannot be changed or swallowed.
#[must_use]
pub fn observe_input(
    _mtm: MainThreadMarker,
    handler: impl Fn(Watched) + 'static,
) -> Option<InputMonitor> {
    let mask = NSEventMask::FlagsChanged
        | NSEventMask::KeyDown
        | NSEventMask::LeftMouseDown
        | NSEventMask::RightMouseDown
        | NSEventMask::OtherMouseDown
        | NSEventMask::LeftMouseDragged;
    let block = RcBlock::new(move |event: NonNull<NSEvent>| {
        // SAFETY: AppKit passes a valid event that lives for the call.
        let event = unsafe { event.as_ref() };
        handler(watched(event));
    });
    // Installed on the main thread (`_mtm`); the block runs there.
    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block).map(InputMonitor)
}

fn watched(event: &NSEvent) -> Watched {
    let kind = event.r#type();
    if kind == NSEventType::FlagsChanged {
        return Watched::Modifiers(modifiers(event.modifierFlags()));
    }
    if kind == NSEventType::KeyDown {
        return Watched::Key;
    }
    Watched::Pointer
}

/// The four modifiers micwm knows. Caps lock, fn and the keypad flag are left out.
fn modifiers(flags: NSEventModifierFlags) -> Modifiers {
    let pairs = [
        (NSEventModifierFlags::Control, Modifier::Ctrl),
        (NSEventModifierFlags::Option, Modifier::Alt),
        (NSEventModifierFlags::Shift, Modifier::Shift),
        (NSEventModifierFlags::Command, Modifier::Cmd),
    ];
    let mut held = Modifiers::NONE;
    for (flag, modifier) in pairs {
        if flags.contains(flag) {
            held = held.with(modifier);
        }
    }
    held
}
```

Import `micwm_core::{Modifier, Modifiers}` and the AppKit names; add a Cargo feature to
`objc2-app-kit` only if the compiler asks for one. Re-export `Watched`, `InputMonitor`
and `observe_input` from `lib.rs` the way `MainLoop` is. `modifiers` is the only pure
part; test it:

```rust
#[test]
fn caps_lock_and_fn_are_not_modifiers() {
    let flags = NSEventModifierFlags::Option
        | NSEventModifierFlags::CapsLock
        | NSEventModifierFlags::Function;
    assert_eq!(modifiers(flags), Modifiers::NONE.with(Modifier::Alt));
}

#[test]
fn all_four_modifiers_are_read() {
    let flags = NSEventModifierFlags::Control
        | NSEventModifierFlags::Option
        | NSEventModifierFlags::Shift
        | NSEventModifierFlags::Command;
    assert_eq!(modifiers(flags).to_vec(), Modifier::ALL.to_vec());
}
```

- [ ] **Step 2: Write `examples/watch.rs`**

It installs the monitor, registers one Carbon hotkey (`ctrl-alt-cmd-k`, through the
public `Hotkeys` type in `crates/macos/src/hotkeys.rs`; read it for the API), runs the
main loop for 30 seconds and prints one line per event: `modifiers: alt`, `key`,
`pointer` (at most one `pointer` line per second), `hotkey`. It prints no key codes and
no characters. Its module doc says what to look for:

```text
1. Hold alt alone            -> "modifiers: alt", then "modifiers:" on release
2. Type a letter with alt    -> "key"
3. Press ctrl-alt-cmd-k      -> "hotkey" and NO "key" line
3b. Hold ctrl-alt-cmd-k for two seconds -> only "hotkey" lines, no "key" lines
4. Click somewhere           -> "pointer"
No dialog asking for Input Monitoring may appear.
```

Do not run it. `cargo build -p micwm-macos --example watch` must pass.

- [ ] **Step 3: Checks and commit**

```bash
cargo test -p micwm-macos && cargo clippy --all-targets --all-features -- -D warnings
git commit -m "Watch modifiers, keys and the pointer in other apps"
```

- [ ] **Step 4 (the user, by hand): run `cargo run -p micwm-macos --example watch`**

The controller stops here and asks the user for the four results. If 1 fails or a
permission dialog appears, stop and go back to the spec's "First thing to check". If
only 3 fails (a hotkey also prints `key`), Task 9 additionally feeds nothing for a
`Key` that arrives within 50 ms of a `DaemonInput::Hotkey`; note it in the brief.

---

### Task 2: The `hud` setting

**Files:**
- Modify: `crates/core/src/config.rs`, `crates/core/src/key.rs`
- Modify: `crates/config/src/locked.rs`, `module.rs`, `settings_file.rs`,
  `tests/settings.rs`, `tests/errors.rs`, `default_init.lua`

- [ ] **Step 1: Failing tests in core** (`key.rs` tests)

```rust
#[test]
fn includes_is_true_for_a_subset() {
    let alt = Modifiers::NONE.with(Modifier::Alt);
    let both = alt.with(Modifier::Shift);
    assert!(both.includes(alt));
    assert!(alt.includes(alt));
    assert!(!alt.includes(both));
    assert!(alt.includes(Modifiers::NONE));
}

#[test]
fn common_keeps_what_both_hold() {
    let alt = Modifiers::NONE.with(Modifier::Alt);
    let both = alt.with(Modifier::Shift);
    assert_eq!(both.common(alt), alt);
    assert_eq!(alt.common(Modifiers::NONE.with(Modifier::Cmd)), Modifiers::NONE);
}
```

- [ ] **Step 2: Implement**

```rust
/// Whether every modifier of `other` is in the set.
#[must_use]
pub const fn includes(self, other: Self) -> bool {
    self.0 & other.0 == other.0
}

/// The modifiers in both sets.
#[must_use]
pub const fn common(self, other: Self) -> Self {
    Self(self.0 & other.0)
}
```

In `config.rs` add to `Settings`, with `hud: true` in `Default`:

```rust
/// Whether the workspaces show while the workspace modifier is held.
pub hud: bool,
```

Fix every `Settings { .. }` literal the compiler points at.

- [ ] **Step 3: The config crate, tests first**

In `tests/settings.rs` and `tests/errors.rs`, next to the `update_check` tests and in
their style, add: `m.set { hud = false }` gives `settings.hud == false` and
`SettingKey::Hud` in `locked.settings`; `m.set { hud = "no" }` is an error that names
`` `hud` in `set` `` and expects `a boolean`; `{"version":1,"hud":false}` in
`settings.json` loads as `false`; `{"hud":"no"}` is an error; a saved `SettingsFile`
with `hud: Some(false)` reads back equal (extend the existing round-trip property test's
strategy with `hud`); with `"hud": false` in the file and `m.set { hud = true }` in
`init.lua` the result is `true` and locked.

Then: `SettingKey::Hud` in `locked.rs`; `"hud"` in `SET_FIELDS`; `pub hud: Option<bool>`
in `SettingsFile`, parsed, written and applied exactly where `update_check` is.
In `module.rs::set` the `if` chain is at the complexity limit: move the body of the
loop into `fn assign(reader, settings, field, value) -> mlua::Result<SettingKey>` and
split it further if clippy still complains. Read a boolean the way `border` does
(`Value::Boolean`), with `reader.invalid(&what, type_of(value), "a boolean")` otherwise.

In `default_init.lua`, after the `border` lines:

```lua
-- m.set { hud = false } -- no workspace strip while the modifier is held
```

- [ ] **Step 4: Checks and commit**

```bash
cargo test -p micwm-core -p micwm-config
git commit -m "Add the hud setting to both config files"
```

---

### Task 3: The switch in the settings window

**Files:**
- Modify: `crates/macos/src/settings/mod.rs` (`Values`, `Locks`, `Change`)
- Modify: `crates/macos/src/settings/pages/general.rs`, `state.rs`,
  `window/snapshot.rs`, `crates/macos/examples/settings.rs`
- Modify: `crates/micwm/src/settings/mod.rs`, `settings/tests.rs`

- [ ] **Step 1: Failing tests in `crates/micwm/src/settings/tests.rs`**, in the style of
  the `update_check` ones: `change(.., Change::Hud(false))` writes `"hud": false` and
  queues a reload; a snapshot of an `init.lua` with `m.set { hud = false }` has
  `locks.hud == true` and `values.hud == false`.

- [ ] **Step 2: Implement.** `pub hud: bool` in `Values` and in `Locks`,
  `Change::Hud(bool)`, mapped in `crates/micwm/src/settings/mod.rs` wherever
  `update_check` is. On the General page add a row after the border rows: label
  `Workspace strip`, caption `Shows your workspaces while the workspace modifier is
  held`, a `toggle`, locked by `locks.hud` like the other rows. `general.rs::rows` and
  `locked` list the rows; the page is laid out from that list, so check the page still
  fits 460 points with the border rows open (the `general-custom` snapshot) and reduce
  the row gap if it does not.

- [ ] **Step 3: Snapshots.** `cargo run -p micwm-macos --example settings -- --snapshot
  <scratch dir>`; look at `general-light`, `general-locked-dark`, `general-custom-light`.
  The onboarding snapshots (`--example onboarding -- --snapshot`) must be byte-identical
  before and after (`cmp`).

- [ ] **Step 4: Checks and commit**

```bash
cargo test -p micwm-macos -p micwm
git commit -m "Switch the workspace strip in the settings window"
```

---

### Task 4: Trigger, machine and gate

**Files:**
- Create: `crates/micwm/src/hud/mod.rs`, `trigger.rs`, `machine.rs`, `gate.rs`
- Modify: `crates/micwm/src/lib.rs` (`pub mod hud;`)

`mod.rs`:

```rust
//! When the workspace strip shows: which modifiers call it up ([`trigger`]), what the
//! monitor's reports are worth passing on ([`Gate`]), and the state ([`Machine`]).
//! Nothing here touches the window system.

mod gate;
mod machine;
mod trigger;

pub use self::gate::Gate;
pub use self::machine::{Event, Machine};
pub use self::trigger::trigger;
```

- [ ] **Step 1: `trigger.rs`, tests first**

```rust
//! The modifiers that call the strip up.

use micwm_core::{Command, Config, DEFAULT_MODE, Modifiers};

/// The modifiers every `workspace <name>` binding of the default mode shares, or
/// `None` when there is no such binding or they share none.
#[must_use]
pub fn trigger(config: &Config) -> Option<Modifiers> {
    let bindings = config.bindings.get(DEFAULT_MODE)?;
    let mut shared: Option<Modifiers> = None;
    for (chord, command) in bindings {
        let Command::Workspace(_) = command else {
            continue;
        };
        shared = Some(match shared {
            Some(held) => held.common(chord.modifiers),
            None => chord.modifiers,
        });
    }
    shared.filter(|held| !held.is_empty())
}
```

`let ... else` with a non-matching `continue` is the allowed form; do not write a
`match` with a wildcard arm. Tests, building configs with `Config::bind` and chords
parsed from text (`"alt-1".parse::<KeyChord>()`):

```rust
#[test] fn the_default_config_gives_alt()            // micwm_config's default, or bind alt-1..alt-9
#[test] fn two_shared_modifiers_are_both_needed()    // ctrl-alt-1, ctrl-alt-2 -> ctrl+alt
#[test] fn mixed_bindings_keep_what_they_share()     // alt-1, alt-shift-2 -> alt
#[test] fn no_shared_modifier_gives_none()           // alt-1, cmd-2 -> None
#[test] fn no_workspace_binding_gives_none()         // only alt-h focus left -> None
#[test] fn other_modes_and_commands_do_not_count()   // workspace bound in "resize" only -> None;
                                                     // cmd-m move-to-workspace 1 ignored
```

Write each as a real test with assertions; the comments say what it sets up.

- [ ] **Step 2: `machine.rs`, tests first**

```rust
//! Whether the strip is on screen.

use micwm_core::Modifiers;

/// What the machine reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The modifiers held now.
    Modifiers(Modifiers),
    /// A key no hotkey took went down.
    Key,
    /// A mouse button went down or the mouse was dragged.
    Pointer,
    /// The timer of this generation ended.
    Expired(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Armed(u64),
    Shown,
    Suppressed,
}

/// The state of the strip. Without a trigger it stays idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    trigger: Option<Modifiers>,
    state: State,
    next: u64,
}

impl Default for Machine {
    fn default() -> Self {
        Self { trigger: None, state: State::Idle, next: 1 }
    }
}

impl Machine {
    /// The modifiers that call the strip up, if it is on.
    #[must_use]
    pub const fn trigger(&self) -> Option<Modifiers> {
        self.trigger
    }

    /// Changes the trigger and goes back to idle.
    pub const fn set_trigger(&mut self, trigger: Option<Modifiers>) {
        self.trigger = trigger;
        self.state = State::Idle;
    }

    /// Whether the strip belongs on screen.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.state == State::Shown
    }

    /// Takes an event in. Returns a generation when a timer has to start; its end
    /// comes back as [`Event::Expired`] with that generation.
    pub fn feed(&mut self, event: Event) -> Option<u64> {
        let trigger = self.trigger?;
        match event {
            Event::Modifiers(held) => self.modifiers(held, trigger),
            Event::Key | Event::Pointer => {
                self.interrupt();
                None
            }
            Event::Expired(generation) => {
                if self.state == State::Armed(generation) {
                    self.state = State::Shown;
                }
                None
            }
        }
    }

    fn modifiers(&mut self, held: Modifiers, trigger: Modifiers) -> Option<u64> {
        if !held.includes(trigger) {
            self.state = State::Idle;
            return None;
        }
        if self.state != State::Idle || held != trigger {
            return None;
        }
        let generation = self.next;
        self.next = generation.wrapping_add(1).max(1);
        self.state = State::Armed(generation);
        Some(generation)
    }

    fn interrupt(&mut self) {
        match self.state {
            State::Armed(_) | State::Shown => self.state = State::Suppressed,
            State::Idle | State::Suppressed => {}
        }
    }
}
```

Tests, one per row of the spec's table plus:

```rust
#[test] fn without_a_trigger_nothing_happens()
#[test] fn holding_the_trigger_arms_and_the_timer_shows()
#[test] fn a_stale_timer_is_ignored()                  // arm, release, arm again, Expired(first)
#[test] fn a_key_while_armed_suppresses_until_release()// then Expired(g) does not show;
                                                       // release + hold arms again
#[test] fn a_pointer_while_shown_hides()
#[test] fn an_extra_modifier_keeps_the_strip()         // shown, alt+shift -> still shown
#[test] fn an_extra_modifier_from_the_start_does_not_arm()
#[test] fn releasing_hides()
#[test] fn a_key_while_idle_changes_nothing()
#[test] fn set_trigger_resets()
```

And the property test:

```rust
proptest! {
    #[test]
    fn releasing_the_trigger_always_ends_idle(events in vec(event(), 0..40)) {
        let alt = Modifiers::NONE.with(Modifier::Alt);
        let mut machine = Machine::default();
        machine.set_trigger(Some(alt));
        for event in events {
            machine.feed(event);
        }
        machine.feed(Event::Modifiers(Modifiers::NONE));
        prop_assert!(!machine.is_shown());
        prop_assert_eq!(machine.feed(Event::Modifiers(alt)).is_some(), true);
    }
}
```

`event()` is a strategy over all four variants, with modifier sets built from four
booleans and generations in `0..5`. The last line proves the state is `Idle`: only
`Idle` arms.

- [ ] **Step 3: `gate.rs`, tests first**

```rust
//! Keeps the daemon's queue quiet: of all the keys and pointer events the monitor
//! reports, only the first after each modifier change can matter.

use micwm_core::Modifiers;
use micwm_macos::Watched;

/// Decides which reports go on to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Gate {
    held: Modifiers,
    interrupted: bool,
}

impl Gate {
    /// Whether `watched` is worth passing on.
    pub fn pass(&mut self, watched: Watched) -> bool {
        match watched {
            Watched::Modifiers(held) => {
                self.held = held;
                self.interrupted = false;
                true
            }
            Watched::Key | Watched::Pointer => {
                if self.held.is_empty() || self.interrupted {
                    return false;
                }
                self.interrupted = true;
                true
            }
        }
    }
}
```

Tests: `keys_without_a_modifier_do_not_pass`, `only_the_first_key_after_a_modifier_change_passes`,
`a_new_modifier_change_opens_the_gate_again`, `every_modifier_change_passes`.

- [ ] **Step 4: Checks and commit**

```bash
cargo test -p micwm hud
git commit -m "Decide when the workspace strip shows"
```

---

### Task 5: The strip's data and its layout

**Files:**
- Create: `crates/macos/src/hud/mod.rs`, `crates/macos/src/hud/layout.rs`
- Modify: `crates/macos/src/lib.rs` (`pub mod hud;`, "What is pure" list)

- [ ] **Step 1: Data, in `hud/mod.rs`**

```rust
//! The workspace strip: one pill per workspace at the bottom of the screen.

pub mod layout;

/// What the strip shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Strip {
    /// The workspaces, left to right.
    pub pills: Vec<Pill>,
}

/// One workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pill {
    /// The workspace name.
    pub name: String,
    /// Whether it is the workspace on screen.
    pub visible: bool,
    /// Its apps, each once.
    pub apps: Vec<PillApp>,
}

/// One app on a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PillApp {
    /// The bundle ID.
    pub app_id: String,
    /// How many windows it has on this workspace.
    pub windows: usize,
    /// Whether the workspace's focused window is one of them.
    pub focused: bool,
}
```

- [ ] **Step 2: Layout tests first** (`layout.rs`, `#[cfg(test)] mod tests`)

The function under test:

```rust
/// Places `strip` in at most `max_width` points.
#[must_use]
pub fn place(strip: &Strip, max_width: f64) -> Placed
```

with

```rust
/// How much of each pill is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit { Full, Small, Compact }

/// A strip with a place for everything. Coordinates are in the strip, top-left origin.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub width: f64,
    pub fit: Fit,
    pub pills: Vec<PlacedPill>,
    /// Where the chip for pills left out goes, and how many there are.
    pub left_out: Option<(Box2, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPill {
    /// Index into `Strip::pills`.
    pub index: usize,
    pub rect: Box2,
    /// The name as drawn, cut to 8 characters with an ellipsis.
    pub name: String,
    pub name_at: (f64, f64),
    /// One box per icon drawn, in `Pill::apps` order.
    pub icons: Vec<Box2>,
    /// The `+N` chip of a crowded pill.
    pub more: Option<(Box2, usize)>,
    /// For a compact pill: the number of apps, drawn as text after the name.
    pub count: Option<(usize, (f64, f64))>,
}
```

Constants (public, the drawing uses them): `HEIGHT 64`, `PAD 10` (strip edge to
pills), `PILL_GAP 6`, `PILL_H 44`, `PILL_PAD 10`, `ICON 28`, `ICON_SMALL 22`,
`ICON_GAP 6`, `MAX_ICONS 6`, `NAME_CHAR 8.5` (points per name character, names are
drawn in a fixed-advance digit-friendly size), `NAME_GAP 8`, `MORE_W 30`, `MARGIN 24`
(strip to screen edge, used by the window).

Widths: a pill is `PILL_PAD + name + [NAME_GAP + icons] + PILL_PAD`, where
`name = chars * NAME_CHAR` and icons are `n * size + (n - 1) * ICON_GAP`, plus
`ICON_GAP + MORE_W` when a `+N` chip follows. A compact pill replaces the icons with a
count of `digits * NAME_CHAR`. An empty pill has no `NAME_GAP`. The strip is
`PAD + pills + gaps + PAD`.

`place` tries `Fit::Full`, then `Fit::Small` (icon size 22), then `Fit::Compact` (every
pill but the visible one compact, the visible one small). If compact is still wider
than `max_width`, it drops pills from the end, skipping the visible one, until the rest
plus a `MORE_W` chip fits; a strip narrower than one pill keeps the visible pill only.
Keep `place` under the complexity limit by splitting: `fn widths(strip, fit) -> Vec<f64>`,
`fn total(widths) -> f64`, `fn build(strip, fit, kept: &[usize]) -> Placed`.

Tests:

```rust
#[test] fn a_small_strip_is_full_and_hugs_its_pills()   // width == sum, fit == Full
#[test] fn a_crowded_pill_shows_six_icons_and_the_rest_as_a_chip() // 9 apps -> 6 icons, more == 3
#[test] fn icons_shrink_before_anything_is_hidden()     // width between small and full totals
#[test] fn other_pills_go_compact_and_the_visible_one_keeps_its_icons()
#[test] fn pills_are_left_out_from_the_end_but_never_the_visible_one()
#[test] fn an_empty_visible_workspace_is_a_pill_with_only_its_name()
#[test] fn a_long_name_is_cut_with_an_ellipsis()        // "development" -> "developm…"
#[test] fn an_empty_strip_has_no_pills_and_only_its_padding()
```

```rust
proptest! {
    #[test]
    fn nothing_leaves_the_strip(strip in strip(), max in 120.0f64..3000.0) {
        let placed = place(&strip, max);
        // One pill may be wider than a very narrow screen; nothing else may overflow.
        if placed.pills.len() > 1 || placed.left_out.is_some() {
            prop_assert!(placed.width <= max);
        }
        for pill in &placed.pills {
            prop_assert!(pill.rect.x >= 0.0 && pill.rect.x + pill.rect.w <= placed.width);
            for icon in &pill.icons {
                prop_assert!(icon.x >= pill.rect.x && icon.x + icon.w <= pill.rect.x + pill.rect.w);
            }
        }
        let visible = strip.pills.iter().position(|pill| pill.visible);
        if let Some(visible) = visible {
            prop_assert!(placed.pills.iter().any(|pill| pill.index == visible));
        }
    }
}
```

`strip()` generates 0..14 pills, names of 1..12 lowercase letters, 0..12 apps each, at
most one visible.

- [ ] **Step 3: Implement until the tests pass, then commit**

```bash
cargo test -p micwm-macos hud
git commit -m "Lay out the workspace strip"
```

---

### Task 6: Drawing and the overlay window

**Files:**
- Create: `crates/macos/src/hud/draw.rs`, `crates/macos/examples/hud.rs`
- Modify: `crates/macos/src/hud/mod.rs`, `crates/macos/src/ffi/shortcuts.rs`,
  `crates/macos/src/shortcuts/mod.rs` (caller of the changed `show`)

- [ ] **Step 1: Let `OverlayWindow` be placed anywhere**

Replace `show(mtm, content, size, margin)` by

```rust
/// Where an overlay sits in the primary screen's usable area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// At the right edge, centered vertically, this far from the edge.
    Right(f64),
    /// At the bottom, centered horizontally, this far from the edge.
    Bottom(f64),
}

pub fn show(&self, mtm: MainThreadMarker, content: &NSView, size: (f64, f64), place: Place)
```

and compute the origin from the variant with a pure helper
`fn origin(area: (f64, f64, f64, f64), size: (f64, f64), place: Place) -> (f64, f64)`
(AppKit coordinates, origin bottom-left), tested for both variants. The shortcuts
overlay passes `Place::Right(panel::MARGIN)`; its behaviour does not change. Add
`pub fn usable_width(mtm) -> Option<f64>` next to `usable_height`, and

```rust
/// Raises the window above full-screen apps and the Dock.
pub fn float_above_everything(&self) {
    self.window.setLevel(NSStatusWindowLevel);
}

/// Fades the window to `alpha` over `seconds`; with `alpha` 0 it is taken off the
/// screen when the fade ends.
pub fn fade(&self, alpha: f64, seconds: f64)
```

`fade` uses `NSAnimationContext::runAnimationGroup_completionHandler` and the window's
`animator()` proxy, both already used in `ffi/onboarding/window.rs`; copy that pattern.
The completion handler calls `orderOut` only if the window's alpha is still 0, so a
show that starts during a fade-out wins.

- [ ] **Step 2: `draw.rs`**

```rust
/// Draws a placed strip. `icon` gives the bundle path of an app, if it is installed.
pub fn draw(p: &Painter, strip: &Strip, placed: &Placed, icon: &dyn Fn(&str) -> Option<PathBuf>)
```

- The strip: `p.fill(whole, 20.0, Role::Paper)` and a 1-point `Role::Separator` stroke,
  as the shortcuts panel does. (The spec's blur: put the canvas in an
  `NSVisualEffectView` the way `ffi/onboarding/window.rs` builds one, and fill the paper
  at 80% alpha. If the painter has no alpha fill, add `Painter::fill_alpha(rect, radius,
  role, alpha)` next to `fill`.)
- A visible pill: `p.disc`-style accent fill of its rect, radius 12 (`Paint::Accent`;
  add `Painter::fill_paint(rect, radius, Paint)` if only `disc` takes a `Paint`), name
  in `Role::Paper`-contrasting white. Other pills: no fill, name in `Role::Secondary`,
  icons drawn at 70% alpha (wrap in the painter's alpha group if there is one;
  otherwise draw them plainly and keep the dimming to the name).
- Each icon: `p.app_icon(path.as_deref(), rect, &letter)` where `letter` is the first
  character after the last `.` of the bundle ID, upper-cased (pure helper `letter(app_id)`,
  tested: `com.apple.Safari` -> `S`, `` -> `?`).
- A focused app: a 2-point-radius disc centered under its icon, 3 points below.
- `windows > 1`: a 13-point disc at the icon's top-right corner with the number in it
  (`9+` above 9; pure helper `badge(windows) -> Option<String>`, tested for 1, 2, 9, 10).
- `more` and `left_out`: `+N` centered in the chip, `Role::Secondary`.
- A compact pill's count after its name, `Role::Secondary`.

- [ ] **Step 3: The overlay, in `hud/mod.rs`**

```rust
/// The strip's window. Lives on the main thread.
pub struct Hud {
    window: OverlayWindow,
    icons: RefCell<BTreeMap<String, Option<PathBuf>>>,
}

impl Hud {
    pub fn new() -> Result<Self, Error>          // NotMainThread off the main thread
    pub fn show(&self, strip: &Strip)            // place() with usable_width - 2 * MARGIN,
                                                 // Place::Bottom(MARGIN), fade to 1 over 0.12 s
                                                 // only when it was hidden
    pub fn hide(&self)                           // fade to 0 over 0.08 s, then off screen
    pub fn render(&self, strip: &Strip, max_width: f64, dark: bool) -> Option<Vec<u8>>
}
```

Icon paths come from `crate::ffi::settings::app_face(mtm, app_id)` (its `path`), looked
up once per bundle ID and kept in `icons`; `render` takes a fixed lookup that returns
`None`, so snapshots show letter tiles and do not depend on the machine. A redraw while
shown replaces the content view without a fade. `new` calls
`window.float_above_everything()`.

- [ ] **Step 4: `examples/hud.rs`**

`--snapshot <dir>` only; without it print the usage and exit 2 (no preview window in
this example). Renders light and dark of: `usual` (4 workspaces, 2 has focus and a
two-window app), `crowded` (one pill with 9 apps), `small` (width forcing `Fit::Small`),
`compact`, `left-out` (14 workspaces at 700 points), `empty-visible`, `long-name`.
Run it, look at every PNG, fix what looks wrong.

- [ ] **Step 5: Checks and commit**

Shortcuts and onboarding snapshots must be byte-identical before and after.

```bash
cargo test -p micwm-macos
git commit -m "Draw the workspace strip in a click-through overlay"
```

---

### Task 7: The seam and the daemon

**Files:**
- Modify: `crates/micwm/src/seams.rs`, `queue.rs`, `testing.rs`, `dry_run.rs`
- Create: `crates/micwm/src/daemon/hud.rs`
- Modify: `crates/micwm/src/daemon/mod.rs`, `describe.rs`, `indicator.rs`,
  `daemon/tests/mod.rs` (or a new `daemon/tests/hud.rs`)

- [ ] **Step 1: Seam, inputs, fake**

`seams.rs`, in `Desktop`:

```rust
/// Shows the workspace strip, or redraws it; hides it with `None`. The default
/// shows nothing.
fn show_hud(&mut self, strip: Option<&Strip>) {
    let _ = strip;
}

/// Starts the wait before the strip shows: after it, the platform sends
/// [`DaemonInput::HudExpired`](crate::queue::DaemonInput::HudExpired) with
/// `generation`. The default never does.
fn hud_timer(&mut self, generation: u64) {
    let _ = generation;
}
```

`queue.rs`: `Watched(micwm_macos::Watched)` and `HudExpired(u64)`, documented;
`describe.rs` gets a line for each. `FakePlatform` records `huds: Vec<Option<Strip>>`
and `hud_timers: Vec<u64>` with `take_huds()` and `take_hud_timers()`. `DryRun`
forwards both to the real desktop (the strip moves no window).

- [ ] **Step 2: Failing daemon tests** (with `FakePlatform`, in the style of the
  shortcuts-overlay tests; the default test config binds `alt-1`..`alt-9`, check and
  bind them in the test if not)

```rust
#[test] fn holding_the_modifier_starts_the_timer_and_its_end_shows_the_strip()
    // Watched(Modifiers(alt)) -> take_hud_timers() == [g], no hud yet;
    // HudExpired(g) -> take_huds() == [Some(strip)] with the visible workspace's pill
#[test] fn a_key_before_the_timer_ends_keeps_the_strip_away()
#[test] fn a_key_hides_the_strip()                     // [.., None]
#[test] fn releasing_hides_the_strip()
#[test] fn a_workspace_switch_redraws_the_strip()      // shown, Hotkey for workspace 2 ->
                                                       // a second Some with pill "2" visible
#[test] fn an_input_that_changes_nothing_does_not_redraw()
#[test] fn the_strip_stays_away_while_the_shortcuts_show()
#[test] fn the_setting_turns_it_off()                  // config with hud = false: no timer
#[test] fn bindings_without_a_shared_modifier_turn_it_off()
#[test] fn a_reload_that_turns_it_off_hides_the_strip()
#[test] fn stopping_hides_the_strip()
#[test] fn the_strip_counts_windows_and_marks_the_focused_app()
    // two windows of app A and one of B on workspace 1, B focused:
    // apps == [A{windows: 2, focused: false}, B{windows: 1, focused: true}]
```

- [ ] **Step 3: `daemon/hud.rs`**

```rust
//! The workspace strip: the daemon's side of [`crate::hud`].

impl<P: Desktop> Daemon<P> {
    /// Takes in what the monitor saw.
    pub(super) fn watched(&mut self, watched: Watched) {
        let event = match watched {
            Watched::Modifiers(held) => Event::Modifiers(held),
            Watched::Key => Event::Key,
            Watched::Pointer => Event::Pointer,
        };
        self.feed_hud(event);
    }

    /// Takes in the end of a timer.
    pub(super) fn hud_expired(&mut self, generation: u64) {
        self.feed_hud(Event::Expired(generation));
    }

    fn feed_hud(&mut self, event: Event) {
        if let Some(generation) = self.hud.feed(event) {
            self.platform.hud_timer(generation);
        }
    }

    /// Brings the trigger in line with the config, then the screen in line with the
    /// machine. Called after every input.
    pub(super) fn refresh_hud(&mut self) {
        let config = self.world.config();
        let trigger = if config.settings.hud { hud::trigger(config) } else { None };
        if trigger != self.hud.trigger() {
            if config.settings.hud && trigger.is_none() {
                log::info("the workspace strip is off: the workspace bindings share no modifier");
            }
            self.hud.set_trigger(trigger);
        }
        let wanted = (self.hud.is_shown() && self.shortcuts.is_none()).then(|| strip(&self.world));
        if wanted != self.hud_shown {
            self.platform.show_hud(wanted.as_ref());
            self.hud_shown = wanted;
        }
    }
}

/// The strip for a world: the workspaces the menu bar item lists, in its order.
fn strip(world: &World) -> Strip
```

`strip` uses the workspace selection and order of `indicator::of`. Move that part of
`indicator::of` into `pub(super) fn listed(world: &World) -> Vec<WorkspaceView>` and
call it from both. For each workspace walk `tiled` then `floating`; the first window
of an app adds a `PillApp`, later ones add to `windows`; `focused` is true for the app
of `workspace.focused`.

`Daemon` gets `hud: hud::Machine` and `hud_shown: Option<Strip>`. `refresh_hud` is
called in `start` and in `handle` next to `refresh_border`; `dispatch` routes the two
new inputs; `shutdown` hides the strip if `hud_shown.take().is_some()`.

A new machine has no trigger, so a config whose workspace bindings share no modifier
never differs from it and the log line above would never be written. Keep
`hud_trigger_known: bool` on the daemon, false until the first `refresh_hud`, and treat
the first refresh as a change. The test for it: a daemon built with `alt-1` and `cmd-2`
bound to workspaces starts no timer when alt is held.

- [ ] **Step 4: Checks and commit**

```bash
cargo test -p micwm
git commit -m "Show the workspace strip from the daemon"
```

---

### Task 8: The real desktop and the monitor

**Files:**
- Modify: `crates/micwm/src/wiring/desktop.rs`, `crates/micwm/src/wiring/mod.rs`

- [ ] **Step 1: `MacDesktop`**

Add `hud: Option<micwm_macos::hud::Hud>` and implement, following `show_shortcuts`:

```rust
fn show_hud(&mut self, strip: Option<&Strip>) {
    let Some(strip) = strip else {
        if let Some(hud) = &self.hud {
            hud.hide();
        }
        return;
    };
    if self.hud.is_none() {
        match Hud::new() {
            Ok(hud) => self.hud = Some(hud),
            Err(error) => {
                log::warn(&format!("cannot show the workspace strip: {error}"));
                return;
            }
        }
    }
    if let Some(hud) = &self.hud {
        hud.show(strip);
    }
}

fn hud_timer(&mut self, generation: u64) {
    let daemon = self.daemon.clone();
    let timer = thread::Builder::new()
        .name("hud delay".to_owned())
        .spawn(move || {
            thread::sleep(HUD_DELAY);
            // The daemon may be gone by then; nothing is left to show.
            let _ = daemon.send(DaemonInput::HudExpired(generation));
        });
    if let Err(error) = timer {
        log::warn(&format!("the workspace strip will not show: {error}"));
    }
}
```

`HUD_DELAY` is `Duration::from_millis(200)`.

The spec hides the strip at once after a key or the pointer and fades it on release.
The seam has one way to hide, so the strip always fades out, over 80 ms; `Hud::hide`
takes no argument (change Task 6's signature to match). Task 9 writes this into the
spec.

- [ ] **Step 2: Install the monitor in `run_server`**

After the desktop is built, on the main thread:

```rust
/// Passes what the monitor sees on to the daemon, through the gate.
fn watch_input(sender: DaemonSender) -> Option<micwm_macos::InputMonitor> {
    let mtm = micwm_macos::main_thread()?;
    let gate = Cell::new(Gate::default());
    let monitor = micwm_macos::observe_input(mtm, move |watched| {
        let mut current = gate.get();
        let pass = current.pass(watched);
        gate.set(current);
        if pass {
            // The daemon may be stopping; nothing is lost.
            let _ = sender.send(DaemonInput::Watched(watched));
        }
    });
    if monitor.is_none() {
        log::warn("cannot watch the keyboard; the workspace strip stays off");
    }
    monitor
}
```

Use whatever the crate already exposes for the main-thread marker (see how
`ShortcutsOverlay::new` gets it; if `main_thread` is not public, give `observe_input` a
wrapper in `micwm_macos` that returns `None` off the main thread and takes no marker).
Keep the monitor alive for the whole run: move it into the closure of `drive` the way
the server is, or hold it in a local that lives until `run_server` returns.
`run_server` is at 89 lines; put the call in an existing helper if it would pass 100.
Install it for a dry run too: the strip moves nothing.

- [ ] **Step 3: Checks and commit**

```bash
cargo test --workspace && cargo clippy --all-targets --all-features -- -D warnings
git commit -m "Wire the workspace strip to the keyboard monitor"
```

---

### Task 9: Documentation

**Files:** `README.md`, `site/docs.html`, `crates/core/src/lib.rs` (if it lists
settings), `docs/superpowers/specs/2026-12-20-workspace-hud-design.md`

- [ ] **Step 1:** README: a `### Workspace strip` section before `### Settings window`
  (what it shows, the 200 ms hold, what hides it, that the trigger follows the
  `workspace` bindings, how to turn it off in both files and in the window), and `hud`
  in the `settings.json` example and in the `m.set` list. The same in `site/docs.html`.
  Plain wording; avoid: critical, crucial, essential, significant, comprehensive,
  robust, elegant.
- [ ] **Step 2:** Bring the spec in line with what was built (the always-fading hide,
  anything Task 1's hand check changed).
- [ ] **Step 3:** `git commit -m "Describe the workspace strip"`

---

## Final review

One reviewer reads the whole diff against the spec: architecture, code quality, tests,
performance (the monitor's handler runs for every key press in every app; it must do
nothing but the gate's two comparisons when the gate is closed). Findings are fixed
with a test each.

## Manual check (the user)

1. `cargo run -p micwm-macos --example hud -- --snapshot /tmp/hud` and look at the PNGs.
2. With the real daemon running this build: hold alt for a moment; the strip fades in.
   Release; it fades out.
3. Hold alt, press `alt-2`, `alt-3`: the strip stays and the filled pill moves.
4. Hold alt and type a letter that is not bound: the strip goes and stays away until
   alt is released.
5. Hold alt and drag a window (or alt-click in an app): the strip does not appear.
6. Tap alt quickly, and type `alt`-characters in a text field: nothing flashes.
7. Open the shortcuts overlay, hold alt: no strip.
8. Settings window, General, switch "Workspace strip" off: holding alt shows nothing.
   Switch it on again.
9. A native-fullscreen window in front, hold alt: the strip shows above it.
