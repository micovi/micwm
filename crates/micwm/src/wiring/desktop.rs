//! The macOS backend as the daemon's [`Desktop`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use micwm_core::{
    Modifiers, MonitorInfo, Pid, Platform, PlatformError, Rect, WindowId, WindowInfo,
};
use micwm_macos::hud::{Hud, Strip};
use micwm_macos::{
    Backend, Chip, ChipStyle, FailureRecord, FocusBorder, InputMonitor, MenuBarItem, Segment,
    ShortcutsOverlay, Watched,
};

use super::menu::{self, Menu, MenuContext};
use crate::hud::Gate;
use crate::log;
use crate::queue::{DaemonInput, DaemonSender};
use crate::seams::{
    Border, Desktop, DesktopStatus, Indicator, IndicatorApp, IndicatorWorkspace, PlatformFailure,
    Shortcuts, SweepReason, Swept,
};

/// The menu bar item: it shows the workspaces in use, and a click opens its menu
/// ([`Menu`]). Main thread only.
pub struct StatusMenu {
    item: Rc<RefCell<MenuBarItem>>,
    /// The menu last shown. The select handler reads it; both run on the main thread,
    /// never at the same time.
    menu: Rc<RefCell<Menu>>,
    /// The indicator last shown, to build the menu again after a checkmark changes.
    indicator: Rc<RefCell<Indicator>>,
    context: Rc<MenuContext>,
}

impl StatusMenu {
    /// Makes the item's menu work: each choice is carried out by `context`.
    pub fn new(item: MenuBarItem, context: Rc<MenuContext>) -> Self {
        let item = Rc::new(RefCell::new(item));
        let menu = Rc::new(RefCell::new(Menu::default()));
        let indicator = Rc::new(RefCell::new(Indicator::default()));
        let shown = Rc::clone(&menu);
        let acting = Rc::clone(&context);
        context
            .refresh_menu
            .set(rebuilder(&item, &menu, &indicator, &context));
        item.borrow_mut().on_select(move |id| {
            // The borrow ends before the action runs.
            let action = shown.borrow().action(id).cloned();
            let Some(action) = action else {
                return;
            };
            let rebuild = action.changes_checkmark();
            acting.perform(action);
            // The checkmark follows the file at once, not at the next change.
            if rebuild {
                acting.refresh_menu.call();
            }
        });
        Self {
            item,
            menu,
            indicator,
            context,
        }
    }

    /// The workspaces as chips ([`segments`]), the mode as a note after them; the menu
    /// to match.
    fn show(&mut self, indicator: &Indicator) {
        menu::updates::refresh(&indicator.update);
        let segments = segments(indicator);
        let note = if indicator.update.available() {
            Some(
                indicator
                    .mode
                    .as_ref()
                    .map_or_else(|| "•".to_owned(), |mode| format!("{mode}  •")),
            )
        } else {
            indicator.mode.clone()
        };
        let mut item = self.item.borrow_mut();
        item.show(&segments, note.as_deref());
        let menu = Menu::build(indicator, self.context.files(), &app_name);
        item.set_menu(menu.entries());
        *self.menu.borrow_mut() = menu;
        indicator.clone_into(&mut self.indicator.borrow_mut());
    }
}

/// What builds the item's menu again from the files and the indicator last shown: a
/// checkmark follows its file at once, whether the menu or the settings window
/// changed it. The context keeps the result, so it holds the context and the item
/// weakly.
fn rebuilder(
    item: &Rc<RefCell<MenuBarItem>>,
    menu: &Rc<RefCell<Menu>>,
    indicator: &Rc<RefCell<Indicator>>,
    context: &Rc<MenuContext>,
) -> Rc<dyn Fn()> {
    let (item, context) = (Rc::downgrade(item), Rc::downgrade(context));
    let (shown, last) = (Rc::clone(menu), Rc::clone(indicator));
    Rc::new(move || {
        let (Some(item), Some(context)) = (item.upgrade(), context.upgrade()) else {
            return;
        };
        let menu = Menu::build(&last.borrow(), context.files(), &app_name);
        item.borrow_mut().set_menu(menu.entries());
        *shown.borrow_mut() = menu;
    })
}

/// What the menu bar item draws for an indicator: one chip per workspace and a
/// separator wherever the next workspace is on another monitor.
fn segments(indicator: &Indicator) -> Vec<Segment> {
    let mut segments = Vec::with_capacity(indicator.workspaces.len());
    let mut monitor = None;
    for workspace in &indicator.workspaces {
        if monitor.is_some_and(|monitor| monitor != workspace.monitor) {
            segments.push(Segment::Separator);
        }
        monitor = Some(workspace.monitor);
        segments.push(Segment::Chip(Chip {
            text: workspace.name.clone(),
            style: chip_style(workspace),
        }));
    }
    segments
}

/// The focused workspace is filled, one shown on a monitor without the focus is
/// outlined, and one that is not on screen is plain text.
const fn chip_style(workspace: &IndicatorWorkspace) -> ChipStyle {
    match (workspace.visible, workspace.focused) {
        (true, true) => ChipStyle::Filled,
        (true, false) => ChipStyle::Outlined,
        (false, true | false) => ChipStyle::Plain,
    }
}

/// A backend failure as the daemon reports it.
fn platform_failure(record: &FailureRecord) -> PlatformFailure {
    let once = FailureRecord {
        count: 1,
        ..record.clone()
    };
    PlatformFailure {
        what: once.to_string(),
        count: record.count,
    }
}

/// How long the shortcuts overlay stays without a key press.
const SHORTCUTS_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the workspace modifier is held before the strip shows, and how long
/// until a strip on screen is checked again.
const HUD_DELAY: Duration = Duration::from_millis(200);

/// What the keyboard monitor calls for each report: passes on to the daemon what the
/// [`Gate`] lets through. It runs for every key press in every app, and for one the
/// gate holds back it does nothing but the gate's check.
fn forward_watched(sender: DaemonSender) -> impl Fn(Watched) {
    let gate = Cell::new(Gate::default());
    move |watched| {
        let mut current = gate.get();
        let pass = current.pass(watched);
        gate.set(current);
        if pass {
            // The daemon may be stopping; nothing is lost.
            let _ = sender.send(DaemonInput::Watched(watched));
        }
    }
}

/// Watches modifiers, keys and the pointer in other apps for the workspace strip,
/// until the returned monitor is dropped. Without a monitor the strip never shows and
/// everything else works; the log says so.
fn install_monitor(sender: DaemonSender) -> Option<InputMonitor> {
    let monitor = micwm_macos::watch_input(forward_watched(sender));
    if monitor.is_none() {
        log::warn("cannot watch the keyboard; the workspace strip stays off");
    }
    monitor
}

/// Owns the [`Backend`]. The daemon owns this in turn, so the backend has exactly one
/// owner on the main thread and is dropped there together with the daemon; everything
/// the wiring needs from it later (trust, counters, the final flush) goes through
/// [`Desktop`].
pub struct MacDesktop {
    backend: Backend,
    /// Where the workspaces in use are shown; `None` when the item could not be made.
    menu_bar: Option<StatusMenu>,
    /// The ring around the focused window, made the first time one is shown.
    border: Option<FocusBorder>,
    /// The key binding overlay, made the first time it is shown.
    shortcuts: Option<ShortcutsOverlay>,
    /// The workspace strip, made the first time it is shown.
    hud: Option<Hud>,
    /// The monitor behind the strip, installed only while the daemon asks for it.
    keyboard: Option<InputMonitor>,
    /// Where the overlay's timeout, the end of the strip's wait and what the monitor
    /// sees go.
    daemon: DaemonSender,
    /// Opens the settings window, or brings the open one to the front.
    open_settings: Rc<dyn Fn()>,
}

impl MacDesktop {
    /// Wraps a started backend and the menu bar item that shows the workspaces.
    /// `open_settings` opens the settings window.
    pub fn new(
        backend: Backend,
        menu_bar: Option<StatusMenu>,
        daemon: DaemonSender,
        open_settings: Rc<dyn Fn()>,
    ) -> Self {
        Self {
            backend,
            menu_bar,
            border: None,
            shortcuts: None,
            hud: None,
            keyboard: None,
            daemon,
            open_settings,
        }
    }
}

impl Platform for MacDesktop {
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError> {
        self.backend.set_frame(window, frame)
    }

    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.backend.focus(window)
    }

    fn close(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.backend.close(window)
    }

    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError> {
        self.backend.sweep()
    }

    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        self.backend.monitors()
    }
}

impl Desktop for MacDesktop {
    fn exec(&mut self, line: &str) -> Result<(), String> {
        crate::exec::run(line)
    }

    /// Asking also lets the backend notice that the permission was granted since the
    /// last look; it then starts observing apps and sends its first sweep.
    fn status(&self) -> DesktopStatus {
        let stats = self.backend.stats();
        DesktopStatus {
            accessibility: self.backend.trusted(),
            dry_run: false,
            timeouts: stats.timeouts,
            failures: stats.failures,
        }
    }

    fn failures(&self) -> Vec<PlatformFailure> {
        self.backend
            .failures()
            .iter()
            .map(platform_failure)
            .collect()
    }

    /// Never blocks the main thread: the list always arrives on the queue.
    ///
    /// At start nothing is requested, because the backend sends one sweep by itself
    /// when it starts with the permission, or as soon as the permission is granted.
    /// A second request here would scan every app twice.
    fn list_windows(&mut self, reason: SweepReason) -> Result<Swept, PlatformError> {
        match reason {
            SweepReason::Start => Ok(Swept::Queued),
            SweepReason::Sync => {
                if !self.backend.trusted() {
                    return Err(PlatformError::NotTrusted);
                }
                self.backend.request_sweep();
                Ok(Swept::Queued)
            }
        }
    }

    fn flush(&mut self, timeout: Duration) -> bool {
        self.backend.flush(timeout)
    }

    fn show_border(&mut self, border: Option<&Border>) {
        let Some(border) = border else {
            if let Some(ring) = &self.border {
                ring.hide();
            }
            return;
        };
        if self.border.is_none() {
            match FocusBorder::new() {
                Ok(ring) => self.border = Some(ring),
                Err(error) => {
                    log::warn(&format!("cannot draw the focus border: {error}"));
                    return;
                }
            }
        }
        if let Some(ring) = &self.border {
            ring.show(border.window, border.frame, border.style);
        }
    }

    fn show_shortcuts(&mut self, shortcuts: Option<Shortcuts<'_>>, generation: u64) {
        let Some(shortcuts) = shortcuts else {
            if let Some(overlay) = &self.shortcuts {
                overlay.hide();
            }
            return;
        };
        if self.shortcuts.is_none() {
            match ShortcutsOverlay::new() {
                Ok(overlay) => self.shortcuts = Some(overlay),
                Err(error) => {
                    log::warn(&format!("cannot show the shortcuts: {error}"));
                    return;
                }
            }
        }
        if let Some(overlay) = &self.shortcuts {
            overlay.show(shortcuts.sheet, shortcuts.area);
        }
        let daemon = self.daemon.clone();
        let timer = thread::Builder::new()
            .name("shortcuts timeout".to_owned())
            .spawn(move || {
                thread::sleep(SHORTCUTS_TIMEOUT);
                // The daemon may be gone by then; nothing is left to hide.
                let _ = daemon.send(DaemonInput::ShortcutsExpired(generation));
            });
        if let Err(error) = timer {
            log::warn(&format!(
                "the shortcuts overlay will not hide by itself: {error}"
            ));
        }
    }

    fn show_settings(&mut self) {
        (self.open_settings)();
    }

    fn show_hud(&mut self, strip: Option<(&Strip, Rect)>) {
        let Some((strip, area)) = strip else {
            if let Some(hud) = &self.hud {
                hud.hide();
            }
            return;
        };
        if self.hud.is_none() {
            match Hud::new() {
                Ok(hud) => self.hud = Some(hud),
                Err(error) => {
                    log::warn(&format!("cannot show the workspace strip: {error}"));
                    return;
                }
            }
        }
        if let Some(hud) = &self.hud {
            hud.show(strip, area);
        }
    }

    fn hud_timer(&mut self, generation: u64) {
        let daemon = self.daemon.clone();
        let timer = thread::Builder::new()
            .name("hud delay".to_owned())
            .spawn(move || {
                thread::sleep(HUD_DELAY);
                // The daemon may be gone by then; nothing is left to show.
                let _ = daemon.send(DaemonInput::HudExpired(generation));
            });
        if let Err(error) = timer {
            log::warn(&format!("the workspace strip will not show: {error}"));
        }
    }

    /// Each start is a new monitor with a new gate, so nothing from before a stop is
    /// remembered. A start that fails is tried again only when the daemon asks again.
    fn watch_keyboard(&mut self, on: bool) {
        if !on {
            self.keyboard = None;
            return;
        }
        if self.keyboard.is_none() {
            self.keyboard = install_monitor(self.daemon.clone());
        }
    }

    fn modifiers_held(&self) -> Option<Modifiers> {
        Some(micwm_macos::modifiers_held())
    }

    fn show_indicator(&mut self, indicator: &Indicator) {
        if let Some(menu) = &mut self.menu_bar {
            menu.show(indicator);
        }
    }
}

/// The name the Dock shows for an app, or the end of its bundle ID.
fn app_name(app: &IndicatorApp) -> String {
    micwm_macos::probe::app_name(Pid(app.pid)).unwrap_or_else(|| menu::fallback_name(&app.app_id))
}

#[cfg(test)]
mod tests {
    use micwm_core::Modifier;
    use micwm_macos::AxCall;

    use super::*;
    use crate::queue::queue;
    use crate::seams::IndicatorWorkspace;

    const ALT: Modifiers = Modifiers::NONE.with(Modifier::Alt);

    #[test]
    fn the_monitor_s_reports_reach_the_daemon_through_the_gate() {
        let (sender, inputs) = queue();
        let forward = forward_watched(sender);
        forward(Watched::Key);
        forward(Watched::Pointer);
        assert_eq!(inputs.try_iter().count(), 0, "nothing while typing");

        forward(Watched::Modifiers(ALT));
        forward(Watched::Key);
        forward(Watched::Key);
        forward(Watched::Pointer);
        forward(Watched::Modifiers(Modifiers::NONE));
        forward(Watched::Key);
        let mut got = Vec::new();
        for input in inputs.try_iter() {
            got.push(format!("{input:?}"));
        }
        assert_eq!(
            got,
            vec![
                format!("Watched(Modifiers({ALT:?}))"),
                "Watched(Key)".to_owned(),
                format!("Watched(Modifiers({:?}))", Modifiers::NONE),
            ]
        );
    }

    #[test]
    fn a_report_for_a_daemon_that_is_gone_is_dropped() {
        let (sender, inputs) = queue();
        drop(inputs);
        let forward = forward_watched(sender);
        forward(Watched::Modifiers(ALT));
        forward(Watched::Key);
    }

    #[test]
    fn off_the_main_thread_there_is_no_monitor() {
        let (sender, inputs) = queue();
        let installed = thread::spawn(move || install_monitor(sender).is_some()).join();
        assert_eq!(installed.ok(), Some(false));
        assert_eq!(inputs.try_iter().count(), 0);
    }

    fn workspace(name: &str, visible: bool, monitor: usize, focused: bool) -> IndicatorWorkspace {
        IndicatorWorkspace {
            name: name.to_owned(),
            visible,
            monitor,
            focused,
            apps: Vec::new(),
        }
    }

    fn chip(text: &str, style: ChipStyle) -> Segment {
        Segment::Chip(Chip {
            text: text.to_owned(),
            style,
        })
    }

    #[test]
    fn the_focused_workspace_is_filled_and_one_shown_elsewhere_outlined() {
        let indicator = Indicator {
            workspaces: vec![
                workspace("1", true, 0, true),
                workspace("3", false, 0, false),
                workspace("2", true, 1, false),
                workspace("4", false, 1, false),
            ],
            ..Indicator::default()
        };
        assert_eq!(
            segments(&indicator),
            vec![
                chip("1", ChipStyle::Filled),
                chip("3", ChipStyle::Plain),
                Segment::Separator,
                chip("2", ChipStyle::Outlined),
                chip("4", ChipStyle::Plain),
            ]
        );
    }

    #[test]
    fn one_monitor_has_no_separator_and_no_outlined_chip() {
        let indicator = Indicator {
            workspaces: vec![
                workspace("1", false, 0, false),
                workspace("2", true, 0, true),
                workspace("C", false, 0, false),
            ],
            ..Indicator::default()
        };
        assert_eq!(
            segments(&indicator),
            vec![
                chip("1", ChipStyle::Plain),
                chip("2", ChipStyle::Filled),
                chip("C", ChipStyle::Plain),
            ]
        );
    }

    #[test]
    fn a_workspace_is_drawn_by_where_it_shows() {
        assert_eq!(
            chip_style(&workspace("1", true, 0, true)),
            ChipStyle::Filled
        );
        assert_eq!(
            chip_style(&workspace("1", true, 0, false)),
            ChipStyle::Outlined
        );
        assert_eq!(
            chip_style(&workspace("1", false, 0, false)),
            ChipStyle::Plain
        );
        // Focus implies being shown; a hidden workspace is never drawn as focused.
        assert_eq!(
            chip_style(&workspace("1", false, 0, true)),
            ChipStyle::Plain
        );
    }

    #[test]
    fn a_failure_record_keeps_its_count_apart() {
        let record = FailureRecord {
            bundle_id: "com.example.app".to_owned(),
            call: AxCall::Read,
            name: "AXWindows",
            code: -25204,
            count: 15,
        };
        let failure = platform_failure(&record);
        assert_eq!(failure.count, 15);
        assert!(!failure.what.contains("x15"), "{}", failure.what);
        assert_eq!(failure.to_string(), record.to_string());
    }
}
