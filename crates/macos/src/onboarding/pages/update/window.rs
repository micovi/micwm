use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSWindow};

use super::super::rect;
use super::{Action, Button, Content, artwork, layout};
use crate::error::Error;
use crate::ffi::onboarding::{self as native, Canvas, CloseWatch, Ticker};
use crate::onboarding::style;

struct Panel {
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    root: Retained<Canvas>,
    banner: Retained<Canvas>,
    notes: RefCell<Option<Retained<Canvas>>>,
    footer: RefCell<Option<Retained<Canvas>>>,
    content: RefCell<Content>,
    elapsed: Cell<f64>,
    copied: Cell<Option<Instant>>,
    watch: RefCell<Option<CloseWatch>>,
    timer: RefCell<Option<Ticker>>,
    dispatch: Box<dyn Fn(Action)>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Panel>>> = const { RefCell::new(None) };
}

/// Open one window from the menu. A second request brings it to the front.
///
/// # Errors
///
/// Returns an error when used outside the `AppKit` thread.
pub fn show(content: Content, dispatch: impl Fn(Action) + 'static) -> Result<(), Error> {
    let mtm = MainThreadMarker::new().ok_or(Error::NotMainThread)?;
    let open = OPEN.with(|slot| slot.borrow().clone());
    let this = if let Some(window) = open {
        window.refresh(content);
        window
    } else {
        let window = Panel::new(mtm, content, dispatch);
        window.observe();
        OPEN.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&window)));
        window
    };
    this.window.makeFirstResponder(Some(&this.root));
    native::bring_forward(&this.window, mtm);
    Ok(())
}

/// Only refresh an open window. Background events must never take focus.
pub fn refresh(content: Content) {
    if let Some(open) = OPEN.with(|slot| slot.borrow().clone()) {
        open.refresh(content);
    }
}

impl Panel {
    fn new(
        mtm: MainThreadMarker,
        content: Content,
        dispatch: impl Fn(Action) + 'static,
    ) -> Rc<Self> {
        let (window, background) = native::new_window(mtm, (style::WIDTH, style::HEIGHT));
        let root = Canvas::new(mtm, rect(0.0, 0.0, style::WIDTH, style::HEIGHT));
        let banner = Canvas::new(
            mtm,
            rect(0.0, 0.0, style::WIDTH, layout::banner_height(&content)),
        );
        background.addSubview(&root);
        root.addSubview(&banner);
        let this = Rc::new(Self {
            mtm,
            window,
            root,
            banner,
            content: RefCell::new(content),
            elapsed: Cell::new(0.0),
            copied: Cell::new(None),
            notes: RefCell::new(None),
            footer: RefCell::new(None),
            watch: RefCell::new(None),
            timer: RefCell::new(None),
            dispatch: Box::new(dispatch),
        });
        let weak = Rc::downgrade(&this);
        this.root.on_draw(move |p| {
            if let Some(window) = weak.upgrade() {
                layout::body(p, &window.content.borrow());
            }
        });
        let weak = Rc::downgrade(&this);
        this.banner.on_draw(move |p| {
            if let Some(window) = weak.upgrade() {
                artwork::banner(p, &window.content.borrow(), window.elapsed.get());
            }
        });
        let weak = Rc::downgrade(&this);
        this.root.on_key(move |key| {
            if key == 53
                && let Some(window) = weak.upgrade()
            {
                window.window.close();
                return true;
            }
            false
        });
        this.rebuild_notes();
        this.rebuild_footer();
        this
    }

    fn observe(self: &Rc<Self>) {
        let mtm = self.mtm;
        let watch = CloseWatch::new(mtm, &self.window, move || {
            let open = OPEN.with(|slot| slot.borrow_mut().take());
            // Keep the notification observer alive until this callback returns.
            native::soon(mtm, move || drop(open));
        });
        *self.watch.borrow_mut() = Some(watch);
        let weak = Rc::downgrade(self);
        let started = Instant::now();
        *self.timer.borrow_mut() = Some(Ticker::every(mtm, style::TICK, move || {
            if let Some(window) = weak.upgrade() {
                window.tick(started.elapsed().as_secs_f64());
            }
        }));
    }

    fn tick(self: &Rc<Self>, seconds: f64) {
        let last = self.elapsed.replace(seconds);
        let content = self.content.borrow();
        if content.progress().is_some()
            && let Some(footer) = self.footer.borrow().as_ref()
        {
            footer.setNeedsDisplay(true);
        }
        let offset = |time| (super::super::draw::loop_phase(time) * 5.0).round();
        if (offset(seconds) - offset(last)).abs() > 0.5
            && let Content::Checking | Content::Available(_) | Content::Installing(..) = &*content
        {
            self.banner.setNeedsDisplay(true);
        }
        if self
            .copied
            .get()
            .is_some_and(|start| start.elapsed().as_millis() >= 1500)
        {
            self.copied.set(None);
            self.rebuild_footer();
        }
    }

    fn refresh(self: &Rc<Self>, content: Content) {
        if *self.content.borrow() == content {
            return;
        }
        let old = self.content.replace(content);
        self.copied.set(None);
        let new = self.content.borrow();
        let height = layout::banner_height(&new);
        self.banner.place(rect(0.0, 0.0, style::WIDTH, height));
        // Preserve the reader's scroll position when the download starts.
        if old.offer().is_none() || old.offer() != new.offer() {
            self.rebuild_notes();
        }
        self.rebuild_footer();
        native::redraw(&self.root);
    }

    fn rebuild_notes(&self) {
        if let Some(old) = self.notes.borrow_mut().take() {
            old.removeFromSuperview();
        }
        if let Some(view) = layout::notes(self.mtm, &self.content.borrow()) {
            self.root.addSubview(&view);
            *self.notes.borrow_mut() = Some(view);
        }
    }

    fn rebuild_footer(self: &Rc<Self>) {
        if let Some(old) = self.footer.borrow_mut().take() {
            old.removeFromSuperview();
        }
        let weak = Rc::downgrade(self);
        let send: layout::Handler = Rc::new(move |action| {
            if let Some(window) = weak.upgrade() {
                window.act(action);
            }
        });
        let content = self.content.borrow();
        let view = layout::footer(self.mtm, &content, &send, self.copied.get().is_some());
        if let Some(text) = content.progress() {
            let text = text.to_owned();
            let weak = Rc::downgrade(self);
            view.on_draw(move |p| {
                if let Some(window) = weak.upgrade() {
                    layout::progress(p, &text, window.elapsed.get());
                }
            });
        }
        self.root.addSubview(&view);
        *self.footer.borrow_mut() = Some(view);
    }

    fn act(self: &Rc<Self>, action: Button) {
        match action {
            Button::Close => self.window.close(),
            Button::Copy(command) => {
                native::copy(&command);
                self.copied.set(Some(Instant::now()));
                self.rebuild_footer();
            }
            Button::Request(request) => (self.dispatch)(request),
        }
    }
}

/// Render a fixture with no daemon, requests, permission checks or visible window.
///
/// # Errors
///
/// Reports `AppKit` and file errors.
#[doc(hidden)]
pub fn snapshot(content: Content, dir: &Path, name: &str) -> std::io::Result<()> {
    let mtm = MainThreadMarker::new().ok_or_else(|| std::io::Error::other(Error::NotMainThread))?;
    let _app = NSApplication::sharedApplication(mtm);
    let this = Panel::new(mtm, Content::Checking, |_| {});
    if let Content::Installing(Some(offer), _) = &content {
        this.refresh(Content::Available(offer.clone()));
    }
    this.refresh(content);
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        native::set_appearance(&this.window, dark);
        native::redraw(&this.root);
        let png = native::window_png(&this.window)
            .ok_or_else(|| std::io::Error::other("could not render update window"))?;
        std::fs::write(dir.join(format!("{name}-{theme}.png")), png)?;
    }
    Ok(())
}
