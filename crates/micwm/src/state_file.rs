//! The state file: the on-screen frame of every parked window.
//!
//! It exists so that a start after a crash can move parked windows back on screen. It
//! is written whenever the set of parked frames changes and removed when nothing is
//! parked.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use micwm_core::{Rect, WindowId};
use serde::{Deserialize, Serialize};

/// The on-screen frame per parked window, as [`micwm_core::World::restore_frames`]
/// returns it.
pub type Frames = BTreeMap<WindowId, Rect>;

const VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    version: u32,
    frames: Vec<SavedFrame>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedFrame {
    window: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// The state file path: `$XDG_STATE_HOME/micwm/state.json` when that variable is an
/// absolute path, else `$HOME/.local/state/micwm/state.json`. `None` without either.
#[must_use]
pub fn default_path(xdg_state_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    let xdg = xdg_state_home
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute());
    let base = if let Some(dir) = xdg {
        dir
    } else {
        let home = home.filter(|home| !home.is_empty())?;
        Path::new(home).join(".local").join("state")
    };
    Some(base.join("micwm").join("state.json"))
}

/// Writes `bytes` and a line break to `path`: into `<path>.tmp` in the same directory
/// first (creating the directory), then renamed over `path`, so a crash never leaves
/// half a file behind.
///
/// # Errors
///
/// When the directory or the file cannot be written.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = temp_path(path);
    let mut file = File::create(&temp)?;
    file.write_all(bytes)?;
    file.write_all(b"\n")?;
    drop(file);
    fs::rename(&temp, path)
}

/// Where [`write_atomically`] writes before the rename.
fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// The state file at one path.
#[derive(Debug, Clone)]
pub struct StateFile {
    path: PathBuf,
}

impl StateFile {
    /// A state file at `path`. Nothing is read or written yet.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Where the file is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the saved frames. `None` when there is no file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is not a state file of this version.
    pub fn load(&self) -> anyhow::Result<Option<Frames>> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", self.path.display()));
            }
        };
        let saved: Saved = serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", self.path.display()))?;
        if saved.version != VERSION {
            bail!(
                "{} has version {}, expected {VERSION}",
                self.path.display(),
                saved.version
            );
        }
        let mut frames = Frames::new();
        for frame in saved.frames {
            frames.insert(
                WindowId(frame.window),
                Rect::new(frame.x, frame.y, frame.w, frame.h),
            );
        }
        Ok(Some(frames))
    }

    /// Writes the frames: to a temporary file in the same directory first, then renamed
    /// over the state file, so a crash of the daemon never leaves half a file. The file
    /// is not synced to the disk: it only has to outlive this process, not the system,
    /// since no window outlives the system either, and the daemon writes it on the main
    /// thread before it parks a window.
    ///
    /// # Errors
    ///
    /// When the directory or the file cannot be written.
    pub fn save(&self, frames: &Frames) -> anyhow::Result<()> {
        let mut saved = Saved {
            version: VERSION,
            frames: Vec::new(),
        };
        for (window, frame) in frames {
            saved.frames.push(SavedFrame {
                window: window.0,
                x: frame.x,
                y: frame.y,
                w: frame.w,
                h: frame.h,
            });
        }
        let json = serde_json::to_string(&saved).context("encoding the state file")?;
        write_atomically(&self.path, json.as_bytes())
            .with_context(|| format!("writing {}", self.path.display()))
    }

    /// Deletes the file. A missing file is fine.
    ///
    /// # Errors
    ///
    /// When the file exists and cannot be deleted.
    pub fn remove(&self) -> anyhow::Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error).with_context(|| format!("removing {}", self.path.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn frames() -> Frames {
        Frames::from([
            (WindowId(7), Rect::new(8, 8, 700, 884)),
            (WindowId(9), Rect::new(716, 8, 716, 884)),
        ])
    }

    #[test]
    fn default_path_prefers_an_absolute_xdg_state_home() {
        let home = Some(OsStr::new("/Users/me"));
        assert_eq!(
            default_path(Some(OsStr::new("/x/state")), home),
            Some(PathBuf::from("/x/state/micwm/state.json"))
        );
        let fallback = Some(PathBuf::from("/Users/me/.local/state/micwm/state.json"));
        assert_eq!(default_path(None, home), fallback);
        assert_eq!(default_path(Some(OsStr::new("relative")), home), fallback);
        assert_eq!(default_path(Some(OsStr::new("")), home), fallback);
        assert_eq!(default_path(None, None), None);
        assert_eq!(default_path(None, Some(OsStr::new(""))), None);
    }

    #[test]
    fn save_then_load_round_trips_and_creates_the_directory() {
        let dir = TempDir::new();
        let file = StateFile::new(dir.path().join("nested/micwm/state.json"));
        assert_eq!(file.load().unwrap(), None);
        file.save(&frames()).unwrap();
        assert_eq!(file.load().unwrap(), Some(frames()));
        assert!(!temp_path(file.path()).exists());
        assert_eq!(
            temp_path(Path::new("/s/state.json.dry-run")),
            PathBuf::from("/s/state.json.dry-run.tmp")
        );
        let text = fs::read_to_string(file.path()).unwrap();
        assert!(text.starts_with("{\"version\":1,\"frames\":[{\"window\":7,\"x\":8,"));
    }

    #[test]
    fn save_replaces_the_previous_content() {
        let dir = TempDir::new();
        let file = StateFile::new(dir.path().join("state.json"));
        file.save(&frames()).unwrap();
        let one = Frames::from([(WindowId(1), Rect::new(0, 0, 10, 10))]);
        file.save(&one).unwrap();
        assert_eq!(file.load().unwrap(), Some(one));
    }

    #[test]
    fn remove_deletes_the_file_and_accepts_a_missing_one() {
        let dir = TempDir::new();
        let file = StateFile::new(dir.path().join("state.json"));
        file.remove().unwrap();
        file.save(&frames()).unwrap();
        file.remove().unwrap();
        assert!(!file.path().exists());
    }

    #[test]
    fn a_corrupt_file_or_another_version_is_an_error() {
        let dir = TempDir::new();
        let file = StateFile::new(dir.path().join("state.json"));
        fs::write(file.path(), "{not json").unwrap();
        let error = file.load().unwrap_err();
        assert!(format!("{error:#}").contains("parsing"), "{error:#}");
        fs::write(file.path(), "{\"version\":2,\"frames\":[]}").unwrap();
        let error = file.load().unwrap_err();
        assert!(format!("{error:#}").contains("version 2"), "{error:#}");
    }

    #[test]
    fn save_fails_when_the_directory_cannot_be_created() {
        let dir = TempDir::new();
        fs::write(dir.path().join("blocker"), "").unwrap();
        let file = StateFile::new(dir.path().join("blocker/state.json"));
        let error = file.save(&frames()).unwrap_err();
        assert!(format!("{error:#}").contains("writing"), "{error:#}");
    }

    #[test]
    fn load_and_remove_fail_on_a_directory() {
        let dir = TempDir::new();
        let file = StateFile::new(dir.path().to_path_buf());
        assert!(file.load().is_err());
        assert!(file.remove().is_err());
    }
}
