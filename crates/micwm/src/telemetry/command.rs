//! `micwm telemetry`: shows and changes the choices in `telemetry.json`. Needs no
//! daemon: the daemon reads the file before every send.

use std::path::Path;

use serde::Serialize;

use super::settings::{self, Env};
use crate::cli::args::{Sharing, TelemetryCommand};

/// What `micwm telemetry` reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    /// `first_run`, `active`, `updated` are on in the file.
    pub usage: bool,
    /// `crash`, `update_failed` are on in the file.
    pub crashes: bool,
    /// `DO_NOT_TRACK` or `MICWM_TELEMETRY=0` is set in this environment.
    pub refused_by_environment: bool,
    /// This build has an app key, so it can send at all.
    pub app_key: bool,
    /// The settings file.
    pub file: String,
}

/// Runs the command against the file at `path`.
///
/// # Errors
///
/// When a change cannot be written.
pub fn run(
    command: TelemetryCommand,
    path: &Path,
    env: Env,
    app_key: bool,
) -> Result<Status, String> {
    let settings = match command {
        TelemetryCommand::Status => settings::read(path),
        TelemetryCommand::Set(sharing, on) => settings::update(path, |settings| match sharing {
            Sharing::Usage => settings.usage = on,
            Sharing::Crashes => settings.crashes = on,
        })
        .map_err(|error| format!("cannot write {}: {error:#}", path.display()))?,
    };
    Ok(Status {
        usage: settings.usage,
        crashes: settings.crashes,
        refused_by_environment: env == Env::Refused,
        app_key,
        file: path.display().to_string(),
    })
}

fn word(on: bool) -> &'static str {
    if on { "on " } else { "off" }
}

/// The status for people.
#[must_use]
pub fn render(status: &Status) -> String {
    let mut text = format!(
        "Share anonymous usage  {}  first_run, active (once a day), updated\n\
         Send crash reports     {}  crash, update_failed\n\
         Settings               {}\n",
        word(status.usage),
        word(status.crashes),
        status.file,
    );
    if status.refused_by_environment {
        text.push_str("DO_NOT_TRACK or MICWM_TELEMETRY=0 is set here: nothing is sent while it is\n");
    }
    if !status.app_key {
        text.push_str("This build has no Aptabase key: it never sends anything\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn switches_write_the_file_and_status_reads_it() {
        let dir = TempDir::new();
        let path = dir.path().join("telemetry.json");
        let status = run(TelemetryCommand::Status, &path, Env::Allowed, true).unwrap();
        assert!(status.usage && !status.crashes);
        assert!(!path.exists(), "status writes nothing");
        run(TelemetryCommand::Set(Sharing::Usage, false), &path, Env::Allowed, true).unwrap();
        let status = run(TelemetryCommand::Set(Sharing::Crashes, true), &path, Env::Allowed, true)
            .unwrap();
        assert!(!status.usage && status.crashes);
        assert_eq!(settings::read(&path).crashes, true);
        let text = render(&status);
        assert!(text.starts_with("Share anonymous usage  off  first_run"), "{text}");
        assert!(text.contains("Send crash reports     on   crash"), "{text}");
        assert!(!text.contains("DO_NOT_TRACK"), "{text}");
    }

    #[test]
    fn the_environment_and_a_missing_key_are_named() {
        let dir = TempDir::new();
        let path = dir.path().join("telemetry.json");
        let status = run(TelemetryCommand::Status, &path, Env::Refused, false).unwrap();
        let text = render(&status);
        assert!(text.contains("DO_NOT_TRACK or MICWM_TELEMETRY=0 is set here"), "{text}");
        assert!(text.contains("no Aptabase key"), "{text}");
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["refused_by_environment"], true);
        assert_eq!(json["app_key"], false);
    }

    #[test]
    fn a_change_that_cannot_be_written_fails() {
        let dir = TempDir::new();
        let blocker = dir.path().join("file");
        fs::write(&blocker, "").unwrap();
        let error = run(
            TelemetryCommand::Set(Sharing::Usage, false),
            &blocker.join("telemetry.json"),
            Env::Allowed,
            true,
        )
        .unwrap_err();
        assert!(error.starts_with("cannot write"), "{error}");
    }
}
