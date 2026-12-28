//! One thread per app. Every Accessibility call for an app happens on its thread, so
//! an app that hangs delays nothing but its own windows.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use micwm_core::{
    Input, NativeState, Pid, PlatformError, Rect, SettledBy, WindowId, WindowInfo, WindowKind,
};

use crate::apps::AppInfo;
use crate::ax_error::{AxError, AxFailure, AxResult};
use crate::classify::{Fixture, classify};
use crate::coalesce::WriteQueue;
use crate::enhanced;
use crate::ffi::appkit;
use crate::ffi::ax::{self, Element, Observer, ObserverEvent};
use crate::ffi::runloop::{RunEnd, WakeSource, run_once};
use crate::names::{self, Notification};
use crate::registry::{Unlisted, unlisted};
use crate::settling::{self, Change, Reading, Settling};
use crate::shared::{Shared, lock};
use crate::window;

/// How long an Accessibility call waits for an app. Set for the whole process when
/// the backend starts and again on each app element.
pub const AX_TIMEOUT_SECONDS: f32 = 1.0;
/// How long the run loop sleeps when nothing is pending. Wakes end the sleep early.
const IDLE_SECONDS: f64 = 3600.0;
/// How long to wait before trying again to observe an app that was not ready.
const RETRY_SECONDS: f64 = 0.5;
/// How long after a click the window list is read, so that the app has had time to
/// close the window that was clicked.
const RECHECK_SECONDS: f64 = 0.3;
/// How often observing an app is retried on a timer. Later scans try again.
const MAX_RETRIES: u32 = 20;

/// What the main thread asks of an app thread.
pub enum Request {
    /// Frame writes are waiting in the queue.
    Writes,
    /// Raise and focus a window.
    Focus(WindowId),
    /// Press a window's close button.
    Close(WindowId),
    /// Describe every window again; signal on the channel when done.
    Scan(Option<Sender<()>>),
    /// Report the focused window when this app is frontmost.
    ReportFocus,
    /// Shortly, compare the app's window list with the known windows.
    Recheck,
    /// The pointer was released while this app was in front: report where its
    /// focused window is, then that the pointer was released.
    PointerReleased,
    /// Dump the focused window's attributes as a fixture.
    Dump(Sender<Result<String, PlatformError>>),
    /// Signal once every pending frame write was carried out.
    Flush(Sender<()>),
    /// The app terminated: report its windows gone and exit.
    Terminated,
    /// Exit without reporting anything.
    Stop,
}

/// The main thread's handle to an app thread.
pub struct AppHandle {
    tx: Sender<Request>,
    wake: Arc<OnceLock<WakeSource>>,
    writes: Arc<Mutex<WriteQueue>>,
}

impl AppHandle {
    /// Starts the thread of an app. With `initial_scan` the thread describes the app's
    /// windows right away; without, it waits for a [`Request::Scan`].
    pub fn spawn(app: &AppInfo, shared: Arc<Shared>, initial_scan: bool) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let wake = Arc::new(OnceLock::new());
        let writes = Arc::new(Mutex::new(WriteQueue::new()));
        let (pid, bundle_id) = (app.pid, app.bundle_id.clone());
        let (thread_wake, thread_writes) = (Arc::clone(&wake), Arc::clone(&writes));
        thread::Builder::new()
            .name(format!("micwm-ax-{pid}"))
            .spawn(move || {
                let worker = Worker::new(pid, bundle_id, shared, thread_writes);
                worker.run(&rx, &thread_wake, initial_scan);
            })?;
        Ok(Self { tx, wake, writes })
    }

    /// Sends a request and wakes the thread. Returns whether the thread still runs.
    pub fn send(&self, request: Request) -> bool {
        if self.tx.send(request).is_err() {
            return false;
        }
        // Before the thread has installed its wake source it has not yet drained the
        // channel for the first time, so the request is seen either way.
        if let Some(wake) = self.wake.get() {
            wake.wake();
        }
        true
    }

    /// Queues a frame write, replacing a pending one for the same window.
    pub fn write(&self, window: WindowId, frame: Rect) -> bool {
        lock(&self.writes).push(window, frame);
        self.send(Request::Writes)
    }
}

/// Whether the thread keeps running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Stop,
}

/// What the thread knows about one window.
struct Tracked {
    element: Element,
    info: WindowInfo,
    /// What the window itself says: minimized, fullscreen, or neither.
    native: NativeState,
    /// Whether the app left the window out of its list although it exists.
    unlisted: bool,
    /// The native state last sent to the daemon.
    reported: NativeState,
    /// Whether the per-window notifications are registered.
    observed: bool,
    /// Whether the app may still be placing the window it opened.
    settling: Settling,
}

/// A window as just read from the app.
struct Described {
    info: WindowInfo,
    native: NativeState,
}

struct Worker {
    pid: i32,
    bundle_id: String,
    app: Element,
    observer: Option<Observer>,
    app_observed: bool,
    /// Whether the app is hidden (Cmd-H).
    app_hidden: bool,
    retries: u32,
    /// Whether a [`Request::Recheck`] waits for the run loop to go quiet.
    recheck: bool,
    windows: HashMap<WindowId, Tracked>,
    shared: Arc<Shared>,
    writes: Arc<Mutex<WriteQueue>>,
    /// Whether the app lets `AXEnhancedUserInterface` be switched off.
    enhanced: enhanced::Toggle,
}

extern "C-unwind" fn woke(_info: *mut std::ffi::c_void) {}

impl Worker {
    fn new(
        pid: i32,
        bundle_id: String,
        shared: Arc<Shared>,
        writes: Arc<Mutex<WriteQueue>>,
    ) -> Self {
        Self {
            pid,
            bundle_id,
            app: Element::application(pid),
            observer: None,
            app_observed: false,
            app_hidden: false,
            retries: 0,
            recheck: false,
            windows: HashMap::new(),
            shared,
            writes,
            enhanced: enhanced::Toggle::default(),
        }
    }

    fn run(mut self, rx: &Receiver<Request>, wake: &OnceLock<WakeSource>, initial_scan: bool) {
        let Some(source) = WakeSource::install(woke) else {
            return;
        };
        let _ = wake.set(source.clone());
        if let Err(error) = self.app.set_timeout(AX_TIMEOUT_SECONDS) {
            self.note(error);
        }
        if initial_scan {
            appkit::with_pool(|| self.relist(Depth::All));
        }
        // One pool per round, so nothing autoreleased outlives the round it was made in.
        while appkit::with_pool(|| self.turn(rx)) == Flow::Continue {}
        self.observer = None;
        source.invalidate();
    }

    /// One round: requests, writes, notifications, a window that is due to settle, then
    /// sleep in the run loop.
    fn turn(&mut self, rx: &Receiver<Request>) -> Flow {
        if self.drain(rx) == Flow::Stop {
            return Flow::Stop;
        }
        self.perform_writes();
        self.handle_events(ax::take_events());
        self.settle_due();
        let waiting_to_observe = !self.app_observed && self.retries < MAX_RETRIES;
        let sleep = Sleep::new(
            sleep_seconds(self.recheck, waiting_to_observe),
            self.until_next_settles(),
        );
        match (run_once(sleep.seconds), sleep.timeout) {
            // The next round settles the window.
            (RunEnd::HandledSource, _) | (RunEnd::TimedOut, Timeout::Settling) => {}
            (RunEnd::TimedOut, Timeout::Quiet) => self.on_quiet(waiting_to_observe),
            // Not expected while the wake source is installed; do not spin if it happens.
            (RunEnd::Stopped, _) => thread::sleep(Duration::from_millis(50)),
        }
        Flow::Continue
    }

    /// The run loop slept its full time without a request or a notification.
    fn on_quiet(&mut self, waiting_to_observe: bool) {
        if waiting_to_observe {
            self.retries += 1;
            self.recheck = false;
            self.relist(Depth::All);
        } else if self.recheck {
            self.recheck = false;
            self.relist(Depth::NewOnly);
        }
    }

    fn drain(&mut self, rx: &Receiver<Request>) -> Flow {
        loop {
            match rx.try_recv() {
                Ok(request) => {
                    if self.handle(request) == Flow::Stop {
                        return Flow::Stop;
                    }
                }
                Err(TryRecvError::Empty) => return Flow::Continue,
                Err(TryRecvError::Disconnected) => return Flow::Stop,
            }
        }
    }

    fn handle(&mut self, request: Request) -> Flow {
        // Writes requested before this request are carried out before it, so a frame
        // is in place before its window is focused.
        self.perform_writes();
        match request {
            Request::Writes => {}
            Request::Focus(id) => self.focus(id),
            Request::Close(id) => self.close(id),
            Request::Scan(done) => {
                self.relist(Depth::All);
                if let Some(done) = done {
                    let _ = done.send(());
                }
            }
            Request::ReportFocus => self.report_focus(),
            Request::Recheck => self.recheck = true,
            Request::PointerReleased => self.pointer_released(),
            Request::Dump(reply) => {
                let _ = reply.send(self.dump().map_err(PlatformError::from));
            }
            Request::Flush(done) => {
                let _ = done.send(());
            }
            Request::Terminated => {
                self.forget_all();
                return Flow::Stop;
            }
            Request::Stop => return Flow::Stop,
        }
        Flow::Continue
    }

    fn note(&self, error: AxError) {
        self.shared.note(&self.bundle_id, error);
    }

    fn send(&self, input: Input) {
        self.shared.sink.send(input);
    }

    // Observing

    /// Makes sure the app-level notifications are registered. Apps that are still
    /// launching refuse at first.
    fn ensure_observer(&mut self) {
        if self.app_observed {
            return;
        }
        if self.observer.is_none() {
            match Observer::new(self.pid) {
                Ok(observer) => self.observer = Some(observer),
                Err(error) => self.note(error),
            }
        }
        let Some(observer) = &self.observer else {
            return;
        };
        match add_all(observer, &self.app, &Notification::APP, 0) {
            Ok(()) => self.app_observed = true,
            Err(error) => self.note(error),
        }
    }

    fn observe_window(&self, id: WindowId, element: &Element) -> bool {
        let Some(observer) = &self.observer else {
            return false;
        };
        let refcon = usize::try_from(id.0).unwrap_or(0);
        match add_all(observer, element, &Notification::WINDOW, refcon) {
            Ok(()) => true,
            Err(error) => {
                self.note(error);
                false
            }
        }
    }

    // Describing

    fn describe(&self, id: WindowId, element: &Element) -> AxResult<Described> {
        let attributes = window::read_attributes(element, id.0, &self.bundle_id)?;
        let title = element.string(names::TITLE)?.unwrap_or_default();
        let frame = window::read_frame(element)?;
        let native = window::read_native(element)?;
        let concealed = self.app_hidden || native == NativeState::Minimized;
        let known = self.windows.get(&id).map(|tracked| tracked.info.kind);
        let classified = classify(&attributes, &self.shared.exceptions);
        let kind = settled_kind(classified, concealed, known);
        let info = WindowInfo {
            id,
            pid: Pid(self.pid),
            app_id: self.bundle_id.clone(),
            title,
            frame,
            kind,
        };
        Ok(Described { info, native })
    }

    /// Describes a window and reports what changed. An unknown window becomes known; a
    /// known one keeps its last description when the app does not answer.
    fn refresh(&mut self, id: WindowId, element: Element) -> AxResult<()> {
        let described = self.describe(id, &element)?;
        self.record(element, described);
        Ok(())
    }

    fn record(&mut self, element: Element, described: Described) {
        let Described { info, native } = described;
        let id = info.id;
        let previous = self.windows.remove(&id);
        let before = previous.as_ref().map(|tracked| tracked.info.clone());
        let was_observed = previous.as_ref().is_some_and(|tracked| tracked.observed);
        let observed = was_observed || self.observe_window(id, &element);
        let settling = previous.as_ref().map(|tracked| tracked.settling);
        let settling = Settling::described(settling, info.kind, Instant::now());
        let reported = previous.map_or(NativeState::Normal, |tracked| tracked.reported);
        let tracked = Tracked {
            element,
            info: info.clone(),
            native,
            unlisted: false,
            reported,
            observed,
            settling,
        };
        self.windows.insert(id, tracked);
        if before.is_some() {
            // A window coming back is no longer minimized before its description
            // changes, so the daemon sees an ordinary window being promoted.
            self.sync_native(id);
            self.report_description(before.as_ref(), &info);
        } else {
            // The daemon drops inputs about windows it does not know yet.
            self.report_description(None, &info);
            self.sync_native(id);
        }
    }

    fn report_description(&self, before: Option<&WindowInfo>, info: &WindowInfo) {
        if before.is_none_or(|before| differs_beyond_frame(before, info)) {
            self.shared.publish(
                |registry| registry.upsert(info.clone()),
                Input::WindowAppeared(info.clone()),
            );
        } else if before.is_some_and(|before| before.frame != info.frame) {
            let (id, frame) = (info.id, info.frame);
            self.shared.publish(
                |registry| registry.set_frame(id, frame),
                Input::FrameObserved { id, frame },
            );
        }
    }

    /// Reports the native state when it differs from the one last reported.
    fn sync_native(&mut self, id: WindowId) {
        let Some(tracked) = self.windows.get_mut(&id) else {
            return;
        };
        let concealed = tracked.unlisted || self.app_hidden;
        let state = effective_state(tracked.native, concealed);
        if tracked.reported == state {
            return;
        }
        tracked.reported = state;
        self.send(Input::NativeStateChanged { id, state });
    }

    fn set_native(&mut self, id: WindowId, state: NativeState) {
        if let Some(tracked) = self.windows.get_mut(&id) {
            tracked.native = state;
        }
        self.sync_native(id);
    }

    fn set_unlisted(&mut self, id: WindowId, unlisted: bool) {
        if let Some(tracked) = self.windows.get_mut(&id) {
            tracked.unlisted = unlisted;
        }
        self.sync_native(id);
    }

    /// The app was hidden or shown: all its windows leave or rejoin the layout.
    fn set_app_hidden(&mut self, hidden: bool) {
        self.app_hidden = hidden;
        let known: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in known {
            self.sync_native(id);
        }
    }

    fn read_app_hidden(&mut self) -> AxResult<()> {
        if let Some(hidden) = self.app.boolean(names::HIDDEN)? {
            self.set_app_hidden(hidden);
        }
        Ok(())
    }

    /// Reads the app's window list. New windows are described; with [`Depth::All`]
    /// known ones are described again too. Known windows that are not listed are
    /// dropped when proven gone and marked hidden when they still exist.
    fn relist(&mut self, depth: Depth) {
        self.ensure_observer();
        if let Err(error) = self.read_app_hidden() {
            self.note(error);
            if error == AxError::TimedOut {
                return;
            }
        }
        let elements = match self.app.elements(names::WINDOWS) {
            Ok(elements) => elements,
            Err(error) => return self.note(error),
        };
        let mut listed = Vec::with_capacity(elements.len());
        for element in elements {
            let Ok(id) = element.window_id() else {
                continue;
            };
            let id = WindowId(id);
            listed.push(id);
            if self.visit(id, element, depth) == Err(AxError::TimedOut) {
                // The app stopped answering: everything known stays as it is.
                return;
            }
        }
        self.reconcile(&listed);
    }

    fn visit(&mut self, id: WindowId, element: Element, depth: Depth) -> AxResult<()> {
        if depth == Depth::NewOnly && self.windows.contains_key(&id) {
            self.set_unlisted(id, false);
            return Ok(());
        }
        let result = self.refresh(id, element);
        if let Err(error) = result {
            self.note(error);
        }
        result
    }

    fn reconcile(&mut self, listed: &[WindowId]) {
        if self.shared.locked.load(Ordering::SeqCst) {
            // Apps list odd things behind the lock screen; decide after the unlock.
            return;
        }
        let known: Vec<WindowId> = self.windows.keys().copied().collect();
        for (id, verdict) in unlisted(&known, listed, |id| self.probe(id)) {
            match verdict {
                Unlisted::Gone => self.forget(id),
                Unlisted::Hidden => self.set_unlisted(id, true),
            }
        }
    }

    /// Asks a known window for its role, to learn whether its element still exists.
    fn probe(&self, id: WindowId) -> AxResult<()> {
        let Some(tracked) = self.windows.get(&id) else {
            return Ok(());
        };
        let result = tracked.element.string(names::ROLE).map(|_| ());
        if let Err(error) = result {
            self.note(error);
        }
        result
    }

    fn forget(&mut self, id: WindowId) {
        if self.windows.remove(&id).is_none() {
            return;
        }
        lock(&self.writes).cancel(id);
        self.shared.publish(
            |registry| {
                registry.remove(id);
            },
            Input::WindowGone(id),
        );
    }

    fn forget_all(&mut self) {
        let known: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in known {
            self.forget(id);
        }
    }

    // Notifications

    fn handle_events(&mut self, events: Vec<ObserverEvent>) {
        let mut frames_read = HashSet::new();
        let mut relist = None;
        for event in events {
            let Some(notification) = Notification::from_name(&event.notification) else {
                continue;
            };
            let id = u32::try_from(event.refcon).map_or(WindowId(0), WindowId);
            match notification {
                Notification::WindowCreated => {
                    self.on_created(event.element);
                    relist = relist.or(Some(Depth::NewOnly));
                }
                Notification::FocusedWindowChanged => {
                    self.on_focused(&event.element);
                    relist = relist.or(Some(Depth::NewOnly));
                }
                Notification::ApplicationHidden => self.set_app_hidden(true),
                Notification::ApplicationShown => {
                    self.set_app_hidden(false);
                    // Windows described while their app was hidden are classified again.
                    relist = Some(Depth::All);
                }
                Notification::Destroyed => self.forget(id),
                Notification::Miniaturized => self.set_native(id, NativeState::Minimized),
                Notification::Deminiaturized => self.refresh_known(id),
                Notification::Moved | Notification::Resized => {
                    if frames_read.insert(id) {
                        let button = appkit::left_button();
                        self.on_frame_changed(id, Reading::Notified(button));
                    }
                }
            }
        }
        if let Some(depth) = relist {
            // A new tab hides the window of the previous one without any notification
            // about it; only the window list shows it.
            self.relist(depth);
        }
    }

    fn on_created(&mut self, element: Element) {
        let Ok(id) = element.window_id() else {
            return;
        };
        if let Err(error) = self.refresh(WindowId(id), element) {
            self.note(error);
        }
    }

    /// The app's focused window changed. The window is described again, since a popup
    /// can turn into a real window, and reported when the app is frontmost.
    fn on_focused(&mut self, element: &Element) {
        let Ok(id) = element.window_id() else {
            return;
        };
        let id = WindowId(id);
        if let Err(error) = self.refresh(id, element.clone()) {
            self.note(error);
        }
        let frontmost = self.shared.frontmost.load(Ordering::SeqCst) == self.pid;
        if frontmost && self.windows.contains_key(&id) {
            self.send(Input::WindowFocused(id));
        }
    }

    fn report_focus(&mut self) {
        match self.app.element(names::FOCUSED_WINDOW) {
            Ok(Some(element)) => self.on_focused(&element),
            Ok(None) => {}
            Err(error) => self.note(error),
        }
    }

    /// The pointer was released while this app was in front. The window the user
    /// dragged, if any, is its focused one, and the notification about where it was
    /// dropped may not be here yet: its frame is read and reported first, so the
    /// daemon knows where the window is when it learns that the drag is over.
    fn pointer_released(&mut self) {
        match self.app.element(names::FOCUSED_WINDOW) {
            Ok(Some(element)) => {
                if let Ok(id) = element.window_id() {
                    self.on_frame_changed(WindowId(id), Reading::PointerReleased);
                }
            }
            Ok(None) => {}
            Err(error) => self.note(error),
        }
        self.send(Input::PointerReleased);
    }

    fn refresh_known(&mut self, id: WindowId) {
        let Some(element) = self.windows.get(&id).map(|tracked| tracked.element.clone()) else {
            return;
        };
        if let Err(error) = self.refresh(id, element) {
            self.note(error);
        }
    }

    /// A window moved or changed size. Ignored windows are classified again; others
    /// report their frame and a change of native fullscreen.
    fn on_frame_changed(&mut self, id: WindowId, reading: Reading) {
        let Some(tracked) = self.windows.get(&id) else {
            return;
        };
        if tracked.info.kind == WindowKind::Ignored {
            return self.refresh_known(id);
        }
        let element = tracked.element.clone();
        match window::read_frame(&element) {
            Ok(frame) => self.observe_frame(id, frame, reading),
            Err(error) => return self.note(error),
        }
        match window::read_native(&element) {
            Ok(state) => self.set_native(id, state),
            Err(error) => self.note(error),
        }
    }

    /// Takes in a frame just read. A frame the user gave a settling window is reported
    /// after the window counts as settled, so the daemon leaves it there; when the
    /// period is over the frame goes first, so the daemon can still correct it.
    fn observe_frame(&mut self, id: WindowId, frame: Rect, reading: Reading) {
        let Some(tracked) = self.windows.get_mut(&id) else {
            return;
        };
        let change = if tracked.info.frame == frame {
            Change::Unchanged
        } else {
            Change::Changed
        };
        tracked.info.frame = frame;
        let report = report_for(reading, change);
        match tracked.settling.ended_by(reading, change) {
            Some(SettledBy::User) => {
                self.settle(id, SettledBy::User);
                self.report_frame(id, frame, report);
            }
            Some(SettledBy::Time) => {
                self.report_frame(id, frame, report);
                self.settle(id, SettledBy::Time);
            }
            None => self.report_frame(id, frame, report),
        }
    }

    fn report_frame(&self, id: WindowId, frame: Rect, report: Report) {
        match report {
            Report::Skip => {}
            Report::Send => self.shared.publish(
                |registry| registry.set_frame(id, frame),
                Input::FrameObserved { id, frame },
            ),
        }
    }

    // Settling

    /// How long until the next settling period is over; `None` when none runs.
    fn until_next_settles(&self) -> Option<Duration> {
        let (_, deadline) = settling::next_deadline(self.settling_windows())?;
        Some(deadline.saturating_duration_since(Instant::now()))
    }

    fn settling_windows(&self) -> impl Iterator<Item = (WindowId, Settling)> + '_ {
        self.windows
            .iter()
            .map(|(id, tracked)| (*id, tracked.settling))
    }

    /// Ends the settling period of a window whose time is over, after reporting where
    /// the window is. One window per round, so that requests are not kept waiting when
    /// the app answers slowly; the run loop does not sleep while another one is due.
    fn settle_due(&mut self) {
        let Some(id) = settling::due(self.settling_windows(), Instant::now()) else {
            return;
        };
        // A frame requested meanwhile is in place before the window is looked at.
        self.perform_writes();
        let Some(element) = self.element_of(id) else {
            return;
        };
        let button = appkit::left_button();
        match window::read_frame(&element) {
            Ok(frame) => self.observe_frame(id, frame, Reading::PeriodOver(button)),
            Err(error) => {
                self.note(error);
                self.settle(id, SettledBy::Time);
            }
        }
    }

    /// Ends the settling period of a window and tells the daemon.
    fn settle(&mut self, id: WindowId, by: SettledBy) {
        let Some(tracked) = self.windows.get_mut(&id) else {
            return;
        };
        tracked.settling = Settling::Settled;
        self.send(Input::WindowSettled { id, by });
    }

    // Effects

    /// Carries out the pending frame writes with `AXEnhancedUserInterface` switched
    /// off, since apps that have it on animate or delay frame changes.
    fn perform_writes(&mut self) {
        if lock(&self.writes).is_empty() {
            return;
        }
        let reported_on = self.app.boolean(names::ENHANCED_USER_INTERFACE) == Ok(Some(true));
        let mut restore = false;
        if enhanced::should_switch_off(self.enhanced, reported_on) {
            let result = self.app.set_boolean(names::ENHANCED_USER_INTERFACE, false);
            let outcome = enhanced::switched_off(self.enhanced, result);
            self.enhanced = outcome.toggle;
            restore = outcome.restore;
            if let Some(error) = outcome.failure {
                self.note(error);
            }
        }
        loop {
            let next = lock(&self.writes).pop();
            let Some((id, frame)) = next else {
                break;
            };
            if self.write(id, frame) == Err(AxError::TimedOut) {
                // The app hangs: the rest would time out one by one. The next sweep
                // writes again whatever is off.
                self.drop_pending_writes();
            }
        }
        if restore {
            self.check(self.app.set_boolean(names::ENHANCED_USER_INTERFACE, true));
        }
    }

    fn drop_pending_writes(&self) {
        let mut writes = lock(&self.writes);
        while writes.pop().is_some() {}
    }

    fn check(&self, result: AxResult<()>) {
        if let Err(error) = result {
            self.note(error);
        }
    }

    fn element_of(&self, id: WindowId) -> Option<Element> {
        self.windows.get(&id).map(|tracked| tracked.element.clone())
    }

    /// Writes one frame and reports the frame the window really has afterwards.
    fn write(&mut self, id: WindowId, frame: Rect) -> AxResult<()> {
        let Some(element) = self.element_of(id) else {
            return Ok(());
        };
        let result =
            window::write_frame(&element, frame).and_then(|()| window::read_frame(&element));
        match result {
            Ok(actual) => {
                self.observe_frame(id, actual, Reading::Written);
                Ok(())
            }
            Err(error) => {
                self.note(error);
                Err(error)
            }
        }
    }

    /// Raises the window first, so it is already on top when its app comes forward.
    fn focus(&self, id: WindowId) {
        let Some(element) = self.element_of(id) else {
            return;
        };
        self.check(window::raise(&element));
        appkit::activate(self.pid);
    }

    fn close(&self, id: WindowId) {
        let Some(element) = self.element_of(id) else {
            return;
        };
        self.check(window::close(&element));
    }

    fn dump(&self) -> AxResult<String> {
        dump_focused(&self.app, &self.bundle_id)
    }
}

/// How long the run loop may sleep: until the pending recheck, until the next try to
/// observe an app that was not ready, or until something happens.
fn sleep_seconds(recheck: bool, waiting_to_observe: bool) -> f64 {
    match (recheck, waiting_to_observe) {
        (true, _) => RECHECK_SECONDS,
        (false, true) => RETRY_SECONDS,
        (false, false) => IDLE_SECONDS,
    }
}

/// How long the run loop sleeps, and what it means when nothing ends the sleep early.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sleep {
    seconds: f64,
    timeout: Timeout,
}

/// What a sleep that lasted its full time means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timeout {
    /// Nothing happened for as long as the pending recheck or retry waits.
    Quiet,
    /// The settling period of a window is over. This says nothing about a pending
    /// recheck or retry, which goes on waiting.
    Settling,
}

impl Sleep {
    /// Sleeps for `quiet` seconds, or less when a window settles before that.
    fn new(quiet: f64, until_settled: Option<Duration>) -> Self {
        let settles = until_settled.map(|left| left.as_secs_f64());
        match settles {
            Some(seconds) if seconds < quiet => Self {
                seconds,
                timeout: Timeout::Settling,
            },
            Some(_) | None => Self {
                seconds: quiet,
                timeout: Timeout::Quiet,
            },
        }
    }
}

/// How much of a listed window is read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Depth {
    /// Describe every listed window.
    All,
    /// Describe only windows that are not known yet.
    NewOnly,
}

/// The native state reported to the daemon. A window that exists but is not shown (a
/// background tab, a window on another Space, a window of a hidden app) is reported as
/// minimized: it leaves the layout, keeps its identity, and comes back when it shows
/// again.
fn effective_state(native: NativeState, concealed: bool) -> NativeState {
    match (native, concealed) {
        (NativeState::Normal, true) => NativeState::Minimized,
        (NativeState::Normal | NativeState::Fullscreen | NativeState::Minimized, _) => native,
    }
}

/// The kind to report for a window. A minimized window, or one of a hidden app, does
/// not describe itself reliably (its subrole reads as a dialog), so a known window
/// keeps its kind and a new one stays ignored until it shows and is classified again.
fn settled_kind(classified: WindowKind, concealed: bool, known: Option<WindowKind>) -> WindowKind {
    match (concealed, known) {
        (false, _) => classified,
        (true, Some(known)) => known,
        (true, None) => WindowKind::Ignored,
    }
}

/// Whether a frame that was read goes to the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Report {
    Send,
    Skip,
}

/// The daemon waits for an answer to every write; otherwise only a change is news.
fn report_for(reading: Reading, change: Change) -> Report {
    match (reading, change) {
        (Reading::Written, _) | (_, Change::Changed) => Report::Send,
        (
            Reading::Notified(_) | Reading::PointerReleased | Reading::PeriodOver(_),
            Change::Unchanged,
        ) => Report::Skip,
    }
}

fn add_all(
    observer: &Observer,
    element: &Element,
    notifications: &[Notification],
    refcon: usize,
) -> AxResult<()> {
    for notification in notifications {
        // A notification the element does not support is skipped: the others are
        // still registered and the element counts as observed.
        let _supported = observer.add(element, notification.name(), refcon)?;
    }
    Ok(())
}

/// Whether two descriptions of a window differ in more than the frame.
fn differs_beyond_frame(before: &WindowInfo, after: &WindowInfo) -> bool {
    let after_with_old_frame = WindowInfo {
        frame: before.frame,
        ..after.clone()
    };
    *before != after_with_old_frame
}

/// The fixture JSON for the focused (or else main) window of an app.
pub fn dump_focused(app: &Element, bundle_id: &str) -> AxResult<String> {
    let focused = match app.element(names::FOCUSED_WINDOW)? {
        Some(element) => Some(element),
        None => app.element(names::MAIN_WINDOW)?,
    };
    let no_window = AxError::Failed(AxFailure::Unsupported);
    let element = focused.ok_or(no_window)?;
    let id = element.window_id()?;
    let attributes = window::read_attributes(&element, id, bundle_id)?;
    Fixture::capture(attributes)
        .to_json()
        .map_err(|_| AxError::Failed(AxFailure::Other(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settling::LeftButton;

    fn info(title: &str, frame: Rect, kind: WindowKind) -> WindowInfo {
        WindowInfo {
            id: WindowId(1),
            pid: Pid(2),
            app_id: "a".to_owned(),
            title: title.to_owned(),
            frame,
            kind,
        }
    }

    #[test]
    fn a_pending_recheck_shortens_the_sleep() {
        assert!((sleep_seconds(true, false) - RECHECK_SECONDS).abs() < f64::EPSILON);
        assert!((sleep_seconds(true, true) - RECHECK_SECONDS).abs() < f64::EPSILON);
        assert!((sleep_seconds(false, true) - RETRY_SECONDS).abs() < f64::EPSILON);
        assert!((sleep_seconds(false, false) - IDLE_SECONDS).abs() < f64::EPSILON);
    }

    #[test]
    fn a_window_that_settles_sooner_shortens_the_sleep_without_counting_as_quiet() {
        let soon = Some(Duration::from_millis(100));
        for quiet in [RECHECK_SECONDS, RETRY_SECONDS, IDLE_SECONDS] {
            let sleep = Sleep::new(quiet, soon);
            assert_eq!(sleep.timeout, Timeout::Settling);
            assert!((sleep.seconds - 0.1).abs() < 1e-9);
        }
        let overdue = Sleep::new(IDLE_SECONDS, Some(Duration::ZERO));
        assert_eq!(overdue.timeout, Timeout::Settling);
        assert!(overdue.seconds.abs() < f64::EPSILON);
    }

    #[test]
    fn a_sleep_without_a_window_that_settles_sooner_ends_quiet() {
        for until_settled in [None, Some(Duration::from_secs(1))] {
            let sleep = Sleep::new(RECHECK_SECONDS, until_settled);
            assert_eq!(sleep.timeout, Timeout::Quiet);
            assert!((sleep.seconds - RECHECK_SECONDS).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn a_frame_is_reported_after_every_write_and_otherwise_when_it_changed() {
        assert_eq!(
            report_for(Reading::Written, Change::Unchanged),
            Report::Send
        );
        for reading in [
            Reading::Notified(LeftButton::Up),
            Reading::PointerReleased,
            Reading::PeriodOver(LeftButton::Up),
        ] {
            assert_eq!(report_for(reading, Change::Changed), Report::Send);
            assert_eq!(report_for(reading, Change::Unchanged), Report::Skip);
        }
    }

    #[test]
    fn a_moved_window_differs_in_frame_only() {
        let before = info("t", Rect::new(0, 0, 10, 10), WindowKind::Tiled);
        let after = info("t", Rect::new(5, 5, 10, 10), WindowKind::Tiled);
        assert!(!differs_beyond_frame(&before, &after));
        assert!(!differs_beyond_frame(&before, &before));
    }

    #[test]
    fn a_hidden_window_is_reported_as_minimized() {
        assert_eq!(
            effective_state(NativeState::Normal, true),
            NativeState::Minimized
        );
        assert_eq!(
            effective_state(NativeState::Normal, false),
            NativeState::Normal
        );
    }

    #[test]
    fn hiding_does_not_mask_fullscreen_or_minimized() {
        for native in [NativeState::Fullscreen, NativeState::Minimized] {
            assert_eq!(effective_state(native, true), native);
            assert_eq!(effective_state(native, false), native);
        }
    }

    #[test]
    fn a_visible_window_gets_its_classification() {
        for known in [None, Some(WindowKind::Ignored), Some(WindowKind::Floating)] {
            assert_eq!(
                settled_kind(WindowKind::Tiled, false, known),
                WindowKind::Tiled
            );
        }
    }

    #[test]
    fn a_concealed_window_keeps_its_kind_or_waits_as_ignored() {
        assert_eq!(
            settled_kind(WindowKind::Floating, true, Some(WindowKind::Tiled)),
            WindowKind::Tiled
        );
        assert_eq!(
            settled_kind(WindowKind::Floating, true, None),
            WindowKind::Ignored
        );
        assert_eq!(
            settled_kind(WindowKind::Tiled, true, None),
            WindowKind::Ignored
        );
    }

    #[test]
    fn a_new_title_or_kind_is_a_new_description() {
        let before = info("t", Rect::new(0, 0, 10, 10), WindowKind::Ignored);
        let renamed = info("u", Rect::new(0, 0, 10, 10), WindowKind::Ignored);
        let reclassified = info("t", Rect::new(9, 9, 10, 10), WindowKind::Tiled);
        assert!(differs_beyond_frame(&before, &renamed));
        assert!(differs_beyond_frame(&before, &reclassified));
    }
}
