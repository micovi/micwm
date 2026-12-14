//! SIGINT, SIGTERM, and SIGHUP become a [`DaemonInput::Shutdown`](crate::queue::DaemonInput) on
//! the queue.
//!
//! The handler itself only writes one byte to a pipe, which is async-signal-safe. A
//! thread reads the pipe and does the real work.

use std::io::{self, Read};
use std::thread;

use crate::queue::DaemonSender;
use crate::sys;

/// Calls `on_signal` on a helper thread each time one of `signals` arrives, until it
/// returns `false`.
///
/// # Errors
///
/// The OS error when the pipe, the handler, or the thread cannot be set up.
pub fn watch(
    signals: &[i32],
    mut on_signal: impl FnMut() -> bool + Send + 'static,
) -> io::Result<()> {
    let mut pipe = sys::signal_pipe(signals)?;
    thread::Builder::new()
        .name("micwm-signals".to_owned())
        .spawn(move || {
            let mut byte = [0_u8; 1];
            while pipe.read_exact(&mut byte).is_ok() {
                if !on_signal() {
                    break;
                }
            }
        })?;
    Ok(())
}

/// Queues a shutdown when SIGINT, SIGTERM, or SIGHUP (the terminal the daemon runs in
/// was closed) arrives, so parked windows are put back before the process ends.
///
/// # Errors
///
/// See [`watch`].
pub fn forward_shutdown(sender: &DaemonSender) -> io::Result<()> {
    let sender = sender.clone();
    watch(&[libc::SIGINT, libc::SIGTERM, libc::SIGHUP], move || {
        sender.shutdown().is_ok()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_signal_reaches_the_callback() {
        let (tx, rx) = mpsc::channel();
        watch(&[libc::SIGUSR1], move || tx.send(()).is_ok()).unwrap();
        sys::raise(libc::SIGUSR1);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        sys::raise(libc::SIGUSR1);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}
