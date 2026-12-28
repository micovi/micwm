//! The daemon: one [`World`], changed by one thread, one input at a time.
//!
//! [`Daemon`] has no threads and no socket of its own. Whoever owns it feeds it
//! [`DaemonInput`]s, either with [`Daemon::run`] on a queue or one by one with
//! [`Daemon::handle`]. It is not `Send`-bound: it may live on the main thread next to a
//! platform that must stay there.

pub mod convert;
mod describe;
mod effects;
mod hotkeys;
mod hud;
mod indicator;
mod layout;
mod persist;
mod requests;
mod subscribers;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use micwm_core::{Command, Config, Effect, Error, Input, MonitorInfo, Rect, World};
use micwm_ipc::{ErrorKind, Reply, Response};

pub use self::hotkeys::HotkeyTable;
use self::layout::Arrangement;
pub use self::subscribers::Subscribers;
use crate::layout_file::LayoutFile;
use crate::log;
use crate::queue::DaemonInput;
use crate::seams::{
    Border, ConfigSource, Desktop, DesktopStatus, HotkeySink, Indicator, Shortcuts, SweepReason,
};
use crate::state_file::{Frames, StateFile};
use crate::whoami::{ParentLookup, ProcParents};

/// The usable area of the one monitor assumed when the platform cannot report its
/// monitors at start. The real ones arrive later as [`Input::MonitorsChanged`].
pub const FALLBACK_SCREEN: Rect = Rect::new(0, 0, 1440, 900);

/// The monitors the platform reports at start, else one monitor of
/// [`FALLBACK_SCREEN`].
fn monitors_at_start<P: Desktop>(platform: &P) -> Vec<MonitorInfo> {
    match effects::read_monitors(platform) {
        Ok(list) => list,
        Err(error) => {
            log::warn(&format!("cannot read the displays: {error}"));
            vec![MonitorInfo::primary(FALLBACK_SCREEN)]
        }
    }
}

/// A world without windows on these monitors.
fn world_on(config: Config, monitors: Vec<MonitorInfo>) -> World {
    let primary = monitors
        .get(micwm_core::monitor::primary(&monitors))
        .cloned()
        .unwrap_or_else(|| MonitorInfo::primary(FALLBACK_SCREEN));
    let mut world = World::new(config, primary);
    // Nothing to carry out: there is no window to place and no subscriber to tell.
    if let Err(error) = world.apply(Input::MonitorsChanged(monitors)) {
        log::warn(&format!("monitors rejected: {error}"));
    }
    world
}

/// How long a stopping daemon waits for the platform to carry out the frame writes
/// that put parked windows back.
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(3);

/// What a daemon needs besides its seams.
#[derive(Debug, Clone)]
pub struct DaemonOptions {
    /// Where parked frames are saved.
    pub state_path: PathBuf,
    /// Where the arrangement of workspaces and windows is kept for a restart.
    pub layout_path: PathBuf,
}

/// Whether the daemon keeps going after an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Feed the next input.
    Continue,
    /// The daemon stopped: parked windows are back on screen and nothing more will be
    /// handled.
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    Stopped,
}

/// Owns the model and carries out what it decides.
pub struct Daemon<P: Desktop> {
    pub(crate) update_boot: Option<u64>,
    pub(crate) updates: Option<crate::update::Controller>,
    world: World,
    platform: P,
    config: Box<dyn ConfigSource>,
    /// The error of the last config load, while the active config is not the file's.
    config_error: Option<String>,
    hotkeys: HotkeyTable,
    subscribers: Subscribers,
    state: StateFile,
    /// What the state file holds now.
    saved: Frames,
    /// Frames from a previous run that could not be written back yet.
    unrecovered: Frames,
    /// Frames from a previous run, until the first list of all windows was handled.
    /// The platform may still describe these windows at the parking corner.
    recovering: Frames,
    parents: Box<dyn ParentLookup>,
    phase: Phase,
    shutdown_saved: bool,
    /// The text last given to [`Desktop::show_indicator`].
    indicator: Option<Indicator>,
    /// The border last given to [`Desktop::show_border`].
    border: Option<Border>,
    /// The generation of the shortcuts overlay on screen, if it is.
    shortcuts: Option<u64>,
    /// The generation the next overlay gets.
    next_shortcuts: u64,
    /// Whether the workspace strip belongs on screen.
    hud: crate::hud::Machine,
    /// What the strip's trigger was last worked out to be; `None` before the first
    /// time.
    hud_wanted: Option<hud::Wanted>,
    /// Whether the platform was last asked to watch the keyboard for the strip.
    hud_watching: bool,
    /// The strip last given to [`Desktop::show_hud`] and its area, while it is on
    /// screen.
    hud_shown: Option<(micwm_macos::hud::Strip, micwm_core::Rect)>,
    /// Where the arrangement is kept, and whether it is restored or saved now.
    layout: LayoutFile,
    arrangement: Arrangement,
    /// The platform failures already logged.
    failures_logged: BTreeSet<String>,
}

impl<P: Desktop> Daemon<P> {
    /// Builds the daemon: loads the config (the source's fallback when it is invalid;
    /// the error then shows in `server status`), reads the
    /// monitors, and registers the hotkeys of the default mode. No window is touched
    /// until [`Daemon::start`].
    pub fn new(
        platform: P,
        config: Box<dyn ConfigSource>,
        hotkeys: Box<dyn HotkeySink>,
        options: DaemonOptions,
    ) -> Self {
        let (loaded, config_error) = match config.load() {
            Ok(loaded) => (loaded, None),
            Err(message) => {
                log::warn(&format!("invalid config, using the defaults: {message}"));
                (config.fallback(), Some(message))
            }
        };
        let mut daemon = Self {
            update_boot: None,
            updates: None,
            world: world_on(loaded, monitors_at_start(&platform)),
            platform,
            config,
            config_error,
            hotkeys: HotkeyTable::new(hotkeys),
            subscribers: Subscribers::default(),
            state: StateFile::new(options.state_path),
            saved: Frames::new(),
            unrecovered: Frames::new(),
            recovering: Frames::new(),
            parents: Box::new(ProcParents),
            phase: Phase::Running,
            shutdown_saved: false,
            indicator: None,
            border: None,
            shortcuts: None,
            next_shortcuts: 1,
            hud: crate::hud::Machine::default(),
            hud_wanted: None,
            hud_watching: false,
            hud_shown: None,
            layout: LayoutFile::new(options.layout_path),
            arrangement: Arrangement::Waiting(None),
            failures_logged: BTreeSet::new(),
        };
        daemon.hotkeys.sync(&daemon.world);
        daemon
    }

    /// Takes over the desktop: reads the arrangement a previous run saved, moves
    /// windows that a crashed run left parked back on screen, using the state file,
    /// then asks the platform for every window. The first list of all windows restores
    /// the saved arrangement.
    pub fn start(&mut self) {
        self.load_layout();
        self.recover();
        if let Err(error) = self.sweep(SweepReason::Start) {
            log::warn(&format!("the first sweep failed: {error}"));
        }
        self.refresh_indicator();
        self.refresh_border();
        self.refresh_hud();
    }

    /// Handles one input. After [`Flow::Stop`] every further input is dropped.
    pub fn handle(&mut self, input: DaemonInput) -> Flow {
        if self.phase == Phase::Stopped {
            return Flow::Stop;
        }
        log::debug(|| format!("input: {}", describe::input(&input)));
        let flow = self.dispatch(input);
        if flow == Flow::Continue {
            self.refresh_indicator();
            self.refresh_border();
            self.refresh_hud();
        }
        flow
    }

    /// Shows the workspaces in use and the config error when they differ from what is
    /// on display.
    fn refresh_indicator(&mut self) {
        let mut indicator = indicator::of(&self.world, self.config_error.as_deref());
        if let Some(worker) = &self.updates {
            indicator.update = worker.display.clone();
        }
        if self.indicator.as_ref() != Some(&indicator) {
            self.platform.show_indicator(&indicator);
            self.indicator = Some(indicator);
        }
    }

    /// Shows the ring around the focused window, when the config asks for one, if it
    /// differs from what is on display.
    fn refresh_border(&mut self) {
        let border = self.world.config().settings.border.and_then(|style| {
            let (window, frame) = self.world.focus_frame()?;
            Some(Border {
                window,
                frame,
                style,
            })
        });
        if border != self.border {
            self.platform.show_border(border.as_ref());
            self.border = border;
        }
    }

    fn dispatch(&mut self, input: DaemonInput) -> Flow {
        match input {
            DaemonInput::CheckUpdates => self.menu_update(micwm_ipc::UpdateAction::Check, None),
            DaemonInput::Install(version) => {
                self.menu_update(micwm_ipc::UpdateAction::Install, Some(version))
            }
            DaemonInput::Update(event) => self.update_event(event),
            DaemonInput::Platform(input) => {
                self.platform_input(input);
                Flow::Continue
            }
            DaemonInput::Hotkey(id) => {
                self.hotkey(id);
                Flow::Continue
            }
            DaemonInput::Command(command) => {
                let text = command.to_string();
                if let Err(error) = self.apply(Input::Command(command)) {
                    log::warn(&format!("`{text}` failed: {error}"));
                }
                Flow::Continue
            }
            DaemonInput::Request { request, reply } => {
                let (response, flow) = self.answer(request);
                // A client that hung up does not need its answer.
                let _ = reply.send(response);
                flow
            }
            DaemonInput::Rejected { message, reply } => {
                let response = Response::error(self.revision(), ErrorKind::Protocol, message);
                let _ = reply.send(response);
                Flow::Continue
            }
            DaemonInput::Subscribe { events, reply } => {
                self.subscribers.add(events);
                let _ = reply.send(Response::ok(self.revision(), Reply::Done));
                Flow::Continue
            }
            DaemonInput::ShortcutsExpired(generation) => {
                if self.shortcuts == Some(generation) {
                    self.hide_shortcuts();
                }
                Flow::Continue
            }
            DaemonInput::Watched(watched) => {
                self.watched(watched);
                Flow::Continue
            }
            DaemonInput::HudExpired(generation) => {
                self.hud_expired(generation);
                Flow::Continue
            }
            DaemonInput::Shutdown => {
                self.shutdown();
                Flow::Stop
            }
        }
    }

    fn menu_update(&mut self, action: micwm_ipc::UpdateAction, offer: Option<String>) -> Flow {
        if let Err(error) = self.update(action, None, offer) {
            log::warn(&error.to_string());
            let mut shown = indicator::of(&self.world, self.config_error.as_deref());
            shown.update = crate::seams::UpdateDisplay::Failed(action, error.to_string());
            self.platform.show_indicator(&shown);
        }
        Flow::Continue
    }

    fn update_event(&mut self, event: crate::update::Event) -> Flow {
        let Some(controller) = self.updates.as_mut() else {
            return Flow::Continue;
        };
        controller.observe(event);
        let handoff = controller.handoff.clone();
        if handoff.borrow().is_none() {
            return Flow::Continue;
        }
        self.shutdown();
        if let Some((_, saved)) = handoff.borrow_mut().as_mut() {
            *saved = self.shutdown_saved;
        }
        Flow::Stop
    }

    pub(crate) fn update_policy(&self) -> micwm_core::UpdateCheck {
        if self.config_error.is_some() {
            return micwm_core::UpdateCheck::Manual;
        }
        self.world.config().settings.update_check
    }

    /// Handles inputs from a queue until the daemon stops. Blocks the calling thread.
    /// Whenever the queue runs empty the daemon [settles](Daemon::settle). When every
    /// sender is gone the daemon shuts down as if asked to.
    pub fn run(&mut self, inputs: &Receiver<DaemonInput>) {
        loop {
            let Ok(input) = inputs.recv() else {
                self.shutdown();
                return;
            };
            if self.handle(input) == Flow::Stop {
                return;
            }
            for input in inputs.try_iter() {
                if self.handle(input) == Flow::Stop {
                    return;
                }
            }
            self.settle();
        }
    }

    /// What is done once per burst of inputs, when the queue ran empty: saves the
    /// arrangement if it changed and logs failures of the window system not seen
    /// before.
    pub fn settle(&mut self) {
        self.save_layout();
        self.log_new_failures();
    }

    /// Stops the daemon: writes the on-screen frame of every parked window and waits
    /// for the platform to carry the writes out, deletes the state file (it keeps the
    /// windows that could not be reached), releases the hotkeys, and ends every event
    /// stream. Does nothing the second time.
    pub fn shutdown(&mut self) {
        if self.phase == Phase::Stopped {
            return;
        }
        self.phase = Phase::Stopped;
        self.shutdown_saved = self.save_layout();
        log::info("stopping: putting parked windows back on screen");
        self.shutdown_saved &= self.restore_parked();
        self.hotkeys.clear();
        self.subscribers.clear();
        if self.border.take().is_some() {
            self.platform.show_border(None);
        }
        if self.shortcuts.take().is_some() {
            self.platform.show_shortcuts(None, 0);
        }
        if self.hud_shown.take().is_some() {
            self.platform.show_hud(None);
        }
        self.watch_keyboard(false);
    }

    /// Shows the shortcuts overlay, or hides it when it is shown.
    pub(super) fn toggle_shortcuts(&mut self) {
        if self.shortcuts.is_some() {
            self.hide_shortcuts();
            return;
        }
        let generation = self.next_shortcuts;
        self.next_shortcuts = generation.wrapping_add(1).max(1);
        let sheet = crate::onboarding::keys::cheatsheet(self.world.config(), self.world.mode());
        let shortcuts = Shortcuts {
            sheet: &sheet,
            area: self.world.focused_monitor().info.usable,
        };
        self.platform.show_shortcuts(Some(shortcuts), generation);
        self.shortcuts = Some(generation);
        self.hotkeys.set_dismiss(true);
        self.hotkeys.sync(&self.world);
    }

    fn hide_shortcuts(&mut self) {
        self.shortcuts = None;
        self.platform.show_shortcuts(None, 0);
        self.hotkeys.set_dismiss(false);
        self.hotkeys.sync(&self.world);
    }

    /// Whether the daemon stopped. A stopped daemon handles nothing.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.phase == Phase::Stopped
    }

    /// The model, for queries.
    #[must_use]
    pub const fn world(&self) -> &World {
        &self.world
    }

    /// How the window system is doing right now.
    #[must_use]
    pub fn desktop_status(&self) -> DesktopStatus {
        self.platform.status()
    }

    /// Replaces the process table used by `whoami`.
    pub fn set_parent_lookup(&mut self, parents: Box<dyn ParentLookup>) {
        self.parents = parents;
    }

    /// How many clients follow the event stream.
    #[must_use]
    pub const fn subscriber_count(&self) -> usize {
        self.subscribers.len()
    }

    const fn revision(&self) -> u64 {
        self.world.revision().0
    }

    /// Applies an input to the model, carries out the effects, and brings hotkeys and
    /// the state file in line with the new state. The state file learns about windows
    /// that are about to be parked before the first frame is written.
    fn apply(&mut self, input: Input) -> Result<(), Error> {
        let effects = self.world.apply(input)?;
        self.carry_out(effects);
        Ok(())
    }

    /// Carries out what the model decided, with the state file ahead of every write.
    fn carry_out(&mut self, effects: Vec<Effect>) {
        self.persist_ahead();
        self.perform(effects);
        self.hotkeys.sync(&self.world);
        self.persist();
    }

    /// Handles what the window system reported. A list of all windows is also the
    /// moment to retry frames a crashed run left behind: the platform now knows its
    /// windows, which it may not have at start (no permission yet, or a slow app).
    /// The first such list restores the saved arrangement, after the frames of a
    /// crashed run were written back, so a window the arrangement keeps on a hidden
    /// workspace is parked again and every other one is on screen.
    fn platform_input(&mut self, mut input: Input) {
        match &mut input {
            Input::Sweep(windows) => {
                self.retry_recovery();
                for window in windows.iter_mut() {
                    self.describe_recovered(window);
                }
                self.recovering.clear();
                if self.arrangement.is_waiting() {
                    let saved = self.arrangement.take_saved();
                    self.first_sweep(saved, std::mem::take(windows));
                    return;
                }
            }
            Input::WindowAppeared(window) => self.describe_recovered(window),
            Input::WindowGone(_)
            | Input::WindowFocused(_)
            | Input::NativeStateChanged { .. }
            | Input::FrameObserved { .. }
            | Input::WindowSettled { .. }
            | Input::PointerReleased
            | Input::MonitorsChanged(_)
            | Input::LockChanged(_)
            | Input::Command(_)
            | Input::ConfigLoaded(_) => {}
        }
        self.apply_logged(input);
    }

    fn apply_logged(&mut self, input: Input) {
        if let Err(error) = self.apply(input) {
            log::warn(&format!("input rejected: {error}"));
        }
    }

    fn hotkey(&mut self, id: u32) {
        let Some(command) = self.hotkeys.command(id).cloned() else {
            log::debug(|| format!("hotkey {id} is no longer bound"));
            return;
        };
        let text = command.to_string();
        log::debug(|| format!("hotkey {id}: {text}"));
        // Any other key closes the overlay before it does its own work.
        if self.shortcuts.is_some() && command != Command::Shortcuts {
            self.hide_shortcuts();
        }
        if let Err(error) = self.apply(Input::Command(command)) {
            log::warn(&format!("hotkey `{text}` failed: {error}"));
        }
    }
}

impl<P: Desktop> Drop for Daemon<P> {
    /// A daemon that goes away without being stopped still puts parked windows back.
    fn drop(&mut self) {
        self.shutdown();
    }
}
