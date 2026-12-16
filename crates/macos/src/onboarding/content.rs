//! What the onboarding window shows: plain data, built by the caller.

use std::path::PathBuf;

/// One piece of a key row: a keycap or a word between keycaps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyPart {
    /// Drawn as a keycap, for example `⌥` or `1–9`.
    Cap(String),
    /// Plain secondary text, for example `+` or `then`.
    Text(String),
}

/// A row of the keys step: a label and its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    /// What the keys do, for example `Focus`.
    pub label: String,
    /// The keys, left to right.
    pub parts: Vec<KeyPart>,
}

/// Which app `AXIsProcessTrusted` answers for in this process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checker {
    /// The micwm app bundle at this path.
    App(PathBuf),
    /// Another app, such as the terminal the command runs in, by name or bundle id.
    Host(String),
}

/// Whether the config file exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigFile {
    /// It exists.
    Present,
    /// It does not; the step offers to create it.
    Missing,
}

/// Whether the launch agent is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autostart {
    /// The plist exists.
    Installed,
    /// It does not.
    Missing,
}

/// What telemetry may send, as `telemetry.json` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Telemetry {
    /// Anonymous usage: version, macOS version and language, once a day.
    pub usage: bool,
    /// Crash reports: where micwm crashed, and failed updates.
    pub crashes: bool,
}

/// Everything the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    /// Which app the permission check is about.
    pub checker: Checker,
    /// Up to three workspace names for the menu bar illustration.
    pub workspaces: Vec<String>,
    /// The rows of the keys step.
    pub keys: Vec<KeyRow>,
    /// The line under the keys, for example `Read from ~/.config/micwm/init.lua`.
    pub keys_note: String,
    /// The config file.
    pub config_path: PathBuf,
    /// The config file as shown, with `~` for the home directory.
    pub config_display: String,
    /// Whether it exists.
    pub config: ConfigFile,
    /// Whether micwm starts at login.
    pub autostart: Autostart,
    /// The telemetry choices.
    pub telemetry: Telemetry,
}
