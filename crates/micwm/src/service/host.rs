//! The real [`Host`]: `/bin/launchctl` and the daemon's socket.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use micwm_ipc::{Reply, Request};

use super::{Host, Setup};
use crate::cli::client::Client;
use crate::sys;

/// The system as it is, with the daemon behind `socket`.
#[derive(Debug, Clone)]
pub struct System {
    socket: PathBuf,
}

impl System {
    /// The system, with the daemon behind `socket`.
    #[must_use]
    pub fn new(socket: &Path) -> Self {
        Self {
            socket: socket.to_owned(),
        }
    }

    fn request(&self, request: &Request) -> Result<Reply, String> {
        let mut client = Client::connect(&self.socket).map_err(|error| error.to_string())?;
        let response = client.request(request).map_err(|error| error.to_string())?;
        response.into_result().map_err(|error| error.to_string())
    }
}

impl Host for System {
    fn launchctl(&self, args: &[&str]) -> Result<String, String> {
        let output = Command::new("/bin/launchctl")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run launchctl: {error}"))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "launchctl {} failed: {}",
            args.join(" "),
            stderr.trim()
        ))
    }

    fn daemon_pid(&self) -> Option<u32> {
        match self.request(&Request::Status) {
            Ok(Reply::Status(view)) => Some(view.pid),
            Ok(
                Reply::Done
                | Reply::Listing(_)
                | Reply::Window(_)
                | Reply::Workspace(_)
                | Reply::Update(_)
                | Reply::UpdatePending { .. },
            )
            | Err(_) => None,
        }
    }

    fn stop_daemon(&self) -> Result<(), String> {
        self.request(&Request::Stop).map(drop)
    }

    fn sleep(&self, interval: Duration) {
        thread::sleep(interval);
    }
}

/// The setup of this process: `HOME`, this executable, and the real user ID.
///
/// # Errors
///
/// When `HOME` is not set or this executable cannot be found.
pub fn current_setup() -> Result<Setup, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".to_owned())?;
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot find the micwm binary: {error}"))?;
    Ok(Setup {
        home,
        exe,
        uid: sys::current_uid(),
    })
}
