//! `init.lua` and `settings.json` as the daemon's [`ConfigSource`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use micwm_core::Config;

use crate::seams::ConfigSource;

/// The environment variable that names the config file.
pub const CONFIG_ENV: &str = "MICWM_CONFIG";

/// Loads one `init.lua` over the `settings.json` next to it. A file that does not
/// exist means the built-in defaults; a file with errors is an error, and the daemon
/// then keeps what it has (the built-in defaults at start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileConfig {
    path: PathBuf,
}

impl FileConfig {
    /// The file `MICWM_CONFIG` names, otherwise [`micwm_config::default_path`].
    #[must_use]
    pub fn from_env() -> Self {
        Self::at(std::env::var_os(CONFIG_ENV))
    }

    /// The file `named`, otherwise [`micwm_config::default_path`].
    pub(crate) fn at(named: Option<OsString>) -> Self {
        let path = match named {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            Some(_) | None => micwm_config::default_path(),
        };
        Self { path }
    }

    /// The file that is loaded.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The settings file that is loaded under the config.
    #[must_use]
    pub fn settings_path(&self) -> PathBuf {
        micwm_config::settings_path(&self.path)
    }
}

impl ConfigSource for FileConfig {
    fn load(&self) -> Result<Config, String> {
        match micwm_config::load_pair(&self.path, &self.settings_path()) {
            Ok(loaded) => Ok(loaded.config),
            Err(error) => Err(error.to_string()),
        }
    }

    fn fallback(&self) -> Config {
        micwm_config::default_config()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_missing_file_means_the_built_in_defaults() {
        let dir = TempDir::new();
        let source = FileConfig::at(Some(dir.path().join("none.lua").into_os_string()));
        let defaults = micwm_config::default_config();
        assert!(!defaults.bindings.is_empty());
        assert_eq!(source.load(), Ok(defaults.clone()));
        assert_eq!(source.fallback(), defaults);
    }

    #[test]
    fn a_valid_file_is_loaded_and_a_broken_one_reports_its_line() {
        let dir = TempDir::new();
        let path = dir.path().join("init.lua");
        let source = FileConfig::at(Some(path.clone().into_os_string()));
        assert_eq!(source.path(), path);
        fs::write(&path, "require('micwm').bind('alt-q', 'close')\n").unwrap();
        let config = source.load().unwrap();
        assert_eq!(config.bindings["default"].len(), 1);

        fs::write(
            &path,
            "local m = require('micwm')\nm.bind('alt-q', 'clsoe')\n",
        )
        .unwrap();
        let error = source.load().unwrap_err();
        assert!(
            error.starts_with(&format!("{}:2: ", path.display())),
            "{error}"
        );
        assert!(error.contains("clsoe"), "{error}");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_and_not_the_defaults() {
        let dir = TempDir::new();
        // A directory exists and cannot be read as a file.
        let source = FileConfig::at(Some(dir.path().as_os_str().to_owned()));
        let error = source.load().unwrap_err();
        assert!(error.contains("cannot read the file"), "{error}");
    }

    #[test]
    fn without_a_name_the_default_path_is_used() {
        let expected = micwm_config::default_path();
        assert_eq!(FileConfig::at(None).path(), expected);
        assert_eq!(FileConfig::at(Some(OsString::new())).path(), expected);
    }

    #[test]
    fn settings_json_next_to_the_config_is_read_under_it() {
        let dir = TempDir::new();
        let path = dir.path().join("init.lua");
        let source = FileConfig::at(Some(path.clone().into_os_string()));
        assert_eq!(source.settings_path(), dir.path().join("settings.json"));

        fs::write(source.settings_path(), r#"{ "version": 1, "gaps": 20 }"#).unwrap();
        let config = source.load().unwrap();
        assert_eq!(config.settings.gaps, 20);
        assert_eq!(config.bindings, micwm_config::default_config().bindings);

        fs::write(&path, "require('micwm').set { gaps = 3 }\n").unwrap();
        assert_eq!(source.load().unwrap().settings.gaps, 3);
    }

    #[test]
    fn a_broken_settings_json_is_an_error_that_names_it() {
        let dir = TempDir::new();
        let path = dir.path().join("init.lua");
        let source = FileConfig::at(Some(path.into_os_string()));
        fs::write(source.settings_path(), r#"{ "version": 1, "gap": 20 }"#).unwrap();
        let error = source.load().unwrap_err();
        let settings = source.settings_path().display().to_string();
        assert!(error.starts_with(&settings), "{error}");
        assert!(error.contains("unknown field `gap`"), "{error}");
        assert_eq!(source.fallback(), micwm_config::default_config());
    }
}
