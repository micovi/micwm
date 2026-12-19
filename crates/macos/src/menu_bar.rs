//! An item in the menu bar that shows a row of short labels in groups, one label
//! emphasized, and opens a menu when clicked.

use crate::error::Error;
use crate::ffi::appkit::{self, Mark, MenuLine, StatusItem, Stroke, TextStyle};

/// How a [`Chip`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipStyle {
    /// On a filled rounded rectangle, the text cut out of it.
    Filled,
    /// In the outline of the same rounded rectangle, not filled.
    Outlined,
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

/// One thing in the menu bar item, left to right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// A label.
    Chip(Chip),
    /// A thin vertical line between two groups of labels.
    Separator,
}

/// What [`layout`] needs to know of a [`Segment`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extent {
    /// A chip whose text is this wide, in this style.
    Chip(f64, ChipStyle),
    /// A separator.
    Separator,
}

/// The height of the drawing in points; the menu bar centers it.
pub const HEIGHT: f64 = 16.0;
/// Space between the text and the ends of a filled or outlined chip.
const FILLED_PADDING: f64 = 5.0;
/// A filled or outlined chip is never narrower than this, so one character still reads
/// as a pill.
const FILLED_MIN_WIDTH: f64 = 18.0;
/// Space on each side of a plain chip.
const PLAIN_PADDING: f64 = 2.0;
/// Space between chips.
const GAP: f64 = 3.0;
/// Space on each side of a separator.
const SEPARATOR_GAP: f64 = 4.0;
/// The thickness of a separator.
const SEPARATOR_WIDTH: f64 = 1.0;
/// Space between the last chip and the note.
const NOTE_GAP: f64 = 6.0;

/// Where one segment goes: its left edge and width.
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
    /// One slot per segment, in order.
    pub slots: Vec<Slot>,
    /// The left edge of the note, when there is one.
    pub note_x: Option<f64>,
    /// The total width.
    pub width: f64,
}

/// Lays segments out left to right, chips from their text widths, then the note.
#[must_use]
pub fn layout(segments: &[Extent], note_width: Option<f64>) -> Layout {
    let mut slots = Vec::with_capacity(segments.len());
    let mut x = 0.0;
    let mut previous: Option<Extent> = None;
    for segment in segments {
        if let Some(previous) = previous {
            x += gap(previous, *segment);
        }
        let width = match segment {
            Extent::Chip(text_width, ChipStyle::Filled | ChipStyle::Outlined) => {
                (text_width + 2.0 * FILLED_PADDING).max(FILLED_MIN_WIDTH)
            }
            Extent::Chip(text_width, ChipStyle::Plain) => text_width + 2.0 * PLAIN_PADDING,
            Extent::Separator => SEPARATOR_WIDTH,
        };
        slots.push(Slot { x, width });
        x += width;
        previous = Some(*segment);
    }
    let mut note_x = None;
    if let Some(note_width) = note_width {
        if !segments.is_empty() {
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

/// The space between two segments that follow each other.
const fn gap(left: Extent, right: Extent) -> f64 {
    match (left, right) {
        (Extent::Chip(..), Extent::Chip(..)) => GAP,
        (Extent::Separator, Extent::Chip(..) | Extent::Separator)
        | (Extent::Chip(..), Extent::Separator) => SEPARATOR_GAP,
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

    /// Replaces what the item shows: the segments in order, then an optional dimmed
    /// note. The drawing follows the menu bar's light or dark appearance.
    pub fn show(&mut self, segments: &[Segment], note: Option<&str>) {
        let (layout, marks) = marks(segments, note);
        self.item.set_drawing(layout.width, HEIGHT, marks);
    }
}

/// What [`MenuBarItem::show`] would draw, as TIFF data (black on transparent). `None`
/// when the image cannot be rendered. Lets a drawing be checked without a menu bar.
#[must_use]
pub fn preview_tiff(segments: &[Segment], note: Option<&str>) -> Option<Vec<u8>> {
    let (layout, marks) = marks(segments, note);
    appkit::drawing_tiff(layout.width, HEIGHT, marks)
}

/// Measures and places the segments and the note; returns where they go and how they
/// are drawn.
fn marks(segments: &[Segment], note: Option<&str>) -> (Layout, Vec<Mark>) {
    let mut extents = Vec::with_capacity(segments.len());
    for segment in segments {
        extents.push(match segment {
            Segment::Chip(chip) => {
                let width = appkit::text_size(&chip.text, text_style(chip.style)).0;
                Extent::Chip(width, chip.style)
            }
            Segment::Separator => Extent::Separator,
        });
    }
    let note_width = note.map(|note| appkit::text_size(note, TextStyle::Note).0);
    let layout = layout(&extents, note_width);
    let mut marks = Vec::with_capacity(segments.len() + 1);
    for (segment, slot) in segments.iter().zip(&layout.slots) {
        marks.push(match segment {
            Segment::Chip(chip) => Mark::Text(Stroke {
                text: chip.text.clone(),
                style: text_style(chip.style),
                x: slot.x,
                width: slot.width,
            }),
            Segment::Separator => Mark::Rule {
                x: slot.x,
                width: slot.width,
            },
        });
    }
    if let (Some(note), Some(x), Some(width)) = (note, layout.note_x, note_width) {
        marks.push(Mark::Text(Stroke {
            text: note.to_owned(),
            style: TextStyle::Note,
            x,
            width,
        }));
    }
    (layout, marks)
}

const fn text_style(style: ChipStyle) -> TextStyle {
    match style {
        ChipStyle::Filled => TextStyle::CutOut,
        ChipStyle::Outlined => TextStyle::Outlined,
        ChipStyle::Plain => TextStyle::Dimmed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_follow_each_other_with_a_gap() {
        let layout = layout(
            &[
                Extent::Chip(8.0, ChipStyle::Plain),
                Extent::Chip(10.0, ChipStyle::Filled),
            ],
            None,
        );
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
        let layout = layout(&[Extent::Chip(4.0, ChipStyle::Filled)], None);
        assert_eq!(
            layout.slots,
            vec![Slot {
                x: 0.0,
                width: 18.0
            }]
        );
    }

    #[test]
    fn an_outlined_chip_takes_the_room_of_a_filled_one() {
        for width in [4.0, 10.0, 31.5] {
            assert_eq!(
                layout(&[Extent::Chip(width, ChipStyle::Outlined)], None),
                layout(&[Extent::Chip(width, ChipStyle::Filled)], None)
            );
        }
    }

    #[test]
    fn a_separator_is_a_thin_slot_with_a_wider_gap_on_each_side() {
        let layout = layout(
            &[
                Extent::Chip(10.0, ChipStyle::Filled),
                Extent::Separator,
                Extent::Chip(4.0, ChipStyle::Outlined),
                Extent::Chip(8.0, ChipStyle::Plain),
            ],
            None,
        );
        assert_eq!(
            layout.slots,
            vec![
                Slot {
                    x: 0.0,
                    width: 20.0
                },
                Slot {
                    x: 24.0,
                    width: 1.0
                },
                Slot {
                    x: 29.0,
                    width: 18.0
                },
                Slot {
                    x: 50.0,
                    width: 12.0
                }
            ]
        );
        assert!((layout.width - 62.0).abs() < f64::EPSILON);
    }

    #[test]
    fn the_note_follows_the_chips_after_a_wider_gap() {
        let layout = layout(&[Extent::Chip(8.0, ChipStyle::Filled)], Some(30.5));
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
