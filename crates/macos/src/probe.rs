//! Read-only inspection for debug commands.
//!
//! Unlike the [`Backend`](crate::Backend), these functions make their Accessibility
//! calls on the calling thread and change nothing: no observers, no writes, no focus.
//! Where noted they need the Accessibility permission for the calling process; they
//! never prompt.

use micwm_core::{MonitorInfo, NativeState, Pid, PlatformError, Rect, WindowId, WindowKind};

use crate::apps::should_manage;
use crate::ax_error::{AxError, AxResult};
use crate::backend::monitor_list;
use crate::classify::{AxAttributes, BUILTIN_EXCEPTIONS, classify};
use crate::failures::{self, FailureLog, FailureRecord};
use crate::ffi::appkit;
use crate::ffi::ax::{self, Element};
use crate::ffi::display;
use crate::geometry::cocoa_to_ax;
use crate::names;
use crate::window;
use crate::worker::{AX_TIMEOUT_SECONDS, dump_focused};

/// One window as the backend would see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedWindow {
    /// The owning process.
    pub pid: Pid,
    /// The `CGWindowID`.
    pub id: WindowId,
    /// What classification looked at.
    pub attributes: AxAttributes,
    /// The verdict with the built-in exceptions.
    pub kind: WindowKind,
    /// The frame in Accessibility coordinates.
    pub frame: Rect,
    /// Minimized, fullscreen, or neither.
    pub native: NativeState,
}

/// What a probe of all apps found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProbeReport {
    /// The windows that could be described.
    pub windows: Vec<ProbedWindow>,
    /// How many apps were asked.
    pub apps: usize,
    /// How many apps or windows did not answer in time.
    pub timeouts: usize,
    /// How many apps or windows answered with an error. Elements in an app's window
    /// list that are not windows (no window ID) are skipped, not counted.
    pub failures: usize,
}

/// A [`ProbeReport`] with the reasons for its timeouts and failures.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExplainedReport {
    /// What the probe found.
    pub report: ProbeReport,
    /// Which calls did not succeed, on which app, with which error code: one record
    /// per distinct failure, timeouts included, the most recent last. No window
    /// content.
    pub failed: Vec<FailureRecord>,
}

fn own_pid() -> i32 {
    i32::try_from(std::process::id()).unwrap_or(0)
}

fn probe_window(pid: i32, id: u32, bundle_id: &str, element: &Element) -> AxResult<ProbedWindow> {
    let attributes = window::read_attributes(element, id, bundle_id)?;
    Ok(ProbedWindow {
        pid: Pid(pid),
        id: WindowId(id),
        kind: classify(&attributes, BUILTIN_EXCEPTIONS),
        attributes,
        frame: window::read_frame(element)?,
        native: window::read_native(element)?,
    })
}

/// Counts a failed call and records which call it was. Call it right after the call,
/// on the same thread.
fn record<T>(
    report: &mut ProbeReport,
    log: &mut FailureLog,
    bundle_id: &str,
    result: AxResult<T>,
) -> Option<T> {
    let error = match result {
        Ok(value) => return Some(value),
        Err(error) => error,
    };
    if error.proves_gone() {
        // Closed while being read: no failure, as in the backend.
        return None;
    }
    match error {
        AxError::TimedOut => report.timeouts += 1,
        AxError::Failed(_) => report.failures += 1,
    }
    log.note(bundle_id, failures::fault_of(error));
    None
}

/// Every connected monitor, the primary one first, in Accessibility coordinates:
/// what the backend reports to the model. Needs no permission.
///
/// # Errors
///
/// [`PlatformError::Failed`] off the main thread, without a screen, and when macOS
/// gives no screen a UUID.
pub fn monitors() -> Result<Vec<MonitorInfo>, PlatformError> {
    readable(monitor_list())
}

/// A monitor list that has an entry, else the error for an unreadable one.
fn readable(list: Option<Vec<MonitorInfo>>) -> Result<Vec<MonitorInfo>, PlatformError> {
    match list {
        Some(list) if !list.is_empty() => Ok(list),
        Some(_) | None => Err(PlatformError::Failed(
            "the displays cannot be read".to_owned(),
        )),
    }
}

/// One display as `NSScreen` reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbedDisplay {
    /// The name System Settings shows.
    pub name: String,
    /// The `CGDirectDisplayID`; it may change when the display is reconnected.
    pub number: u32,
    /// The UUID, the same across reconnects; `None` when macOS has none for it.
    pub uuid: Option<String>,
    /// The full frame in Accessibility coordinates.
    pub frame: Rect,
    /// The frame without menu bar and Dock, in Accessibility coordinates.
    pub visible: Rect,
    /// Pixels per point.
    pub scale: f64,
}

/// Every display, the primary one first. Needs no permission.
///
/// # Errors
///
/// [`PlatformError::Failed`] off the main thread or without a screen.
pub fn displays() -> Result<Vec<ProbedDisplay>, PlatformError> {
    let unreadable = || PlatformError::Failed("the displays cannot be read".to_owned());
    let mtm = appkit::main_thread().ok_or_else(unreadable)?;
    let screens = appkit::screens(mtm);
    let primary_height = screens.first().ok_or_else(unreadable)?.frame.h;
    let mut found = Vec::with_capacity(screens.len());
    for screen in screens {
        found.push(ProbedDisplay {
            uuid: display::uuid(screen.display),
            number: screen.display,
            name: screen.name,
            frame: cocoa_to_ax(screen.frame, primary_height),
            visible: cocoa_to_ax(screen.visible, primary_height),
            scale: screen.scale,
        });
    }
    Ok(found)
}

/// The apps the backend would manage, as pid and bundle ID. Needs no permission.
#[must_use]
pub fn managed_apps() -> Vec<(Pid, String)> {
    appkit::running_apps()
        .into_iter()
        .filter(|app| should_manage(app, own_pid()))
        .map(|app| (Pid(app.pid), app.bundle_id))
        .collect()
}

/// The name of the running app with this process ID, as the Dock shows it; `None`
/// when no such app runs. Read-only.
#[must_use]
pub fn app_name(pid: Pid) -> Option<String> {
    appkit::app_name(pid.0)
}

/// The process ID of the app that has keyboard focus.
#[must_use]
pub fn frontmost_pid() -> Option<Pid> {
    appkit::frontmost_app().map(|app| Pid(app.pid))
}

/// Lists the windows of every app the backend would manage, with their classification.
///
/// # Errors
///
/// [`PlatformError::NotTrusted`] without the Accessibility permission.
pub fn list_windows() -> Result<ProbeReport, PlatformError> {
    list_windows_explained().map(|explained| explained.report)
}

/// Like [`list_windows`], with a record of which call failed for each timeout and
/// failure.
///
/// # Errors
///
/// [`PlatformError::NotTrusted`] without the Accessibility permission.
pub fn list_windows_explained() -> Result<ExplainedReport, PlatformError> {
    if !ax::is_trusted() {
        return Err(PlatformError::NotTrusted);
    }
    let mut report = ProbeReport::default();
    let mut log = FailureLog::default();
    let _ = ax::set_global_timeout(AX_TIMEOUT_SECONDS);
    for app in appkit::running_apps() {
        if !should_manage(&app, own_pid()) {
            continue;
        }
        report.apps += 1;
        let element = Element::application(app.pid);
        let _ = element.set_timeout(AX_TIMEOUT_SECONDS);
        let listed = element.elements(names::WINDOWS);
        let Some(windows) = record(&mut report, &mut log, &app.bundle_id, listed) else {
            continue;
        };
        for window in windows {
            // Like the backend, skip what has no window ID: Finder lists the desktop,
            // an `AXScrollArea`, among its windows.
            let Ok(id) = window.window_id() else {
                continue;
            };
            let probed = probe_window(app.pid, id, &app.bundle_id, &window);
            if let Some(probed) = record(&mut report, &mut log, &app.bundle_id, probed) {
                report.windows.push(probed);
            }
        }
    }
    Ok(ExplainedReport {
        report,
        failed: log.snapshot(),
    })
}

/// The Accessibility attributes of the focused window of an app, as the JSON of a
/// classification fixture.
///
/// # Errors
///
/// [`PlatformError::NotTrusted`] without the permission, [`PlatformError::TimedOut`]
/// when the app does not answer, [`PlatformError::Failed`] when it has no focused
/// window or `pid` is this process.
pub fn dump_window(pid: Pid) -> Result<String, PlatformError> {
    if !ax::is_trusted() {
        return Err(PlatformError::NotTrusted);
    }
    if pid.0 == own_pid() {
        return Err(PlatformError::Failed(
            "refusing to inspect this process".to_owned(),
        ));
    }
    let bundle_id = appkit::running_apps()
        .into_iter()
        .find(|app| app.pid == pid.0)
        .map(|app| app.bundle_id)
        .unwrap_or_default();
    let _ = ax::set_global_timeout(AX_TIMEOUT_SECONDS);
    let element = Element::application(pid.0);
    let _ = element.set_timeout(AX_TIMEOUT_SECONDS);
    Ok(dump_focused(&element, &bundle_id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monitor_list_with_an_entry_is_readable() {
        let list = vec![MonitorInfo::primary(Rect::new(0, 0, 800, 600))];
        assert_eq!(readable(Some(list.clone())), Ok(list));
    }

    #[test]
    fn a_missing_or_empty_monitor_list_is_an_error() {
        let unreadable = Err(PlatformError::Failed(
            "the displays cannot be read".to_owned(),
        ));
        assert_eq!(readable(None), unreadable);
        assert_eq!(readable(Some(Vec::new())), unreadable);
    }
}
