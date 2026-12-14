//! The daemon: one [`World`], changed by one thread, one input at a time.
//!
//! [`Daemon`] has no threads and no socket of its own. Whoever owns it feeds it
//! [`DaemonInput`]s, either with [`Daemon::run`] on a queue or one by one with
//! [`Daemon::handle`]. It is not `Send`-bound: it may live on the main thread next to a
//! platform that must stay there.

pub mod convert;
mod effects;
mod hotkeys;
mod persist;
mod requests;
mod subscribers;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use micwm_core::{Error, Input, Platform, Rect, World};
use micwm_ipc::{ErrorKind, Reply, Response};

pub use self::hotkeys::HotkeyTable;
pub use self::subscribers::Subscribers;
use crate::log;
use crate::queue::DaemonInput;
use crate::seams::{ConfigSource, HotkeySink};
use crate::state_file::{Frames, StateFile};
use crate::whoami::{ParentLookup, ProcParents};

/// The screen assumed when the platform cannot report one at start. The real size
/// arrives later as [`Input::ScreenChanged`].
pub const FALLBACK_SCREEN: Rect = Rect::new(0, 0, 1440, 900);

/// What a daemon needs besides its seams.
#[derive(Debug, Clone)]
pub struct DaemonOptions {
    /// Where parked frames are saved.
    pub state_path: PathBuf,
    /// Whether the Accessibility permission is granted, for `server status`.
    pub accessibility: bool,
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
pub struct Daemon<P: Platform> {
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
    parents: Box<dyn ParentLookup>,
    accessibility: bool,
    phase: Phase,
}

impl<P: Platform> Daemon<P> {
    /// Builds the daemon: loads the config (the source's fallback when it is invalid;
    /// the error then shows in `server status`), reads the
    /// screen, and registers the hotkeys of the default mode. No window is touched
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
        let screen = match platform.screen() {
            Ok(screen) => screen,
            Err(error) => {
                log::warn(&format!("cannot read the screen: {error}"));
                FALLBACK_SCREEN
            }
        };
        let mut daemon = Self {
            world: World::new(loaded, screen),
            platform,
            config,
            config_error,
            hotkeys: HotkeyTable::new(hotkeys),
            subscribers: Subscribers::default(),
            state: StateFile::new(options.state_path),
            saved: Frames::new(),
            unrecovered: Frames::new(),
            parents: Box::new(ProcParents),
            accessibility: options.accessibility,
            phase: Phase::Running,
        };
        daemon.hotkeys.sync(&daemon.world);
        daemon
    }

    /// Takes over the desktop: first moves windows that a crashed run left parked back
    /// on screen, using the state file, then sweeps the platform for every window.
    pub fn start(&mut self) {
        self.recover();
        if let Err(error) = self.sweep() {
            log::warn(&format!("the first sweep failed: {error}"));
        }
    }

    /// Handles one input. After [`Flow::Stop`] every further input is dropped.
    pub fn handle(&mut self, input: DaemonInput) -> Flow {
        if self.phase == Phase::Stopped {
            return Flow::Stop;
        }
        match input {
            DaemonInput::Platform(input) => {
                self.apply_logged(input);
                Flow::Continue
            }
            DaemonInput::Hotkey(id) => {
                self.hotkey(id);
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
            DaemonInput::Shutdown => {
                self.shutdown();
                Flow::Stop
            }
        }
    }

    /// Handles inputs from a queue until the daemon stops. Blocks the calling thread.
    /// When every sender is gone the daemon shuts down as if asked to.
    pub fn run(&mut self, inputs: &Receiver<DaemonInput>) {
        loop {
            let Ok(input) = inputs.recv() else {
                self.shutdown();
                return;
            };
            if self.handle(input) == Flow::Stop {
                return;
            }
        }
    }

    /// Stops the daemon: writes the on-screen frame of every parked window, deletes the
    /// state file (it keeps the windows that could not be reached), releases the
    /// hotkeys, and ends every event stream. Does nothing the second time.
    pub fn shutdown(&mut self) {
        if self.phase == Phase::Stopped {
            return;
        }
        self.phase = Phase::Stopped;
        self.restore_parked();
        self.hotkeys.clear();
        self.subscribers.clear();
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

    /// Updates the Accessibility flag shown by `server status`.
    pub const fn set_accessibility(&mut self, trusted: bool) {
        self.accessibility = trusted;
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
    /// the state file in line with the new state.
    fn apply(&mut self, input: Input) -> Result<(), Error> {
        let effects = self.world.apply(input)?;
        self.perform(effects);
        self.hotkeys.sync(&self.world);
        self.persist();
        Ok(())
    }

    fn apply_logged(&mut self, input: Input) {
        if let Err(error) = self.apply(input) {
            log::warn(&format!("input rejected: {error}"));
        }
    }

    fn hotkey(&mut self, id: u32) {
        let Some(command) = self.hotkeys.command(id).cloned() else {
            return;
        };
        let text = command.to_string();
        if let Err(error) = self.apply(Input::Command(command)) {
            log::warn(&format!("hotkey `{text}` failed: {error}"));
        }
    }
}

impl<P: Platform> Drop for Daemon<P> {
    /// A daemon that goes away without being stopped still puts parked windows back.
    fn drop(&mut self) {
        self.shutdown();
    }
}
