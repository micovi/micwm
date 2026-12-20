//! Step 4: the key bindings as rows of keycaps.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;

use super::draw::{card, line_height, scene, scene_text};
use super::{count, page_frame, rect};
use crate::ffi::onboarding::{Align, Canvas, Painter, Role, Scene, scroll_view, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::content::{KeyPart, KeyRow};
use crate::onboarding::style;

/// Where the keys start in every row: right-aligned to the widest row, but never over
/// the labels.
#[must_use]
pub fn keys_column(table_width: f64, label_max: f64, parts_max: f64) -> f64 {
    let after_labels = style::ROW_PAD + label_max + style::LABEL_GAP;
    let right_aligned = table_width - style::ROW_PAD - parts_max;
    after_labels.max(right_aligned)
}

/// The width of a row's parts, laid out with `gap` between them.
#[must_use]
pub fn parts_width(parts: &[KeyPart], measure: impl Fn(&KeyPart) -> f64, gap: f64) -> f64 {
    let widths: f64 = parts.iter().map(measure).sum();
    widths + gap * count(parts.len().saturating_sub(1))
}

/// The height of the visible list that shows at most `max_rows` rows: every row when
/// they fit, otherwise half a row less than fits, so the cut row shows that the list
/// scrolls.
#[must_use]
pub fn list_height(rows: usize, max_rows: usize) -> f64 {
    if rows > max_rows {
        (count(max_rows) - 0.5) * style::ROW_HEIGHT
    } else {
        count(rows.max(1)) * style::ROW_HEIGHT
    }
}

pub(crate) fn part_width(part: &KeyPart) -> f64 {
    const CAP_PAD: f64 = 12.0;
    match part {
        KeyPart::Cap(text) => (text_size(text, style::CAP).0 + CAP_PAD).max(style::CAP_MIN_WIDTH),
        KeyPart::Text(text) => text_size(text, style::BODY).0,
    }
}

/// Step 4's page; the list scrolls when it has more rows than fit.
pub fn page(mtm: MainThreadMarker, rows: &[KeyRow], note: &str) -> Retained<Canvas> {
    let page = Canvas::new(mtm, page_frame());
    let width = style::WIDTH - 2.0 * style::INSET;
    let frame = rect(
        style::INSET,
        style::KEYS_TOP,
        width,
        list_height(rows.len(), style::MAX_ROWS),
    );
    let note = note.to_owned();
    page.on_draw(move |p| {
        scene(p, Scene::LakeStrip, style::KEYS_SCENE);
        let title_at = (style::WIDTH / 2.0, style::KEYS_TITLE_TOP);
        scene_text(
            p,
            "Your keys",
            title_at,
            style::TITLE_ON_SCENE,
            Align::Center,
        );
        card(p, frame);
        let note_at = (style::INSET, frame.y + frame.h + style::NOTE_GAP);
        p.text(
            &note,
            note_at,
            (style::CAPTION, Role::Secondary),
            Align::Left,
        );
    });
    page.addSubview(&list(mtm, rows, frame, style::MAX_ROWS));
    page
}

/// The key list at `frame`, which is as wide as the list's card and [`list_height`]
/// tall; it scrolls when it has more than `max_rows` rows. The card is the caller's
/// to draw.
pub(crate) fn list(
    mtm: MainThreadMarker,
    rows: &[KeyRow],
    frame: Box2,
    max_rows: usize,
) -> Retained<NSView> {
    let table_height = count(rows.len()) * style::ROW_HEIGHT;
    let table = table(mtm, rows, rect(0.0, 0.0, frame.w, table_height));
    if rows.len() > max_rows {
        scroll_view(mtm, frame, &table)
    } else {
        table.place(frame);
        Retained::into_super(table)
    }
}

fn table(mtm: MainThreadMarker, rows: &[KeyRow], frame: Box2) -> Retained<Canvas> {
    let table = Canvas::new(mtm, frame);
    let label_max = rows
        .iter()
        .map(|row| text_size(&row.label, style::BODY).0)
        .fold(0.0, f64::max);
    let parts_max = rows
        .iter()
        .map(|row| parts_width(&row.parts, part_width, style::PART_GAP))
        .fold(0.0, f64::max);
    let column = keys_column(frame.w, label_max, parts_max);
    let rows = rows.to_vec();
    table.on_draw(move |p| {
        for (i, row) in rows.iter().enumerate() {
            let top = count(i) * style::ROW_HEIGHT;
            if i > 0 {
                p.line(&[(1.0, top), (p.width() - 1.0, top)], 1.0, Role::Separator);
            }
            key_row(p, row, top, column);
        }
    });
    table
}

fn key_row(p: &Painter, row: &KeyRow, top: f64, column: f64) {
    let text_top = top + (style::ROW_HEIGHT - line_height(style::BODY)) / 2.0;
    let label_at = (style::ROW_PAD, text_top);
    p.text(
        &row.label,
        label_at,
        (style::BODY, Role::Label),
        Align::Left,
    );
    let cap_top = top + (style::ROW_HEIGHT - style::CAP_HEIGHT) / 2.0 - 1.0;
    let mut x = column;
    for part in &row.parts {
        let width = part_width(part);
        match part {
            KeyPart::Cap(text) => keycap(p, rect(x, cap_top, width, style::CAP_HEIGHT), text),
            KeyPart::Text(text) => {
                p.text(
                    text,
                    (x, text_top),
                    (style::BODY, Role::Secondary),
                    Align::Left,
                );
            }
        }
        x += width + style::PART_GAP;
    }
}

pub(crate) fn keycap(p: &Painter, cap: Box2, text: &str) {
    const EDGE: f64 = 2.0;
    let edge = rect(cap.x, cap.y + EDGE, cap.w, cap.h);
    p.fill(edge, style::CAP_RADIUS, Role::Ledge);
    p.fill(cap, style::CAP_RADIUS, Role::Raised);
    p.stroke(cap, style::CAP_RADIUS, Role::Tertiary, 1.0);
    let at = (
        cap.x + cap.w / 2.0,
        cap.y + (cap.h - line_height(style::CAP)) / 2.0,
    );
    p.text(text, at, (style::CAP, Role::Label), Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_right_aligned_to_the_widest_row() {
        assert!((keys_column(500.0, 100.0, 200.0) - 284.0).abs() < 1e-9);
    }

    #[test]
    fn keys_never_cover_the_labels() {
        assert!((keys_column(500.0, 300.0, 400.0) - 340.0).abs() < 1e-9);
    }

    #[test]
    fn a_list_that_scrolls_shows_half_a_row_less() {
        let full = count(style::MAX_ROWS) * style::ROW_HEIGHT;
        let cut = full - style::ROW_HEIGHT / 2.0;
        let max = style::MAX_ROWS;
        assert!((list_height(max, max) - full).abs() < 1e-9);
        assert!((list_height(max + 1, max) - cut).abs() < 1e-9);
        assert!((list_height(0, max) - style::ROW_HEIGHT).abs() < 1e-9);
        assert!((list_height(9, 9) - 9.0 * style::ROW_HEIGHT).abs() < 1e-9);
        assert!((list_height(30, 9) - 8.5 * style::ROW_HEIGHT).abs() < 1e-9);
    }

    #[test]
    fn parts_are_measured_with_gaps_between() {
        let parts = [
            KeyPart::Cap("⌥".to_owned()),
            KeyPart::Text("+".to_owned()),
            KeyPart::Cap("F".to_owned()),
        ];
        let width = parts_width(&parts, |_| 10.0, 6.0);
        assert!((width - 42.0).abs() < 1e-9);
        assert!(parts_width(&[], |_| 10.0, 6.0).abs() < 1e-9);
    }
}
