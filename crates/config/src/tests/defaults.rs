//! The built-in config and the default path.

use std::ffi::OsString;
use std::path::PathBuf;

use micwm_core::{Command, Config, DEFAULT_MODE, LayoutKind, Settings};

use crate::{DEFAULT_INIT_LUA, default_config, default_path, load_str, resolve_path};

fn command(config: &Config, mode: &str, key: &str) -> String {
    let chord = key.parse().unwrap();
    let Some(command) = config.binding(mode, &chord) else {
        panic!("`{key}` is not bound in mode `{mode}`");
    };
    command.to_string()
}

#[test]
fn embedded_default_loads() {
    let config = load_str(DEFAULT_INIT_LUA, "default_init.lua").unwrap();
    assert_eq!(config, default_config());
    assert_ne!(config, Config::default());
}

#[test]
fn default_settings_and_rules() {
    let config = default_config();
    assert_eq!(config.settings.gaps, 8);
    assert_eq!(config.settings.default_layout, LayoutKind::Bsp);
    // The file sets nothing, so that a copy of it leaves every setting to settings.json.
    assert_eq!(config.settings, Settings::default());
    assert!(config.rules.is_empty());
    assert_eq!(config.modes(), vec![DEFAULT_MODE, "resize"]);
}

#[test]
fn default_keymap_directions() {
    let config = default_config();
    let directions = [("h", "left"), ("j", "down"), ("k", "up"), ("l", "right")];
    for (key, direction) in directions {
        let focus = command(&config, DEFAULT_MODE, &format!("alt-{key}"));
        assert_eq!(focus, format!("focus {direction}"));
        let moved = command(&config, DEFAULT_MODE, &format!("alt-shift-{key}"));
        assert_eq!(moved, format!("move {direction}"));
        let resize = command(&config, "resize", key);
        assert_eq!(resize, format!("resize {direction} 5"));
    }
}

#[test]
fn default_keymap_workspaces() {
    let config = default_config();
    for i in 1..=9 {
        let show = command(&config, DEFAULT_MODE, &format!("alt-{i}"));
        assert_eq!(show, format!("workspace {i}"));
        let send = command(&config, DEFAULT_MODE, &format!("alt-shift-{i}"));
        assert_eq!(send, format!("move-to-workspace {i}"));
    }
}

#[test]
fn default_keymap_single_keys() {
    let config = default_config();
    for (mode, key, expected) in [
        (DEFAULT_MODE, "alt-tab", "workspace back"),
        (DEFAULT_MODE, "alt-f", "zoom"),
        (DEFAULT_MODE, "alt-shift-space", "float"),
        (DEFAULT_MODE, "alt-r", "mode resize"),
        (DEFAULT_MODE, "alt-shift-slash", "shortcuts"),
        ("resize", "escape", "mode default"),
    ] {
        assert_eq!(command(&config, mode, key), expected, "{key}");
    }
    assert_eq!(config.bindings[DEFAULT_MODE].len(), 32);
    assert_eq!(config.bindings["resize"].len(), 5);
}

#[test]
fn default_keymap_retiles_with_alt_shift_r() {
    let config = default_config();
    assert_eq!(command(&config, DEFAULT_MODE, "alt-shift-r"), "retile");
}

#[test]
fn every_default_mode_command_has_a_target() {
    let config = default_config();
    for bindings in config.bindings.values() {
        for command in bindings.values() {
            if let Command::Mode(name) = command {
                assert!(config.has_mode(name), "mode `{name}` is missing");
            }
        }
    }
}

#[test]
fn path_uses_an_absolute_xdg_config_home() {
    let path = resolve_path(Some(OsString::from("/xdg")), Some(PathBuf::from("/home/u")));
    assert_eq!(path, PathBuf::from("/xdg/micwm/init.lua"));
}

#[test]
fn path_falls_back_to_the_home_directory() {
    let home = Some(PathBuf::from("/home/u"));
    let expected = PathBuf::from("/home/u/.config/micwm/init.lua");
    assert_eq!(resolve_path(None, home.clone()), expected);
    assert_eq!(resolve_path(Some(OsString::new()), home.clone()), expected);
    assert_eq!(
        resolve_path(Some(OsString::from("relative")), home),
        expected
    );
}

#[test]
fn path_without_a_home_directory_is_relative() {
    assert_eq!(
        resolve_path(None, None),
        PathBuf::from(".config/micwm/init.lua")
    );
}

#[test]
fn default_path_ends_with_the_file_name() {
    assert!(default_path().ends_with("micwm/init.lua"));
}
