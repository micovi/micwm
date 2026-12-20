//! The one queue every daemon input goes through.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;

use micwm_core::{Command, Input};
use micwm_ipc::{Event, Request, Response};

/// Something the daemon must handle. Inputs are handled one at a time, in queue order.
#[derive(Debug)]
pub enum DaemonInput {
    /// Release worker progress, processed on the main thread.
    Update(crate::update::Event),
    /// An update window or menu check.
    CheckUpdates,
    /// An install click pins the version that was offered.
    Install(String),
    /// The window system reported something.
    Platform(Input),
    /// A registered hotkey was pressed; the ID is the one given to the
    /// [`HotkeySink`](crate::seams::HotkeySink).
    Hotkey(u32),
    /// A command from the user that has no client to answer, such as a click on the
    /// menu bar item. A failure is logged.
    Command(Command),
    /// A client asked for something. The answer goes to `reply`.
    Request {
        /// The request.
        request: Request,
        /// Where the response goes.
        reply: Sender<Response>,
    },
    /// A client sent a line that is not a request. Answered with a protocol error.
    Rejected {
        /// Why the line was rejected.
        message: String,
        /// Where the response goes.
        reply: Sender<Response>,
    },
    /// A client subscribed to events. After the response, every event goes to `events`
    /// until its receiver is dropped or falls [`EVENT_BUFFER`] events behind.
    Subscribe {
        /// Where events go.
        events: SyncSender<Event>,
        /// Where the response goes.
        reply: Sender<Response>,
    },
    /// The shortcuts overlay shown with this generation timed out.
    ShortcutsExpired(u64),
    /// The keyboard monitor saw a modifier change, or the first key or pointer press
    /// after one.
    Watched(micwm_macos::Watched),
    /// The wait before the workspace strip shows, started with this generation, ended.
    HudExpired(u64),
    /// Put parked windows back and stop (SIGINT, SIGTERM).
    Shutdown,
}

/// How many events may wait for one subscriber before it is dropped.
pub const EVENT_BUFFER: usize = 1024;

/// The daemon is gone; the input was not delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disconnected;

impl fmt::Display for Disconnected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the daemon is not running")
    }
}

impl std::error::Error for Disconnected {}

type Waker = Arc<dyn Fn() + Send + Sync>;

/// The sending side of the daemon's queue. Cheap to clone; usable from any thread.
#[derive(Clone)]
pub struct DaemonSender {
    tx: Sender<DaemonInput>,
    waker: Option<Waker>,
}

impl fmt::Debug for DaemonSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DaemonSender")
            .field("waker", &self.waker.is_some())
            .finish_non_exhaustive()
    }
}

impl DaemonSender {
    /// Queues an input and wakes the daemon's thread if a waker was given.
    ///
    /// # Errors
    ///
    /// [`Disconnected`] when the daemon is gone.
    pub fn send(&self, input: DaemonInput) -> Result<(), Disconnected> {
        self.tx.send(input).map_err(|_| Disconnected)?;
        if let Some(waker) = &self.waker {
            waker();
        }
        Ok(())
    }

    /// Queues a platform input.
    ///
    /// # Errors
    ///
    /// [`Disconnected`] when the daemon is gone.
    pub fn platform(&self, input: Input) -> Result<(), Disconnected> {
        self.send(DaemonInput::Platform(input))
    }

    /// Queues a hotkey press.
    ///
    /// # Errors
    ///
    /// [`Disconnected`] when the daemon is gone.
    pub fn hotkey(&self, id: u32) -> Result<(), Disconnected> {
        self.send(DaemonInput::Hotkey(id))
    }

    /// Queues a shutdown.
    ///
    /// # Errors
    ///
    /// [`Disconnected`] when the daemon is gone.
    pub fn shutdown(&self) -> Result<(), Disconnected> {
        self.send(DaemonInput::Shutdown)
    }

    /// A plain channel of core inputs for a platform backend that takes a
    /// `Sender<Input>`. A small thread forwards them into the queue; it ends when every
    /// clone of the returned sender is dropped or the daemon is gone.
    ///
    /// # Errors
    ///
    /// The OS error when the thread cannot be started.
    pub fn platform_inputs(&self) -> io::Result<Sender<Input>> {
        let (tx, rx) = mpsc::channel::<Input>();
        let sender = self.clone();
        thread::Builder::new()
            .name("micwm-inputs".to_owned())
            .spawn(move || {
                for input in rx {
                    if sender.platform(input).is_err() {
                        break;
                    }
                }
            })?;
        Ok(tx)
    }
}

/// A queue for a daemon that blocks on it in its own loop
/// ([`Server::run`](crate::server::Server::run)).
#[must_use]
pub fn queue() -> (DaemonSender, Receiver<DaemonInput>) {
    let (tx, rx) = mpsc::channel();
    (DaemonSender { tx, waker: None }, rx)
}

/// A queue for a daemon that is pumped from another loop
/// ([`Server::pump`](crate::server::Server::pump)), such as the main run loop on macOS.
/// `waker` runs on the sending thread after every send and must make that loop call
/// `pump` soon; it must not block.
#[must_use]
pub fn queue_with_waker(
    waker: impl Fn() + Send + Sync + 'static,
) -> (DaemonSender, Receiver<DaemonInput>) {
    let (tx, rx) = mpsc::channel();
    let waker: Waker = Arc::new(waker);
    (
        DaemonSender {
            tx,
            waker: Some(waker),
        },
        rx,
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use micwm_core::WindowId;

    use super::*;

    #[test]
    fn inputs_arrive_in_order_and_the_waker_runs_per_send() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&wakes);
        let (sender, rx) = queue_with_waker(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        sender.hotkey(3).unwrap();
        sender.platform(Input::WindowGone(WindowId(1))).unwrap();
        sender.shutdown().unwrap();
        assert_eq!(wakes.load(Ordering::SeqCst), 3);
        let got: Vec<String> = rx.try_iter().map(|input| format!("{input:?}")).collect();
        assert_eq!(
            got,
            vec!["Hotkey(3)", "Platform(WindowGone(WindowId(1)))", "Shutdown"]
        );
    }

    #[test]
    fn sending_to_a_dropped_daemon_fails() {
        let (sender, rx) = queue();
        drop(rx);
        assert_eq!(sender.shutdown(), Err(Disconnected));
        assert_eq!(Disconnected.to_string(), "the daemon is not running");
    }

    #[test]
    fn platform_inputs_are_forwarded_into_the_queue() {
        let (sender, rx) = queue();
        let inputs = sender.platform_inputs().unwrap();
        inputs.send(Input::WindowGone(WindowId(9))).unwrap();
        let got = rx.recv().unwrap();
        assert_eq!(format!("{got:?}"), "Platform(WindowGone(WindowId(9)))");
    }
}
