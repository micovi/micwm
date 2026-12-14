//! Where the window system, the config loader, and the hotkeys are plugged in.
//!
//! This file is the single place the integrator edits. Today nothing is wired:
//! `micwm server run` and `micwm debug dump-window` report that and exit with an error,
//! and no code path in this crate can touch a window. Every other subcommand is a
//! client of a running daemon and works as is.
//!
//! # What to provide
//!
//! 1. [`micwm_core::Platform`] for the window system
//!    ([`ServerSetup::platform`](crate::server::ServerSetup)).
//! 2. [`ConfigSource`](crate::seams::ConfigSource): `fn load(&self) -> Result<Config,
//!    String>`, called at start and on `reload`. A closure works.
//! 3. [`HotkeySink`](crate::seams::HotkeySink): `fn set(&mut self, &[(KeyChord, u32)])
//!    -> Result<(), String>`, called with the active mode's bindings. A closure works.
//!    Report presses with [`DaemonSender::hotkey`](crate::queue::DaemonSender::hotkey).
//! 4. The Accessibility flag for `server status`
//!    ([`ServerSetup::accessibility`](crate::server::ServerSetup)).
//! 5. Optionally [`Seams::dump_window`].
//!
//! # Replacing `run_server`
//!
//! With a platform that can be called from the thread that runs the daemon:
//!
//! ```text
//! fn run_server() -> anyhow::Result<()> {
//!     let paths = ServerPaths::for_current_user()?;
//!     server::run_server(&paths, |sender| {
//!         let platform = Backend::start(sender.platform_inputs()?)?;
//!         let presses = sender.clone();
//!         let hotkeys = Hotkeys::new(move |id| drop(presses.hotkey(id)))?;
//!         Ok(ServerSetup {
//!             platform,
//!             config: Box::new(|| micwm_config::load(&path).map_err(|e| e.to_string())),
//!             hotkeys: Box::new(hotkeys),
//!             accessibility: accessibility_trusted(),
//!         })
//!     })
//! }
//! ```
//!
//! With a platform that owns the main thread's run loop, pump the server from it:
//!
//! ```text
//! let (sender, inputs) = queue::queue_with_waker(move || run_loop_source.signal());
//! let bound = Bound::bind(&paths, &sender, inputs)?;   // fails if a daemon is running
//! signals::forward_shutdown(&sender)?;
//! let mut server = bound.start(ServerSetup { .. });    // recovery and first sweep
//! // in the run loop source callback, on the main thread:
//! if server.pump() == Flow::Stop { /* stop the run loop */ }
//! ```

use anyhow::bail;

use crate::cli::Seams;

/// The seams of this build.
#[must_use]
pub fn seams() -> Seams<'static> {
    Seams {
        server: &run_server,
        dump_window: None,
    }
}

/// `micwm server run`. Not wired to a window system yet; see the module docs.
fn run_server() -> anyhow::Result<()> {
    bail!("server run is not available: this build has no window system backend")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unwired_build_refuses_to_run_a_server_and_has_no_dump() {
        let seams = seams();
        let error = (seams.server)().unwrap_err();
        assert_eq!(
            error.to_string(),
            "server run is not available: this build has no window system backend"
        );
        assert!(seams.dump_window.is_none());
    }
}
