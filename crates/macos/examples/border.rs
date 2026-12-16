//! Draws the focus border around a window for a few seconds, to look at it.
//!
//! Takes the window's ID and its frame in Accessibility coordinates, as
//! `micwm ls --json` shows them, and optionally a colour, how many seconds to show it
//! (4 by default), and the corner radius:
//!
//! ```sh
//! cargo run -p micwm-macos --example border -- 5121 8 33 712 859 '#ff8800' 10 16
//! ```

use std::thread;
use std::time::Duration;

use micwm_core::{BorderColor, BorderStyle, Rect, WindowId};
use micwm_macos::{FocusBorder, MainLoop};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, x, y, w, h, rest @ ..] = args.as_slice() else {
        return Err(
            "usage: border <window id> <x> <y> <w> <h> [#rrggbb|accent] [seconds] [radius]".into(),
        );
    };
    let frame = Rect::new(x.parse()?, y.parse()?, w.parse()?, h.parse()?);
    let mut style = BorderStyle::default();
    if let Some(hex) = rest.first().and_then(|text| text.strip_prefix('#')) {
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16);
        style.color = BorderColor::Rgb {
            red: channel(0)?,
            green: channel(2)?,
            blue: channel(4)?,
        };
    }
    let seconds = rest.get(1).map_or(Ok(4), |text| text.parse())?;
    if let Some(radius) = rest.get(2) {
        style.radius = radius.parse()?;
    }
    let main_loop = MainLoop::new()?;
    let border = FocusBorder::new()?;
    border.show(WindowId(id.parse()?), frame, style);
    let waker = main_loop.waker();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(seconds));
        waker.stop();
    });
    main_loop.run(|| {});
    border.hide();
    Ok(())
}
