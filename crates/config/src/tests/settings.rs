//! `settings.json`: its JSON form, saving, and its place under `init.lua`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, io, process};

use micwm_core::target::is_name;
use micwm_core::{BorderColor, BorderStyle, LayoutKind, Rule, UpdateCheck};
use proptest::prelude::*;

use crate::{
    AppWorkspaces, DEFAULT_INIT_LUA, LoadError, Loaded, Locked, SettingKey, SettingsError,
    SettingsErrorKind, SettingsFile, default_config, load_over, load_pair, settings_path,
};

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
        "hud": false,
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
        hud: Some(false),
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
        (
            r#"{ "version": 2, "future": 1 }"#,
            "version 2 is not supported",
        ),
        (r#"{ "version": "1" }"#, "`version`: invalid type"),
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
        (r#"{ "version": 1, "hud": "no" }"#, "invalid type"),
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
            r#"{ "version": 1, "app_workspaces": { "on": true } }"#,
            "unknown field `on`",
        ),
        (r#"{ "version": 1, "border": true }"#, "invalid type"),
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
        hud: Some(false),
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
fn a_directory_in_place_of_the_file_is_a_read_error_and_not_a_missing_file() {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    fs::create_dir_all(&path).unwrap();
    let error = SettingsFile::load(&path).unwrap_err();
    assert!(!error.is_not_found(), "{error}");
    let SettingsErrorKind::Read { kind, .. } = &error.kind else {
        panic!("not a read error: {error}");
    };
    assert_ne!(*kind, io::ErrorKind::NotFound);

    let pair = load_pair(&dir.0.join("init.lua"), &path).unwrap_err();
    assert_eq!(pair, LoadError::Settings(error));
    let message = pair.to_string();
    assert!(
        message.starts_with(&format!("{}: cannot read the file", path.display())),
        "{message}"
    );
}

/// A directory nothing can be created in, writable again when dropped so that it
/// can be removed.
struct ReadOnlyDir(TempDir);

impl ReadOnlyDir {
    fn new() -> Self {
        let dir = TempDir::new();
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o500)).unwrap();
        Self(dir)
    }
}

impl Drop for ReadOnlyDir {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.0.0, fs::Permissions::from_mode(0o700));
    }
}

/// Saves to `name` below a read-only directory and checks that the save fails as a
/// write error that leaves nothing behind.
fn save_below_a_read_only_directory(name: &str) {
    let dir = ReadOnlyDir::new();
    let folder = &dir.0.0;
    let path = folder.join(name);
    let Err(error) = SettingsFile::default().save(&path) else {
        // Root may write anywhere, so there is no failure to look at.
        return;
    };
    assert_eq!(error.path, path.display().to_string());
    let SettingsErrorKind::Write { message } = &error.kind else {
        panic!("not a write error: {error}");
    };
    assert!(!message.is_empty());
    assert!(names_in(folder).is_empty(), "something was left behind");
}

#[test]
fn a_save_into_a_read_only_directory_is_a_write_error() {
    save_below_a_read_only_directory("settings.json");
}

#[test]
fn a_save_that_cannot_create_its_directory_is_a_write_error() {
    save_below_a_read_only_directory("sub/settings.json");
}

#[test]
fn saving_keeps_the_permissions_of_the_file_it_replaces() {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    fs::write(&path, r#"{ "version": 1 }"#).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let file = SettingsFile {
        gaps: Some(4),
        ..SettingsFile::default()
    };
    file.save(&path).unwrap();
    assert_eq!(SettingsFile::load(&path), Ok(file));
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    assert_eq!(names_in(&dir.0), vec!["settings.json"]);
}

#[test]
fn saves_at_the_same_time_leave_one_whole_file_and_no_temporary_file() {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    let mut saves = Vec::new();
    for gaps in 0..8 {
        let path = path.clone();
        saves.push(std::thread::spawn(move || {
            let file = SettingsFile {
                gaps: Some(gaps),
                ..SettingsFile::default()
            };
            file.save(&path)
        }));
    }
    for save in saves {
        assert_eq!(save.join().unwrap(), Ok(()));
    }
    let gaps = SettingsFile::load(&path).unwrap().gaps.unwrap();
    assert!(gaps < 8, "{gaps}");
    assert_eq!(names_in(&dir.0), vec!["settings.json"]);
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
fn a_save_below_a_regular_file_fails_to_resolve_its_path_and_keeps_that_file() {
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

/// Saves `file` into an empty directory, which has to stay empty, and returns why
/// the save was refused.
fn refused(file: &SettingsFile) -> SettingsErrorKind {
    let dir = TempDir::new();
    let path = dir.0.join("settings.json");
    let error = file.save(&path).unwrap_err();
    assert_eq!(error.path, path.display().to_string());
    assert_eq!(file.to_json(), Err(error.kind.clone()));
    assert!(names_in(&dir.0).is_empty(), "a file was written");
    error.kind
}

fn bordered(width: u32, radius: u32) -> SettingsFile {
    SettingsFile {
        border: Some(BorderStyle {
            width,
            radius,
            color: BorderColor::Accent,
        }),
        ..SettingsFile::default()
    }
}

fn assigning(app: &str, workspace: &str) -> SettingsFile {
    SettingsFile {
        app_workspaces: AppWorkspaces {
            enabled: true,
            apps: BTreeMap::from([(app.to_owned(), workspace.to_owned())]),
        },
        ..SettingsFile::default()
    }
}

fn not_valid(what: &str, value: &str, expected: &'static str) -> SettingsErrorKind {
    SettingsErrorKind::Invalid {
        what: what.to_owned(),
        value: value.to_owned(),
        expected,
    }
}

#[test]
fn a_border_width_out_of_range_is_not_saved() {
    let kind = refused(&bordered(99, 0));
    assert_eq!(kind, not_valid("`border.width`", "99", "1 to 20"));
    assert_eq!(
        parse(r#"{ "version": 1, "border": { "width": 99 } }"#),
        Err(kind)
    );
}

#[test]
fn a_border_radius_out_of_range_is_not_saved() {
    let kind = refused(&bordered(1, 41));
    assert_eq!(kind, not_valid("`border.radius`", "41", "0 to 40"));
    assert_eq!(
        parse(r#"{ "version": 1, "border": { "radius": 41 } }"#),
        Err(kind)
    );
}

#[test]
fn a_workspace_that_is_not_a_name_is_not_saved() {
    let kind = refused(&assigning("a.b", "focused"));
    let SettingsErrorKind::Invalid { what, value, .. } = &kind else {
        panic!("not an invalid value: {kind}");
    };
    assert_eq!(
        (what.as_str(), value.as_str()),
        ("the workspace of `a.b`", "focused")
    );
    let text = r#"{ "version": 1, "app_workspaces": { "apps": { "a.b": "focused" } } }"#;
    assert_eq!(parse(text), Err(kind));
}

#[test]
fn an_empty_bundle_id_is_not_saved() {
    let kind = refused(&assigning("", "1"));
    assert_eq!(
        kind,
        not_valid("a key of `app_workspaces.apps`", "", "a bundle ID")
    );
    let text = r#"{ "version": 1, "app_workspaces": { "apps": { "": "1" } } }"#;
    assert_eq!(parse(text), Err(kind));
}

#[test]
fn a_bundle_id_with_an_upper_case_letter_is_not_saved() {
    let kind = refused(&assigning("com.apple.Safari", "web"));
    assert_eq!(
        kind,
        not_valid(
            "a key of `app_workspaces.apps`",
            "com.apple.Safari",
            "a lower-case bundle ID"
        )
    );
}

#[test]
fn an_app_listed_twice_has_its_own_error() {
    let text = r#"{ "version": 1, "app_workspaces": { "apps": { "a.B": "1", "A.b": "2" } } }"#;
    let kind = parse(text).unwrap_err();
    assert_eq!(
        kind,
        SettingsErrorKind::Duplicate {
            app: "a.b".to_owned()
        }
    );
    assert_eq!(
        kind.to_string(),
        "`a.b` is listed twice in `app_workspaces.apps`"
    );
}

#[test]
fn assigning_lower_cases_the_app_and_replaces_its_workspace() {
    let mut apps = AppWorkspaces::default();
    assert_eq!(apps.assign("com.apple.Safari", "web"), Ok(()));
    assert_eq!(apps.assign("COM.apple.safari", "2"), Ok(()));
    assert_eq!(
        apps.apps,
        BTreeMap::from([("com.apple.safari".to_owned(), "2".to_owned())])
    );
    assert!(!apps.enabled);
    let file = SettingsFile {
        app_workspaces: apps,
        ..SettingsFile::default()
    };
    assert_eq!(parse(&file.to_json().unwrap()), Ok(file));
}

#[test]
fn assigning_refuses_what_would_not_load_and_changes_nothing() {
    let mut apps = AppWorkspaces::default();
    apps.assign("a.b", "1").unwrap();
    let before = apps.clone();
    assert_eq!(
        apps.assign("", "1"),
        Err(not_valid(
            "a key of `app_workspaces.apps`",
            "",
            "a bundle ID"
        ))
    );
    for workspace in ["", "focused", "#1", "a:b", "two words"] {
        let SettingsErrorKind::Invalid { what, value, .. } =
            apps.assign("A.B", workspace).unwrap_err()
        else {
            panic!("not an invalid value for {workspace:?}");
        };
        assert_eq!(
            (what.as_str(), value.as_str()),
            ("the workspace of `a.b`", workspace)
        );
    }
    assert_eq!(apps, before);
}

#[test]
fn unassigning_ignores_case_and_says_whether_the_app_was_assigned() {
    let mut apps = AppWorkspaces::default();
    apps.assign("com.apple.safari", "web").unwrap();
    assert!(!apps.unassign("com.apple.finder"));
    assert!(apps.unassign("com.Apple.Safari"));
    assert!(apps.apps.is_empty());
    assert!(!apps.unassign("com.apple.safari"));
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
        prop::option::of(any::<bool>()),
        prop::option::of(border),
        any::<bool>(),
        apps,
    )
        .prop_map(
            |(gaps, default_layout, update_check, hud, border, enabled, apps)| SettingsFile {
                gaps,
                default_layout,
                update_check,
                hud,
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

fn assigned() -> SettingsFile {
    SettingsFile {
        gaps: Some(20),
        default_layout: Some(LayoutKind::Niri),
        update_check: Some(UpdateCheck::Manual),
        hud: Some(false),
        border: Some(BorderStyle::default()),
        app_workspaces: AppWorkspaces {
            enabled: true,
            apps: BTreeMap::from([("com.spotify.client".to_owned(), "9".to_owned())]),
        },
    }
}

fn over(file: &SettingsFile, lua: &str) -> Loaded {
    load_over(
        file,
        &format!("local m = require('micwm')\n{lua}"),
        "test.lua",
    )
    .unwrap()
}

fn rule(app: &str, workspace: &str) -> Rule {
    Rule {
        app: app.to_owned(),
        float: None,
        workspace: Some(workspace.to_owned()),
    }
}

#[test]
fn the_file_replaces_the_defaults_and_locks_nothing() {
    let loaded = over(&assigned(), "");
    assert_eq!(loaded.config.settings.gaps, 20);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    assert_eq!(loaded.config.settings.update_check, UpdateCheck::Manual);
    assert!(!loaded.config.settings.hud);
    assert_eq!(loaded.config.settings.border, Some(BorderStyle::default()));
    assert_eq!(loaded.config.rules, vec![rule("com.spotify.client", "9")]);
    assert_eq!(loaded.locked, Locked::default());
}

#[test]
fn the_example_init_lua_sets_nothing_so_the_file_decides() {
    let before = default_config();
    let loaded = load_over(&assigned(), DEFAULT_INIT_LUA, "default_init.lua").unwrap();
    assert_eq!(loaded.config.settings.gaps, 20);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    assert_eq!(loaded.config.settings.update_check, UpdateCheck::Manual);
    assert!(!loaded.config.settings.hud);
    assert!(loaded.locked.settings.is_empty(), "{:?}", loaded.locked);
    assert_eq!(loaded.config.bindings, before.bindings);
}

#[test]
fn init_lua_wins_and_locks_what_it_sets() {
    let lua = "m.set { gaps = 2, border = false }\n\
               m.rule { app = 'com.Spotify.client', workspace = 'media' }\n\
               m.rule { app = 'com.apple.finder', float = true }";
    let loaded = over(&assigned(), lua);
    assert_eq!(loaded.config.settings.gaps, 2);
    assert_eq!(loaded.config.settings.border, None);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    // Later rules win, so the rule of init.lua decides.
    assert_eq!(loaded.config.rules[0], rule("com.spotify.client", "9"));
    assert_eq!(loaded.config.rules[1], rule("com.Spotify.client", "media"));
    assert_eq!(
        loaded.locked,
        Locked {
            settings: BTreeSet::from([SettingKey::Gaps, SettingKey::Border]),
            apps: BTreeSet::from(["com.spotify.client".to_owned()]),
        }
    );
}

#[test]
fn the_strip_setting_of_the_file_is_read_and_an_absent_one_is_the_default() {
    let off = parse(r#"{ "version": 1, "hud": false }"#).unwrap();
    assert_eq!(off.hud, Some(false));
    let loaded = over(&off, "");
    assert!(!loaded.config.settings.hud);
    assert!(loaded.locked.settings.is_empty(), "{:?}", loaded.locked);
    assert!(over(&SettingsFile::default(), "").config.settings.hud);
}

#[test]
fn init_lua_wins_over_the_strip_setting_of_the_file_and_locks_it() {
    let off = parse(r#"{ "version": 1, "hud": false }"#).unwrap();
    let loaded = over(&off, "m.set { hud = true }");
    assert!(loaded.config.settings.hud);
    assert_eq!(loaded.locked.settings, BTreeSet::from([SettingKey::Hud]));
    let loaded = over(&SettingsFile::default(), "m.set { hud = false }");
    assert!(!loaded.config.settings.hud);
    assert_eq!(loaded.locked.settings, BTreeSet::from([SettingKey::Hud]));
}

#[test]
fn every_set_field_has_its_key() {
    let lua = "m.set { gaps = 1, default_layout = 'bsp', update_check = 'daily', border = true, \
               hud = true }";
    let keys = [
        SettingKey::Gaps,
        SettingKey::DefaultLayout,
        SettingKey::UpdateCheck,
        SettingKey::Border,
        SettingKey::Hud,
    ];
    assert_eq!(
        over(&SettingsFile::default(), lua).locked.settings,
        BTreeSet::from(keys)
    );
}

#[test]
fn disabled_assignments_stay_in_the_file_and_make_no_rules() {
    let mut file = assigned();
    file.app_workspaces.enabled = false;
    assert!(over(&file, "").config.rules.is_empty());
    assert_eq!(file.app_workspaces.apps.len(), 1);
}

#[test]
fn the_pair_loads_without_init_lua() {
    let dir = TempDir::new();
    let init = dir.0.join("init.lua");
    let settings = settings_path(&init);
    assert_eq!(settings, dir.0.join("settings.json"));

    // Neither file: the built-in defaults.
    let loaded = load_pair(&init, &settings).unwrap();
    assert_eq!(loaded.config, default_config());
    assert_eq!(loaded.locked, Locked::default());

    // Only settings.json: the built-in keys with the file's settings, nothing locked.
    assigned().save(&settings).unwrap();
    let loaded = load_pair(&init, &settings).unwrap();
    assert_eq!(loaded.config.settings.gaps, 20);
    assert_eq!(loaded.config.bindings, default_config().bindings);
    assert_eq!(loaded.config.rules, vec![rule("com.spotify.client", "9")]);
    assert_eq!(loaded.locked, Locked::default());
}

#[test]
fn the_pair_loads_init_lua_over_the_file_or_alone() {
    let dir = TempDir::new();
    let init = dir.0.join("init.lua");
    let settings = settings_path(&init);
    assigned().save(&settings).unwrap();

    // Both: init.lua over the file.
    fs::write(&init, "require('micwm').set { gaps = 3 }\n").unwrap();
    let loaded = load_pair(&init, &settings).unwrap();
    assert_eq!(loaded.config.settings.gaps, 3);
    assert_eq!(loaded.config.settings.default_layout, LayoutKind::Niri);
    assert_eq!(loaded.locked.settings, BTreeSet::from([SettingKey::Gaps]));

    // Only init.lua.
    fs::remove_file(&settings).unwrap();
    assert_eq!(load_pair(&init, &settings).unwrap().config.settings.gaps, 3);
}

#[test]
fn the_pair_fails_on_a_broken_file_of_either_kind() {
    let dir = TempDir::new();
    let init = dir.0.join("init.lua");
    let settings = settings_path(&init);
    fs::write(&settings, "{").unwrap();
    let message = load_pair(&init, &settings).unwrap_err().to_string();
    assert!(
        message.starts_with(&settings.display().to_string()),
        "{message}"
    );

    fs::remove_file(&settings).unwrap();
    fs::write(&init, "require('micwm').bind('alt-q', 'clsoe')\n").unwrap();
    let message = load_pair(&init, &settings).unwrap_err().to_string();
    assert!(
        message.starts_with(&format!("{}:1: ", init.display())),
        "{message}"
    );

    // A directory exists and cannot be read as a file.
    let message = load_pair(&dir.0, &settings).unwrap_err().to_string();
    assert!(message.contains("cannot read the file"), "{message}");
}
