//! An item in the menu bar that shows a row of short labels, one of them emphasized,
//! and reports which label a left click hit.

use std::cell::RefCell;
use std::rc::Rc;

use crate::error::Error;
use crate::ffi::appkit::{self, ButtonClick, StatusItem, Stroke, TextStyle};

/// How a [`Chip`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipStyle {
    /// On a filled rounded rectangle, the text cut out of it.
    Filled,
    /// Plain dimmed text.
    Plain,
}

/// One label in the menu bar item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    /// The text.
    pub text: String,
    /// How it is drawn.
    pub style: ChipStyle,
}

/// The height of the drawing in points; the menu bar centers it.
pub const HEIGHT: f64 = 16.0;
/// Space between the text and the ends of a filled chip.
const FILLED_PADDING: f64 = 5.0;
/// A filled chip is never narrower than this, so one character still reads as a pill.
const FILLED_MIN_WIDTH: f64 = 18.0;
/// Space on each side of a plain chip.
const PLAIN_PADDING: f64 = 2.0;
/// Space between chips.
const GAP: f64 = 3.0;
/// Space between the last chip and the note.
const NOTE_GAP: f64 = 6.0;

/// Where one chip goes: its left edge and width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    /// The left edge.
    pub x: f64,
    /// The width, padding included.
    pub width: f64,
}

/// Where everything goes in the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// One slot per chip, in order.
    pub slots: Vec<Slot>,
    /// The left edge of the note, when there is one.
    pub note_x: Option<f64>,
    /// The total width.
    pub width: f64,
}

/// Lays chips out left to right from their text widths, then the note.
#[must_use]
pub fn layout(chips: &[(f64, ChipStyle)], note_width: Option<f64>) -> Layout {
    let mut slots = Vec::with_capacity(chips.len());
    let mut x = 0.0;
    for (index, (text_width, style)) in chips.iter().enumerate() {
        if index > 0 {
            x += GAP;
        }
        let width = match style {
            ChipStyle::Filled => (text_width + 2.0 * FILLED_PADDING).max(FILLED_MIN_WIDTH),
            ChipStyle::Plain => text_width + 2.0 * PLAIN_PADDING,
        };
        slots.push(Slot { x, width });
        x += width;
    }
    let mut note_x = None;
    if let Some(note_width) = note_width {
        if !chips.is_empty() {
            x += NOTE_GAP;
        }
        note_x = Some(x);
        x += note_width;
    }
    Layout {
        slots,
        note_x,
        width: x.ceil(),
    }
}

/// The chip at `x`, in points from the left edge of the drawing: the index of the slot
/// that contains it. `None` in a gap, on the note, or outside the drawing.
#[must_use]
pub fn chip_at(layout: &Layout, x: f64) -> Option<usize> {
    for (index, slot) in layout.slots.iter().enumerate() {
        if x >= slot.x && x < slot.x + slot.width {
            return Some(index);
        }
    }
    None
}

/// Where a point `x` points from the left edge of a button `button_width` wide falls in
/// a drawing `image_width` wide that the button centers.
#[must_use]
pub fn image_x(x: f64, button_width: f64, image_width: f64) -> f64 {
    x - (button_width - image_width) / 2.0
}

/// An item in the system menu bar. Main thread only; the item leaves the bar when this
/// is dropped.
pub struct MenuBarItem {
    item: StatusItem,
    /// Where the chips last shown are, for hit-testing clicks.
    shown: Rc<RefCell<Layout>>,
}

impl MenuBarItem {
    /// Adds an empty item to the menu bar. It is only an indicator until
    /// [`MenuBarItem::on_click`].
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] when not called on the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = appkit::main_thread().ok_or(Error::NotMainThread)?;
        Ok(Self {
            item: StatusItem::new(mtm),
            shown: Rc::new(RefCell::new(layout(&[], None))),
        })
    }

    /// Calls `handler` on the main thread with the index of the chip that a left click
    /// hit, an index into the `chips` last given to [`MenuBarItem::show`]. A click in
    /// a gap, on the note, or beside the drawing calls nothing. The handler may call
    /// [`MenuBarItem::show`]. A second call replaces the handler.
    ///
    /// Returns whether clicks are reported; when not, the item still shows its chips.
    pub fn on_click(&mut self, handler: impl Fn(usize) + 'static) -> bool {
        let shown = Rc::clone(&self.shown);
        self.item.set_click_handler(move |click: ButtonClick| {
            // The borrow ends before the handler runs, which may show new chips.
            let hit = {
                let layout = shown.borrow();
                chip_at(&layout, image_x(click.x, click.width, layout.width))
            };
            if let Some(index) = hit {
                handler(index);
            }
        })
    }

    /// Replaces what the item shows: the chips in order, then an optional dimmed note.
    /// The drawing follows the menu bar's light or dark appearance.
    pub fn show(&mut self, chips: &[Chip], note: Option<&str>) {
        let (layout, strokes) = strokes(chips, note);
        self.item.set_drawing(layout.width, HEIGHT, strokes);
        *self.shown.borrow_mut() = layout;
    }
}

/// What [`MenuBarItem::show`] would draw, as TIFF data (black on transparent). `None`
/// when the image cannot be rendered. Lets a drawing be checked without a menu bar.
#[must_use]
pub fn preview_tiff(chips: &[Chip], note: Option<&str>) -> Option<Vec<u8>> {
    let (layout, strokes) = strokes(chips, note);
    appkit::drawing_tiff(layout.width, HEIGHT, strokes)
}

/// Measures and places the chips and the note; returns where they go and how they are
/// drawn.
fn strokes(chips: &[Chip], note: Option<&str>) -> (Layout, Vec<Stroke>) {
    {
        let mut measured = Vec::with_capacity(chips.len());
        for chip in chips {
            let style = text_style(chip.style);
            measured.push((appkit::text_size(&chip.text, style).0, chip.style));
        }
        let note_width = note.map(|note| appkit::text_size(note, TextStyle::Note).0);
        let layout = layout(&measured, note_width);
        let mut strokes = Vec::with_capacity(chips.len() + 1);
        for (chip, slot) in chips.iter().zip(&layout.slots) {
            strokes.push(Stroke {
                text: chip.text.clone(),
                style: text_style(chip.style),
                x: slot.x,
                width: slot.width,
            });
        }
        if let (Some(note), Some(x), Some(width)) = (note, layout.note_x, note_width) {
            strokes.push(Stroke {
                text: note.to_owned(),
                style: TextStyle::Note,
                x,
                width,
            });
        }
        (layout, strokes)
    }
}

const fn text_style(style: ChipStyle) -> TextStyle {
    match style {
        ChipStyle::Filled => TextStyle::CutOut,
        ChipStyle::Plain => TextStyle::Dimmed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_follow_each_other_with_a_gap() {
        let layout = layout(&[(8.0, ChipStyle::Plain), (10.0, ChipStyle::Filled)], None);
        assert_eq!(
            layout.slots,
            vec![
                Slot {
                    x: 0.0,
                    width: 12.0
                },
                Slot {
                    x: 15.0,
                    width: 20.0
                }
            ]
        );
        assert_eq!(layout.note_x, None);
        assert!((layout.width - 35.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_filled_chip_keeps_a_minimum_width() {
        let layout = layout(&[(4.0, ChipStyle::Filled)], None);
        assert_eq!(
            layout.slots,
            vec![Slot {
                x: 0.0,
                width: 18.0
            }]
        );
    }

    #[test]
    fn the_note_follows_the_chips_after_a_wider_gap() {
        let layout = layout(&[(8.0, ChipStyle::Filled)], Some(30.5));
        assert_eq!(layout.note_x, Some(24.0));
        assert!((layout.width - 55.0).abs() < f64::EPSILON);
    }

    fn two_chips_and_a_note() -> Layout {
        // Slots [0, 12) and [15, 35), the note from 41.
        layout(
            &[(8.0, ChipStyle::Plain), (10.0, ChipStyle::Filled)],
            Some(20.0),
        )
    }

    #[test]
    fn a_click_inside_a_slot_hits_its_chip() {
        let layout = two_chips_and_a_note();
        assert_eq!(chip_at(&layout, 0.0), Some(0));
        assert_eq!(chip_at(&layout, 11.9), Some(0));
        assert_eq!(chip_at(&layout, 15.0), Some(1));
        assert_eq!(chip_at(&layout, 34.5), Some(1));
    }

    #[test]
    fn a_click_in_a_gap_hits_nothing() {
        let layout = two_chips_and_a_note();
        assert_eq!(chip_at(&layout, 12.0), None);
        assert_eq!(chip_at(&layout, 14.9), None);
        assert_eq!(chip_at(&layout, 35.0), None);
    }

    #[test]
    fn a_click_on_the_note_hits_nothing() {
        let layout = two_chips_and_a_note();
        assert_eq!(chip_at(&layout, 41.0), None);
        assert_eq!(chip_at(&layout, 60.0), None);
    }

    #[test]
    fn a_click_outside_the_drawing_hits_nothing() {
        let layout = two_chips_and_a_note();
        assert_eq!(chip_at(&layout, -0.1), None);
        assert_eq!(chip_at(&layout, 1000.0), None);
        assert_eq!(chip_at(&layout, f64::NAN), None);
        assert_eq!(chip_at(&super::layout(&[], None), 0.0), None);
    }

    #[test]
    fn a_drawing_centered_in_a_wider_button_is_offset() {
        // A 40 point drawing in a 50 point button starts 5 points in.
        assert!((image_x(5.0, 50.0, 40.0)).abs() < f64::EPSILON);
        assert!((image_x(20.0, 50.0, 40.0) - 15.0).abs() < f64::EPSILON);
        assert!(image_x(2.0, 50.0, 40.0) < 0.0);
        assert!((image_x(7.5, 40.0, 40.0) - 7.5).abs() < f64::EPSILON);
    }

    #[test]
    fn a_click_through_a_wide_button_hits_the_chip_under_it() {
        let layout = two_chips_and_a_note();
        let button = layout.width + 8.0;
        assert_eq!(
            chip_at(&layout, image_x(4.0 + 1.0, button, layout.width)),
            Some(0)
        );
        assert_eq!(
            chip_at(&layout, image_x(4.0 + 20.0, button, layout.width)),
            Some(1)
        );
        assert_eq!(
            chip_at(&layout, image_x(4.0 + 13.0, button, layout.width)),
            None
        );
    }

    #[test]
    fn a_note_alone_starts_at_the_left_edge() {
        let layout = layout(&[], Some(20.0));
        assert_eq!(layout.note_x, Some(0.0));
        assert!((layout.width - 20.0).abs() < f64::EPSILON);
    }
}
