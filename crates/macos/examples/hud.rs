//! Renders the workspace strip to PNG files.
//!
//! `cargo run -p micwm-macos --example hud -- --snapshot <dir>` writes
//! `<case>-<light|dark>.png` to `<dir>`. Nothing is shown on the screen.
//!
//! Liquid Glass cannot be rendered off screen, so these pictures have a flat grey
//! panel in its place: they show the ink, the sizes and the spacing, not the glass.
//! `paper-<case>-<light|dark>.png` is the strip of a system without glass, for two
//! of the cases.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use micwm_core::BorderColor;
use micwm_macos::MainLoop;
use micwm_macos::hud::layout::{self, Fit};
use micwm_macos::hud::{Hud, Look, Pill, PillApp, Strip};

/// A width every sample fits in without shrinking.
const WIDE: f64 = 1464.0;

const APPS: [&str; 12] = [
    "com.apple.Safari",
    "com.mitchellh.ghostty",
    "com.apple.dt.Xcode",
    "com.tinyspeck.slackmacgap",
    "com.apple.mail",
    "com.figma.Desktop",
    "com.apple.Notes",
    "com.apple.iCal",
    "org.mozilla.firefox",
    "md.obsidian",
    "com.apple.Preview",
    "com.apple.Terminal",
];

fn app(app_id: &str) -> PillApp {
    PillApp {
        app_id: app_id.to_owned(),
        windows: 1,
        focused: false,
    }
}

/// A workspace with the first `apps` sample apps, starting at `from`.
fn pill(name: &str, from: usize, apps: usize) -> Pill {
    let mut shown = Vec::new();
    for app_id in APPS.iter().cycle().skip(from).take(apps) {
        shown.push(app(app_id));
    }
    Pill {
        name: name.to_owned(),
        visible: false,
        apps: shown,
    }
}

/// Four workspaces; the second is on screen, its second app has two windows and the
/// focus.
fn usual() -> Strip {
    let mut pills = vec![
        pill("1", 0, 2),
        pill("2", 2, 3),
        pill("3", 5, 1),
        pill("C", 6, 2),
    ];
    if let Some(second) = pills.get_mut(1) {
        second.visible = true;
        if let Some(busy) = second.apps.get_mut(1) {
            busy.windows = 2;
            busy.focused = true;
        }
    }
    if let Some(app) = pills.first_mut().and_then(|pill| pill.apps.first_mut()) {
        app.focused = true;
        app.windows = 12;
    }
    Strip {
        pills,
        ..Strip::default()
    }
}

/// One workspace with nine apps next to a quiet one.
fn crowded() -> Strip {
    let mut busy = pill("1", 0, 9);
    busy.visible = true;
    let mut other = pill("2", 3, 8);
    if let Some(app) = other.apps.first_mut() {
        app.focused = true;
    }
    Strip {
        pills: vec![busy, other, pill("3", 9, 2)],
        ..Strip::default()
    }
}

/// `count` numbered workspaces with a few apps each; the third is on screen.
fn many(count: usize) -> Strip {
    let mut pills = Vec::new();
    for index in 0..count {
        let mut pill = pill(&(index + 1).to_string(), index, 1 + index % 4);
        pill.visible = index == 2;
        if let Some(app) = pill.apps.first_mut() {
            app.focused = true;
        }
        pills.push(pill);
    }
    Strip {
        pills,
        ..Strip::default()
    }
}

/// The workspace on screen has no windows.
fn empty_visible() -> Strip {
    let mut empty = pill("3", 0, 0);
    empty.visible = true;
    Strip {
        pills: vec![pill("1", 0, 2), pill("2", 4, 1), empty],
        ..Strip::default()
    }
}

/// Named workspaces, one of them longer than a pill shows.
fn long_name() -> Strip {
    let mut code = pill("code", 1, 2);
    code.visible = true;
    Strip {
        pills: vec![
            pill("1", 0, 1),
            code,
            pill("development", 4, 2),
            pill("mmmmwwww", 7, 1),
        ],
        ..Strip::default()
    }
}

/// The usual strip of a config whose focus border has its own colour.
fn custom_colour() -> Strip {
    Strip {
        accent: BorderColor::Rgb {
            red: 255,
            green: 95,
            blue: 31,
        },
        ..usual()
    }
}

/// A crowded strip whose focus border is a light yellow, with apps that have no
/// icon: everything on the visible pill has to be dark to be read.
fn light_colour() -> Strip {
    let mut strip = crowded();
    strip.accent = BorderColor::Rgb {
        red: 255,
        green: 221,
        blue: 87,
    };
    if let Some(busy) = strip.pills.first_mut() {
        "web".clone_into(&mut busy.name);
        if let Some(app) = busy.apps.get_mut(1) {
            app.focused = true;
            app.windows = 3;
        }
    }
    strip
}

/// The width `strip` takes when every pill is drawn with `fit`.
fn natural(strip: &Strip, fit: Fit) -> f64 {
    let mut width = 2.0 * layout::PAD;
    for (index, pill) in strip.pills.iter().enumerate() {
        if index > 0 {
            width += layout::PILL_GAP;
        }
        width += layout::pill_width(pill, fit);
    }
    width
}

/// The samples: a name, what is shown, and the width it has to fit in.
fn cases() -> Vec<(&'static str, Strip, f64)> {
    let small = many(7);
    let small_width = natural(&small, Fit::Small);
    let compact = many(7);
    let compact_width = natural(&compact, Fit::Compact);
    vec![
        ("usual", usual(), WIDE),
        ("crowded", crowded(), WIDE),
        ("small", small, small_width),
        ("compact", compact, compact_width),
        ("left-out", many(14), 700.0),
        ("empty-visible", empty_visible(), WIDE),
        ("long-name", long_name(), WIDE),
        ("custom-colour", custom_colour(), WIDE),
        ("light-colour", light_colour(), WIDE),
    ]
}

const USAGE: &str = "usage: hud --snapshot <dir>";

/// Says what went wrong on stderr and returns `code`.
fn fail(message: &dyn std::fmt::Display, code: u8) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "hud: {message}");
    ExitCode::from(code)
}

/// The cases that are also drawn as on a system without glass.
const ON_PAPER: [&str; 2] = ["usual", "light-colour"];

/// The looks `name` is drawn in, each with what its files start with.
fn looks(name: &str) -> Vec<(Look, &'static str)> {
    let mut looks = vec![(Look::Glass, "")];
    if ON_PAPER.contains(&name) {
        looks.push((Look::Paper, "paper-"));
    }
    looks
}

fn write(hud: &Hud, dir: &Path) -> Result<(), String> {
    for (name, strip, width) in cases() {
        for (look, prefix) in looks(name) {
            for (dark, mode) in [(false, "light"), (true, "dark")] {
                let path = dir.join(format!("{prefix}{name}-{mode}.png"));
                let png = hud
                    .render(&strip, width, (look, dark))
                    .ok_or_else(|| format!("cannot render {name}"))?;
                std::fs::write(&path, png)
                    .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
            }
        }
    }
    Ok(())
}

fn snapshot(dir: &Path) -> ExitCode {
    if let Err(error) = std::fs::create_dir_all(dir) {
        return fail(&format_args!("cannot create {}: {error}", dir.display()), 1);
    }
    // The main loop is never run: it only makes this process an app, which drawing
    // needs.
    let _main_loop = match MainLoop::new() {
        Ok(main_loop) => main_loop,
        Err(error) => return fail(&error, 1),
    };
    let hud = match Hud::new() {
        Ok(hud) => hud,
        Err(error) => return fail(&error, 1),
    };
    match write(&hud, dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error, 1),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [flag, dir] = args.as_slice() else {
        return fail(&USAGE, 2);
    };
    if flag != "--snapshot" {
        return fail(&USAGE, 2);
    }
    snapshot(Path::new(dir))
}
