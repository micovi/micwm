//! A flipped view that draws with a closure and can act as a button.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSEvent,
    NSEventModifierFlags, NSScrollView, NSView,
};
use objc2_foundation::{NSArray, NSRect};

use super::{Painter, ns_rect};
use crate::onboarding::art::Box2;

type DrawFn = Rc<dyn Fn(&Painter)>;
type ClickFn = Rc<dyn Fn()>;
type KeyFn = Rc<dyn Fn(KeyPress) -> bool>;
type PointerFn = Rc<dyn Fn(Pointer)>;

/// The points one step of a mouse wheel scrolls; a trackpad reports points itself.
const WHEEL_STEP: f64 = 16.0;

/// A pointer event on a canvas, in the canvas's coordinates (top left origin).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    /// The mouse button went down at this point.
    Down((f64, f64)),
    /// The mouse moved to this point with the button down. The point can lie outside
    /// the canvas.
    Dragged((f64, f64)),
    /// The mouse button came up at this point. The point can lie outside the canvas.
    Up((f64, f64)),
    /// A scroll by this many points down.
    Scrolled(f64),
}

/// A key going down on a canvas that takes the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPress {
    /// The key's code, whatever the keyboard layout.
    pub code: u16,
    /// Whether Command, Control or Option is held, which makes the press a shortcut
    /// and not the key alone. Shift does not count.
    pub chord: bool,
}

/// The instance variables of [`Canvas`].
pub struct CanvasIvars {
    draw: RefCell<Option<DrawFn>>,
    click: RefCell<Option<ClickFn>>,
    key: RefCell<Option<KeyFn>>,
    pointer: RefCell<Option<PointerFn>>,
    pressed: Cell<bool>,
}

define_class!(
    /// A flipped view that draws with a closure. With a click handler it is a button;
    /// with a key handler it takes the keyboard; with a pointer handler it reports
    /// presses, drags, releases and scrolls.
    // SAFETY: `NSView` has no subclassing requirements beyond calling its designated
    // initializer, which `Canvas::new` does, and `Canvas` does not implement `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MicwmOnboardingCanvas"]
    #[ivars = CanvasIvars]
    pub struct Canvas;

    impl Canvas {
        // SAFETY: `-(BOOL)isFlipped`.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: `-(void)drawRect:(NSRect)rect`.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _rect: NSRect) {
            let draw = self.ivars().draw.borrow().clone();
            if let Some(draw) = draw {
                draw(&self.painter());
            }
        }

        // SAFETY: `-(BOOL)acceptsFirstMouse:(NSEvent *)event`.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // SAFETY: `-(BOOL)mouseDownCanMoveWindow`.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn can_move_window(&self) -> bool {
            self.ivars().click.borrow().is_none() && self.ivars().pointer.borrow().is_none()
        }

        // SAFETY: `-(void)mouseDown:(NSEvent *)event`.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if self.report(Pointer::Down(self.position(event))) {
                return;
            }
            if self.ivars().click.borrow().is_none() {
                // SAFETY: passing the event on to `NSView`'s own handler.
                unsafe { msg_send![super(self), mouseDown: event] }
            } else {
                self.ivars().pressed.set(true);
                self.setNeedsDisplay(true);
            }
        }

        // SAFETY: `-(void)mouseUp:(NSEvent *)event`.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if self.report(Pointer::Up(self.position(event))) {
                return;
            }
            let click = self.ivars().click.borrow().clone();
            let Some(click) = click else {
                // SAFETY: as in `mouseDown:`.
                unsafe { msg_send![super(self), mouseUp: event] }
                return;
            };
            self.ivars().pressed.set(false);
            self.setNeedsDisplay(true);
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let size = self.bounds().size;
            if at.x >= 0.0 && at.y >= 0.0 && at.x <= size.width && at.y <= size.height {
                click();
            }
        }

        // SAFETY: `-(void)mouseDragged:(NSEvent *)event`.
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if self.report(Pointer::Dragged(self.position(event))) {
                return;
            }
            // SAFETY: as in `mouseDown:`.
            unsafe { msg_send![super(self), mouseDragged: event] }
        }

        // SAFETY: `-(void)scrollWheel:(NSEvent *)event`.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let step = if event.hasPreciseScrollingDeltas() {
                1.0
            } else {
                WHEEL_STEP
            };
            // A positive delta moves the content down, which scrolls up.
            if self.report(Pointer::Scrolled(-event.scrollingDeltaY() * step)) {
                return;
            }
            // SAFETY: as in `mouseDown:`.
            unsafe { msg_send![super(self), scrollWheel: event] }
        }

        // SAFETY: `-(BOOL)acceptsFirstResponder`.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.ivars().key.borrow().is_some()
        }

        // SAFETY: `-(void)keyDown:(NSEvent *)event`.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let key = self.ivars().key.borrow().clone();
            let chords = NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option;
            let press = KeyPress {
                code: event.keyCode(),
                chord: event.modifierFlags().intersects(chords),
            };
            if key.is_some_and(|key| key(press)) {
                return;
            }
            // SAFETY: as in `mouseDown:`.
            unsafe { msg_send![super(self), keyDown: event] }
        }
    }
);

impl Canvas {
    /// A canvas at `frame` in its future superview, drawing nothing yet.
    #[must_use]
    pub fn new(mtm: MainThreadMarker, frame: Box2) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CanvasIvars {
            draw: RefCell::new(None),
            click: RefCell::new(None),
            key: RefCell::new(None),
            pointer: RefCell::new(None),
            pressed: Cell::new(false),
        });
        // SAFETY: `initWithFrame:` is `NSView`'s designated initializer and the ivars
        // are set.
        unsafe { msg_send![super(this), initWithFrame: ns_rect(frame)] }
    }

    fn painter(&self) -> Painter {
        let size = self.bounds().size;
        // SAFETY: the names are immutable AppKit constants.
        let names = unsafe { [NSAppearanceNameAqua, NSAppearanceNameDarkAqua] };
        let names = NSArray::from_slice(&names);
        let dark = self
            .effectiveAppearance()
            .bestMatchFromAppearancesWithNames(&names)
            // SAFETY: as above.
            .is_some_and(|name| &*name == unsafe { NSAppearanceNameDarkAqua });
        Painter::new((size.width, size.height), dark, self.ivars().pressed.get())
    }

    /// Sets what the canvas draws.
    pub fn on_draw(&self, draw: impl Fn(&Painter) + 'static) {
        *self.ivars().draw.borrow_mut() = Some(Rc::new(draw));
        self.setNeedsDisplay(true);
    }

    /// Makes the canvas a button: a click that ends inside it calls `click`.
    pub fn on_click(&self, click: impl Fn() + 'static) {
        *self.ivars().click.borrow_mut() = Some(Rc::new(click));
    }

    /// Makes the canvas report pointer events. A canvas with a pointer handler does
    /// not move the window when dragged, and takes precedence over `on_click`.
    pub fn on_pointer(&self, pointer: impl Fn(Pointer) + 'static) {
        *self.ivars().pointer.borrow_mut() = Some(Rc::new(pointer));
    }

    /// Where a mouse event happened, in the canvas's coordinates.
    fn position(&self, event: &NSEvent) -> (f64, f64) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        (at.x, at.y)
    }

    /// Passes `event` to the pointer handler; `false` when there is none.
    fn report(&self, event: Pointer) -> bool {
        let pointer = self.ivars().pointer.borrow().clone();
        let Some(pointer) = pointer else {
            return false;
        };
        pointer(event);
        true
    }

    /// Lets the canvas take the keyboard; `key` gets each key code, whatever
    /// modifiers are held, and says whether it handled it.
    pub fn on_key(&self, key: impl Fn(u16) -> bool + 'static) {
        self.on_key_press(move |press| key(press.code));
    }

    /// Like [`Canvas::on_key`], for a handler that also wants to know whether the
    /// press is a shortcut.
    pub fn on_key_press(&self, key: impl Fn(KeyPress) -> bool + 'static) {
        *self.ivars().key.borrow_mut() = Some(Rc::new(key));
    }

    /// Moves the canvas within its superview.
    pub fn place(&self, frame: Box2) {
        self.setFrame(ns_rect(frame));
    }
}

/// Marks a view and everything in it for drawing.
pub fn redraw(view: &NSView) {
    view.setNeedsDisplay(true);
    for child in view.subviews().to_vec() {
        redraw(&child);
    }
}

/// A scroll view at `frame` that scrolls `document` vertically, without a background.
#[must_use]
pub fn scroll_view(mtm: MainThreadMarker, frame: Box2, document: &NSView) -> Retained<NSView> {
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ns_rect(frame));
    scroll.setDrawsBackground(false);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDocumentView(Some(document));
    Retained::into_super(scroll)
}
