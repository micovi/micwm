//! Configuration as plain data. `micwm-config` builds it from `init.lua`.

use std::collections::BTreeMap;

use crate::command::Command;
use crate::key::KeyChord;
use crate::layout::LayoutKind;

/// The mode that is active at start and always exists.
pub const DEFAULT_MODE: &str = "default";

/// The daemon's background release-check policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateCheck {
    /// Check automatically at most once per 24 hours.
    #[default]
    Daily,
    /// Check only on request.
    Manual,
}

/// The colour of the focus border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BorderColor {
    /// The accent colour chosen in System Settings, followed when it changes.
    #[default]
    Accent,
    /// A fixed colour.
    Rgb {
        /// Red, 0 to 255.
        red: u8,
        /// Green, 0 to 255.
        green: u8,
        /// Blue, 0 to 255.
        blue: u8,
    },
}

/// How the ring around the focused window looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorderStyle {
    /// The thickness of the ring in points, drawn outside the window's frame.
    pub width: u32,
    /// The corner radius of the window the ring surrounds, in points.
    pub radius: u32,
    /// The colour.
    pub color: BorderColor,
}

impl BorderStyle {
    /// The thinnest and thickest ring.
    pub const WIDTHS: std::ops::RangeInclusive<u32> = 1..=20;
    /// The smallest and largest corner radius.
    pub const RADII: std::ops::RangeInclusive<u32> = 0..=40;
}

impl Default for BorderStyle {
    fn default() -> Self {
        Self {
            width: 3,
            radius: 16,
            color: BorderColor::Accent,
        }
    }
}

/// Global settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Points kept free around the edge of each monitor's usable area and between
    /// tiled windows.
    pub gaps: u32,
    /// The layout of new workspaces. A kind without an engine falls back to `bsp`.
    pub default_layout: LayoutKind,
    /// When to look for new releases.
    pub update_check: UpdateCheck,
    /// The ring around the focused window; `None` shows none.
    pub border: Option<BorderStyle>,
    /// Whether the workspaces show while the workspace modifier is held.
    pub hud: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gaps: 8,
            default_layout: LayoutKind::Bsp,
            update_check: UpdateCheck::Daily,
            border: None,
            hud: true,
        }
    }
}

/// A per-app rule, applied when a window first appears. Later rules win.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// The bundle ID to match, compared without case.
    pub app: String,
    /// `Some(true)` floats the window, `Some(false)` tiles it, `None` keeps the
    /// platform's classification. Ignored windows stay ignored.
    pub float: Option<bool>,
    /// The name of the workspace the window is sent to.
    pub workspace: Option<String>,
}

/// The whole configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Config {
    /// Global settings.
    pub settings: Settings,
    /// Key bindings by mode name. [`DEFAULT_MODE`] exists even without an entry.
    pub bindings: BTreeMap<String, BTreeMap<KeyChord, Command>>,
    /// Per-app rules in the order they were declared.
    pub rules: Vec<Rule>,
}

impl Config {
    /// Whether `mode` can be switched to.
    #[must_use]
    pub fn has_mode(&self, mode: &str) -> bool {
        mode == DEFAULT_MODE || self.bindings.contains_key(mode)
    }

    /// The names of all modes, [`DEFAULT_MODE`] included.
    #[must_use]
    pub fn modes(&self) -> Vec<&str> {
        let mut modes = vec![DEFAULT_MODE];
        for mode in self.bindings.keys() {
            if mode != DEFAULT_MODE {
                modes.push(mode);
            }
        }
        modes
    }

    /// Adds a binding to a mode, replacing an earlier binding of the same chord.
    pub fn bind(&mut self, mode: &str, chord: KeyChord, command: Command) {
        self.bindings
            .entry(mode.to_owned())
            .or_default()
            .insert(chord, command);
    }

    /// The command bound to `chord` in `mode`.
    #[must_use]
    pub fn binding(&self, mode: &str, chord: &KeyChord) -> Option<&Command> {
        self.bindings.get(mode)?.get(chord)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_always_exists() {
        let mut config = Config::default();
        assert!(config.has_mode(DEFAULT_MODE));
        assert!(!config.has_mode("resize"));
        let chord: KeyChord = "h".parse().unwrap();
        config.bind("resize", chord.clone(), Command::Zoom);
        config.bind("resize", chord.clone(), Command::Float);
        assert!(config.has_mode("resize"));
        assert_eq!(config.modes(), vec![DEFAULT_MODE, "resize"]);
        assert_eq!(config.binding("resize", &chord), Some(&Command::Float));
        assert_eq!(config.binding(DEFAULT_MODE, &chord), None);
    }

    #[test]
    fn default_settings() {
        assert_eq!(
            Settings::default(),
            Settings {
                gaps: 8,
                default_layout: LayoutKind::Bsp,
                update_check: UpdateCheck::Daily,
                border: None,
                hud: true,
            }
        );
        assert_eq!(
            BorderStyle::default(),
            BorderStyle {
                width: 3,
                radius: 16,
                color: BorderColor::Accent,
            }
        );
    }
}
