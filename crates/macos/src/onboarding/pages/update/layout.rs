use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;

use super::super::button::{Face, Look, button, button_width};
use super::super::draw::{card, heading, spinner};
use super::super::rect;
use super::{Action, Button, Content, Method};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, scroll_view, wrapped_height};
use crate::onboarding::style;

const LEFT: f64 = style::INSET + style::CARD_PAD;
const NOTES_TOP: f64 = 241.0;
const FOOTER: f64 = style::HEIGHT - style::FOOTER_HEIGHT;
const CONTROL_TOP: f64 = style::FOOTER_HEIGHT - style::FOOTER_INSET - style::BUTTON.1;
pub(super) type Handler = Rc<dyn Fn(Button)>;

pub(super) fn banner_height(content: &Content) -> f64 {
    match content {
        Content::Checking | Content::Current(_) | Content::Installing(None, _) => {
            style::TILING_SCENE
        }
        Content::Failed(_)
        | Content::InstallFailed(_)
        | Content::Available(_)
        | Content::Installing(Some(_), _) => style::CONFIG_SCENE,
    }
}

pub(super) fn body(p: &Painter, content: &Content) {
    p.fill(
        rect(0.0, 0.0, style::WIDTH, style::HEIGHT),
        0.0,
        Role::Paper,
    );
    let (title, body) = content.heading();
    let top = if banner_height(content) > style::CONFIG_SCENE {
        style::TILING_TITLE_TOP
    } else {
        style::CONFIG_TITLE_TOP
    };
    heading(p, top, &title, Some((&body, style::BODY_WIDTH)));
}

fn section(content: &Content) -> Option<(&'static str, &[String])> {
    if let Content::Failed(why) | Content::InstallFailed(why) = content {
        return Some(("Details", std::slice::from_ref(why)));
    }
    let offer = content.offer()?;
    Some(("What’s new", &offer.notes))
}

pub(super) fn notes(mtm: MainThreadMarker, content: &Content) -> Option<Retained<Canvas>> {
    let (title, lines) = section(content)?;
    let command = content.offer().and_then(|offer| {
        if let Method::Homebrew(command) = &offer.method {
            Some(command.clone())
        } else {
            None
        }
    });
    let height = FOOTER - NOTES_TOP - 6.0;
    let group = Canvas::new(mtm, rect(0.0, NOTES_TOP, style::WIDTH, height));
    let bottom = if command.is_some() {
        height - 31.0
    } else {
        height
    };
    let frame = rect(style::INSET, 0.0, style::BODY_WIDTH, bottom);
    let text_area = rect(LEFT, 36.0, frame.w - 2.0 * style::CARD_PAD, bottom - 46.0);
    let error = content.offer().is_none();
    let document = list(mtm, lines, text_area.w - 15.0, error);
    let scroll = document.frame().size.height > text_area.h;
    group.on_draw(move |p| {
        card(p, frame);
        p.text(
            title,
            (LEFT, 11.0),
            (style::STRONG, Role::Label),
            Align::Left,
        );
        if scroll {
            let at = (frame.x + frame.w - 54.0, 12.0);
            p.text(
                "Scroll ↓",
                at,
                (style::CAPTION, Role::Secondary),
                Align::Left,
            );
        }
        if let Some(command) = &command {
            let at = (style::WIDTH / 2.0, bottom + 10.0);
            p.text(command, at, (style::MONO, Role::Label), Align::Center);
        }
    });
    if scroll {
        group.addSubview(&scroll_view(mtm, text_area, &document));
    } else {
        document.place(text_area);
        group.addSubview(&document);
    }
    Some(group)
}

fn list(mtm: MainThreadMarker, lines: &[String], width: f64, error: bool) -> Retained<Canvas> {
    let mut rows = Vec::new();
    let mut top = 0.0;
    let indent = if error { 0.0 } else { 15.0 };
    for line in lines {
        let height = wrapped_height(line, width - indent, style::BODY) + 2.0;
        rows.push((line.clone(), rect(indent, top, width - indent, height)));
        top += height + 9.0;
    }
    let table = Canvas::new(mtm, rect(0.0, 0.0, width, (top - 9.0).max(22.0)));
    table.on_draw(move |p| {
        if rows.is_empty() {
            p.text(
                "See the full release on GitHub for details.",
                (0.0, 0.0),
                (style::BODY, Role::Secondary),
                Align::Left,
            );
        }
        for (text, frame) in &rows {
            if !error {
                p.fill(rect(1.0, frame.y + 7.0, 5.0, 5.0), 0.0, Role::Accent);
            }
            p.paragraph(text, *frame, (style::BODY, Role::Label), Align::Left);
        }
    });
    table
}

pub(super) fn footer(
    mtm: MainThreadMarker,
    content: &Content,
    handler: &Handler,
    copied: bool,
) -> Retained<Canvas> {
    let view = Canvas::new(mtm, rect(0.0, FOOTER, style::WIDTH, style::FOOTER_HEIGHT));
    let Some((label, action)) = content.primary() else {
        return view;
    };
    let primary = if copied { "Copied" } else { label };
    let width = button_width(label, Look::Filled).max(style::BUTTON.0);
    let x = style::WIDTH - style::FOOTER_INSET - width;
    let send = Rc::clone(handler);
    let close = action == Button::Close;
    view.addSubview(&button(
        mtm,
        rect(x, CONTROL_TOP, width, style::BUTTON.1),
        Look::Filled,
        move || Face::new(primary),
        move || send(action.clone()),
    ));
    if !close {
        let send = Rc::clone(handler);
        let later = if let Content::Failed(_) | Content::InstallFailed(_) = content {
            "Close"
        } else {
            "Later"
        };
        let w = button_width(later, Look::Plain);
        let frame = rect(x - w - style::LATER_GAP, CONTROL_TOP, w, style::BUTTON.1);
        view.addSubview(&button(
            mtm,
            frame,
            Look::Plain,
            move || Face::new(later),
            move || send(Button::Close),
        ));
    }
    if let Content::Available(offer) = content
        && offer.method != Method::Manual
    {
        let send = Rc::clone(handler);
        let version = offer.latest.clone();
        let label = "View on GitHub ↗";
        let w = button_width(label, Look::Link);
        let frame = rect(
            style::INSET - style::BUTTON_PAD / 2.0,
            CONTROL_TOP,
            w,
            style::BUTTON.1,
        );
        view.addSubview(&button(
            mtm,
            frame,
            Look::Link,
            move || Face::new(label),
            move || send(Button::Request(Action::Notes(version.clone()))),
        ));
    }
    view
}

pub(super) fn progress(p: &Painter, text: &str, seconds: f64) {
    let y = CONTROL_TOP + style::BUTTON.1 / 2.0;
    spinner(p, (style::INSET + 11.0, y), seconds);
    p.text(
        text,
        (LEFT + 20.0, y - 9.0),
        (style::STRONG, Role::Label),
        Align::Left,
    );
    let width = 300.0;
    let bar = rect(style::WIDTH - style::INSET - width, y - 3.0, width, 6.0);
    p.fill(bar, 3.0, Role::Separator);
    let phase = (1.0 - (seconds * 3.5).cos()) / 2.0;
    let x = bar.x + (width - 72.0) * phase;
    p.fill(rect(x, bar.y, 72.0, bar.h), 3.0, Role::Accent);
}
