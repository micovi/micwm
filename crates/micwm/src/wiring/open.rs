//! The real side of [`crate::finder`]: the alert, the programs, and the daemon's
//! socket.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::cli::args::{Place, RunOptions};
use crate::cli::client::Client;
use crate::finder::{self, Answer, Folders, Mover, Next};
use crate::server::ServerPaths;
use crate::service;
use crate::sys;

/// The alert and `/usr/bin` programs.
struct SystemMover;

impl Mover for SystemMover {
    fn ask(&self) -> Result<Answer, String> {
        let answer = micwm_macos::alert::ask(
            "Move micwm to Applications?",
            "micwm runs from the disk image. Move it to the Applications folder so it \
             keeps working after the disk image is ejected, and starts at login.",
            &["Move to Applications", "Quit"],
        )
        .map_err(|error| error.to_string())?;
        Ok(match answer {
            Some(0) => Answer::Move,
            Some(_) | None => Answer::Quit,
        })
    }

    fn run(&self, program: &str, args: &[&OsStr]) -> Result<(), String> {
        let output = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run {program}: {error}"))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("{program} failed: {}", stderr.trim()))
    }
}

/// What opening `micwm.app` from the Finder does.
///
/// # Errors
///
/// Why the move, the setup window, or the daemon failed.
pub fn open_app() -> Result<String, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot find the micwm binary: {error}"))?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let socket = ServerPaths::socket_for_current_user();
    let agent = home
        .as_deref()
        .is_some_and(|home| service::plist_path(home).is_file());
    let running = Client::connect(&socket).is_ok();
    match finder::next(&service::locate(&exe), running, agent) {
        Next::OfferMove(bundle) => {
            let home = home.ok_or_else(|| "HOME is not set".to_owned())?;
            let folders = Folders {
                system: PathBuf::from("/Applications"),
                user: home.join("Applications"),
                system_writable: sys::writable(Path::new("/Applications")),
            };
            finder::relocate(&SystemMover, &bundle, &folders.target(Path::exists))
        }
        Next::Setup => crate::onboarding::run_command(Place::Auto),
        Next::StartAgent => super::start::start_server(&socket),
        Next::Run => super::run_server(RunOptions::default())
            .map(|()| String::new())
            .map_err(|error| format!("{error:#}")),
    }
}
