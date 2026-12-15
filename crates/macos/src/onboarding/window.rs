//! The onboarding window: the steps, the footer, the timer that animates and checks the
//! permission, and what each button does.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSWindow};

use crate::error::Error;
use crate::ffi::ax;
use crate::ffi::onboarding::{self as native, Canvas, CloseWatch, Painter, Role, Ticker};
use crate::onboarding::pages::{self, Dispatch, Face, Look, rect};
use crate::onboarding::style;
use crate::onboarding::{Actions, Checker, ConfigFile, Content};

/// The Accessibility list in System Settings.
pub const PRIVACY_ACCESSIBILITY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
/// Privacy & Security in System Settings, when the list itself does not open.
pub const PRIVACY: &str = "x-apple.systempreferences:com.apple.preference.security";

/// Key codes that press the primary button: Return and the keypad's Enter.
const RETURN_KEYS: [u16; 2] = [36, 76];

/// One screen of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// What micwm does.
    Tiling,
    /// Workspaces and the menu bar.
    Workspaces,
    /// The Accessibility permission.
    Permission,
    /// The key bindings.
    Keys,
    /// The config file and autostart.
    Config,
}

impl Step {
    /// The steps in order.
    pub const ALL: [Self; 5] = [
        Self::Tiling,
        Self::Workspaces,
        Self::Permission,
        Self::Keys,
        Self::Config,
    ];

    /// The position, from 0.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Tiling => 0,
            Self::Workspaces => 1,
            Self::Permission => 2,
            Self::Keys => 3,
            Self::Config => 4,
        }
    }

    /// The step after this one; `None` for the last.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Tiling => Some(Self::Workspaces),
            Self::Workspaces => Some(Self::Permission),
            Self::Permission => Some(Self::Keys),
            Self::Keys => Some(Self::Config),
            Self::Config => None,
        }
    }
}

/// What the footer shows for a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footer {
    /// Whether "Later" is there.
    pub later: bool,
    /// The primary button's label.
    pub primary: &'static str,
    /// Whether the primary button works.
    pub enabled: bool,
    /// Whether it is green.
    pub accent: bool,
}

/// The footer of a step, given whether the permission is there.
#[must_use]
pub const fn footer(step: Step, trusted: bool) -> Footer {
    match step {
        Step::Permission => Footer {
            later: true,
            primary: "Continue",
            enabled: trusted,
            accent: trusted,
        },
        Step::Config => Footer {
            later: false,
            primary: "Done",
            enabled: true,
            accent: false,
        },
        Step::Tiling | Step::Workspaces | Step::Keys => Footer {
            later: false,
            primary: "Continue",
            enabled: true,
            accent: false,
        },
    }
}

/// Which "Copy" button was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// `micwm reload`.
    Reload,
    /// The install command.
    Install,
}

/// What the user did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The primary button, or Return.
    Primary,
    /// "Later".
    Later,
    /// "Open System Settings".
    OpenSettings,
    /// "Show in Finder".
    ShowInFinder,
    /// "Reveal" or "Create from defaults".
    ConfigButton,
    /// A "Copy" button.
    Copy(Copied),
}

/// One tick of the "Copied" countdown: `None` once it runs out.
#[must_use]
pub fn count_down(copied: Option<(Copied, u32)>) -> Option<(Copied, u32)> {
    let (which, left) = copied?;
    (left > 1).then(|| (which, left - 1))
}

/// What the pages draw from; changed by the window.
pub struct State {
    /// What the window shows.
    pub content: Content,
    /// The visible step.
    pub step: Cell<Step>,
    /// Whether the permission is there.
    pub trusted: Cell<bool>,
    /// Timer ticks so far.
    pub tick: Cell<u64>,
    /// The tick the visible step appeared at.
    pub since: Cell<u64>,
    /// Whether the config file exists, updated after "Create from defaults".
    pub config: Cell<ConfigFile>,
    /// Why "Create from defaults" failed.
    pub config_error: RefCell<Option<String>>,
    /// The "Copy" button showing "Copied", and for how many more ticks.
    pub copied: Cell<Option<(Copied, u32)>>,
}

impl State {
    /// Seconds since the visible step appeared.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        let ticks = self.tick.get().saturating_sub(self.since.get());
        #[expect(clippy::cast_precision_loss, reason = "ticks stay far below 2^52")]
        let ticks = ticks as f64;
        ticks * style::TICK
    }

    /// Whether a "Copy" button shows "Copied".
    #[must_use]
    pub fn copied(&self, which: Copied) -> bool {
        self.copied.get().is_some_and(|(shown, _)| shown == which)
    }
}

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
    *this.ticker.borrow_mut() = Some(Ticker::every(style::TICK, move || {
        if let Some(this) = weak.upgrade() {
            this.tick();
        }
    }));
    let weak = Weak::clone(&this.me);
    *this.watch.borrow_mut() = Some(CloseWatch::new(&this.window, move || {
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
    native::soon(move || {
        if let Some(this) = weak.upgrade() {
            native::bring_forward(&this.window, mtm);
        }
    });
    Ok(())
}

/// The pictures [`snapshot`] takes: each step, and step 3 also with the permission.
const SHOTS: [(Step, bool); 6] = [
    (Step::Tiling, false),
    (Step::Workspaces, false),
    (Step::Permission, false),
    (Step::Permission, true),
    (Step::Keys, false),
    (Step::Config, false),
];

/// Renders every step in light and dark to `dir/step<N>[-granted]-<light|dark>.png`,
/// without showing the window or asking for the permission.
///
/// # Errors
///
/// When not on the main thread, a step cannot be rendered, or a file cannot be written.
pub fn snapshot(content: Content, dir: &Path) -> std::io::Result<()> {
    let mtm = MainThreadMarker::new()
        .ok_or_else(|| std::io::Error::other(Error::NotMainThread.to_string()))?;
    let _app = NSApplication::sharedApplication(mtm);
    let actions = Actions {
        create_config: Box::new(|| Ok(())),
        closed: Box::new(|| {}),
    };
    let this = Onboarding::new(mtm, content, actions, false);
    for (dark, mode) in [(false, "light"), (true, "dark")] {
        native::set_appearance(&this.window, dark);
        for (step, granted) in SHOTS {
            this.state.trusted.set(granted);
            this.state.step.set(step);
            this.settle();
            native::redraw(&this.root);
            let png = native::window_png(&this.window)
                .ok_or_else(|| std::io::Error::other("the window could not be rendered"))?;
            let suffix = if granted { "-granted" } else { "" };
            let name = format!("step{}{suffix}-{mode}.png", step.index() + 1);
            std::fs::write(dir.join(name), png)?;
        }
    }
    Ok(())
}

impl Onboarding {
    fn new(mtm: MainThreadMarker, content: Content, actions: Actions, trusted: bool) -> Rc<Self> {
        let (window, background) = native::new_window(mtm, (style::WIDTH, style::HEIGHT));
        let root = Canvas::new(mtm, rect(0.0, 0.0, style::WIDTH, style::HEIGHT));
        background.addSubview(&root);
        let state = Rc::new(State {
            config: Cell::new(content.config),
            content,
            step: Cell::new(Step::Tiling),
            trusted: Cell::new(trusted),
            tick: Cell::new(0),
            since: Cell::new(0),
            config_error: RefCell::new(None),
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
            root.addSubview(&footer_view(mtm, &state, &dispatch));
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
            Event::Copy(which) => {
                native::copy(match which {
                    Copied::Reload => pages::RELOAD,
                    Copied::Install => pages::INSTALL,
                });
                self.state.copied.set(Some((which, style::COPIED_TICKS)));
                native::redraw(&self.root);
            }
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
        let animated = match step {
            Step::Tiling | Step::Workspaces => true,
            Step::Permission => {
                if tick.is_multiple_of(style::POLL_EVERY_TICKS) {
                    self.poll();
                }
                !self.state.trusted.get()
            }
            Step::Keys | Step::Config => false,
        };
        if animated && let Some(page) = self.pages.borrow().get(step.index()) {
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
                // The button that was clicked is part of the page being replaced, so
                // the page is replaced after the click has been handled.
                let weak = Weak::clone(&self.me);
                native::soon(move || {
                    if let Some(this) = weak.upgrade() {
                        this.rebuild(Step::Config);
                    }
                });
            }
        }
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
        (self.actions.closed)();
        // Dropped after the close notification has been handled: the window's observer
        // goes with it.
        let open = OPEN.with(|open| open.borrow_mut().take());
        native::soon(move || drop(open));
    }
}

fn footer_view(mtm: MainThreadMarker, state: &Rc<State>, dispatch: &Dispatch) -> Retained<Canvas> {
    let top = style::HEIGHT - style::FOOTER_HEIGHT;
    let view = Canvas::new(mtm, rect(0.0, top, style::WIDTH, style::FOOTER_HEIGHT));
    let drawn = Rc::clone(state);
    view.on_draw(move |p| dots(p, drawn.step.get()));
    let (width, height) = style::BUTTON;
    let width = ["Continue", "Done"]
        .iter()
        .map(|label| pages::button_width(label, Look::Filled) + 8.0)
        .fold(width, f64::max);
    let button_top = style::FOOTER_HEIGHT - style::FOOTER_INSET - height;
    let x = style::WIDTH - style::FOOTER_INSET - width;
    let face_state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    view.addSubview(&pages::button(
        mtm,
        rect(x, button_top, width, height),
        Look::Filled,
        move || {
            let footer = footer(face_state.step.get(), face_state.trusted.get());
            Face {
                enabled: footer.enabled,
                accent: footer.accent,
                ..Face::new(footer.primary)
            }
        },
        move || send(Event::Primary),
    ));
    let later = pages::button_width("Later", Look::Plain);
    let face_state = Rc::clone(state);
    let send = Rc::clone(dispatch);
    view.addSubview(&pages::button(
        mtm,
        rect(x - later - 4.0, button_top, later, height),
        Look::Plain,
        move || Face {
            visible: footer(face_state.step.get(), face_state.trusted.get()).later,
            ..Face::new("Later")
        },
        move || send(Event::Later),
    ));
    view
}

fn dots(p: &Painter, step: Step) {
    let center = p.height() - style::FOOTER_INSET - style::BUTTON.1 / 2.0;
    let mut x = style::INSET;
    for each in Step::ALL {
        let active = each == step;
        let width = if active {
            style::DOT_ACTIVE
        } else {
            style::DOT
        };
        let role = if active { Role::Label } else { Role::Tertiary };
        let dot = rect(x, center - style::DOT / 2.0, width, style::DOT);
        p.fill(dot, style::DOT / 2.0, role);
        x += width + style::DOT_GAP;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_in_order_and_end_at_the_config() {
        let mut step = Step::Tiling;
        let mut seen = vec![step];
        while let Some(next) = step.next() {
            step = next;
            seen.push(step);
        }
        assert_eq!(seen, Step::ALL);
        for (i, step) in Step::ALL.iter().enumerate() {
            assert_eq!(step.index(), i);
        }
    }

    #[test]
    fn the_permission_step_waits_for_the_permission() {
        let waiting = footer(Step::Permission, false);
        assert!(waiting.later);
        assert!(!waiting.enabled);
        assert!(!waiting.accent);
        let granted = footer(Step::Permission, true);
        assert!(granted.later);
        assert!(granted.enabled);
        assert!(granted.accent);
    }

    #[test]
    fn only_the_permission_step_has_later_and_the_last_says_done() {
        for step in Step::ALL {
            for trusted in [false, true] {
                let footer = footer(step, trusted);
                assert_eq!(footer.later, step == Step::Permission);
                let done = step == Step::Config;
                assert_eq!(footer.primary, if done { "Done" } else { "Continue" });
                if step != Step::Permission {
                    assert!(footer.enabled);
                }
            }
        }
    }

    #[test]
    fn copied_counts_down_to_nothing() {
        assert_eq!(count_down(None), None);
        assert_eq!(
            count_down(Some((Copied::Reload, 3))),
            Some((Copied::Reload, 2))
        );
        assert_eq!(count_down(Some((Copied::Install, 1))), None);
    }
}
