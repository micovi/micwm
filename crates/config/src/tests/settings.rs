//! `settings.json`: its JSON form, saving, and its place under `init.lua`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, process};

use micwm_core::target::is_name;
use micwm_core::{BorderColor, BorderStyle, LayoutKind, UpdateCheck};
use proptest::prelude::*;

use crate::{AppWorkspaces, SettingsError, SettingsErrorKind, SettingsFile};

fn parse(text: &str) -> Result<SettingsFile, SettingsErrorKind> {
    SettingsFile::from_json(text)
}

fn invalid(text: &str) -> String {
    parse(text).unwrap_err().to_string()
}

#[test]
fn a_file_with_only_a_version_is_the_defaults() {
    assert_eq!(parse(r#"{ "version": 1 }"#), Ok(SettingsFile::default()));
}

#[test]
fn every_key_is_read() {
    let text = r##"{
        "version": 1,
        "gaps": 12,
        "default_layout": "niri",
        "update_check": "manual",
        "border": { "width": 4, "radius": 20, "color": "#FF8800" },
        "app_workspaces": {
            "enabled": true,
            "apps": { "com.Spotify.client": "9", "com.apple.Safari": "web" }
        }
    }"##;
    let apps = BTreeMap::from([
        ("com.apple.safari".to_owned(), "web".to_owned()),
        ("com.spotify.client".to_owned(), "9".to_owned()),
    ]);
    let expected = SettingsFile {
        gaps: Some(12),
        default_layout: Some(LayoutKind::Niri),
        update_check: Some(UpdateCheck::Manual),
        border: Some(BorderStyle {
            width: 4,
            radius: 20,
            color: BorderColor::Rgb {
                red: 255,
                green: 136,
                blue: 0,
            },
        }),
        app_workspaces: AppWorkspaces {
            enabled: true,
            apps,
        },
    };
    assert_eq!(parse(text), Ok(expected));
}

#[test]
fn a_null_border_and_an_empty_border_differ() {
    let none = parse(r#"{ "version": 1, "border": null }"#).unwrap();
    assert_eq!(none.border, None);
    let default = parse(r#"{ "version": 1, "border": {} }"#).unwrap();
    assert_eq!(default.border, Some(BorderStyle::default()));
}

#[test]
fn each_mistake_is_an_error_that_names_it() {
    let cases = [
        ("{", "EOF"),
        (r#"{ "gaps": 8 }"#, "version"),
        (r#"{ "version": 2 }"#, "version 2 is not supported"),
        (r#"{ "version": 1, "gap": 8 }"#, "unknown field `gap`"),
        (r#"{ "version": 1, "gaps": "8" }"#, "invalid type"),
        (r#"{ "version": 1, "gaps": -1 }"#, "invalid value"),
        (
            r#"{ "version": 1, "default_layout": "grid" }"#,
            "`default_layout` is `grid`",
        ),
        (
            r#"{ "version": 1, "update_check": "hourly" }"#,
            "`update_check` is `hourly`",
        ),
        (
            r#"{ "version": 1, "border": { "width": 0 } }"#,
            "`border.width` is `0`",
        ),
        (
            r#"{ "version": 1, "border": { "width": 21 } }"#,
            "`border.width` is `21`",
        ),
        (
            r#"{ "version": 1, "border": { "radius": 41 } }"#,
            "`border.radius` is `41`",
        ),
        (
            r#"{ "version": 1, "border": { "color": "red" } }"#,
            "`border.color` is `red`",
        ),
        (
            r#"{ "version": 1, "border": { "colour": "accent" } }"#,
            "unknown field `colour`",
        ),
        (
            r#"{ "version": 1, "app_workspaces": { "apps": { "": "1" } } }"#,
            "a bundle ID",
        ),
        (
            r#"{ "version": 1, "app_workspaces": { "apps": { "a.b": "focused" } } }"#,
            "the workspace of `a.b` is `focused`",
        ),
        (
            r#"{ "version": 1, "app_workspaces": { "apps": { "a.B": "1", "A.b": "2" } } }"#,
            "`a.b` is listed twice",
        ),
    ];
    for (text, detail) in cases {
        let message = invalid(text);
        assert!(message.contains(detail), "{text}: {message}");
    }
}

#[test]
fn printing_then_parsing_returns_the_same_settings() {
    let file = SettingsFile {
        gaps: Some(0),
        default_layout: Some(LayoutKind::Bsp),
        update_check: Some(UpdateCheck::Daily),
        border: Some(BorderStyle::default()),
        app_workspaces: AppWorkspaces {
            enabled: false,
            apps: BTreeMap::from([("com.apple.finder".to_owned(), "1".to_owned())]),
        },
    };
    let text = file.to_json().unwrap();
    assert!(text.starts_with("{\n  \"version\": 1,"), "{text}");
    assert!(text.ends_with("}\n"), "{text}");
    assert_eq!(parse(&text), Ok(file));
    assert_eq!(
        SettingsFile::default().to_json().unwrap(),
        "{\n  \"version\": 1\n}\n"
    );
}

/// A directory that is removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "micwm-config-test-{}-{}",
            process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The names of the entries of a directory, sorted.
fn names_in(folder: &Path) -> Vec<OsString> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        names.push(entry.unwrap().file_name());
    }
    names.sort();
    names
}

#[test]
fn a_missing_file_is_not_found() {
    let dir = TempDir::new();
    let error = SettingsFile::load(&dir.0.join("settings.json")).unwrap_err();
    assert!(error.is_not_found(), "{error}");
}

#[test]
fn a_broken_file_names_its_path() {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    fs::write(&path, r#"{ "version": 3 }"#).unwrap();
    let error = SettingsFile::load(&path).unwrap_err();
    assert!(!error.is_not_found());
    assert_eq!(
        error,
        SettingsError {
            path: path.display().to_string(),
            kind: SettingsErrorKind::Version(3),
        }
    );
    assert!(
        error
            .to_string()
            .starts_with(&format!("{}: version 3", path.display()))
    );
}

#[test]
fn saving_creates_the_directory_and_leaves_no_temporary_file() {
    let dir = TempDir::new();
    let folder = dir.0.join("micwm");
    let path = folder.join("settings.json");
    let file = SettingsFile {
        gaps: Some(4),
        ..SettingsFile::default()
    };
    file.save(&path).unwrap();
    assert_eq!(SettingsFile::load(&path), Ok(file));
    assert_eq!(names_in(&folder), vec!["settings.json"]);
}

#[test]
fn saving_through_a_symlink_writes_the_file_it_points_to() {
    let dir = TempDir::new();
    let (real, link) = (dir.0.join("real"), dir.0.join("link"));
    fs::create_dir_all(&real).unwrap();
    fs::create_dir_all(&link).unwrap();
    let target = real.join("settings.json");
    fs::write(&target, r#"{ "version": 1 }"#).unwrap();
    let path = link.join("settings.json");
    symlink(&target, &path).unwrap();
    let file = SettingsFile {
        gaps: Some(4),
        ..SettingsFile::default()
    };
    file.save(&path).unwrap();
    assert!(
        fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(SettingsFile::load(&target), Ok(file));
    assert_eq!(names_in(&real), vec!["settings.json"]);
    assert_eq!(names_in(&link), vec!["settings.json"]);
}

#[test]
fn saving_through_a_symlink_to_nothing_replaces_the_link() {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    symlink(dir.0.join("missing.json"), &path).unwrap();
    let file = SettingsFile::default();
    file.save(&path).unwrap();
    assert!(fs::symlink_metadata(&path).unwrap().file_type().is_file());
    assert_eq!(SettingsFile::load(&path), Ok(file));
    assert_eq!(names_in(&dir.0), vec!["settings.json"]);
}

#[test]
fn a_save_that_cannot_rename_removes_its_temporary_file() {
    let dir = TempDir::new();
    // A directory that is not empty where the file should be.
    let path = dir.0.join("settings.json");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("kept"), "x").unwrap();
    let error = SettingsFile::default().save(&path).unwrap_err();
    assert_eq!(error.path, path.display().to_string());
    let SettingsErrorKind::Write { .. } = error.kind else {
        panic!("not a write error: {error}");
    };
    assert_eq!(fs::read_to_string(path.join("kept")).unwrap(), "x");
    assert_eq!(names_in(&path), vec!["kept"]);
    assert_eq!(names_in(&dir.0), vec!["settings.json"]);
}

#[test]
fn a_failed_save_says_why_and_keeps_the_old_file() {
    let dir = TempDir::new();
    // A regular file where the directory should be.
    let blocker = dir.0.join("blocker");
    fs::write(&blocker, "x").unwrap();
    let error = SettingsFile::default()
        .save(&blocker.join("settings.json"))
        .unwrap_err();
    let SettingsErrorKind::Write { .. } = error.kind else {
        panic!("not a write error: {error}");
    };
    assert!(error.to_string().contains("cannot write the file"));
    assert_eq!(fs::read_to_string(&blocker).unwrap(), "x");
}

fn settings_file() -> impl Strategy<Value = SettingsFile> {
    let layout = prop::sample::select(vec![LayoutKind::Bsp, LayoutKind::Niri]);
    let check = prop::sample::select(vec![UpdateCheck::Daily, UpdateCheck::Manual]);
    let color = prop_oneof![
        Just(BorderColor::Accent),
        any::<(u8, u8, u8)>().prop_map(|(red, green, blue)| BorderColor::Rgb { red, green, blue }),
    ];
    let border = (1u32..=20, 0u32..=40, color).prop_map(|(width, radius, color)| BorderStyle {
        width,
        radius,
        color,
    });
    let workspace = "[a-z0-9]{1,8}".prop_filter("a workspace name", |name| is_name(name));
    let apps = prop::collection::btree_map("[a-z][a-z0-9.]{0,20}", workspace, 0..5);
    (
        prop::option::of(any::<u32>()),
        prop::option::of(layout),
        prop::option::of(check),
        prop::option::of(border),
        any::<bool>(),
        apps,
    )
        .prop_map(
            |(gaps, default_layout, update_check, border, enabled, apps)| SettingsFile {
                gaps,
                default_layout,
                update_check,
                border,
                app_workspaces: AppWorkspaces { enabled, apps },
            },
        )
}

proptest! {
    #[test]
    fn saving_then_loading_returns_the_same_settings(file in settings_file()) {
        let dir = TempDir::new();
        let path = dir.0.join("settings.json");
        file.save(&path).unwrap();
        prop_assert_eq!(SettingsFile::load(&path), Ok(file));
    }
}
