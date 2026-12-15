//! `micwm service` with the real launchd and the current user's daemon.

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
