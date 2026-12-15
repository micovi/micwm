//! The daemon behind its socket: what `micwm server run` runs.
//!
//! # Threads
//!
//! - One thread owns the [`Daemon`] and is the only one that touches the model. It is
//!   whichever thread calls [`Server::run`] or [`Server::pump`].
//! - `micwm-socket` accepts connections; each connection gets a `micwm-client` thread
//!   that turns request lines into [`DaemonInput`]s and
//!   waits for the answer.
//! - `micwm-signals` turns SIGINT and SIGTERM into a shutdown input
//!   ([`signals::forward_shutdown`]).
//!
//! Everything meets in one queue ([`crate::queue`]).
//!
//! # Two ways to drive it
//!
//! [`run_server`] blocks the calling thread in the daemon loop. Use it when the
//! platform can be called from that thread.
//!
//! When the main thread belongs to a run loop, as on macOS, create the queue with
//! [`queue_with_waker`](crate::queue::queue_with_waker), bind with [`Bound::bind`],
//! start with [`Bound::start`], and call [`Server::pump`] from the run loop each time
//! the waker fired. `pump` never blocks. Stop the run loop when it returns
//! [`Flow::Stop`].

mod connection;
pub mod peer;
pub mod socket;
#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use anyhow::Context;

use self::socket::SocketServer;
use crate::daemon::{Daemon, DaemonOptions, Flow};
use crate::queue::{DaemonInput, DaemonSender, queue};
use crate::seams::{ConfigSource, Desktop, HotkeySink};
use crate::{signals, state_file, sys};

/// Where a server keeps its socket, its state file, and its layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerPaths {
    /// The Unix socket clients connect to.
    pub socket: PathBuf,
    /// The file that holds the frames of parked windows.
    pub state: PathBuf,
    /// The file that holds the arrangement of workspaces and windows, for a restart.
    pub layout: PathBuf,
}

/// The name of the layout file, in the directory of the state file.
pub const LAYOUT_FILE: &str = "layout.json";

/// The environment variable that names the socket, for a second instance or a test.
pub const SOCKET_ENV: &str = "MICWM_SOCKET";
/// The environment variable that names the state file.
pub const STATE_ENV: &str = "MICWM_STATE";

/// The path an environment variable names. An empty value counts as unset.
fn path_from(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|value| !value.is_empty()).map(PathBuf::from)
}

impl ServerPaths {
    /// The socket of the current user: the path in `MICWM_SOCKET` when set, otherwise
    /// `micwm-<uid>.sock` in the per-user temporary directory the system reports
    /// ([`micwm_ipc::runtime_dir`]). The daemon and the client both use this, and they
    /// agree also when one was started by launchd and the other in a shell.
    #[must_use]
    pub fn socket_for_current_user() -> PathBuf {
        path_from(std::env::var_os(SOCKET_ENV)).unwrap_or_else(|| {
            let dir = micwm_ipc::runtime_dir(sys::user_temp_dir(), std::env::var_os("TMPDIR"));
            micwm_ipc::socket_path_in(&dir, sys::current_uid())
        })
    }

    /// The paths of the current user: the socket from
    /// [`ServerPaths::socket_for_current_user`], the state file from `MICWM_STATE`
    /// when set, otherwise from [`state_file::default_path`], and the layout file
    /// ([`LAYOUT_FILE`]) in the state file's directory.
    ///
    /// # Errors
    ///
    /// When neither `MICWM_STATE`, `XDG_STATE_HOME`, nor `HOME` says where state goes.
    pub fn for_current_user() -> anyhow::Result<Self> {
        let xdg = std::env::var_os("XDG_STATE_HOME");
        let home = std::env::var_os("HOME");
        let state = Self::state_from(std::env::var_os(STATE_ENV), xdg.as_deref(), home.as_deref())?;
        Ok(Self::with_state(Self::socket_for_current_user(), state))
    }

    /// The paths for a socket and a state file, with the layout file next to the state
    /// file.
    #[must_use]
    pub fn with_state(socket: PathBuf, state: PathBuf) -> Self {
        let layout = state.with_file_name(LAYOUT_FILE);
        Self {
            socket,
            state,
            layout,
        }
    }

    fn state_from(
        named: Option<OsString>,
        xdg: Option<&OsStr>,
        home: Option<&OsStr>,
    ) -> anyhow::Result<PathBuf> {
        if let Some(path) = path_from(named) {
            return Ok(path);
        }
        state_file::default_path(xdg, home)
            .context("cannot place the state file: set HOME, XDG_STATE_HOME, or MICWM_STATE")
    }

    /// The same socket with a state file and a layout file of its own, so that a dry
    /// run, which only pretends to move windows, can neither use up nor overwrite the
    /// frames and the arrangement a real run saved.
    #[must_use]
    pub fn for_dry_run(mut self) -> Self {
        for path in [&mut self.state, &mut self.layout] {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".dry-run");
            path.set_file_name(name);
        }
        self
    }
}

/// The seams of one server: everything the integrator provides.
pub struct ServerSetup<P: Desktop> {
    /// The window system.
    pub platform: P,
    /// Where the config comes from, at start and on `reload`.
    pub config: Box<dyn ConfigSource>,
    /// Where the active mode's key bindings go.
    pub hotkeys: Box<dyn HotkeySink>,
}

/// A bound socket waiting for its daemon. Clients can already connect; their requests
/// wait in the queue until the server is started.
#[derive(Debug)]
pub struct Bound {
    socket: SocketServer,
    inputs: Receiver<DaemonInput>,
    paths: ServerPaths,
}

/// A running daemon with its socket.
pub struct Server<P: Desktop> {
    daemon: Daemon<P>,
    inputs: Receiver<DaemonInput>,
    socket: SocketServer,
}

impl<P: Desktop> Server<P> {
    /// Handles everything that is queued, then lets the daemon
    /// [settle](Daemon::settle), and returns without waiting. Call it from the thread
    /// that owns the server whenever the queue's waker fired.
    pub fn pump(&mut self) -> Flow {
        if self.daemon.is_stopped() {
            return Flow::Stop;
        }
        loop {
            match self.inputs.try_recv() {
                Ok(input) => {
                    if self.daemon.handle(input) == Flow::Stop {
                        return self.stop();
                    }
                }
                Err(TryRecvError::Empty) => {
                    self.daemon.settle();
                    return Flow::Continue;
                }
                Err(TryRecvError::Disconnected) => return self.stop(),
            }
        }
    }

    /// Handles inputs until the daemon stops. Blocks the calling thread.
    pub fn run(mut self) {
        self.daemon.run(&self.inputs);
        self.stop();
    }

    /// Restores parked windows if that has not happened yet and closes the socket.
    fn stop(&mut self) -> Flow {
        self.daemon.shutdown();
        // Requests that came too late get no answer; dropping them tells their
        // connections so, instead of leaving them waiting.
        while self.inputs.try_recv().is_ok() {}
        self.socket.shutdown();
        Flow::Stop
    }

    /// The daemon, for queries.
    #[must_use]
    pub const fn daemon(&self) -> &Daemon<P> {
        &self.daemon
    }

    /// The daemon, for example to replace the process table `whoami` uses.
    pub const fn daemon_mut(&mut self) -> &mut Daemon<P> {
        &mut self.daemon
    }
}

impl Bound {
    /// Binds the socket and starts accepting connections. This is the step that
    /// notices another running daemon, so do it before building the platform.
    /// `inputs` must be the receiving end of the queue `sender` feeds.
    ///
    /// # Errors
    ///
    /// When another daemon is running or the socket cannot be bound.
    pub fn bind(
        paths: &ServerPaths,
        sender: &DaemonSender,
        inputs: Receiver<DaemonInput>,
    ) -> anyhow::Result<Self> {
        let socket = SocketServer::start(&paths.socket, sys::current_uid(), sender.clone())?;
        Ok(Self {
            socket,
            inputs,
            paths: paths.clone(),
        })
    }

    /// Builds the daemon and lets it take over: the saved layout is read, crash
    /// recovery from the state file, then the first sweep. Call it on the thread that will run or pump the server.
    pub fn start<P: Desktop>(self, setup: ServerSetup<P>) -> Server<P> {
        let options = DaemonOptions {
            state_path: self.paths.state,
            layout_path: self.paths.layout,
        };
        let mut daemon = Daemon::new(setup.platform, setup.config, setup.hotkeys, options);
        daemon.start();
        Server {
            daemon,
            inputs: self.inputs,
            socket: self.socket,
        }
    }
}

/// Runs a server on the calling thread until `stop`, SIGINT, or SIGTERM.
///
/// The socket is bound first, so a second daemon fails before `build` creates the
/// platform. `build` gets the queue's sender to hand to the platform (window events
/// through [`DaemonSender::platform`] or [`DaemonSender::platform_inputs`]) and to the
/// hotkey callback ([`DaemonSender::hotkey`]).
///
/// # Errors
///
/// When the socket cannot be bound, the signal handler cannot be installed, or `build`
/// fails. Nothing has touched a window in any of these cases.
pub fn run_server<P: Desktop>(
    paths: &ServerPaths,
    build: impl FnOnce(&DaemonSender) -> anyhow::Result<ServerSetup<P>>,
) -> anyhow::Result<()> {
    let (sender, inputs) = queue();
    let bound = Bound::bind(paths, &sender, inputs)?;
    signals::forward_shutdown(&sender).context("installing the signal handler")?;
    let setup = build(&sender)?;
    drop(sender);
    bound.start(setup).run();
    Ok(())
}
