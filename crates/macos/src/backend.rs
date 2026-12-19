//! The backend: the daemon's view of the window system.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use micwm_core::{
    Input, LockState, MonitorId, MonitorInfo, Pid, Platform, PlatformError, Rect, WindowId,
    WindowInfo,
};

use crate::apps::{AppInfo, should_manage};
use crate::classify::BUILTIN_EXCEPTIONS;
use crate::error::Error;
use crate::failures::{FailureLog, FailureRecord};
use crate::ffi::appkit::{self, ClickMonitor, Observation, ScreenInfo, Signal};
use crate::ffi::{ax, display};
#[cfg(test)]
use crate::geometry::FloatRect;
use crate::geometry::cocoa_to_ax;
use crate::main_loop::Waker;
use crate::registry::Registry;
use crate::shared::{Counters, Shared, Sink, Stats, lock};
use crate::worker::{AX_TIMEOUT_SECONDS, AppHandle, Request};

/// How long a sweep waits for apps before it falls back to what was last known.
const SWEEP_DEADLINE: Duration = Duration::from_secs(2);
/// How long [`Backend::dump_window`] waits for the app.
const DUMP_DEADLINE: Duration = Duration::from_secs(5);

const SIGNALS: [Signal; 8] = [
    Signal::AppLaunched,
    Signal::AppTerminated,
    Signal::AppActivated,
    Signal::Woke,
    Signal::SpaceChanged,
    Signal::ScreenLocked,
    Signal::ScreenUnlocked,
    Signal::ScreenParametersChanged,
];

/// The macOS implementation of [`Platform`].
///
/// It lives on the main thread (it is not `Send`). Requests are handed to the thread
/// of the app that owns the window and return at once; what the system does shows up
/// later as [`Input`] values on the channel given to [`Backend::start`], each followed
/// by a wake of the main loop.
pub struct Backend {
    shared: Arc<Shared>,
    _observations: Vec<Observation>,
    _clicks: Option<ClickMonitor>,
}

impl Backend {
    /// Starts observing the system. Inputs go to `tx`; `waker` is woken after each.
    ///
    /// With the Accessibility permission granted, every running app gets its thread and
    /// one [`Input::Sweep`] followed by [`Input::WindowFocused`] is sent on its own.
    /// Without it nothing is touched, every [`Platform`] call returns
    /// [`PlatformError::NotTrusted`], and the backend starts working at the first call
    /// or app notification after the permission was granted. This never prompts.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] when not called on the main thread.
    pub fn start(tx: Sender<Input>, waker: Waker) -> Result<Self, Error> {
        let mtm = appkit::main_thread().ok_or(Error::NotMainThread)?;
        let frontmost = appkit::frontmost_app().map_or(0, |app| app.pid);
        let own_pid = i32::try_from(std::process::id()).unwrap_or(0);
        let shared = Arc::new(Shared {
            sink: Sink::new(tx, waker),
            registry: Mutex::new(Registry::new()),
            apps: Mutex::new(HashMap::new()),
            frontmost: AtomicI32::new(frontmost),
            active: AtomicBool::new(false),
            locked: AtomicBool::new(false),
            exceptions: BUILTIN_EXCEPTIONS.to_vec(),
            counters: Counters::default(),
            failures: Mutex::new(FailureLog::default()),
            own_pid,
        });
        let mut observations = Vec::with_capacity(SIGNALS.len());
        for signal in SIGNALS {
            let shared = Arc::clone(&shared);
            observations.push(appkit::observe(mtm, signal, move |app| {
                on_signal(&shared, signal, app.as_ref());
            }));
        }
        let clicked = Arc::clone(&shared);
        let clicks = appkit::observe_clicks(mtm, move || on_click(&clicked));
        let _ = activate(&shared);
        Ok(Self {
            shared,
            _observations: observations,
            _clicks: clicks,
        })
    }

    /// Whether the backend is working, which needs the Accessibility permission.
    /// Checks the permission again when it was missing so far; never prompts.
    #[must_use]
    pub fn trusted(&self) -> bool {
        activate(&self.shared).is_ok()
    }

    /// Counts of Accessibility calls that timed out or failed since the start.
    #[must_use]
    pub fn stats(&self) -> Stats {
        self.shared.counters.snapshot()
    }

    /// The most recent distinct Accessibility calls that failed or timed out, the most
    /// recent last, at most [`failures::CAPACITY`](crate::failures::CAPACITY). Each
    /// names the app's bundle ID, the call, the attribute or notification, and the
    /// error code; never window content. Any thread may hold the copy.
    #[must_use]
    pub fn failures(&self) -> Vec<FailureRecord> {
        self.shared.failures()
    }

    /// Starts a sweep in the background. When every app has answered or
    /// the deadline of two seconds has passed, [`Input::Sweep`] is sent, then
    /// [`Input::WindowFocused`] for the frontmost window. The backend does this itself
    /// at start, on wake, on unlock, and when the native Space changes; call it for
    /// `micwm sync`.
    pub fn request_sweep(&self) {
        if activate(&self.shared).is_ok() {
            request_sweep(&self.shared);
        }
    }

    /// Waits until every app thread has carried out the frame writes requested so far,
    /// at most `timeout`. Returns whether all of them finished. Call it before the
    /// process exits, after the frames that put parked windows back.
    #[must_use]
    pub fn flush(&self, timeout: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        let waiting = ask_all(&self.shared, || Request::Flush(tx.clone()));
        drop(tx);
        wait_for(&rx, waiting, timeout)
    }

    /// The Accessibility attributes of the focused window of an app, as the JSON of a
    /// classification fixture. Blocks until the app answers, at most five seconds.
    ///
    /// # Errors
    ///
    /// [`PlatformError::NotTrusted`] without the permission,
    /// [`PlatformError::TimedOut`] when the app does not answer, and
    /// [`PlatformError::Failed`] when the app is not managed or has no focused window.
    pub fn dump_window(&self, pid: Pid) -> Result<String, PlatformError> {
        activate(&self.shared)?;
        let (tx, rx) = mpsc::channel();
        let sent = lock(&self.shared.apps)
            .get(&pid.0)
            .is_some_and(|handle| handle.send(Request::Dump(tx)));
        if !sent {
            return Err(PlatformError::Failed(format!(
                "no managed app with pid {}",
                pid.0
            )));
        }
        rx.recv_timeout(DUMP_DEADLINE)
            .map_err(|_| PlatformError::TimedOut)?
    }

    fn ask(
        &self,
        window: WindowId,
        request: impl FnOnce(&AppHandle) -> bool,
    ) -> Result<(), PlatformError> {
        activate(&self.shared)?;
        let missing = PlatformError::NoSuchWindow(window);
        let pid = lock(&self.shared.registry)
            .pid_of(window)
            .ok_or(missing.clone())?;
        let apps = lock(&self.shared.apps);
        let handle = apps.get(&pid.0).ok_or(missing.clone())?;
        if request(handle) {
            Ok(())
        } else {
            Err(missing)
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let mut apps = lock(&self.shared.apps);
        for (_, handle) in apps.drain() {
            handle.send(Request::Stop);
        }
        self.shared.active.store(false, Ordering::SeqCst);
    }
}

impl Platform for Backend {
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError> {
        self.ask(window, |handle| handle.write(window, frame))
    }

    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.ask(window, |handle| handle.send(Request::Focus(window)))
    }

    fn close(&mut self, window: WindowId) -> Result<(), PlatformError> {
        self.ask(window, |handle| handle.send(Request::Close(window)))
    }

    /// Blocks the calling thread until every app has answered, at most two seconds.
    /// Apps that have not answered by then are listed with their last known windows.
    /// [`Input::WindowFocused`] for the frontmost window follows on the channel.
    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError> {
        activate(&self.shared)?;
        let windows = collect_sweep(&self.shared);
        report_focus(&self.shared);
        Ok(windows)
    }

    /// Every screen macOS gives a UUID, the primary one first, in Accessibility
    /// coordinates. Main thread only.
    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        crate::probe::monitors()
    }
}

/// Every connected monitor in Accessibility coordinates, the primary one first. Main
/// thread only: `None` elsewhere and without a screen. A screen macOS gives no UUID
/// is skipped.
pub fn monitor_list() -> Option<Vec<MonitorInfo>> {
    let mtm = appkit::main_thread()?;
    monitors_of(&appkit::screens(mtm), display::uuid)
}

/// The monitors of a list of screens whose first entry is the primary one. `None`
/// for an empty list.
fn monitors_of(
    screens: &[ScreenInfo],
    uuid: impl Fn(u32) -> Option<String>,
) -> Option<Vec<MonitorInfo>> {
    let primary_height = screens.first()?.frame.h;
    let mut monitors = Vec::with_capacity(screens.len());
    for (index, screen) in screens.iter().enumerate() {
        let Some(uuid) = uuid(screen.display) else {
            continue;
        };
        monitors.push(MonitorInfo {
            id: MonitorId(uuid),
            name: screen.name.clone(),
            frame: cocoa_to_ax(screen.frame, primary_height),
            usable: cocoa_to_ax(screen.visible, primary_height),
            primary: index == 0,
        });
    }
    Some(monitors)
}

/// Starts the app threads once the Accessibility permission is there.
fn activate(shared: &Arc<Shared>) -> Result<(), PlatformError> {
    if shared.active.load(Ordering::SeqCst) {
        return Ok(());
    }
    if !ax::is_trusted() {
        return Err(PlatformError::NotTrusted);
    }
    // Before any app thread makes a call: the timeout of calls on window elements.
    if let Err(error) = ax::set_global_timeout(AX_TIMEOUT_SECONDS) {
        shared.note("", error);
    }
    shared.active.store(true, Ordering::SeqCst);
    // The apps that run now describe their windows only through the first sweep, so
    // the daemon lays them out once instead of once per window.
    shared.sink.hold_until_sweep();
    for app in appkit::running_apps() {
        adopt(shared, &app, false);
    }
    request_sweep(shared);
    Ok(())
}

/// Starts the thread of an app unless it has one or must not be managed.
fn adopt(shared: &Arc<Shared>, app: &AppInfo, initial_scan: bool) {
    if !shared.active.load(Ordering::SeqCst) || !should_manage(app, shared.own_pid) {
        return;
    }
    let mut apps = lock(&shared.apps);
    if apps.contains_key(&app.pid) {
        return;
    }
    if let Ok(handle) = AppHandle::spawn(app, Arc::clone(shared), initial_scan) {
        apps.insert(app.pid, handle);
    }
}

fn on_signal(shared: &Arc<Shared>, signal: Signal, app: Option<&AppInfo>) {
    let _ = activate(shared);
    match signal {
        Signal::AppLaunched => {
            if let Some(app) = app {
                adopt(shared, app, true);
            }
        }
        Signal::AppTerminated => {
            if let Some(app) = app {
                on_terminated(shared, app.pid);
            }
        }
        Signal::AppActivated => {
            if let Some(app) = app {
                on_activated(shared, app);
            }
        }
        // An app lists only the windows of the visible Space, and no Accessibility
        // notification tells that the list changed.
        Signal::Woke | Signal::SpaceChanged => request_sweep(shared),
        Signal::ScreenLocked => {
            shared.locked.store(true, Ordering::SeqCst);
            shared.sink.send(Input::LockChanged(LockState::Locked));
        }
        Signal::ScreenUnlocked => {
            shared.locked.store(false, Ordering::SeqCst);
            shared.sink.send(Input::LockChanged(LockState::Unlocked));
            request_sweep(shared);
        }
        Signal::ScreenParametersChanged => {
            if let Some(list) = monitor_list() {
                shared.sink.send(Input::MonitorsChanged(list));
            }
        }
    }
}

/// The user released the left mouse button somewhere in another app.
///
/// A window closed with its close button while it was not focused often goes
/// without a destroyed notification, so every app is asked to compare its window
/// list with what is known.
///
/// The release also ends a drag. The app in front reports it, after the frame of
/// its focused window; when that app has no thread the input is sent from here.
fn on_click(shared: &Arc<Shared>) {
    if !shared.active.load(Ordering::SeqCst) {
        return;
    }
    let _ = ask_all(shared, || Request::Recheck);
    let pid = shared.frontmost.load(Ordering::SeqCst);
    let asked = lock(&shared.apps)
        .get(&pid)
        .is_some_and(|handle| handle.send(Request::PointerReleased));
    if !asked {
        shared.sink.send(Input::PointerReleased);
    }
}

fn on_terminated(shared: &Arc<Shared>, pid: i32) {
    let handle = lock(&shared.apps).remove(&pid);
    if let Some(handle) = handle {
        // The thread reports its windows gone, then exits.
        handle.send(Request::Terminated);
    }
}

fn on_activated(shared: &Arc<Shared>, app: &AppInfo) {
    shared.frontmost.store(app.pid, Ordering::SeqCst);
    // An app that became a regular app after launch gets its thread now.
    adopt(shared, app, true);
    report_focus(shared);
}

/// Asks the frontmost app to report its focused window.
fn report_focus(shared: &Arc<Shared>) {
    let pid = shared.frontmost.load(Ordering::SeqCst);
    if let Some(handle) = lock(&shared.apps).get(&pid) {
        handle.send(Request::ReportFocus);
    }
}

/// Sends a request to every app thread. Returns how many took it.
fn ask_all(shared: &Arc<Shared>, mut request: impl FnMut() -> Request) -> usize {
    let apps = lock(&shared.apps);
    let mut sent = 0;
    for handle in apps.values() {
        if handle.send(request()) {
            sent += 1;
        }
    }
    sent
}

/// Waits for `count` signals, at most `timeout`. Returns whether all arrived.
fn wait_for(rx: &Receiver<()>, count: usize, timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    for _ in 0..count {
        let left = end.saturating_duration_since(Instant::now());
        if rx.recv_timeout(left).is_err() {
            return false;
        }
    }
    true
}

/// Has every app describe its windows, then lists everything known. An app that does
/// not answer in time keeps its last known windows in the list.
fn collect_sweep(shared: &Arc<Shared>) -> Vec<WindowInfo> {
    ask_all_to_scan(shared);
    shared.take_sweep()
}

/// Has every app describe its windows and waits for them, at most the deadline.
fn ask_all_to_scan(shared: &Arc<Shared>) {
    let (tx, rx) = mpsc::channel();
    let waiting = ask_all(shared, || Request::Scan(Some(tx.clone())));
    drop(tx);
    let _ = wait_for(&rx, waiting, SWEEP_DEADLINE);
}

fn request_sweep(shared: &Arc<Shared>) {
    if !shared.active.load(Ordering::SeqCst) {
        // Without the permission nothing is known; an empty sweep would say that
        // every window is gone.
        return;
    }
    let shared = Arc::clone(shared);
    let sweeper = Arc::clone(&shared);
    let spawned = thread::Builder::new()
        .name("micwm-sweep".to_owned())
        .spawn(move || {
            ask_all_to_scan(&sweeper);
            sweeper.send_sweep();
            report_focus(&sweeper);
        });
    if spawned.is_err() {
        // No thread, no sweep: without it a hold of the sink would never end.
        shared.send_sweep();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_for_returns_true_when_every_signal_arrives() {
        let (tx, rx) = mpsc::channel();
        tx.send(()).unwrap();
        tx.send(()).unwrap();
        assert!(wait_for(&rx, 2, Duration::from_millis(10)));
        assert!(wait_for(&rx, 0, Duration::ZERO));
    }

    #[test]
    fn wait_for_gives_up_at_the_deadline() {
        let (tx, rx) = mpsc::channel();
        tx.send(()).unwrap();
        let started = Instant::now();
        assert!(!wait_for(&rx, 2, Duration::from_millis(30)));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    fn screen(display: u32, name: &str, frame: FloatRect, visible: FloatRect) -> ScreenInfo {
        ScreenInfo {
            display,
            name: name.to_owned(),
            frame,
            visible,
            scale: 2.0,
        }
    }

    fn float(x: f64, y: f64, w: f64, h: f64) -> FloatRect {
        FloatRect { x, y, w, h }
    }

    /// A 1440x900 primary screen with a 25 pt menu bar, and a 1920x1080 screen to
    /// its left with the bottoms aligned.
    fn two_screens() -> Vec<ScreenInfo> {
        vec![
            screen(
                1,
                "Built-in",
                float(0.0, 0.0, 1440.0, 900.0),
                float(0.0, 0.0, 1440.0, 875.0),
            ),
            screen(
                2,
                "External",
                float(-1920.0, 0.0, 1920.0, 1080.0),
                float(-1920.0, 0.0, 1920.0, 1055.0),
            ),
        ]
    }

    #[test]
    fn every_screen_is_a_monitor_measured_from_the_primary_one() {
        let monitors = monitors_of(&two_screens(), |display| Some(format!("uuid-{display}")));
        assert_eq!(
            monitors,
            Some(vec![
                MonitorInfo {
                    id: MonitorId("uuid-1".to_owned()),
                    name: "Built-in".to_owned(),
                    frame: Rect::new(0, 0, 1440, 900),
                    usable: Rect::new(0, 25, 1440, 875),
                    primary: true,
                },
                MonitorInfo {
                    id: MonitorId("uuid-2".to_owned()),
                    name: "External".to_owned(),
                    frame: Rect::new(-1920, -180, 1920, 1080),
                    usable: Rect::new(-1920, -155, 1920, 1055),
                    primary: false,
                },
            ])
        );
    }

    #[test]
    fn a_screen_without_a_uuid_is_skipped() {
        let monitors = monitors_of(&two_screens(), |display| {
            (display == 2).then(|| "uuid-2".to_owned())
        })
        .unwrap();
        assert_eq!(monitors.len(), 1);
        // Still measured from the first screen, which is not in the list.
        assert_eq!(monitors[0].frame, Rect::new(-1920, -180, 1920, 1080));
        assert!(!monitors[0].primary);
    }

    #[test]
    fn no_screens_are_no_monitor_list() {
        assert_eq!(monitors_of(&[], |_| Some("uuid".to_owned())), None);
    }

    #[test]
    fn wait_for_stops_when_the_senders_are_gone() {
        let (tx, rx) = mpsc::channel::<()>();
        drop(tx);
        assert!(!wait_for(&rx, 1, Duration::from_secs(60)));
    }
}
