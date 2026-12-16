//! `telemetry.json`: what the user agreed to share, and what was already sent.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file's name, in the state file's directory.
pub const FILE: &str = "telemetry.json";

/// The largest file read; anything bigger is not one this module wrote.
const READ_LIMIT: u64 = 4096;

/// Where the file goes for this state file.
#[must_use]
pub fn path(state: &Path) -> PathBuf {
    state.with_file_name(FILE)
}

/// The file's contents. A field that is missing takes its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `first_run`, `active` and `updated` may be sent. On by default.
    pub usage: bool,
    /// `crash` and `update_failed` may be sent. Off by default.
    pub crashes: bool,
    /// Whether `first_run` went out (or was tried) already.
    pub first_run_sent: bool,
    /// When `active` was last accepted, as [`super::time::utc`] writes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active: Option<String>,
    /// The version the daemon last started as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_version: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            usage: true,
            crashes: false,
            first_run_sent: false,
            last_active: None,
            last_version: None,
        }
    }
}

/// Whether the environment allows telemetry at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Env {
    /// Neither `DO_NOT_TRACK` nor `MICWM_TELEMETRY=0` is set.
    Allowed,
    /// One of them is: nothing is sent, whatever the file says.
    Refused,
}

/// What may be sent now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Consent {
    /// `first_run`, `active`, `updated`.
    pub usage: bool,
    /// `crash`, `update_failed`.
    pub crashes: bool,
}

impl Settings {
    /// The file's choices, unless the environment refuses.
    #[must_use]
    pub fn consent(&self, env: Env) -> Consent {
        let allowed = env == Env::Allowed;
        Consent {
            usage: allowed && self.usage,
            crashes: allowed && self.crashes,
        }
    }
}

/// Reads the environment through `get`: `DO_NOT_TRACK` with any non-empty value but
/// `0`, or `MICWM_TELEMETRY=0`, refuses.
pub fn environment<V: AsRef<OsStr>>(get: impl Fn(&str) -> Option<V>) -> Env {
    let dnt = get("DO_NOT_TRACK");
    let dnt = dnt.as_ref().map(AsRef::as_ref);
    let refused_by_dnt = dnt.is_some_and(|value| !value.is_empty() && value != "0");
    let own = get("MICWM_TELEMETRY");
    let refused_by_own = own.as_ref().map(AsRef::as_ref) == Some(OsStr::new("0"));
    if refused_by_dnt || refused_by_own {
        Env::Refused
    } else {
        Env::Allowed
    }
}

/// The file at `path`; the defaults when it is missing, too large, or not valid.
#[must_use]
pub fn read(path: &Path) -> Settings {
    load(path).unwrap_or_default()
}

fn load(path: &Path) -> Option<Settings> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > READ_LIMIT {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// Reads the file, changes it, and writes it back atomically, creating its directory.
/// Returns what was written.
///
/// # Errors
///
/// When the directory or the file cannot be written.
pub fn update(path: &Path, change: impl FnOnce(&mut Settings)) -> anyhow::Result<Settings> {
    let mut settings = read(path);
    change(&mut settings);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    crate::update::publish(path, &settings)?;
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use crate::testing::TempDir;

    fn env(pairs: &[(&str, &str)]) -> Env {
        environment(|name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        })
    }

    #[test]
    fn do_not_track_and_micwm_telemetry_refuse() {
        let cases: [(&[(&str, &str)], Env); 8] = [
            (&[], Env::Allowed),
            (&[("DO_NOT_TRACK", "1")], Env::Refused),
            (&[("DO_NOT_TRACK", "true")], Env::Refused),
            (&[("DO_NOT_TRACK", "0")], Env::Allowed),
            (&[("DO_NOT_TRACK", "")], Env::Allowed),
            (&[("MICWM_TELEMETRY", "0")], Env::Refused),
            (&[("MICWM_TELEMETRY", "1")], Env::Allowed),
            (
                &[("DO_NOT_TRACK", "0"), ("MICWM_TELEMETRY", "0")],
                Env::Refused,
            ),
        ];
        for (pairs, expected) in cases {
            assert_eq!(env(pairs), expected, "{pairs:?}");
        }
    }

    #[test]
    fn the_environment_overrides_the_file() {
        let all = Settings {
            crashes: true,
            ..Settings::default()
        };
        let on = Consent {
            usage: true,
            crashes: true,
        };
        let off = Consent {
            usage: false,
            crashes: false,
        };
        assert_eq!(all.consent(Env::Allowed), on);
        assert_eq!(all.consent(Env::Refused), off);
        let defaults = Settings::default().consent(Env::Allowed);
        assert!(defaults.usage && !defaults.crashes);
    }

    #[test]
    fn a_missing_or_bad_file_means_the_defaults() {
        let dir = TempDir::new();
        let file = path(&dir.path().join("state.json"));
        assert_eq!(file, dir.path().join("telemetry.json"));
        assert_eq!(read(&file), Settings::default());
        fs::write(&file, "not json").unwrap();
        assert_eq!(read(&file), Settings::default());
        fs::write(&file, vec![b' '; 5000]).unwrap();
        assert_eq!(read(&file), Settings::default());
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!(read(&file), Settings::default());
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let dir = TempDir::new();
        let file = dir.path().join(FILE);
        fs::write(&file, r#"{"crashes":true}"#).unwrap();
        let settings = read(&file);
        assert!(settings.usage && settings.crashes && !settings.first_run_sent);
    }

    #[test]
    fn an_update_round_trips_and_creates_the_directory() {
        let dir = TempDir::new();
        let file = dir.path().join("state").join(FILE);
        let written = update(&file, |settings| {
            settings.usage = false;
            settings.last_version = Some("0.1.6".to_owned());
        })
        .unwrap();
        assert_eq!(read(&file), written);
        assert!(!written.usage);
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("last_active"), "{text}");
    }

    #[test]
    fn an_update_that_cannot_be_written_fails() {
        let dir = TempDir::new();
        let blocker = dir.path().join("file");
        fs::write(&blocker, "").unwrap();
        assert!(update(&blocker.join(FILE), |_| {}).is_err());
    }
}
