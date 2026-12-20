//! The seams the integrator fills in: the window system, where the config comes from,
//! and where hotkeys go.

use std::fmt;
use std::time::Duration;

use micwm_core::{
    BorderStyle, Config, KeyChord, Modifiers, Platform, PlatformError, Rect, WindowId, WindowInfo,
};
use micwm_macos::hud::Strip;
use micwm_macos::shortcuts::Cheatsheet;

/// How the window system is doing, for `server status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopStatus {
    /// Whether the Accessibility permission is granted.
    pub accessibility: bool,
    /// Whether frame writes, focus changes, and closes are only logged.
    pub dry_run: bool,
    /// Platform calls that timed out since the start.
    pub timeouts: u64,
    /// Platform calls that failed since the start.
    pub failures: u64,
}

impl Default for DesktopStatus {
    /// A window system that works and has nothing to report.
    fn default() -> Self {
        Self {
            accessibility: true,
            dry_run: false,
            timeouts: 0,
            failures: 0,
        }
    }
}

/// A kind of call to the window system that did not succeed, for `server status` and
/// the daemon log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformFailure {
    /// What failed, without the count: for the macOS backend the app's bundle ID, the
    /// call, the attribute, and the error, never window content.
    pub what: String,
    /// How often it happened.
    pub count: u64,
}

impl fmt::Display for PlatformFailure {
    /// `what`, followed by ` xN` when it happened more than once.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)?;
        if self.count > 1 {
            write!(f, " x{}", self.count)?;
        }
        Ok(())
    }
}

/// One workspace in an [`Indicator`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndicatorWorkspace {
    /// The workspace name.
    pub name: String,
    /// Whether it is on screen, on any monitor.
    pub visible: bool,
    /// The position of its monitor from left to right, then top to bottom.
    pub monitor: usize,
    /// Whether it is the workspace with the focus: the one on the focused monitor.
    pub focused: bool,
    /// The apps with windows on it, each once: tiled windows in layout order first,
    /// then floating ones.
    pub apps: Vec<IndicatorApp>,
}

/// An app in an [`IndicatorWorkspace`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndicatorApp {
    /// A process of the app, for looking up its name.
    pub pid: i32,
    /// The bundle ID, used when the name cannot be found.
    pub app_id: String,
}

/// Presentation of the last release check or active installation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateDisplay {
    #[default]
    Idle,
    Busy(String),
    Installing(Option<micwm_ipc::UpdateView>, String),
    Result(micwm_ipc::UpdateView),
    Failed(micwm_ipc::UpdateAction, String),
}

impl UpdateDisplay {
    pub(crate) fn available(&self) -> bool {
        if let Self::Result(view) = self {
            return view.outcome == micwm_ipc::UpdateOutcome::Available;
        }
        false
    }
}

/// The workspaces in use, the active mode, and a config that failed to load, for a
/// menu bar item.
///
/// As text it reads `1 [2] C (resize)`: the focused workspace in brackets, the mode in
/// parentheses. With more monitors it reads `1 [2] | (3) C (resize)`: ` | ` between
/// the workspaces of two monitors, and a workspace shown on a monitor without the
/// focus in parentheses. The config error is not part of the text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Indicator {
    /// Updated independently from the layout revision.
    pub update: UpdateDisplay,
    /// Every visible workspace and every other one that holds a window, in display
    /// order: monitor after monitor, so the workspaces of one monitor follow each other.
    pub workspaces: Vec<IndicatorWorkspace>,
    /// The mode, when it is not the default one.
    pub mode: Option<String>,
    /// Why the config file was not loaded, while the daemon runs without it.
    pub config_error: Option<String>,
}

impl fmt::Display for Indicator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut separator = "";
        let mut monitor = None;
        for workspace in &self.workspaces {
            if monitor.is_some_and(|monitor| monitor != workspace.monitor) {
                separator = " | ";
            }
            let name = &workspace.name;
            match (workspace.visible, workspace.focused) {
                (true, true) => write!(f, "{separator}[{name}]")?,
                (true, false) => write!(f, "{separator}({name})")?,
                (false, true | false) => write!(f, "{separator}{name}")?,
            }
            separator = " ";
            monitor = Some(workspace.monitor);
        }
        if let Some(mode) = &self.mode {
            write!(f, "{separator}({mode})")?;
        }
        Ok(())
    }
}

/// Why the daemon wants the list of all windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepReason {
    /// The daemon starts.
    Start,
    /// A client asked for `sync`.
    Sync,
}

/// How a [`Desktop`] delivers the list of all windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Swept {
    /// Here it is.
    Listed(Vec<WindowInfo>),
    /// It arrives later on the queue as [`micwm_core::Input::Sweep`].
    Queued,
}

/// The window system as the daemon uses it: [`Platform`] plus what only a daemon
/// needs. Every method but [`Desktop::exec`] has a default that suits a platform whose
/// calls are carried out before they return.
pub trait Desktop: Platform {
    /// Starts a shell command line from `exec` and returns without waiting for it.
    ///
    /// # Errors
    ///
    /// Why it could not be started. The daemon logs it.
    fn exec(&mut self, line: &str) -> Result<(), String>;

    /// How the window system is doing. Called for every `server status`.
    fn status(&self) -> DesktopStatus {
        DesktopStatus::default()
    }

    /// The most recent distinct calls that did not succeed, the most recent last. The
    /// daemon shows them in `server status` and logs each new one. The default has none.
    fn failures(&self) -> Vec<PlatformFailure> {
        Vec::new()
    }

    /// Produces the list of all windows without holding up the daemon's thread longer
    /// than it must. The default asks [`Platform::sweep`] and waits for it.
    ///
    /// # Errors
    ///
    /// Why no list will come, for example a missing permission.
    fn list_windows(&mut self, reason: SweepReason) -> Result<Swept, PlatformError> {
        let _ = reason;
        self.sweep().map(Swept::Listed)
    }

    /// Waits until the calls made so far have been carried out, at most `timeout`.
    /// Returns whether all of them were. The daemon calls it once, after putting
    /// parked windows back at shutdown.
    fn flush(&mut self, timeout: Duration) -> bool {
        let _ = timeout;
        true
    }

    /// Shows which workspaces are in use where the user can see it at a glance. The
    /// daemon calls it at start and whenever the indicator changes. The default shows
    /// nothing.
    fn show_indicator(&mut self, indicator: &Indicator) {
        let _ = indicator;
    }

    /// Draws the ring around the focused window, or removes it with `None`. The daemon
    /// calls it when what should be shown changes. The default draws nothing.
    fn show_border(&mut self, border: Option<&Border>) {
        let _ = border;
    }

    /// Shows the key binding overlay, or hides it with `None`. A platform that hides
    /// it by itself after a while sends
    /// [`DaemonInput::ShortcutsExpired`](crate::queue::DaemonInput::ShortcutsExpired)
    /// with `generation`. The default shows nothing.
    fn show_shortcuts(&mut self, shortcuts: Option<Shortcuts<'_>>, generation: u64) {
        let _ = (shortcuts, generation);
    }

    /// Opens the settings window, or brings the open one to the front. The default
    /// opens nothing.
    fn show_settings(&mut self) {}

    /// Shows the workspace strip at the bottom of an area, or redraws it; hides it
    /// with `None`. The area is the usable area of the focused monitor, in
    /// Accessibility coordinates. The default shows nothing.
    fn show_hud(&mut self, strip: Option<(&Strip, Rect)>) {
        let _ = strip;
    }

    /// Starts the wait before the strip shows, or before a strip on screen is checked
    /// again: after it, the platform sends
    /// [`DaemonInput::HudExpired`](crate::queue::DaemonInput::HudExpired) with
    /// `generation`. The default never does.
    fn hud_timer(&mut self, generation: u64) {
        let _ = generation;
    }

    /// Starts (`true`) or stops (`false`) watching modifiers, keys and the pointer in
    /// other apps; what is seen arrives as
    /// [`DaemonInput::Watched`](crate::queue::DaemonInput::Watched). The daemon asks
    /// only while the strip can show, so with the strip off nothing is watched. The
    /// default watches nothing.
    fn watch_keyboard(&mut self, on: bool) {
        let _ = on;
    }

    /// The modifiers held right now, read from the keyboard's state and not from the
    /// reports of the monitor, which misses what happens while a micwm window is the
    /// active one. `None` when the platform cannot tell, which is the default.
    fn modifiers_held(&self) -> Option<Modifiers> {
        None
    }
}

/// The key binding overlay and where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcuts<'a> {
    /// What it lists.
    pub sheet: &'a Cheatsheet,
    /// The usable area of the focused monitor, in Accessibility coordinates.
    pub area: Rect,
}

/// The ring around the focused window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Border {
    /// The window it surrounds.
    pub window: WindowId,
    /// The window's frame, in Accessibility coordinates.
    pub frame: Rect,
    /// How it looks.
    pub style: BorderStyle,
}

/// Loads the configuration, at start and on every `reload`.
///
/// The error is the message shown to the user; for `init.lua` it carries the line.
pub trait ConfigSource {
    /// Loads the configuration.
    ///
    /// # Errors
    ///
    /// The reason the configuration is invalid. The daemon then keeps what it has.
    fn load(&self) -> Result<Config, String>;

    /// The configuration the daemon starts with when the first [`ConfigSource::load`]
    /// fails. The model's built-in defaults unless overridden.
    fn fallback(&self) -> Config {
        Config::default()
    }
}

impl<F: Fn() -> Result<Config, String>> ConfigSource for F {
    fn load(&self) -> Result<Config, String> {
        self()
    }
}

/// Receives the key bindings that must be live.
///
/// The daemon calls [`HotkeySink::set`] with the bindings of the active mode when it
/// starts, after every config load, and after every mode change. Each call replaces
/// the previous set. When a chord is pressed the integrator reports its ID with
/// [`DaemonSender::hotkey`](crate::queue::DaemonSender::hotkey). IDs are never reused
/// for another binding, so a press that was queued before a mode change does nothing.
pub trait HotkeySink {
    /// Replaces the live bindings.
    ///
    /// # Errors
    ///
    /// The reason registration failed. The daemon logs it and carries on.
    fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), String>;
}

impl<F: FnMut(&[(KeyChord, u32)]) -> Result<(), String>> HotkeySink for F {
    fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), String> {
        self(bindings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(name: &str, visible: bool, monitor: usize, focused: bool) -> IndicatorWorkspace {
        IndicatorWorkspace {
            name: name.to_owned(),
            visible,
            monitor,
            focused,
            apps: Vec::new(),
        }
    }

    #[test]
    fn monitors_are_separated_and_the_focused_one_is_bracketed() {
        let indicator = Indicator {
            workspaces: vec![
                workspace("1", true, 0, true),
                workspace("3", false, 0, false),
                workspace("2", true, 1, false),
            ],
            ..Indicator::default()
        };
        assert_eq!(indicator.to_string(), "[1] 3 | (2)");
    }

    #[test]
    fn one_monitor_reads_as_it_did_before_there_were_more() {
        let indicator = Indicator {
            workspaces: vec![
                workspace("1", false, 0, false),
                workspace("2", true, 0, true),
                workspace("C", false, 0, false),
            ],
            mode: Some("resize".to_owned()),
            ..Indicator::default()
        };
        assert_eq!(indicator.to_string(), "1 [2] C (resize)");
    }

    #[test]
    fn the_mode_follows_the_last_monitor_after_a_space() {
        let indicator = Indicator {
            workspaces: vec![
                workspace("1", true, 0, false),
                workspace("2", true, 1, true),
            ],
            mode: Some("resize".to_owned()),
            ..Indicator::default()
        };
        assert_eq!(indicator.to_string(), "(1) | [2] (resize)");
    }
}
