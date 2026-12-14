//! Window classification: a pure function from Accessibility attributes to a
//! [`WindowKind`].
//!
//! The rules, in order:
//!
//! 1. The first matching [`AppException`] with [`ExceptionRule::Force`] decides.
//! 2. A role other than `AXWindow` (a sheet, a drawer), a window layer other than 0, or
//!    no title bar buttons at all: [`WindowKind::Ignored`].
//! 3. A subrole other than `AXStandardWindow`, or no enabled fullscreen button:
//!    [`WindowKind::Floating`].
//! 4. Anything else: [`WindowKind::Tiled`].
//!
//! Exceptions relax rules 2 and 3 for apps that draw their own title bar. Titles are
//! never used: they are often empty while an app starts.

use std::borrow::Cow;

use micwm_core::WindowKind;
use serde::{Deserialize, Serialize};

/// The role of a real window.
pub const ROLE_WINDOW: &str = "AXWindow";
/// The subrole of an ordinary document or app window.
pub const SUBROLE_STANDARD: &str = "AXStandardWindow";

/// The state of one title bar button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    /// The window has no such button.
    #[default]
    Absent,
    /// The button exists and is disabled.
    Disabled,
    /// The button exists and is enabled.
    Enabled,
}

/// What classification looks at. Plain data, so a dump from a real window can be kept
/// as a JSON fixture.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxAttributes {
    /// The bundle ID of the owning app; empty when it has none.
    pub bundle_id: String,
    /// `AXRole`.
    pub role: Option<String>,
    /// `AXSubrole`.
    pub subrole: Option<String>,
    /// `AXIdentifier`.
    pub identifier: Option<String>,
    /// `AXCloseButton`.
    pub close_button: Button,
    /// `AXFullScreenButton`.
    pub fullscreen_button: Button,
    /// `AXMinimizeButton`.
    pub minimize_button: Button,
    /// `AXZoomButton`.
    pub zoom_button: Button,
    /// The window layer from the window server; `None` when it could not be read.
    pub layer: Option<i32>,
}

impl AxAttributes {
    fn has_any_button(&self) -> bool {
        [
            self.close_button,
            self.fullscreen_button,
            self.minimize_button,
            self.zoom_button,
        ]
        .iter()
        .any(|button| *button != Button::Absent)
    }
}

/// What an exception changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExceptionRule {
    /// The verdict, without looking at anything else.
    Force(WindowKind),
    /// The app can hide its title bar: missing buttons neither ignore nor float the
    /// window.
    ButtonsOptional,
    /// The app has real windows without an enabled fullscreen button.
    FullscreenButtonOptional,
}

/// A per-app exception to the classification rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppException {
    /// The bundle ID, compared without case.
    pub app: Cow<'static, str>,
    /// When set, only windows with this `AXIdentifier` match.
    pub identifier: Option<Cow<'static, str>>,
    /// What changes for matching windows.
    pub rule: ExceptionRule,
}

impl AppException {
    /// An exception for every window of an app.
    #[must_use]
    pub const fn app(app: &'static str, rule: ExceptionRule) -> Self {
        Self {
            app: Cow::Borrowed(app),
            identifier: None,
            rule,
        }
    }

    /// An exception for the windows of an app that have a given `AXIdentifier`.
    #[must_use]
    pub const fn window(app: &'static str, identifier: &'static str, rule: ExceptionRule) -> Self {
        Self {
            app: Cow::Borrowed(app),
            identifier: Some(Cow::Borrowed(identifier)),
            rule,
        }
    }

    fn matches(&self, attributes: &AxAttributes) -> bool {
        if !self.app.eq_ignore_ascii_case(&attributes.bundle_id) {
            return false;
        }
        match &self.identifier {
            Some(identifier) => attributes.identifier.as_deref() == Some(identifier.as_ref()),
            None => true,
        }
    }
}

/// The exceptions that ship with micwm. Earlier entries win.
pub const BUILTIN_EXCEPTIONS: &[AppException] = &[
    // Panels that position themselves.
    AppException::window(
        "com.mitchellh.ghostty",
        "com.mitchellh.ghostty.quickTerminal",
        ExceptionRule::Force(WindowKind::Ignored),
    ),
    AppException::window(
        "com.apple.dt.Xcode",
        "open_quickly",
        ExceptionRule::Force(WindowKind::Ignored),
    ),
    // Fixed-size apps.
    AppException::app(
        "com.apple.PhotoBooth",
        ExceptionRule::Force(WindowKind::Floating),
    ),
    AppException::app(
        "com.apple.iphonesimulator",
        ExceptionRule::Force(WindowKind::Floating),
    ),
    // Terminals and editors with an option to hide the title bar.
    AppException::app("com.mitchellh.ghostty", ExceptionRule::ButtonsOptional),
    AppException::app("org.alacritty", ExceptionRule::ButtonsOptional),
    AppException::app("net.kovidgoyal.kitty", ExceptionRule::ButtonsOptional),
    AppException::app("com.github.wez.wezterm", ExceptionRule::ButtonsOptional),
    AppException::app("com.googlecode.iterm2", ExceptionRule::ButtonsOptional),
    AppException::app("org.gnu.Emacs", ExceptionRule::ButtonsOptional),
    // Real windows whose fullscreen button is missing or disabled.
    AppException::app("com.google.Chrome", ExceptionRule::FullscreenButtonOptional),
    AppException::app(
        "com.apple.ActivityMonitor",
        ExceptionRule::FullscreenButtonOptional,
    ),
    AppException::app(
        "com.microsoft.VSCode",
        ExceptionRule::FullscreenButtonOptional,
    ),
    AppException::app(
        "com.valvesoftware.steam",
        ExceptionRule::FullscreenButtonOptional,
    ),
];

/// Classifies a window. `exceptions` are tried in order and the first match applies;
/// pass user exceptions before [`BUILTIN_EXCEPTIONS`].
#[must_use]
pub fn classify(attributes: &AxAttributes, exceptions: &[AppException]) -> WindowKind {
    let rule = exceptions
        .iter()
        .find(|exception| exception.matches(attributes))
        .map(|exception| exception.rule);
    let (buttons_required, fullscreen_required) = match rule {
        Some(ExceptionRule::Force(kind)) => return kind,
        Some(ExceptionRule::ButtonsOptional) => (false, false),
        Some(ExceptionRule::FullscreenButtonOptional) => (true, false),
        None => (true, true),
    };
    if is_ignored(attributes, buttons_required) {
        return WindowKind::Ignored;
    }
    if attributes.subrole.as_deref() != Some(SUBROLE_STANDARD) {
        return WindowKind::Floating;
    }
    if fullscreen_required && attributes.fullscreen_button != Button::Enabled {
        return WindowKind::Floating;
    }
    WindowKind::Tiled
}

fn is_ignored(attributes: &AxAttributes, buttons_required: bool) -> bool {
    let not_a_window = attributes
        .role
        .as_deref()
        .is_some_and(|role| role != ROLE_WINDOW);
    let other_layer = attributes.layer.is_some_and(|layer| layer != 0);
    not_a_window || other_layer || (buttons_required && !attributes.has_any_button())
}

/// Serde form of [`WindowKind`], which has no serde support of its own.
#[derive(Serialize, Deserialize)]
#[serde(remote = "WindowKind", rename_all = "snake_case")]
enum WindowKindText {
    Tiled,
    Floating,
    Ignored,
}

/// A classification test case: attributes dumped from a real window and the verdict
/// they must get. The files under `crates/macos/fixtures/` have this shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    /// What the window is, for the reader.
    pub description: String,
    /// The dumped attributes.
    pub attributes: AxAttributes,
    /// The verdict [`classify`] must give with [`BUILTIN_EXCEPTIONS`].
    #[serde(with = "WindowKindText")]
    pub expected: WindowKind,
}

impl Fixture {
    /// A fixture for freshly dumped attributes, expecting the current verdict. Review
    /// `expected` before committing the file.
    #[must_use]
    pub fn capture(attributes: AxAttributes) -> Self {
        let expected = classify(&attributes, BUILTIN_EXCEPTIONS);
        Self {
            description: format!("captured from {}", attributes.bundle_id),
            attributes,
            expected,
        }
    }

    /// The fixture as pretty-printed JSON.
    ///
    /// # Errors
    ///
    /// Never in practice; the type holds only strings and numbers.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    fn standard() -> AxAttributes {
        AxAttributes {
            bundle_id: "com.example.app".to_owned(),
            role: Some(ROLE_WINDOW.to_owned()),
            subrole: Some(SUBROLE_STANDARD.to_owned()),
            identifier: None,
            close_button: Button::Enabled,
            fullscreen_button: Button::Enabled,
            minimize_button: Button::Enabled,
            zoom_button: Button::Enabled,
            layer: Some(0),
        }
    }

    fn buttonless(bundle_id: &str) -> AxAttributes {
        AxAttributes {
            bundle_id: bundle_id.to_owned(),
            close_button: Button::Absent,
            fullscreen_button: Button::Absent,
            minimize_button: Button::Absent,
            zoom_button: Button::Absent,
            ..standard()
        }
    }

    fn load_fixtures() -> Vec<(String, Fixture)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let mut fixtures = Vec::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = fs::read_to_string(&path).unwrap();
            let fixture: Fixture =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            fixtures.push((name, fixture));
        }
        fixtures.sort_by(|a, b| a.0.cmp(&b.0));
        fixtures
    }

    #[test]
    fn every_fixture_gets_its_expected_verdict() {
        let fixtures = load_fixtures();
        assert!(fixtures.len() >= 5, "only {} fixtures", fixtures.len());
        for (name, fixture) in fixtures {
            assert_eq!(
                classify(&fixture.attributes, BUILTIN_EXCEPTIONS),
                fixture.expected,
                "{name}: {}",
                fixture.description
            );
        }
    }

    #[test]
    fn fixtures_cover_every_verdict() {
        let fixtures = load_fixtures();
        for kind in [WindowKind::Tiled, WindowKind::Floating, WindowKind::Ignored] {
            assert!(fixtures.iter().any(|(_, f)| f.expected == kind), "{kind:?}");
        }
    }

    #[test]
    fn a_standard_window_is_tiled() {
        assert_eq!(classify(&standard(), &[]), WindowKind::Tiled);
    }

    #[test]
    fn an_unknown_layer_counts_as_normal() {
        let attributes = AxAttributes {
            layer: None,
            ..standard()
        };
        assert_eq!(classify(&attributes, &[]), WindowKind::Tiled);
    }

    #[test]
    fn another_subrole_floats() {
        for subrole in [Some("AXDialog"), Some("AXFloatingWindow"), None] {
            let attributes = AxAttributes {
                subrole: subrole.map(str::to_owned),
                ..standard()
            };
            assert_eq!(classify(&attributes, &[]), WindowKind::Floating);
        }
    }

    #[test]
    fn a_missing_or_disabled_fullscreen_button_floats() {
        for button in [Button::Absent, Button::Disabled] {
            let attributes = AxAttributes {
                fullscreen_button: button,
                ..standard()
            };
            assert_eq!(classify(&attributes, &[]), WindowKind::Floating);
        }
    }

    #[test]
    fn another_layer_or_role_or_no_buttons_is_ignored() {
        let layered = AxAttributes {
            layer: Some(25),
            ..standard()
        };
        assert_eq!(classify(&layered, &[]), WindowKind::Ignored);
        let sheet = AxAttributes {
            role: Some("AXSheet".to_owned()),
            ..standard()
        };
        assert_eq!(classify(&sheet, &[]), WindowKind::Ignored);
        assert_eq!(
            classify(&buttonless("com.example.app"), &[]),
            WindowKind::Ignored
        );
    }

    #[test]
    fn a_disabled_button_still_counts_as_a_button() {
        let attributes = AxAttributes {
            close_button: Button::Disabled,
            ..buttonless("com.example.app")
        };
        assert_eq!(classify(&attributes, &[]), WindowKind::Floating);
    }

    #[test]
    fn buttons_optional_tiles_a_bare_window_but_keeps_the_other_rules() {
        let exceptions = [AppException::app(
            "com.example.term",
            ExceptionRule::ButtonsOptional,
        )];
        let bare = buttonless("com.example.term");
        assert_eq!(classify(&bare, &exceptions), WindowKind::Tiled);
        let layered = AxAttributes {
            layer: Some(3),
            ..bare.clone()
        };
        assert_eq!(classify(&layered, &exceptions), WindowKind::Ignored);
        let dialog = AxAttributes {
            subrole: Some("AXDialog".to_owned()),
            ..bare
        };
        assert_eq!(classify(&dialog, &exceptions), WindowKind::Floating);
    }

    #[test]
    fn fullscreen_optional_still_needs_some_button() {
        let exceptions = [AppException::app(
            "com.example.app",
            ExceptionRule::FullscreenButtonOptional,
        )];
        let no_fullscreen = AxAttributes {
            fullscreen_button: Button::Disabled,
            ..standard()
        };
        assert_eq!(classify(&no_fullscreen, &exceptions), WindowKind::Tiled);
        assert_eq!(
            classify(&buttonless("com.example.app"), &exceptions),
            WindowKind::Ignored
        );
    }

    #[test]
    fn the_first_matching_exception_wins_and_ids_ignore_case() {
        let exceptions = [
            AppException::window(
                "com.example.app",
                "panel",
                ExceptionRule::Force(WindowKind::Ignored),
            ),
            AppException::app(
                "COM.Example.App",
                ExceptionRule::Force(WindowKind::Floating),
            ),
            AppException::app("com.example.app", ExceptionRule::Force(WindowKind::Tiled)),
        ];
        let panel = AxAttributes {
            identifier: Some("panel".to_owned()),
            ..standard()
        };
        assert_eq!(classify(&panel, &exceptions), WindowKind::Ignored);
        assert_eq!(classify(&standard(), &exceptions), WindowKind::Floating);
        let other = AxAttributes {
            bundle_id: "com.example.other".to_owned(),
            ..standard()
        };
        assert_eq!(classify(&other, &exceptions), WindowKind::Tiled);
    }

    #[test]
    fn user_exceptions_passed_first_override_the_builtin_table() {
        let mut exceptions = vec![AppException::app(
            "org.alacritty",
            ExceptionRule::Force(WindowKind::Floating),
        )];
        exceptions.extend_from_slice(BUILTIN_EXCEPTIONS);
        assert_eq!(
            classify(&buttonless("org.alacritty"), &exceptions),
            WindowKind::Floating
        );
        assert_eq!(
            classify(&buttonless("org.alacritty"), BUILTIN_EXCEPTIONS),
            WindowKind::Tiled
        );
    }

    #[test]
    fn a_captured_fixture_round_trips_and_expects_the_current_verdict() {
        let fixture = Fixture::capture(buttonless("net.kovidgoyal.kitty"));
        assert_eq!(fixture.expected, WindowKind::Tiled);
        let json = fixture.to_json().unwrap();
        assert!(json.contains("\"expected\": \"tiled\""), "{json}");
        assert_eq!(serde_json::from_str::<Fixture>(&json).unwrap(), fixture);
    }

    #[test]
    fn unknown_fixture_fields_are_rejected() {
        let json = r#"{"description":"x","attributes":{"bundle_id":"a","role":null,
            "subrole":null,"identifier":null,"close_button":"absent",
            "fullscreen_button":"absent","minimize_button":"absent","zoom_button":"absent",
            "layer":0,"title":"secret"},"expected":"ignored"}"#;
        assert!(serde_json::from_str::<Fixture>(json).is_err());
    }
}
