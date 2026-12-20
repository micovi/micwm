//! Opens the settings window with sample content, or renders its pages to PNG files.
//!
//! `cargo run -p micwm-macos --example settings` opens the window and prints each
//! change it asks for; nothing is written anywhere. Closing the window does not end
//! the example: stop it with Ctrl-C.
//! `cargo run -p micwm-macos --example settings -- --snapshot <dir>` writes
//! `<page>[-variant]-<light|dark>.png` to `<dir>` instead, with a fixed set of apps as
//! the running ones.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;

use micwm_core::{BorderColor, BorderStyle, LayoutKind, UpdateCheck};
use micwm_macos::MainLoop;
use micwm_macos::onboarding::KeyPart;
use micwm_macos::settings::{
    self, Actions, Change, Content, KeyRow, Locks, Snapshot, Telemetry, Values,
};

/// The sample assignments: five apps over the workspaces 1, 2, 4, 9 and `web`. The
/// app on 9 is not installed, so it is shown without an icon.
const ASSIGNED: [(&str, &str); 5] = [
    ("com.apple.notes", "1"),
    ("com.apple.mail", "2"),
    ("com.apple.music", "4"),
    ("com.example.ghost", "9"),
    ("com.apple.safari", "web"),
];
/// The apps the pictures show as running: Mail has a workspace, the others wait in
/// the tray.
const RUNNING: [&str; 5] = [
    "/System/Library/CoreServices/Finder.app",
    "/System/Applications/Mail.app",
    "/System/Applications/Calculator.app",
    "/System/Applications/Maps.app",
    "/System/Applications/Reminders.app",
];
/// The sample border's colour: the palette's leaf, one of the window's swatches.
const LEAF: BorderColor = BorderColor::Rgb {
    red: 0x60,
    green: 0xc9,
    blue: 0x70,
};
/// The app a rule of the sample `init.lua` sends to a workspace.
const LOCKED: (&str, &str) = ("com.apple.ical", "2");

fn row(label: &str, caps: &[&str]) -> KeyRow {
    let mut parts = Vec::new();
    for cap in caps {
        parts.push(KeyPart::Cap((*cap).to_owned()));
    }
    KeyRow {
        label: label.to_owned(),
        parts,
    }
}

fn sample_keys() -> Vec<KeyRow> {
    vec![
        row("Focus", &["⌥", "←", "↓", "↑", "→"]),
        row("Move window", &["⌥", "⇧", "←", "↓", "↑", "→"]),
        row("Workspace", &["⌥", "1–9"]),
        row("Send to workspace", &["⌥", "⇧", "1–9"]),
        row("Previous workspace", &["⌥", "⇥"]),
        row("Zoom", &["⌥", "F"]),
        row("Float", &["⌥", "⇧", "Space"]),
        row("Settings", &["⌥", ","]),
    ]
}

fn sample() -> Content {
    let mut assignments = BTreeMap::new();
    for (app, workspace) in ASSIGNED {
        assignments.insert(app.to_owned(), workspace.to_owned());
    }
    let mut apps = BTreeMap::new();
    apps.insert(LOCKED.0.to_owned(), LOCKED.1.to_owned());
    Content {
        snapshot: Snapshot {
            values: Values {
                gaps: 8,
                default_layout: LayoutKind::Bsp,
                update_check: UpdateCheck::Daily,
                border: Some(BorderStyle {
                    width: 4,
                    radius: 12,
                    color: LEAF,
                }),
                hud: true,
                assignments_enabled: true,
                assignments,
            },
            locks: Locks {
                update_check: true,
                apps,
                ..Locks::default()
            },
            workspaces: Vec::new(),
            file_error: None,
        },
        keys: sample_keys(),
        keys_note: "Read from ~/.config/micwm/init.lua".to_owned(),
        version: "0.1.7".to_owned(),
        login: true,
        telemetry: Telemetry {
            usage: true,
            crashes: false,
        },
        telemetry_allowed: true,
    }
}

const USAGE: &str = "usage: settings [--snapshot <dir>]";

/// Says what went wrong on stderr and returns `code`.
fn fail(message: &dyn std::fmt::Display, code: u8) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "settings: {message}");
    ExitCode::from(code)
}

/// Says what the window asked for on stdout.
fn say(message: &dyn std::fmt::Debug) {
    let _ = writeln!(std::io::stdout(), "{message:?}");
}

fn snapshot(dir: &Path) -> ExitCode {
    if let Err(error) = std::fs::create_dir_all(dir) {
        return fail(&format_args!("cannot create {}: {error}", dir.display()), 1);
    }
    let mut running = Vec::new();
    for path in RUNNING {
        running.push(PathBuf::from(path));
    }
    match settings::snapshot(sample(), &running, dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error, 1),
    }
}

/// What a change does to the values in memory.
fn change(values: &mut Values, change: Change) {
    match change {
        Change::Gaps(gaps) => values.gaps = gaps,
        Change::DefaultLayout(layout) => values.default_layout = layout,
        Change::UpdateCheck(check) => values.update_check = check,
        Change::Border(border) => values.border = border,
        Change::Hud(hud) => values.hud = hud,
        Change::AssignmentsEnabled(enabled) => values.assignments_enabled = enabled,
        Change::Assign { app, workspace } => {
            values.assignments.insert(app, workspace);
        }
        Change::Unassign { app } => {
            values.assignments.remove(&app);
        }
    }
}

/// What the example keeps in memory in place of the files.
struct Memory {
    snapshot: RefCell<Snapshot>,
    login: Cell<bool>,
    telemetry: Cell<Telemetry>,
}

/// Actions that keep the settings in memory and print what they are asked.
fn actions(start: &Content) -> Actions {
    let memory = Rc::new(Memory {
        snapshot: RefCell::new(start.snapshot.clone()),
        login: Cell::new(start.login),
        telemetry: Cell::new(start.telemetry),
    });
    let (changed, reset, read) = (Rc::clone(&memory), Rc::clone(&memory), Rc::clone(&memory));
    let (login, telemetry) = (Rc::clone(&memory), memory);
    Actions {
        change: Box::new(move |asked| {
            say(&asked);
            let mut snapshot = changed.snapshot.borrow_mut();
            change(&mut snapshot.values, asked);
            Ok(snapshot.clone())
        }),
        reset: Box::new(move || {
            say(&"reset");
            let mut snapshot = reset.snapshot.borrow_mut();
            snapshot.file_error = None;
            Ok(snapshot.clone())
        }),
        reload: Box::new(move || Content {
            snapshot: read.snapshot.borrow().clone(),
            login: read.login.get(),
            telemetry: read.telemetry.get(),
            ..sample()
        }),
        set_login: Box::new(move |on| {
            say(&format_args!("login: {on}"));
            login.login.set(on);
            Ok(())
        }),
        set_telemetry: Box::new(move |wanted| {
            say(&wanted);
            telemetry.telemetry.set(wanted);
            Ok(())
        }),
        open_config: Box::new(|| say(&"open init.lua")),
        check_updates: Box::new(|| say(&"check for updates")),
    }
}

fn open() -> ExitCode {
    let main_loop = match MainLoop::new() {
        Ok(main_loop) => main_loop,
        Err(error) => return fail(&error, 1),
    };
    let content = sample();
    let actions = actions(&content);
    if let Err(error) = settings::show(content, actions) {
        return fail(&error, 1);
    }
    main_loop.run(|| {});
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => open(),
        [flag, dir] if flag == "--snapshot" => snapshot(Path::new(dir)),
        _ => fail(&USAGE, 2),
    }
}
