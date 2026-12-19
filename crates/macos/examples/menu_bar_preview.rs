//! Renders the menu bar drawing to a TIFF file, to look at it without a menu bar.
//!
//! `cargo run -p micwm-macos --example menu_bar_preview -- out.tiff`

use std::process::ExitCode;

use micwm_macos::menu_bar::preview_tiff;
use micwm_macos::{Chip, ChipStyle, Segment};

fn chip(text: &str, style: ChipStyle) -> Segment {
    Segment::Chip(Chip {
        text: text.to_owned(),
        style,
    })
}

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        return ExitCode::from(2);
    };
    // Two monitors: the left one has the focus and shows 2, the right one shows web.
    let segments = [
        chip("1", ChipStyle::Plain),
        chip("2", ChipStyle::Filled),
        chip("10", ChipStyle::Plain),
        Segment::Separator,
        chip("C", ChipStyle::Plain),
        chip("web", ChipStyle::Outlined),
    ];
    let Some(data) = preview_tiff(&segments, Some("resize")) else {
        return ExitCode::FAILURE;
    };
    match std::fs::write(path, data) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
