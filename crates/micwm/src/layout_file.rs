//! The layout file: the arrangement of workspaces and windows, so a restart brings it
//! back.
//!
//! It holds [`micwm_core::World::snapshot`] as JSON. Unlike the state file it is kept
//! across a clean stop: the next start hands it to [`micwm_core::World::restore`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use micwm_core::{SNAPSHOT_VERSION, Snapshot};

use crate::state_file::write_atomically;

/// The layout file at one path.
#[derive(Debug, Clone)]
pub struct LayoutFile {
    path: PathBuf,
}

impl LayoutFile {
    /// A layout file at `path`. Nothing is read or written yet.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Where the file is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the saved arrangement. `None` when there is no file. Whether its parts fit
    /// together is checked by [`micwm_core::World::restore`].
    ///
    /// # Errors
    ///
    /// When the file cannot be read, is not JSON, has another version than
    /// [`SNAPSHOT_VERSION`], or is not a snapshot.
    pub fn load(&self) -> anyhow::Result<Option<Snapshot>> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", self.path.display()));
            }
        };
        let value: serde_json::Value = serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", self.path.display()))?;
        // The version is checked first, so a file of another version is named as such
        // even when its fields changed.
        let version = value.get("version").and_then(serde_json::Value::as_u64);
        let Some(version) = version else {
            bail!("{} has no version", self.path.display());
        };
        if version != u64::from(SNAPSHOT_VERSION) {
            bail!(
                "{} has version {version}, expected {SNAPSHOT_VERSION}",
                self.path.display()
            );
        }
        let snapshot = serde_json::from_value(value)
            .with_context(|| format!("parsing {}", self.path.display()))?;
        Ok(Some(snapshot))
    }

    /// Writes the arrangement atomically (temporary file, then rename).
    ///
    /// # Errors
    ///
    /// When the directory or the file cannot be written.
    pub fn save(&self, snapshot: &Snapshot) -> anyhow::Result<()> {
        let json = serde_json::to_string(snapshot).context("encoding the layout")?;
        write_atomically(&self.path, json.as_bytes())
            .with_context(|| format!("writing {}", self.path.display()))
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::{Command, Config, Input, MonitorInfo, World};

    use super::*;
    use crate::testing::{SCREEN, TempDir, info};

    fn snapshot() -> Snapshot {
        let mut world = World::new(Config::default(), MonitorInfo::primary(SCREEN));
        world
            .apply(Input::Sweep(vec![info(1, "a"), info(2, "b")]))
            .unwrap();
        let command: Command = "move-to-workspace web".parse().unwrap();
        world.apply(Input::Command(command)).unwrap();
        world.snapshot()
    }

    #[test]
    fn save_then_load_round_trips_and_creates_the_directory() {
        let dir = TempDir::new();
        let file = LayoutFile::new(dir.path().join("nested/layout.json"));
        assert_eq!(file.path(), dir.path().join("nested/layout.json"));
        assert_eq!(file.load().unwrap(), None);
        file.save(&snapshot()).unwrap();
        assert_eq!(file.load().unwrap(), Some(snapshot()));
        assert!(!dir.path().join("nested/layout.json.tmp").exists());
    }

    #[test]
    fn a_corrupt_file_is_an_error() {
        let dir = TempDir::new();
        let file = LayoutFile::new(dir.path().join("layout.json"));
        fs::write(file.path(), "{not json").unwrap();
        let error = format!("{:#}", file.load().unwrap_err());
        assert!(error.contains("parsing"), "{error}");
        fs::write(file.path(), "{\"version\":1,\"workspaces\":7}").unwrap();
        let error = format!("{:#}", file.load().unwrap_err());
        assert!(error.contains("parsing"), "{error}");
    }

    #[test]
    fn another_version_or_none_is_named() {
        let dir = TempDir::new();
        let file = LayoutFile::new(dir.path().join("layout.json"));
        fs::write(file.path(), "{\"version\":2,\"whatever\":[]}").unwrap();
        let error = format!("{:#}", file.load().unwrap_err());
        assert!(error.contains("has version 2, expected 1"), "{error}");
        fs::write(file.path(), "[]").unwrap();
        let error = format!("{:#}", file.load().unwrap_err());
        assert!(error.contains("has no version"), "{error}");
    }

    #[test]
    fn reading_and_writing_fail_on_a_directory() {
        let dir = TempDir::new();
        let file = LayoutFile::new(dir.path().to_path_buf());
        assert!(file.load().is_err());
        fs::write(dir.path().join("blocker"), "").unwrap();
        let blocked = LayoutFile::new(dir.path().join("blocker/layout.json"));
        let error = format!("{:#}", blocked.save(&snapshot()).unwrap_err());
        assert!(error.contains("writing"), "{error}");
    }
}
