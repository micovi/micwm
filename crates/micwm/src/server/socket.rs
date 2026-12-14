//! The Unix socket: binding it safely and accepting connections.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, bail};

use super::connection::{self, InFlight};
use super::peer;
use crate::log;
use crate::queue::DaemonSender;

/// How long a stopping server waits for answers still on their way to clients.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

/// Binds the socket at `path` with mode `0600`.
///
/// A socket file left by a daemon that is gone is replaced. A socket that still
/// accepts connections belongs to a running daemon and is left alone.
///
/// # Errors
///
/// When another daemon is running, when `path` is something other than a socket, or
/// when binding fails.
pub fn bind(path: &Path) -> anyhow::Result<UnixListener> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_socket() {
                bail!("{} exists and is not a socket", path.display());
            }
            if UnixStream::connect(path).is_ok() {
                bail!(
                    "another micwm daemon is already running on {}",
                    path.display()
                );
            }
            fs::remove_file(path)
                .with_context(|| format!("removing the stale socket {}", path.display()))?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("checking {}", path.display()));
        }
    }
    let listener =
        UnixListener::bind(path).with_context(|| format!("binding {}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .with_context(|| format!("restricting {}", path.display()))?;
    Ok(listener)
}

/// The listening socket and its accept thread. Each accepted connection of the owner
/// gets a thread of its own; connections of other users are closed at once.
#[derive(Debug)]
pub struct SocketServer {
    path: PathBuf,
    stopping: Arc<AtomicBool>,
    in_flight: Arc<InFlight>,
    accept_thread: Option<JoinHandle<()>>,
}

impl SocketServer {
    /// Binds `path` and starts accepting connections for the user `owner`. Requests go
    /// to `daemon`.
    ///
    /// # Errors
    ///
    /// See [`bind`]; also when the accept thread cannot be started.
    pub fn start(path: &Path, owner: u32, daemon: DaemonSender) -> anyhow::Result<Self> {
        let listener = bind(path)?;
        let stopping = Arc::new(AtomicBool::new(false));
        let in_flight = Arc::new(InFlight::default());
        let accept = Acceptor {
            listener,
            owner,
            daemon,
            stopping: Arc::clone(&stopping),
            in_flight: Arc::clone(&in_flight),
        };
        let accept_thread = thread::Builder::new()
            .name("micwm-socket".to_owned())
            .spawn(move || accept.run())
            .context("starting the socket thread")?;
        Ok(Self {
            path: path.to_path_buf(),
            stopping,
            in_flight,
            accept_thread: Some(accept_thread),
        })
    }

    /// Where the socket is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stops accepting, lets answers already on their way reach their clients, and
    /// removes the socket file. Does nothing the second time.
    pub fn shutdown(&mut self) {
        let Some(accept_thread) = self.accept_thread.take() else {
            return;
        };
        self.stopping.store(true, Ordering::SeqCst);
        // A connection wakes the accept loop so it sees the flag. When the socket file
        // was taken away nothing can wake it; the thread is then left to end with the
        // process instead of being waited for.
        if UnixStream::connect(&self.path).is_err() {
            log::warn("the socket file is gone; not waiting for the socket thread");
        } else if accept_thread.join().is_err() {
            log::warn("the socket thread panicked");
        }
        self.in_flight.wait_idle(DRAIN_TIMEOUT);
        if let Err(error) = fs::remove_file(&self.path) {
            log::warn(&format!("cannot remove {}: {error}", self.path.display()));
        }
    }
}

impl Drop for SocketServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Acceptor {
    listener: UnixListener,
    owner: u32,
    daemon: DaemonSender,
    stopping: Arc<AtomicBool>,
    in_flight: Arc<InFlight>,
}

impl Acceptor {
    fn run(self) {
        for stream in self.listener.incoming() {
            if self.stopping.load(Ordering::SeqCst) {
                return;
            }
            match stream {
                Ok(stream) => self.accept(stream),
                Err(error) => {
                    log::warn(&format!("accepting a connection failed: {error}"));
                    // Out of descriptors, most likely; do not spin.
                    thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    fn accept(&self, stream: UnixStream) {
        if let Err(error) = peer::check_stream(&stream, self.owner) {
            log::warn(&format!("{error:#}"));
            return;
        }
        let daemon = self.daemon.clone();
        let in_flight = Arc::clone(&self.in_flight);
        let spawned = thread::Builder::new()
            .name("micwm-client".to_owned())
            .spawn(move || connection::serve(stream, &daemon, &in_flight));
        if let Err(error) = spawned {
            log::warn(&format!("cannot serve a connection: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};

    use micwm_ipc::{Reply, Response};

    use super::*;
    use crate::queue::{DaemonInput, queue};
    use crate::sys;
    use crate::testing::TempDir;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn bind_creates_a_socket_only_the_owner_can_use() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let _listener = bind(&path).unwrap();
        assert!(fs::metadata(&path).unwrap().file_type().is_socket());
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_stale_socket_file_is_replaced() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        drop(UnixListener::bind(&path).unwrap());
        assert!(path.exists(), "the dead listener left its file");
        let _listener = bind(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
    }

    #[test]
    fn a_live_daemon_keeps_its_socket() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let _live = bind(&path).unwrap();
        let error = bind(&path).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("another micwm daemon is already running"),
            "{error}"
        );
        assert!(path.exists());
    }

    #[test]
    fn a_file_that_is_not_a_socket_is_left_alone() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        fs::write(&path, "precious").unwrap();
        let error = bind(&path).unwrap_err();
        assert!(error.to_string().ends_with("is not a socket"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "precious");
    }

    #[test]
    fn binding_in_a_missing_directory_fails() {
        let dir = TempDir::new();
        let error = bind(&dir.path().join("nope/d.sock")).unwrap_err();
        assert!(error.to_string().starts_with("binding"), "{error}");
    }

    fn ask(path: &Path) -> String {
        let mut stream = UnixStream::connect(path).unwrap();
        stream.write_all(b"{\"type\":\"ls\"}\n").unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap();
        line
    }

    #[test]
    fn the_owner_is_served_and_shutdown_removes_the_socket() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let (sender, inputs) = queue();
        let mut server = SocketServer::start(&path, sys::current_uid(), sender).unwrap();
        assert_eq!(server.path(), path);
        let daemon = thread::spawn(move || {
            let DaemonInput::Request { reply, .. } = inputs.recv().unwrap() else {
                panic!("not a request");
            };
            reply.send(Response::ok(3, Reply::Done)).unwrap();
        });
        assert_eq!(
            ask(&path),
            "{\"revision\":3,\"result\":{\"ok\":{\"type\":\"done\"}}}\n"
        );
        daemon.join().unwrap();
        server.shutdown();
        assert!(!path.exists());
        server.shutdown();
    }

    #[test]
    fn shutdown_does_not_hang_when_the_socket_file_was_taken_away() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let (sender, _inputs) = queue();
        let mut server = SocketServer::start(&path, sys::current_uid(), sender).unwrap();
        fs::remove_file(&path).unwrap();
        server.shutdown();
    }

    #[test]
    fn a_connection_of_another_user_is_closed_without_an_answer() {
        let dir = TempDir::new();
        let path = dir.path().join("d.sock");
        let (sender, inputs) = queue();
        let someone_else = sys::current_uid().wrapping_add(1);
        let _server = SocketServer::start(&path, someone_else, sender).unwrap();
        assert_eq!(ask(&path), "");
        assert!(inputs.try_recv().is_err(), "nothing reached the daemon");
    }
}
