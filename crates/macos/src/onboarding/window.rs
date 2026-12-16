//! The onboarding window: its pages, the timer that animates and checks the
//! permission, and what each button does.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use crate::error::Error;
use crate::ffi::ax;
use crate::ffi::onboarding::{self as native, Canvas, CloseWatch, Role, Ticker};
use crate::onboarding::flow::{Event, Share, State, Step, animates, count_down, footer};
use crate::onboarding::pages::{self, Dispatch, rect};
use crate::onboarding::style;
use crate::onboarding::{Actions, Autostart, Checker, ConfigFile, Content};

/// The Accessibility list in System Settings.
pub const PRIVACY_ACCESSIBILITY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
/// Privacy & Security in System Settings, when the list itself does not open.
pub const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security";

mod snapshot;

pub use self::snapshot::snapshot;

/// Key codes that press the primary button: Return and the keypad's Enter.
const RETURN_KEYS: [u16; 2] = [36, 76];

struct Onboarding {
    me: Weak<Onboarding>,
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    root: Retained<Canvas>,
    pages: RefCell<Vec<Retained<Canvas>>>,
    dispatch: Dispatch,
    state: Rc<State>,
    actions: Actions,
    asked: Cell<bool>,
    closed: Cell<bool>,
    ticker: RefCell<Option<Ticker>>,
    watch: RefCell<Option<CloseWatch>>,
}

thread_local! {
    /// The open window; only ever filled on the main thread.
    static OPEN: RefCell<Option<Rc<Onboarding>>> = const { RefCell::new(None) };
}

/// Opens the window, or brings the open one to the front.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn show(content: Content, actions: Actions) -> Result<(), Error> {
    let mtm = MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    if let Some(open) = OPEN.with(|open| open.borrow().clone()) {
        native::bring_forward(&open.window, mtm);
        return Ok(());
    }
    let this = Onboarding::new(mtm, content, actions, ax::is_trusted());
    let weak = Weak::clone(&this.me);
    *this.ticker.borrow_mut() = Some(Ticker::every(mtm, style::TICK, move || {
        if let Some(this) = weak.upgrade() {
            this.tick();
        }
    }));
    let weak = Weak::clone(&this.me);
    *this.watch.borrow_mut() = Some(CloseWatch::new(mtm, &this.window, move || {
        if let Some(this) = weak.upgrade() {
            this.on_close();
        }
    }));
    OPEN.with(|open| *open.borrow_mut() = Some(Rc::clone(&this)));
    this.window.makeFirstResponder(Some(&this.root));
    native::bring_forward(&this.window, mtm);
    // Before the app's run loop starts (the daemon, `micwm onboarding --here`) the app
    // cannot take the focus yet; ask again once the loop runs.
    let weak = Weak::clone(&this.me);
    native::soon(mtm, move || {
        if let Some(this) = weak.upgrade() {
            native::bring_forward(&this.window, mtm);
        }
    });
    Ok(())
}

impl Onboarding {
    fn new(mtm: MainThreadMarker, content: Content, actions: Actions, trusted: bool) -> Rc<Self> {
        let (window, background) = native::new_window(mtm, (style::WIDTH, style::HEIGHT));
        let root = Canvas::new(mtm, rect(0.0, 0.0, style::WIDTH, style::HEIGHT));
        background.addSubview(&root);
        root.on_draw(|p| {
            p.fill(rect(0.0, 0.0, p.width(), p.height()), 0.0, Role::Paper);
        });
        let state = Rc::new(State {
            config: Cell::new(content.config),
            autostart: Cell::new(content.autostart),
            telemetry: Cell::new(content.telemetry),
            content,
            step: Cell::new(Step::Tiling),
            trusted: Cell::new(trusted),
            tick: Cell::new(0),
            since: Cell::new(0),
            config_error: RefCell::new(None),
            autostart_error: RefCell::new(None),
            telemetry_error: RefCell::new(None),
            copied: Cell::new(None),
        });
        Rc::new_cyclic(|me: &Weak<Self>| {
            let weak = Weak::clone(me);
            let dispatch: Dispatch = Rc::new(move |event| {
                if let Some(this) = weak.upgrade() {
                    this.handle(event);
                }
            });
            let pages = Step::ALL
                .iter()
                .map(|step| {
                    let page = pages::build(mtm, *step, &state, &dispatch);
                    page.setHidden(*step != Step::Tiling);
                    root.addSubview(&page);
                    page
                })
                .collect();
            root.addSubview(&pages::footer_bar(mtm, &state, &dispatch));
            let send = Rc::clone(&dispatch);
            root.on_key(move |code| {
                let pressed = RETURN_KEYS.contains(&code);
                if pressed {
                    send(Event::Primary);
                }
                pressed
            });
            Self {
                me: Weak::clone(me),
                mtm,
                window,
                root,
                pages: RefCell::new(pages),
                dispatch,
                state,
                actions,
                asked: Cell::new(false),
                closed: Cell::new(false),
                ticker: RefCell::new(None),
                watch: RefCell::new(None),
            }
        })
    }

    fn handle(&self, event: Event) {
        match event {
            Event::Primary => self.primary(),
            Event::Later => {
                if let Some(next) = self.state.step.get().next() {
                    self.go(next);
                }
            }
            Event::OpenSettings => self.open_settings(),
            Event::ShowInFinder => {
                if let Checker::App(path) = &self.state.content.checker {
                    native::reveal(path);
                }
            }
            Event::ConfigButton => self.config_button(),
            Event::Copy => {
                native::copy(pages::RELOAD);
                self.state.copied.set(Some(style::COPIED_TICKS));
                native::redraw(&self.root);
            }
            Event::TurnOn => self.turn_on(),
            Event::Share(share) => self.share(share),
        }
    }

    fn primary(&self) {
        let step = self.state.step.get();
        if !footer(step, self.state.trusted.get()).enabled {
            return;
        }
        match step.next() {
            Some(next) => self.go(next),
            None => self.window.close(),
        }
    }

    fn go(&self, to: Step) {
        let from = self.state.step.get();
        if from == to {
            return;
        }
        self.state.step.set(to);
        self.state.since.set(self.state.tick.get());
        if to == Step::Permission {
            self.poll();
        }
        let pages = self.pages.borrow();
        if let (Some(old), Some(new)) = (pages.get(from.index()), pages.get(to.index())) {
            let weak = Weak::clone(&self.me);
            native::cross_fade(old, new, style::FADE, move || {
                if let Some(this) = weak.upgrade() {
                    this.settle();
                }
            });
        }
        native::redraw(&self.root);
    }

    /// Shows only the visible step's page, fully opaque.
    fn settle(&self) {
        let current = self.state.step.get().index();
        for (i, page) in self.pages.borrow().iter().enumerate() {
            page.setHidden(i != current);
            if i == current {
                page.setAlphaValue(1.0);
            }
        }
    }

    fn tick(&self) {
        let tick = self.state.tick.get() + 1;
        self.state.tick.set(tick);
        let copied = self.state.copied.get();
        self.state.copied.set(count_down(copied));
        if copied.is_some() && self.state.copied.get().is_none() {
            native::redraw(&self.root);
        }
        let step = self.state.step.get();
        if step == Step::Permission && tick.is_multiple_of(style::POLL_EVERY_TICKS) {
            self.poll();
        }
        if animates(step, self.state.trusted.get())
            && let Some(page) = self.pages.borrow().get(step.index())
        {
            page.setNeedsDisplay(true);
        }
    }

    fn poll(&self) {
        let trusted = ax::is_trusted();
        if trusted != self.state.trusted.get() {
            self.state.trusted.set(trusted);
            native::redraw(&self.root);
        }
    }

    fn open_settings(&self) {
        if !self.asked.replace(true) && ax::request_trust() {
            self.poll();
        }
        if !native::open_url(PRIVACY_ACCESSIBILITY) {
            let _opened = native::open_url(PRIVACY);
        }
    }

    fn config_button(&self) {
        match self.state.config.get() {
            ConfigFile::Present => native::reveal(&self.state.content.config_path),
            ConfigFile::Missing => {
                match (self.actions.create_config)() {
                    Ok(()) => {
                        self.state.config.set(ConfigFile::Present);
                        *self.state.config_error.borrow_mut() = None;
                    }
                    Err(error) => *self.state.config_error.borrow_mut() = Some(error),
                }
                self.rebuild_config_soon();
            }
        }
    }

    fn turn_on(&self) {
        match self.state.autostart.get() {
            Autostart::Installed => {}
            Autostart::Missing => {
                match (self.actions.install_service)() {
                    Ok(()) => {
                        self.state.autostart.set(Autostart::Installed);
                        *self.state.autostart_error.borrow_mut() = None;
                    }
                    Err(error) => *self.state.autostart_error.borrow_mut() = Some(error),
                }
                self.rebuild_config_soon();
            }
        }
    }

    /// Flips a telemetry choice. The checkbox shows the file: on a failed write it
    /// stays as it was, with the reason below it.
    fn share(&self, share: Share) {
        let wanted = share.flip(self.state.telemetry.get());
        match (self.actions.set_telemetry)(wanted) {
            Ok(()) => {
                self.state.telemetry.set(wanted);
                *self.state.telemetry_error.borrow_mut() = None;
            }
            Err(error) => *self.state.telemetry_error.borrow_mut() = Some((share, error)),
        }
        native::redraw(&self.root);
    }

    /// The button that was clicked is part of the page being replaced, so the page is
    /// replaced after the click has been handled.
    fn rebuild_config_soon(&self) {
        let weak = Weak::clone(&self.me);
        native::soon(self.mtm, move || {
            if let Some(this) = weak.upgrade() {
                this.rebuild(Step::Config);
            }
        });
    }

    fn rebuild(&self, step: Step) {
        let page = pages::build(self.mtm, step, &self.state, &self.dispatch);
        page.setHidden(self.state.step.get() != step);
        self.root.addSubview(&page);
        let mut pages = self.pages.borrow_mut();
        if let Some(slot) = pages.get_mut(step.index()) {
            slot.removeFromSuperview();
            *slot = page;
        }
    }

    fn on_close(&self) {
        if self.closed.replace(true) {
            return;
        }
        drop(self.ticker.borrow_mut().take());
        // Taken first, so `closed` may open a new window.
        let open = OPEN.with(|open| open.borrow_mut().take());
        (self.actions.closed)();
        // Dropped after the close notification has been handled: the window's observer
        // goes with it.
        native::soon(self.mtm, move || drop(open));
    }
}
