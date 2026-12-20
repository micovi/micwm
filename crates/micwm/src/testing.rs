//! Fakes shared by the tests of this crate. Nothing here touches the real desktop.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use micwm_core::{
    Command, Config, KeyChord, Modifiers, MonitorInfo, Pid, Platform, PlatformError, Rect,
    WindowId, WindowInfo, WindowKind,
};

use micwm_macos::hud::Strip;

use crate::seams::{
    Border, ConfigSource, Desktop, DesktopStatus, HotkeySink, Indicator, PlatformFailure,
    Shortcuts, SweepReason, Swept,
};

/// A directory under the system temp dir, deleted on drop. The path is short so a Unix
/// socket inside it fits the 104-byte limit.
#[derive(Debug)]
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("mt-{}-{n}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Best effort: a leftover temp directory does not fail a test.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The screen every fake platform reports.
pub const SCREEN: Rect = Rect::new(0, 0, 800, 600);

/// A window description: pid `1000 + id`, tiled.
pub fn info(id: u32, app: &str) -> WindowInfo {
    WindowInfo {
        id: WindowId(id),
        pid: Pid(1000 + i32::try_from(id).unwrap()),
        app_id: app.to_owned(),
        title: format!("title {id}"),
        frame: Rect::new(100, 100, 400, 300),
        kind: WindowKind::Tiled,
    }
}

/// A floating variant of [`info`].
pub fn floating(id: u32, app: &str) -> WindowInfo {
    WindowInfo {
        kind: WindowKind::Floating,
        ..info(id, app)
    }
}

/// One call the daemon made on the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    SetFrame(u32, Rect),
    Focus(u32),
    Close(u32),
    Exec(String),
    Sweep,
}

/// What the fake platform does and what it saw.
#[derive(Debug)]
pub struct FakeState {
    pub calls: Vec<Call>,
    /// Every text given to `show_indicator`, oldest first.
    pub indicators: Vec<String>,
    /// The indicator last given to `show_indicator`.
    pub indicator: Option<Indicator>,
    /// Every border given to `show_border`, oldest first.
    pub borders: Vec<Option<Border>>,
    /// Every overlay given to `show_shortcuts` as its section titles and generation.
    pub shortcuts: Vec<Option<(Vec<String>, u64)>>,
    /// How often `show_settings` was called.
    pub settings: usize,
    /// Every strip given to `show_hud`, oldest first.
    pub huds: Vec<Option<Strip>>,
    /// The area of every strip given to `show_hud`, oldest first.
    pub hud_areas: Vec<Rect>,
    /// Every generation given to `hud_timer`, oldest first.
    pub hud_timers: Vec<u64>,
    /// Every value given to `watch_keyboard`, oldest first.
    pub keyboard_watches: Vec<bool>,
    /// What `Desktop::modifiers_held` answers.
    pub modifiers_held: Option<Modifiers>,
    /// The area of every overlay given to `show_shortcuts`, oldest first.
    pub shortcut_areas: Vec<Rect>,
    /// What `sweep` returns.
    pub windows: Vec<WindowInfo>,
    /// When set, `sweep` fails with it.
    pub sweep_error: Option<PlatformError>,
    /// What `monitors` returns.
    pub monitors: Result<Vec<MonitorInfo>, PlatformError>,
    /// Windows whose app does not answer: every call on them times out.
    pub hung: BTreeSet<u32>,
    /// Windows the platform does not know.
    pub missing: BTreeSet<u32>,
    /// What `Desktop::status` reports.
    pub status: DesktopStatus,
    /// What `Desktop::failures` reports.
    pub failures: Vec<PlatformFailure>,
    /// When set, `Desktop::list_windows` answers `Queued` instead of sweeping.
    pub background_sweeps: bool,
    /// The reasons `Desktop::list_windows` was called with.
    pub sweep_reasons: Vec<SweepReason>,
    /// How often `Desktop::flush` was called, and what it answers.
    pub flushes: usize,
    pub flush_fails: bool,
    /// When set, `Desktop::exec` fails with it after recording the call.
    pub exec_error: Option<String>,
    /// A file to read at every `set_frame`, and what it held each time (`None` when
    /// it did not exist). Shows what a crash right after the call would leave on disk.
    pub watched_file: Option<PathBuf>,
    pub watched_contents: Vec<Option<String>>,
}

/// A platform that records calls. Clones share one state, so a test keeps a handle
/// after giving the platform to a daemon.
#[derive(Debug, Clone)]
pub struct FakePlatform(Arc<Mutex<FakeState>>);

impl FakePlatform {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(FakeState {
            calls: Vec::new(),
            indicators: Vec::new(),
            indicator: None,
            borders: Vec::new(),
            shortcuts: Vec::new(),
            settings: 0,
            huds: Vec::new(),
            hud_areas: Vec::new(),
            hud_timers: Vec::new(),
            keyboard_watches: Vec::new(),
            modifiers_held: None,
            shortcut_areas: Vec::new(),
            windows: Vec::new(),
            sweep_error: None,
            monitors: Ok(vec![MonitorInfo::primary(SCREEN)]),
            hung: BTreeSet::new(),
            missing: BTreeSet::new(),
            status: DesktopStatus::default(),
            failures: Vec::new(),
            background_sweeps: false,
            sweep_reasons: Vec::new(),
            flushes: 0,
            exec_error: None,
            flush_fails: false,
            watched_file: None,
            watched_contents: Vec::new(),
        })))
    }

    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        self.0.lock().unwrap()
    }

    /// What `monitors` returns from now on.
    pub fn set_monitors(&self, monitors: Vec<MonitorInfo>) {
        self.state().monitors = Ok(monitors);
    }

    /// Makes `monitors` fail from now on.
    pub fn fail_monitors(&self) {
        self.state().monitors = Err(PlatformError::Failed("no display".to_owned()));
    }

    /// The calls so far, emptying the record.
    pub fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.state().calls)
    }

    /// The overlays given to `show_shortcuts` since the last call.
    pub fn take_shortcuts(&self) -> Vec<Option<(Vec<String>, u64)>> {
        std::mem::take(&mut self.state().shortcuts)
    }

    /// How often `show_settings` was called since the last call.
    pub fn take_settings(&self) -> usize {
        std::mem::take(&mut self.state().settings)
    }

    /// The strips given to `show_hud` since the last call.
    pub fn take_huds(&self) -> Vec<Option<Strip>> {
        std::mem::take(&mut self.state().huds)
    }

    /// The generations given to `hud_timer` since the last call.
    pub fn take_hud_timers(&self) -> Vec<u64> {
        std::mem::take(&mut self.state().hud_timers)
    }

    /// The values given to `watch_keyboard` since the last call.
    pub fn take_keyboard_watches(&self) -> Vec<bool> {
        std::mem::take(&mut self.state().keyboard_watches)
    }

    /// The borders given to `show_border` since the last call.
    pub fn take_borders(&self) -> Vec<Option<Border>> {
        std::mem::take(&mut self.state().borders)
    }

    fn check(&self, window: WindowId) -> Result<(), PlatformError> {
        let state = self.state();
        if state.hung.contains(&window.0) {
            return Err(PlatformError::TimedOut);
        }
        if state.missing.contains(&window.0) {
            return Err(PlatformError::NoSuchWindow(window));
        }
        Ok(())
    }
}

impl Platform for FakePlatform {
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError> {
        self.check(window)?;
        let mut state = self.state();
        state.calls.push(Call::SetFrame(window.0, frame));
        if let Some(path) = &state.watched_file {
            let content = fs::read_to_string(path).ok();
            state.watched_contents.push(content);
        }
        Ok(())
    }

    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.check(window)?;
        self.state().calls.push(Call::Focus(window.0));
        Ok(())
    }

    fn close(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.check(window)?;
        self.state().calls.push(Call::Close(window.0));
        Ok(())
    }

    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError> {
        let mut state = self.state();
        state.calls.push(Call::Sweep);
        match &state.sweep_error {
            Some(error) => Err(error.clone()),
            None => Ok(state.windows.clone()),
        }
    }

    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        self.state().monitors.clone()
    }
}

impl Desktop for FakePlatform {
    fn exec(&mut self, line: &str) -> Result<(), String> {
        let mut state = self.state();
        state.calls.push(Call::Exec(line.to_owned()));
        state.exec_error.clone().map_or(Ok(()), Err)
    }

    fn status(&self) -> DesktopStatus {
        self.state().status
    }

    fn failures(&self) -> Vec<PlatformFailure> {
        self.state().failures.clone()
    }

    fn list_windows(&mut self, reason: SweepReason) -> Result<Swept, PlatformError> {
        self.state().sweep_reasons.push(reason);
        if self.state().background_sweeps {
            return Ok(Swept::Queued);
        }
        self.sweep().map(Swept::Listed)
    }

    fn flush(&mut self, _timeout: Duration) -> bool {
        let mut state = self.state();
        state.flushes += 1;
        !state.flush_fails
    }

    fn show_border(&mut self, border: Option<&Border>) {
        self.state().borders.push(border.copied());
    }

    fn show_shortcuts(&mut self, shortcuts: Option<Shortcuts<'_>>, generation: u64) {
        let mut state = self.state();
        let shown = shortcuts.map(|shortcuts| {
            state.shortcut_areas.push(shortcuts.area);
            let sections = &shortcuts.sheet.sections;
            let titles = sections.iter().map(|s| s.title.clone()).collect();
            (titles, generation)
        });
        state.shortcuts.push(shown);
    }

    fn show_settings(&mut self) {
        self.state().settings += 1;
    }

    fn show_hud(&mut self, strip: Option<(&Strip, Rect)>) {
        let mut state = self.state();
        let shown = strip.map(|(strip, area)| {
            state.hud_areas.push(area);
            strip.clone()
        });
        state.huds.push(shown);
    }

    fn hud_timer(&mut self, generation: u64) {
        self.state().hud_timers.push(generation);
    }

    fn watch_keyboard(&mut self, on: bool) {
        self.state().keyboard_watches.push(on);
    }

    fn modifiers_held(&self) -> Option<Modifiers> {
        self.state().modifiers_held
    }

    fn show_indicator(&mut self, indicator: &Indicator) {
        let mut state = self.state();
        state.indicators.push(indicator.to_string());
        state.indicator = Some(indicator.clone());
    }
}

/// One binding set as a sink received it: chords as text, each with its ID.
pub type BindingSet = Vec<(String, u32)>;

/// A hotkey sink that records every binding set it was given.
#[derive(Debug, Clone, Default)]
pub struct FakeHotkeys {
    sets: Arc<Mutex<Vec<BindingSet>>>,
    error: Arc<Mutex<Option<String>>>,
}

impl FakeHotkeys {
    pub fn sets(&self) -> Vec<BindingSet> {
        self.sets.lock().unwrap().clone()
    }

    /// The chords of the latest set.
    pub fn chords(&self) -> Vec<String> {
        let sets = self.sets();
        let last = sets.last().cloned().unwrap_or_default();
        last.into_iter().map(|(chord, _)| chord).collect()
    }

    /// The ID the latest set gave to a chord.
    pub fn id_of(&self, chord: &str) -> u32 {
        let sets = self.sets();
        let last = sets.last().unwrap();
        last.iter().find(|(name, _)| name == chord).unwrap().1
    }

    pub fn fail_with(&self, message: &str) {
        *self.error.lock().unwrap() = Some(message.to_owned());
    }

    pub fn succeed(&self) {
        *self.error.lock().unwrap() = None;
    }
}

impl HotkeySink for FakeHotkeys {
    fn set(&mut self, bindings: &[(KeyChord, u32)]) -> Result<(), String> {
        let set = bindings
            .iter()
            .map(|(chord, id)| (chord.to_string(), *id))
            .collect();
        self.sets.lock().unwrap().push(set);
        match self.error.lock().unwrap().clone() {
            Some(message) => Err(message),
            None => Ok(()),
        }
    }
}

/// A config source whose result a test can change between loads.
#[derive(Debug, Clone)]
pub struct FakeConfig(Arc<Mutex<Result<Config, String>>>);

impl FakeConfig {
    pub fn new(config: Config) -> Self {
        Self(Arc::new(Mutex::new(Ok(config))))
    }

    pub fn failing(message: &str) -> Self {
        Self(Arc::new(Mutex::new(Err(message.to_owned()))))
    }

    pub fn set(&self, result: Result<Config, String>) {
        *self.0.lock().unwrap() = result;
    }
}

impl ConfigSource for FakeConfig {
    fn load(&self) -> Result<Config, String> {
        self.0.lock().unwrap().clone()
    }
}

/// A config from `(mode, chord, command)` triples.
pub fn config(bindings: &[(&str, &str, &str)]) -> Config {
    let mut config = Config::default();
    for (mode, chord, command) in bindings {
        let chord: KeyChord = chord.parse().unwrap();
        let command: Command = command.parse().unwrap();
        config.bind(mode, chord, command);
    }
    config
}
