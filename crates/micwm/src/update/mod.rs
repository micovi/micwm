//! Release selection and installation, shared by the daemon and CLI.
mod archive;
mod bundle;
mod health;
mod install;
mod notes;
mod operation;
mod release;
pub(crate) mod tools;
mod transaction;
mod worker;

pub(crate) use install::{INTERNAL, Origin, helper, startup};
pub(crate) use operation::execute;
pub(crate) use release::{BREW, Version, render};
pub(crate) use transaction::{Startup, publish};
pub(crate) use worker::{Controller, Event, Handoff};

pub(crate) fn recovery_response() -> micwm_ipc::Response {
    use micwm_ipc::{ErrorKind, Reply, Response};
    match install::recover_backup() {
        Ok(()) => Response::ok(0, Reply::Done),
        Err(e) => Response::error(0, ErrorKind::InvalidState, format!("{e:#}")),
    }
}

/// Whether this process is the official signed `micwm.app`.
pub(crate) fn official_build() -> bool {
    bundle::current().is_ok_and(|app| bundle::official(&app))
}
