//! `settings.json`: settings as data, edited by hand, by a script, or through this type.
//!
//! The file is the base `init.lua` is evaluated over. See [`crate::load_pair`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{fs, io, process};

use micwm_core::target::is_name;
use micwm_core::{BorderColor, BorderStyle, Config, LayoutKind, Rule, UpdateCheck};
use serde::{Deserialize, Deserializer, Serialize};

use crate::module::border_color;

/// The only `version` this crate reads and writes.
pub const SETTINGS_VERSION: u32 = 1;

/// The file's name, next to `init.lua`.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

const WORKSPACE_NAME: &str =
    "a workspace name (one word without `:`, not `focused`, no leading `#`)";

const APP_KEY: &str = "a key of `app_workspaces.apps`";

/// The settings of one `settings.json`. A `None` means the key is absent and the
/// built-in default applies; `border: None` also means no border.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SettingsFile {
    /// Points around the screen edge and between tiled windows.
    pub gaps: Option<u32>,
    /// The layout of new workspaces.
    pub default_layout: Option<LayoutKind>,
    /// The background release-check policy.
    pub update_check: Option<UpdateCheck>,
    /// The ring around the focused window.
    pub border: Option<BorderStyle>,
    /// Whether the workspaces show while the workspace modifier is held.
    pub hud: Option<bool>,
    /// Apps assigned to workspaces.
    pub app_workspaces: AppWorkspaces,
}

/// Apps assigned to workspaces, and whether the assignments apply.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppWorkspaces {
    /// Whether the assignments become rules.
    pub enabled: bool,
    /// The workspace name of each app, by lower-cased bundle ID. Change it with
    /// [`AppWorkspaces::assign`] and [`AppWorkspaces::unassign`], which keep the keys
    /// in lower case; a file with another key is not saved.
    pub apps: BTreeMap<String, String>,
}

impl AppWorkspaces {
    /// Assigns the app with bundle ID `app` to the workspace named `workspace`, in
    /// place of the workspace it had. The bundle ID is stored in lower case.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Invalid`] for an empty bundle ID and for a workspace that
    /// is not a workspace name. Nothing is changed then.
    pub fn assign(&mut self, app: &str, workspace: &str) -> Result<(), SettingsErrorKind> {
        let app = app.to_ascii_lowercase();
        assignment(&app, workspace)?;
        self.apps.insert(app, workspace.to_owned());
        Ok(())
    }

    /// Removes the assignment of the app with bundle ID `app`, compared without case.
    /// Returns whether the app was assigned.
    pub fn unassign(&mut self, app: &str) -> bool {
        self.apps.remove(&app.to_ascii_lowercase()).is_some()
    }
}

/// Why a `settings.json` could not be read or written, and which file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}: {kind}")]
pub struct SettingsError {
    /// The file.
    pub path: String,
    /// What went wrong.
    pub kind: SettingsErrorKind,
}

impl SettingsError {
    /// Whether the file does not exist.
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        if let SettingsErrorKind::Read { kind, .. } = &self.kind {
            *kind == io::ErrorKind::NotFound
        } else {
            false
        }
    }
}

/// What went wrong with a `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsErrorKind {
    /// The file could not be read.
    #[error("cannot read the file: {message}")]
    Read {
        /// The kind of I/O error.
        kind: io::ErrorKind,
        /// The message of the I/O error.
        message: String,
    },
    /// The file could not be written.
    #[error("cannot write the file: {message}")]
    Write {
        /// The message of the I/O error.
        message: String,
    },
    /// The text is not JSON of the expected shape: a syntax error, an unknown key, a
    /// missing `version`, or a value of the wrong type.
    #[error("{0}")]
    Json(String),
    /// Two keys of `app_workspaces.apps` are the same bundle ID in different case.
    #[error("`{app}` is listed twice in `app_workspaces.apps`")]
    Duplicate {
        /// The bundle ID, in lower case.
        app: String,
    },
    /// The file has a `version` this crate does not read.
    #[error("version {0} is not supported; this micwm reads version {SETTINGS_VERSION}")]
    Version(u32),
    /// A value has the right type and is not acceptable.
    #[error("{what} is `{value}`, expected {expected}")]
    Invalid {
        /// The key, in words.
        what: String,
        /// The value as text.
        value: String,
        /// What is accepted, in words.
        expected: &'static str,
    },
}

/// The `version` of a file, read before anything else so that a file of another
/// version is reported as such and not by the keys this version does not know.
#[derive(Deserialize)]
struct Versioned {
    #[serde(deserialize_with = "version")]
    version: u32,
}

/// Reads `version`, naming the key when its value is not a whole number.
fn version<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    u32::deserialize(deserializer)
        .map_err(|error| serde::de::Error::custom(format!("`version`: {error}")))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gaps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update_check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    border: Option<RawBorder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hud: Option<bool>,
    #[serde(default, skip_serializing_if = "RawApps::is_default")]
    app_workspaces: RawApps,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBorder {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radius: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApps {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    apps: BTreeMap<String, String>,
}

impl RawApps {
    fn is_default(&self) -> bool {
        !self.enabled && self.apps.is_empty()
    }
}

fn invalid(what: &str, value: &str, expected: &'static str) -> SettingsErrorKind {
    SettingsErrorKind::Invalid {
        what: what.to_owned(),
        value: value.to_owned(),
        expected,
    }
}

fn update_check(text: &str) -> Result<UpdateCheck, SettingsErrorKind> {
    match text {
        "daily" => Ok(UpdateCheck::Daily),
        "manual" => Ok(UpdateCheck::Manual),
        other => Err(invalid("`update_check`", other, "\"daily\" or \"manual\"")),
    }
}

const fn update_check_name(check: UpdateCheck) -> &'static str {
    match check {
        UpdateCheck::Daily => "daily",
        UpdateCheck::Manual => "manual",
    }
}

fn in_range(
    value: u32,
    range: &std::ops::RangeInclusive<u32>,
    names: (&str, &'static str),
) -> Result<(), SettingsErrorKind> {
    if range.contains(&value) {
        Ok(())
    } else {
        Err(invalid(names.0, &value.to_string(), names.1))
    }
}

/// `style` when its width and radius are in range. Reading and saving both use it.
fn checked(style: BorderStyle) -> Result<BorderStyle, SettingsErrorKind> {
    let width = ("`border.width`", "1 to 20");
    in_range(style.width, &BorderStyle::WIDTHS, width)?;
    let radius = ("`border.radius`", "0 to 40");
    in_range(style.radius, &BorderStyle::RADII, radius)?;
    Ok(style)
}

fn border(raw: RawBorder) -> Result<BorderStyle, SettingsErrorKind> {
    let default = BorderStyle::default();
    let color = match raw.color {
        Some(text) => border_color(&text)
            .ok_or_else(|| invalid("`border.color`", &text, "\"accent\" or \"#rrggbb\""))?,
        None => default.color,
    };
    checked(BorderStyle {
        width: raw.width.unwrap_or(default.width),
        radius: raw.radius.unwrap_or(default.radius),
        color,
    })
}

fn color_text(color: BorderColor) -> String {
    match color {
        BorderColor::Accent => "accent".to_owned(),
        BorderColor::Rgb { red, green, blue } => format!("#{red:02x}{green:02x}{blue:02x}"),
    }
}

/// Checks one assignment: a bundle ID that is not empty and a workspace name.
fn assignment(app: &str, workspace: &str) -> Result<(), SettingsErrorKind> {
    if app.is_empty() {
        return Err(invalid(APP_KEY, app, "a bundle ID"));
    }
    if !is_name(workspace) {
        let what = format!("the workspace of `{app}`");
        return Err(invalid(&what, workspace, WORKSPACE_NAME));
    }
    Ok(())
}

/// The assignments of a file that is being read, by lower-cased bundle ID.
fn apps(raw: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, SettingsErrorKind> {
    let mut apps = BTreeMap::new();
    for (app, workspace) in raw {
        assignment(&app, &workspace)?;
        let app = app.to_ascii_lowercase();
        if apps.insert(app.clone(), workspace).is_some() {
            return Err(SettingsErrorKind::Duplicate { app });
        }
    }
    Ok(apps)
}

/// The assignments of a file that is being written: those of `apps`, which have to be
/// what [`apps`] returns for them.
fn saved_apps(
    apps: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, SettingsErrorKind> {
    for (app, workspace) in apps {
        assignment(app, workspace)?;
        if *app != app.to_ascii_lowercase() {
            return Err(invalid(APP_KEY, app, "a lower-case bundle ID"));
        }
    }
    Ok(apps.clone())
}

/// The file a save to `path` has to replace: the one `path` resolves to when it exists,
/// so that a symbolic link is followed, and `path` itself when nothing is there.
fn save_target(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(resolved) => Ok(resolved),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path.to_path_buf()),
        Err(error) => Err(error),
    }
}

/// Counts the temporary files of this process, so that two saves at the same time do
/// not share one.
static NEXT_TEMPORARY: AtomicU32 = AtomicU32::new(0);

/// Writes `text` to a temporary file next to the file `path` stands for and renames it
/// over that file. The temporary file is removed when a step fails.
fn write_then_rename(path: &Path, text: &str) -> io::Result<()> {
    let target = save_target(path)?;
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let number = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
    let temporary = target.with_extension(format!("json.tmp-{}-{number}", process::id()));
    let written = replace_with(&temporary, &target, text);
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// Writes `text` to `temporary`, gives it the permissions of `target` when that
/// exists, and renames it to `target`.
fn replace_with(temporary: &Path, target: &Path, text: &str) -> io::Result<()> {
    fs::write(temporary, text)?;
    match fs::metadata(target) {
        Ok(existing) => fs::set_permissions(temporary, existing.permissions())?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::rename(temporary, target)
}

impl SettingsFile {
    /// Reads the text of a `settings.json`.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Json`] for text that is not JSON, an unknown key, a missing
    /// `version`, and a value of the wrong type;
    /// [`SettingsErrorKind::Duplicate`] for an app listed twice;
    /// [`SettingsErrorKind::Version`] for another version, whatever else the file holds;
    /// [`SettingsErrorKind::Invalid`] for a value out of range.
    pub fn from_json(text: &str) -> Result<Self, SettingsErrorKind> {
        let json = |error: serde_json::Error| SettingsErrorKind::Json(error.to_string());
        let Versioned { version } = serde_json::from_str(text).map_err(json)?;
        if version != SETTINGS_VERSION {
            return Err(SettingsErrorKind::Version(version));
        }
        let raw: Raw = serde_json::from_str(text).map_err(json)?;
        let default_layout = match raw.default_layout {
            Some(text) => Some(
                text.parse::<LayoutKind>()
                    .map_err(|_| invalid("`default_layout`", &text, "\"bsp\" or \"niri\""))?,
            ),
            None => None,
        };
        let update_check = match raw.update_check {
            Some(text) => Some(update_check(&text)?),
            None => None,
        };
        let border = match raw.border {
            Some(raw) => Some(border(raw)?),
            None => None,
        };
        Ok(Self {
            gaps: raw.gaps,
            default_layout,
            update_check,
            border,
            hud: raw.hud,
            app_workspaces: AppWorkspaces {
                enabled: raw.app_workspaces.enabled,
                apps: apps(raw.app_workspaces.apps)?,
            },
        })
    }

    /// The text of the file: indented JSON that ends with a newline.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Invalid`] for settings that [`SettingsFile::from_json`]
    /// would not return: a border width or radius out of range, a workspace that is
    /// not a workspace name, and a bundle ID that is empty or not in lower case.
    pub fn to_json(&self) -> Result<String, SettingsErrorKind> {
        let border = match self.border {
            Some(style) => Some(checked(style)?),
            None => None,
        };
        let raw = Raw {
            version: SETTINGS_VERSION,
            gaps: self.gaps,
            default_layout: self.default_layout.map(|kind| kind.to_string()),
            update_check: self
                .update_check
                .map(|check| update_check_name(check).to_owned()),
            border: border.map(|style| RawBorder {
                width: Some(style.width),
                radius: Some(style.radius),
                color: Some(color_text(style.color)),
            }),
            hud: self.hud,
            app_workspaces: RawApps {
                enabled: self.app_workspaces.enabled,
                apps: saved_apps(&self.app_workspaces.apps)?,
            },
        };
        // Strings and whole numbers always serialize, so this error does not happen.
        let mut text = serde_json::to_string_pretty(&raw)
            .map_err(|error| SettingsErrorKind::Json(error.to_string()))?;
        text.push('\n');
        Ok(text)
    }

    /// Reads the file at `path`.
    ///
    /// # Errors
    ///
    /// [`SettingsErrorKind::Read`] when the file cannot be read (see
    /// [`SettingsError::is_not_found`]), otherwise as [`SettingsFile::from_json`].
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        let fail = |kind| SettingsError {
            path: path.display().to_string(),
            kind,
        };
        let text = fs::read_to_string(path).map_err(|error| {
            fail(SettingsErrorKind::Read {
                kind: error.kind(),
                message: error.to_string(),
            })
        })?;
        Self::from_json(&text).map_err(fail)
    }

    /// Writes the file at `path`, creating its directory. The text goes to a temporary
    /// file in the same directory that is then renamed, so a reader sees the old file
    /// or the new one and never a part of it.
    ///
    /// When `path` is a symbolic link to a file, the file it points to is replaced and
    /// the link stays: the temporary file is written next to that file. A link whose
    /// target does not exist counts as no file, and the new file takes its place.
    /// A file that is replaced keeps its permissions.
    ///
    /// # Errors
    ///
    /// As [`SettingsFile::to_json`] for settings that would not load, before anything
    /// is written; [`SettingsErrorKind::Write`] when the directory or the file cannot
    /// be written. The file at `path` is then as it was. The error names `path` as
    /// given.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let fail = |kind| SettingsError {
            path: path.display().to_string(),
            kind,
        };
        let text = self.to_json().map_err(fail)?;
        write_then_rename(path, &text).map_err(|error| {
            fail(SettingsErrorKind::Write {
                message: error.to_string(),
            })
        })
    }

    /// The rules the assignments stand for: none unless they are enabled.
    #[must_use]
    pub fn rules(&self) -> Vec<Rule> {
        let mut rules = Vec::new();
        if self.app_workspaces.enabled {
            for (app, workspace) in &self.app_workspaces.apps {
                rules.push(Rule {
                    app: app.clone(),
                    float: None,
                    workspace: Some(workspace.clone()),
                });
            }
        }
        rules
    }

    /// `config` with this file's settings in place of its own and this file's rules
    /// before its own.
    #[must_use]
    pub fn over(&self, mut config: Config) -> Config {
        if let Some(gaps) = self.gaps {
            config.settings.gaps = gaps;
        }
        if let Some(layout) = self.default_layout {
            config.settings.default_layout = layout;
        }
        if let Some(check) = self.update_check {
            config.settings.update_check = check;
        }
        config.settings.border = self.border;
        if let Some(hud) = self.hud {
            config.settings.hud = hud;
        }
        let mut rules = self.rules();
        rules.append(&mut config.rules);
        config.rules = rules;
        config
    }
}
