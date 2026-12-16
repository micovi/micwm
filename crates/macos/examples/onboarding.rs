//! Opens the onboarding window with sample content, or renders its steps to PNG files.
//!
//! `cargo run -p micwm-macos --example onboarding` opens the window; closing it ends
//! the example. `cargo run -p micwm-macos --example onboarding -- --snapshot <dir>`
//! writes `step<N>[-granted]-<light|dark>.png` to `<dir>` instead.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use micwm_macos::MainLoop;
use micwm_macos::onboarding::{
    self, Actions, Autostart, Checker, ConfigFile, Content, KeyPart, KeyRow, Telemetry,
};

fn cap(text: &str) -> KeyPart {
    KeyPart::Cap(text.to_owned())
}

fn text(text: &str) -> KeyPart {
    KeyPart::Text(text.to_owned())
}

fn row(label: &str, parts: Vec<KeyPart>) -> KeyRow {
    KeyRow {
        label: label.to_owned(),
        parts,
    }
}

fn arrows() -> Vec<KeyPart> {
    ["←", "↓", "↑", "→"].into_iter().map(cap).collect()
}

fn sample_keys() -> Vec<KeyRow> {
    let with = |mut head: Vec<KeyPart>, tail: Vec<KeyPart>| {
        head.extend(tail);
        head
    };
    vec![
        row("Focus", with(vec![cap("⌥"), text("+")], arrows())),
        row(
            "Move window",
            with(vec![cap("⌥"), cap("⇧"), text("+")], arrows()),
        ),
        row("Workspace", vec![cap("⌥"), text("+"), cap("1–9"), cap("C")]),
        row(
            "Send to workspace",
            vec![cap("⌥"), cap("⇧"), text("+"), cap("1–9"), cap("C")],
        ),
        row("Previous workspace", vec![cap("⌥"), cap("⇥")]),
        row("Zoom", vec![cap("⌥"), cap("F")]),
        row("Float", vec![cap("⌥"), cap("⇧"), cap("Space")]),
        row(
            "Resize",
            with(
                with(vec![cap("⌥"), cap("R"), text("then")], arrows()),
                vec![text("·"), cap("esc"), text("to finish")],
            ),
        ),
    ]
}

fn sample() -> Content {
    let home = std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from);
    Content {
        checker: Checker::App(PathBuf::from("/Applications/micwm.app")),
        workspaces: vec!["1".to_owned(), "2".to_owned(), "C".to_owned()],
        keys: sample_keys(),
        keys_note: "Read from ~/.config/micwm/init.lua".to_owned(),
        config_path: home.join(".config/micwm/init.lua"),
        config_display: "~/.config/micwm/init.lua".to_owned(),
        config: ConfigFile::Present,
        autostart: Autostart::Installed,
        telemetry: Telemetry {
            usage: true,
            crashes: false,
        },
    }
}

const USAGE: &str = "usage: onboarding [--snapshot <dir>]";

/// Says what went wrong on stderr and returns `code`.
fn fail(message: &dyn std::fmt::Display, code: u8) -> ExitCode {
    let _ = writeln!(std::io::stderr(), "onboarding: {message}");
    ExitCode::from(code)
}

fn snapshot(dir: &Path) -> ExitCode {
    if let Err(error) = std::fs::create_dir_all(dir) {
        return fail(&format_args!("cannot create {}: {error}", dir.display()), 1);
    }
    match onboarding::snapshot(sample(), dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error, 1),
    }
}

fn open() -> ExitCode {
    let main_loop = match MainLoop::new() {
        Ok(main_loop) => main_loop,
        Err(error) => return fail(&error, 1),
    };
    let waker = main_loop.waker();
    let actions = Actions {
        create_config: Box::new(|| Ok(())),
        install_service: Box::new(|| Ok(())),
        set_telemetry: Box::new(|_| Ok(())),
        closed: Box::new(move || waker.stop()),
    };
    if let Err(error) = onboarding::show(sample(), actions) {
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
