//! Files the onboarding reads and writes.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use micwm_macos::onboarding::{Autostart, ConfigFile};

use crate::cli::BUNDLE_ID;

/// The marker's file name, in the state file's directory.
const MARKER: &str = "onboarded";

/// Where the marker goes for this state file.
#[must_use]
pub fn marker_path(state: &Path) -> PathBuf {
    state.with_file_name(MARKER)
}

/// Writes the empty marker, creating its directory.
///
/// # Errors
///
/// When the directory or the file cannot be written.
pub fn write_marker(path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, b"")
}

/// Writes the built-in config to `path`, never over an existing file.
///
/// # Errors
///
/// A message naming the path: it exists already, or it cannot be created.
pub fn create_config(path: &Path) -> Result<(), String> {
    let shown = path.display();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|error| format!("cannot create {shown}: {error}"))?;
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(format!("{shown} already exists"));
        }
        Err(error) => return Err(format!("cannot create {shown}: {error}")),
    };
    file.write_all(micwm_config::DEFAULT_INIT_LUA.as_bytes())
        .map_err(|error| format!("cannot write {shown}: {error}"))
}

/// Whether the launch agent `scripts/install.sh --yes` writes is there.
#[must_use]
pub fn autostart(home: &Path) -> Autostart {
    let plist = home
        .join("Library/LaunchAgents")
        .join(format!("{BUNDLE_ID}.plist"));
    if plist.exists() {
        Autostart::Installed
    } else {
        Autostart::Missing
    }
}

/// `path` with the home directory written as `~`.
#[must_use]
pub fn display_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home.and_then(|home| path.strip_prefix(home).ok()) {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

/// Whether the daemon opens the window at start: once, and only when the permission or
/// the config is missing.
#[must_use]
pub fn should_show(marker: bool, trusted: bool, config: ConfigFile) -> bool {
    let missing = !trusted
        || match config {
            ConfigFile::Present => false,
            ConfigFile::Missing => true,
        };
    !marker && missing
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn the_marker_sits_next_to_the_state_file() {
        assert_eq!(
            marker_path(Path::new("/s/micwm/state.json")),
            Path::new("/s/micwm/onboarded")
        );
    }

    #[test]
    fn create_config_writes_the_defaults_once() {
        let temp = TempDir::new();
        let dir = temp.path();
        let path = dir.join("micwm/init.lua");
        create_config(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            micwm_config::DEFAULT_INIT_LUA
        );
        fs::write(&path, "-- mine").unwrap();
        let error = create_config(&path).unwrap_err();
        assert!(error.contains("already exists"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "-- mine");
    }

    #[test]
    fn create_config_reports_a_write_error() {
        let temp = TempDir::new();
        let dir = temp.path();
        fs::write(dir.join("micwm"), "a file where the directory should be").unwrap();
        let error = create_config(&dir.join("micwm/init.lua")).unwrap_err();
        assert!(error.starts_with("cannot create"), "{error}");
    }

    #[test]
    fn write_marker_creates_the_directory() {
        let temp = TempDir::new();
        let dir = temp.path();
        let path = dir.join("state/onboarded");
        write_marker(&path).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn write_marker_reports_a_write_error() {
        let temp = TempDir::new();
        let dir = temp.path();
        fs::write(dir.join("state"), "a file").unwrap();
        assert!(write_marker(&dir.join("state/onboarded")).is_err());
    }

    #[test]
    fn autostart_is_the_agent_plist() {
        let temp = TempDir::new();
        let dir = temp.path();
        assert_eq!(autostart(dir), Autostart::Missing);
        fs::create_dir_all(dir.join("Library/LaunchAgents")).unwrap();
        fs::write(dir.join("Library/LaunchAgents/dev.micovi.micwm.plist"), "").unwrap();
        assert_eq!(autostart(dir), Autostart::Installed);
    }

    #[test]
    fn home_is_shown_as_a_tilde() {
        let home = Path::new("/Users/o");
        let shown = |path: &str, home| display_path(Path::new(path), home);
        assert_eq!(
            shown("/Users/o/.config/micwm/init.lua", Some(home)),
            "~/.config/micwm/init.lua"
        );
        assert_eq!(shown("/etc/x", Some(home)), "/etc/x");
        assert_eq!(shown("/Users/other/x", Some(home)), "/Users/other/x");
        assert_eq!(shown("/etc/x", None), "/etc/x");
    }

    #[test]
    fn the_daemon_shows_it_once_and_only_when_something_is_missing() {
        for marker in [false, true] {
            for trusted in [false, true] {
                for config in [ConfigFile::Present, ConfigFile::Missing] {
                    let missing = !trusted || config == ConfigFile::Missing;
                    let expected = !marker && missing;
                    assert_eq!(
                        should_show(marker, trusted, config),
                        expected,
                        "{marker} {trusted} {config:?}"
                    );
                }
            }
        }
    }
}
