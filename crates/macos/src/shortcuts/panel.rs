//! Where everything goes on the overlay, and how it is drawn.

use crate::ffi::onboarding::{Align, Painter, Role, Scene, text_size};
use crate::onboarding::art::Box2;
use crate::onboarding::pages::draw::{card, line_height, scene_text};
use crate::onboarding::pages::keys::{keycap, keys_column, part_width, parts_width};
use crate::onboarding::pages::rect;
use crate::onboarding::style;
use crate::shortcuts::{Cheatsheet, KeyPart, KeyRow};

/// The width of the panel.
pub const WIDTH: f64 = 440.0;
/// The space between the panel and the screen edge.
pub const MARGIN: f64 = 12.0;
const RADIUS: f64 = 16.0;
const SCENE: f64 = 96.0;
const TITLE_TOP: f64 = 34.0;
const PAD: f64 = 18.0;
const HEADING: f64 = 28.0;
const SECTION_GAP: f64 = 14.0;
const FOOTER: f64 = 40.0;
const NOTE: &str = "esc to close · hides after 10 seconds";

/// One thing on the panel, top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// A section heading at `top`.
    Heading {
        /// Its top edge.
        top: f64,
        /// The text.
        text: String,
        /// Whether the section is the active mode.
        active: bool,
    },
    /// A card of rows at `top`.
    Card {
        /// Its top edge.
        top: f64,
        /// The rows.
        rows: Vec<KeyRow>,
    },
}

/// The blocks of a sheet and the panel's height, at most `max_height`. Rows that do
/// not fit are left out from the end, and a last row says how many.
#[must_use]
pub fn layout(sheet: &Cheatsheet, max_height: f64) -> (Vec<Block>, f64) {
    // Room is kept for the line that counts what was left out.
    let limit = max_height - FOOTER - PAD - HEADING;
    let mut blocks = Vec::new();
    let mut y = SCENE + PAD;
    let mut hidden = 0usize;
    for section in &sheet.sections {
        if y + HEADING + style::ROW_HEIGHT > limit {
            hidden += section.rows.len();
            continue;
        }
        blocks.push(Block::Heading {
            top: y,
            text: section.title.clone(),
            active: section.active,
        });
        y += HEADING;
        let mut rows = Vec::new();
        for row in &section.rows {
            if y + count(rows.len() + 1) * style::ROW_HEIGHT > limit {
                hidden += 1;
            } else {
                rows.push(row.clone());
            }
        }
        let height = count(rows.len()) * style::ROW_HEIGHT;
        if !rows.is_empty() {
            blocks.push(Block::Card { top: y, rows });
        }
        y += height + SECTION_GAP;
    }
    if hidden > 0 {
        blocks.push(Block::Heading {
            top: y,
            text: format!("and {hidden} more"),
            active: false,
        });
        y += HEADING;
    }
    (blocks, y - SECTION_GAP + FOOTER + PAD)
}

fn count(n: usize) -> f64 {
    u32::try_from(n).map_or(f64::MAX, f64::from)
}

/// Draws the panel: paper with a dusk scene on top, the blocks, and a closing note.
pub fn draw(p: &Painter, blocks: &[Block]) {
    let height = p.height();
    let whole = rect(0.0, 0.0, WIDTH, height);
    p.fill(whole, RADIUS, Role::Paper);
    p.clipped(whole, RADIUS, || {
        p.scene(Scene::Dusk, rect(0.0, 0.0, WIDTH, SCENE));
        p.fill(rect(0.0, SCENE - 2.0, WIDTH, 2.0), 0.0, Role::Label);
    });
    p.stroke(whole, RADIUS, Role::Separator, 1.0);
    scene_text(
        p,
        "Shortcuts",
        (WIDTH / 2.0, TITLE_TOP),
        style::TITLE_ON_SCENE,
        Align::Center,
    );
    for block in blocks {
        match block {
            Block::Heading { top, text, active } => heading(p, *top, text, *active),
            Block::Card { top, rows } => rows_card(p, *top, rows),
        }
    }
    let note_top = height - PAD - line_height(style::CAPTION);
    p.text(
        NOTE,
        (WIDTH / 2.0, note_top),
        (style::CAPTION, Role::Secondary),
        Align::Center,
    );
}

fn heading(p: &Painter, top: f64, text: &str, active: bool) {
    let role = if active { Role::Accent } else { Role::Label };
    let text_top = top + (HEADING - line_height(style::STRONG)) / 2.0 - 2.0;
    let width = p.text(text, (PAD, text_top), (style::STRONG, role), Align::Left);
    if active {
        const PILL: &str = "active";
        let (pill_w, _) = text_size(PILL, style::NOTE);
        let pill = rect(PAD + width + 8.0, text_top + 1.0, pill_w + 12.0, 16.0);
        p.fill(pill, 8.0, Role::Accent);
        let pill_text = (
            pill.x + pill.w / 2.0,
            pill.y + (16.0 - line_height(style::NOTE)) / 2.0,
        );
        p.text(PILL, pill_text, (style::NOTE, Role::OnLabel), Align::Center);
    }
}

fn rows_card(p: &Painter, top: f64, rows: &[KeyRow]) {
    let width = WIDTH - 2.0 * PAD;
    let frame = rect(PAD, top, width, count(rows.len()) * style::ROW_HEIGHT);
    card(p, frame);
    let label_max = rows
        .iter()
        .map(|row| text_size(&row.label, style::BODY).0)
        .fold(0.0, f64::max);
    let parts_max = rows
        .iter()
        .map(|row| parts_width(&row.parts, part_width, style::PART_GAP))
        .fold(0.0, f64::max);
    let column = PAD + keys_column(width, label_max, parts_max);
    for (i, row) in rows.iter().enumerate() {
        let row_top = top + count(i) * style::ROW_HEIGHT;
        if i > 0 {
            p.line(
                &[(PAD + 1.0, row_top), (PAD + width - 1.0, row_top)],
                1.0,
                Role::Separator,
            );
        }
        let text_top = row_top + (style::ROW_HEIGHT - line_height(style::BODY)) / 2.0;
        p.text(
            &row.label,
            (PAD + style::ROW_PAD, text_top),
            (style::BODY, Role::Label),
            Align::Left,
        );
        let cap_top = row_top + (style::ROW_HEIGHT - style::CAP_HEIGHT) / 2.0 - 1.0;
        let mut x = column;
        for part in &row.parts {
            let part_w = part_width(part);
            match part {
                KeyPart::Cap(text) => keycap(p, rect(x, cap_top, part_w, style::CAP_HEIGHT), text),
                KeyPart::Text(text) => {
                    p.text(
                        text,
                        (x, text_top),
                        (style::BODY, Role::Secondary),
                        Align::Left,
                    );
                }
            }
            x += part_w + style::PART_GAP;
        }
    }
}

/// The panel's frame for `height`, in the panel's own coordinates.
#[must_use]
pub const fn frame(height: f64) -> Box2 {
    rect(0.0, 0.0, WIDTH, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Section;

    fn row(label: &str) -> KeyRow {
        KeyRow {
            label: label.to_owned(),
            parts: vec![KeyPart::Cap("H".to_owned())],
        }
    }

    fn sheet(rows: &[usize]) -> Cheatsheet {
        let mut sections = Vec::new();
        for (i, &n) in rows.iter().enumerate() {
            sections.push(Section {
                title: format!("S{i}"),
                active: i == 0,
                rows: (0..n).map(|r| row(&format!("r{r}"))).collect(),
            });
        }
        Cheatsheet { sections }
    }

    fn rows_shown(blocks: &[Block]) -> usize {
        let mut shown = 0;
        for block in blocks {
            if let Block::Card { rows, .. } = block {
                shown += rows.len();
            }
        }
        shown
    }

    #[test]
    fn everything_fits_on_a_tall_screen() {
        let (blocks, height) = layout(&sheet(&[3, 2]), 2000.0);
        assert_eq!(rows_shown(&blocks), 5);
        let expected =
            SCENE + PAD + 2.0 * HEADING + 5.0 * style::ROW_HEIGHT + SECTION_GAP + FOOTER + PAD;
        assert!((height - expected).abs() < 1e-9, "{height} vs {expected}");
        assert!(matches!(blocks[0], Block::Heading { active: true, .. }));
    }

    #[test]
    fn rows_that_do_not_fit_are_counted_at_the_end() {
        let max = 400.0;
        let (blocks, height) = layout(&sheet(&[20, 4]), max);
        assert!(height <= max, "{height}");
        let shown = rows_shown(&blocks);
        assert!(shown < 24);
        let Some(Block::Heading { text, .. }) = blocks.last() else {
            panic!("no count at the end: {blocks:?}");
        };
        assert_eq!(text, &format!("and {} more", 24 - shown));
    }
}
