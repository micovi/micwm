//! Opens the onboarding window with sample content, or renders its steps to PNG files.
//!
//! `cargo run -p micwm-macos --example onboarding` opens the window; closing it ends
//! the example. `cargo run -p micwm-macos --example onboarding -- --snapshot <dir>`
//! writes `step<N>[-granted]-<light|dark>.png` to `<dir>` instead.

use std::path::PathBuf;
use std::process::ExitCode;

use micwm_macos::MainLoop;
use micwm_macos::onboarding::{
    self, Actions, Autostart, Checker, ConfigFile, Content, KeyPart, KeyRow,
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
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--snapshot") {
        let Some(dir) = args.next() else {
            return ExitCode::from(2);
        };
        return match onboarding::snapshot(sample(), &PathBuf::from(dir)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    let Ok(main_loop) = MainLoop::new() else {
        return ExitCode::FAILURE;
    };
    let waker = main_loop.waker();
    let actions = Actions {
        create_config: Box::new(|| Ok(())),
        closed: Box::new(move || waker.stop()),
    };
    if onboarding::show(sample(), actions).is_err() {
        return ExitCode::FAILURE;
    }
    main_loop.run(|| {});
    ExitCode::SUCCESS
}
