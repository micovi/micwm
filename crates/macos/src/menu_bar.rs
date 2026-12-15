//! An item in the menu bar that shows a row of short labels, one of them emphasized,
//! and opens a menu when clicked.

use crate::error::Error;
use crate::ffi::appkit::{self, MenuLine, StatusItem, Stroke, TextStyle};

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

/// Names a menu item to the owner of the menu, who chose the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MenuId(pub u32);

/// A menu item that can be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// What choosing it reports.
    pub id: MenuId,
    /// The text.
    pub title: String,
    /// Whether a checkmark is shown before it.
    pub checked: bool,
    /// Whether it can be chosen; a disabled item is greyed out.
    pub enabled: bool,
}

/// One line of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// An item that can be chosen.
    Item(MenuItem),
    /// A greyed-out line of text that cannot be chosen.
    Label(String),
    /// A thin line between groups.
    Separator,
}

/// The tag a menu item carries for an ID. Tags are `NSInteger`s, which hold every
/// `u32` on the 64-bit Macs `AppKit` runs on.
fn tag_of(id: MenuId) -> isize {
    isize::try_from(id.0).unwrap_or(isize::MAX)
}

/// The ID behind a tag; `None` for a tag no ID makes.
fn id_of(tag: isize) -> Option<MenuId> {
    u32::try_from(tag).ok().map(MenuId)
}

/// An item in the system menu bar. A click anywhere on it opens its menu. Main thread
/// only; the item leaves the bar when this is dropped.
pub struct MenuBarItem {
    item: StatusItem,
}

impl MenuBarItem {
    /// Adds an empty item with an empty menu to the menu bar.
    ///
    /// # Errors
    ///
    /// [`Error::NotMainThread`] when not called on the main thread.
    pub fn new() -> Result<Self, Error> {
        let mtm = appkit::main_thread().ok_or(Error::NotMainThread)?;
        Ok(Self {
            item: StatusItem::new(mtm),
        })
    }

    /// Calls `handler` on the main thread with the ID of each menu item the user
    /// chooses. The handler may call [`MenuBarItem::set_menu`] and
    /// [`MenuBarItem::show`]. A second call replaces the handler.
    pub fn on_select(&mut self, handler: impl Fn(MenuId) + 'static) {
        self.item.set_menu_handler(move |tag| {
            if let Some(id) = id_of(tag) {
                handler(id);
            }
        });
    }

    /// Replaces the menu's lines, in order. A menu that is open shows the new lines at
    /// once.
    pub fn set_menu(&mut self, entries: &[MenuEntry]) {
        let mut lines = Vec::with_capacity(entries.len());
        for entry in entries {
            lines.push(match entry {
                MenuEntry::Item(item) => MenuLine::Item {
                    title: &item.title,
                    tag: tag_of(item.id),
                    checked: item.checked,
                    enabled: item.enabled,
                },
                MenuEntry::Label(title) => MenuLine::Label(title),
                MenuEntry::Separator => MenuLine::Separator,
            });
        }
        self.item.set_menu(&lines);
    }

    /// Replaces what the item shows: the chips in order, then an optional dimmed note.
    /// The drawing follows the menu bar's light or dark appearance.
    pub fn show(&mut self, chips: &[Chip], note: Option<&str>) {
        let (layout, strokes) = strokes(chips, note);
        self.item.set_drawing(layout.width, HEIGHT, strokes);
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

    #[test]
    fn a_menu_id_survives_its_tag() {
        for id in [0, 1, 7, u32::MAX] {
            assert_eq!(id_of(tag_of(MenuId(id))), Some(MenuId(id)));
        }
    }

    #[test]
    fn a_tag_no_id_makes_is_ignored() {
        assert_eq!(id_of(-1), None);
        assert_eq!(id_of(isize::MAX), None);
    }

    #[test]
    fn a_note_alone_starts_at_the_left_edge() {
        let layout = layout(&[], Some(20.0));
        assert_eq!(layout.note_x, Some(0.0));
        assert!((layout.width - 20.0).abs() < f64::EPSILON);
    }
}
