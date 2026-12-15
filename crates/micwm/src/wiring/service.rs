//! `micwm service` with the real launchd and the current user's daemon.

use super::menu::Login;
use crate::cli::args::ServiceCommand;
use crate::server::ServerPaths;
use crate::service::host::{self, System};
use crate::service::{self, Report, When};

/// `micwm service <command>`, carried out now.
///
/// # Errors
///
/// Why it failed.
pub fn run_service(command: ServiceCommand) -> Result<Report, String> {
    let setup = host::current_setup()?;
    let system = System::new(&ServerPaths::socket_for_current_user());
    match command {
        ServiceCommand::Install => service::install(&system, &setup, When::Now),
        ServiceCommand::Uninstall => service::uninstall(&system, &setup, When::Now),
        ServiceCommand::Status => Ok(service::status(&system, &setup)),
    }
}

/// "Start at Login" in the daemon's menu: installs or removes the plist for the next
/// login. launchd is not told now; that would stop or duplicate the daemon that asks.
///
/// # Errors
///
/// Why it failed.
pub fn set_login(login: Login) -> Result<(), String> {
    let setup = host::current_setup()?;
    let system = System::new(&ServerPaths::socket_for_current_user());
    let done = match login {
        Login::On => service::install(&system, &setup, When::AtLogin),
        Login::Off => service::uninstall(&system, &setup, When::AtLogin),
    };
    done.map(drop)
}
