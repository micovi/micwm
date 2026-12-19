//! The settings window: the sidebar, the four pages, the error banner, and building
//! the pages again when a setting changed or the files were read again.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;

use crate::error::Error;
use crate::ffi::onboarding::{
    self as native, Align, Canvas, CloseWatch, KeyWatch, Painter, Role, text_size,
};
use crate::onboarding::pages::button::{Face, Look, button, button_width, card_button};
use crate::onboarding::pages::draw::{card, ellipsize};
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::settings::faces::Faces;
use crate::settings::state::{Refresh, State};
use crate::settings::{Actions, Content, Page, layout, pages, sidebar};

mod snapshot;

pub use self::snapshot::snapshot;

/// The label of the banner's button.
const RESET: &str = "Reset settings";
/// The width of the banner's outline.
const OUTLINE: f64 = 1.5;

struct Settings {
    me: Weak<Settings>,
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    root: Retained<Canvas>,
    /// Holds the pages, under the sidebar and the banner.
    stage: Retained<Canvas>,
    /// The pages, in the order of [`Page::ALL`].
    pages: RefCell<Vec<Retained<Canvas>>>,
    banner: Retained<Canvas>,
    state: Rc<State>,
    /// Whether the pages are about to be built again.
    stale: Cell<bool>,
    closed: Cell<bool>,
    watch: RefCell<Option<CloseWatch>>,
    /// Looks again at which apps run and reads the files again each time the user
    /// comes back to the window.
    back: RefCell<Option<KeyWatch>>,
}

thread_local! {
    /// The open window; only ever filled on the main thread.
    static OPEN: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

/// Opens the window on the General page, or brings the open one to the front and
/// shows `content` in it.
///
/// # Errors
///
/// [`Error::NotMainThread`] off the main thread.
pub fn show(content: Content, actions: Actions) -> Result<(), Error> {
    let mtm = MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    if let Some(open) = OPEN.with(|open| open.borrow().clone()) {
        // The caller has just read `content`: the open window shows it too.
        open.state.faces.refresh(mtm);
        open.state.load(content);
        native::bring_forward(&open.window, mtm);
        return Ok(());
    }
    let this = Settings::new(mtm, content, actions, Faces::live());
    let weak = Weak::clone(&this.me);
    *this.watch.borrow_mut() = Some(CloseWatch::new(mtm, &this.window, move || {
        if let Some(this) = weak.upgrade() {
            this.on_close();
        }
    }));
    let weak = Weak::clone(&this.me);
    *this.back.borrow_mut() = Some(KeyWatch::new(mtm, &this.window, move || {
        if let Some(this) = weak.upgrade() {
            this.state.faces.refresh(mtm);
            this.state.reload();
        }
    }));
    OPEN.with(|open| *open.borrow_mut() = Some(Rc::clone(&this)));
    // The root takes the keys, for the Workspaces page.
    this.window.makeFirstResponder(Some(&this.root));
    native::bring_forward(&this.window, mtm);
    // Before the app's run loop starts the app cannot take the focus yet; ask again
    // once the loop runs.
    let weak = Weak::clone(&this.me);
    native::soon(mtm, move || {
        if let Some(this) = weak.upgrade() {
            native::bring_forward(&this.window, mtm);
        }
    });
    Ok(())
}

impl Settings {
    /// A window that is not shown yet. `faces` knows the running apps: the system's,
    /// or a fixed list for the pictures.
    fn new(mtm: MainThreadMarker, content: Content, actions: Actions, faces: Faces) -> Rc<Self> {
        let (window, background) = native::new_window(mtm, (layout::WIDTH, layout::HEIGHT));
        let root = Canvas::new(mtm, pages::frame());
        background.addSubview(&root);
        root.on_draw(|p| {
            p.fill(rect(0.0, 0.0, p.width(), p.height()), 0.0, Role::Paper);
        });
        let state = State::new(content, actions, faces);
        state.faces.refresh(mtm);
        // Keys go to the board of the Workspaces page while it is shown; every other
        // key is left to the window, as without a handler.
        let keyed = Rc::clone(&state);
        root.on_key_press(move |press| {
            keyed.page() == Page::Workspaces && pages::workspaces::key(&keyed, press)
        });
        let stage = Canvas::new(mtm, pages::frame());
        root.addSubview(&stage);
        root.addSubview(&sidebar::build(mtm, &state));
        let banner = banner(mtm, &state);
        root.addSubview(&banner);
        let this = Rc::new_cyclic(|me: &Weak<Self>| Self {
            me: Weak::clone(me),
            mtm,
            window,
            root,
            stage,
            pages: RefCell::new(Vec::new()),
            banner,
            state,
            stale: Cell::new(false),
            closed: Cell::new(false),
            watch: RefCell::new(None),
            back: RefCell::new(None),
        });
        let weak = Weak::clone(&this.me);
        this.state.on_refresh(move |what| {
            let Some(this) = weak.upgrade() else {
                return;
            };
            match what {
                Refresh::Redraw => this.refresh(),
                Refresh::Rebuild => this.rebuild_soon(),
            }
        });
        this.rebuild();
        this
    }

    /// Shows the current page only, the banner while there is an error, and draws
    /// everything again.
    fn refresh(&self) {
        let current = self.state.page();
        for (page, canvas) in Page::ALL.iter().zip(self.pages.borrow().iter()) {
            canvas.setHidden(*page != current);
        }
        self.banner.setHidden(self.state.banner().is_none());
        native::redraw(&self.root);
    }

    /// Builds every page again from the state.
    fn rebuild(&self) {
        self.stale.set(false);
        let mut built = Vec::new();
        for page in Page::ALL {
            let canvas = pages::build(self.mtm, page, &self.state);
            self.stage.addSubview(&canvas);
            built.push(canvas);
        }
        for old in self.pages.replace(built) {
            old.removeFromSuperview();
        }
        self.refresh();
    }

    /// The control that was used is part of a page being replaced, so the pages are
    /// replaced after its event has been handled. The banner is right at once.
    fn rebuild_soon(&self) {
        self.refresh();
        if self.stale.replace(true) {
            return;
        }
        let weak = Weak::clone(&self.me);
        native::soon(self.mtm, move || {
            if let Some(this) = weak.upgrade() {
                this.rebuild();
            }
        });
    }

    fn on_close(&self) {
        if self.closed.replace(true) {
            return;
        }
        let open = OPEN.with(|open| open.borrow_mut().take());
        // Dropped after the close notification has been handled: the window's observer
        // goes with it.
        native::soon(self.mtm, move || drop(open));
    }
}

/// The error banner: a red-outlined card with the message and, when `settings.json`
/// cannot be read, the button that replaces it.
fn banner(mtm: MainThreadMarker, state: &Rc<State>) -> Retained<Canvas> {
    let frame = pages::banner_frame();
    let banner = Canvas::new(mtm, frame);
    let inside = rect(0.0, 0.0, frame.w, frame.h);
    let reset = card_button(inside, button_width(RESET, Look::Bordered));
    let drawn = Rc::clone(state);
    banner.on_draw(move |p| {
        let Some(shown) = drawn.banner() else {
            return;
        };
        let right = if shown.reset {
            reset.x - style::TEXT_GAP
        } else {
            inside.w - style::CARD_PAD
        };
        draw_banner(p, &shown.message, right);
    });
    let (offered, pressed) = (Rc::clone(state), Rc::clone(state));
    let face = move || Face {
        visible: offered.banner().is_some_and(|banner| banner.reset),
        ..Face::new(RESET)
    };
    banner.addSubview(&button(mtm, reset, Look::Bordered, face, move || {
        pressed.reset();
    }));
    banner
}

/// The banner's card and its message, cut to end before `right`.
fn draw_banner(p: &Painter, message: &str, right: f64) {
    let frame = rect(0.0, 0.0, p.width(), p.height());
    // The card lets through what is under it; the banner must not.
    p.fill(frame, style::CARD_RADIUS, Role::Paper);
    card(p, frame);
    p.stroke(frame, style::CARD_RADIUS, Role::Red, OUTLINE);
    let room = right - style::CARD_PAD;
    let fitted = ellipsize(message, room, |text| text_size(text, style::BODY).0);
    let height = text_size(&fitted, style::BODY).1;
    let at = (style::CARD_PAD, ((frame.h - height) / 2.0).round());
    p.text(&fitted, at, (style::BODY, Role::Red), Align::Left);
}
