//! `settings.json`: its JSON form, saving, and its place under `init.lua`.

use std::collections::BTreeMap;

use micwm_core::{BorderColor, BorderStyle, LayoutKind, UpdateCheck};

use crate::{AppWorkspaces, SettingsErrorKind, SettingsFile};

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
