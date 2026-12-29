//! One-line descriptions of inputs and effects for the verbose log.

use micwm_core::{Effect, Input, MonitorInfo, WindowInfo};
use micwm_macos::Watched;

use crate::queue::DaemonInput;

/// A window as the platform described it. The title is left out: it can be long and
/// can hold private text.
fn window(info: &WindowInfo) -> String {
    format!(
        "{} pid {} {} {:?} at {}",
        info.id, info.pid.0, info.app_id, info.kind, info.frame
    )
}

/// A monitor as the platform described it.
fn monitor(info: &MonitorInfo) -> String {
    format!(
        "{} {:?} frame {} usable {}{}",
        info.id,
        info.name,
        info.frame,
        info.usable,
        if info.primary { " primary" } else { "" }
    )
}

fn platform(input: &Input) -> String {
    match input {
        Input::WindowAppeared(info) => format!("window appeared: {}", window(info)),
        Input::WindowGone(id) => format!("window gone: {id}"),
        Input::WindowFocused(id) => format!("window focused: {id}"),
        Input::NativeStateChanged { id, state } => format!("native state of {id}: {state:?}"),
        Input::FrameObserved { id, frame } => format!("frame of {id} observed: {frame}"),
        Input::WindowSettled { id, by } => format!("{id} settled, by: {by:?}"),
        Input::PointerReleased => "pointer released".to_owned(),
        Input::MonitorsChanged(monitors) => {
            let mut text = format!("monitors: {}", monitors.len());
            for info in monitors {
                text.push_str("\n    ");
                text.push_str(&monitor(info));
            }
            text
        }
        Input::Sweep(windows) => {
            let mut text = format!("sweep with {} windows", windows.len());
            for info in windows {
                text.push_str("\n    ");
                text.push_str(&window(info));
            }
            text
        }
        Input::LockChanged(lock) => format!("lock: {lock:?}"),
        Input::Command(command) => format!("command: {command}"),
        Input::ConfigLoaded(config) => format!(
            "config loaded: {} modes, {} rules",
            config.modes().len(),
            config.rules.len()
        ),
    }
}

/// What the keyboard monitor saw. Which key or button is never known.
fn watched_text(watched: Watched) -> String {
    match watched {
        Watched::Modifiers(held) => format!("modifiers held: {:?}", held.to_vec()),
        Watched::Key => "a key that is not bound, with a modifier held".to_owned(),
        Watched::Pointer => "a mouse press or drag, with a modifier held".to_owned(),
    }
}

/// What arrived on the daemon's queue.
pub fn input(input: &DaemonInput) -> String {
    match input {
        DaemonInput::Update(_) => "update worker".to_owned(),
        DaemonInput::CheckUpdates => "check for updates".into(),
        DaemonInput::Install(version) => format!("install micwm {version}"),
        DaemonInput::Platform(input) => platform(input),
        DaemonInput::Hotkey(id) => format!("hotkey {id} pressed"),
        DaemonInput::Command(command) => format!("command from the menu bar: {command}"),
        DaemonInput::Request { request, .. } => format!("request: {request:?}"),
        DaemonInput::Rejected { message, .. } => format!("rejected line: {message}"),
        DaemonInput::Subscribe { .. } => "a client subscribed to events".to_owned(),
        DaemonInput::ShortcutsExpired(generation) => {
            format!("shortcuts overlay {generation} timed out")
        }
        DaemonInput::Watched(watched) => watched_text(*watched),
        DaemonInput::HudExpired(generation) => {
            format!("workspace strip timer {generation} ended")
        }
        DaemonInput::Shutdown => "shutdown (signal)".to_owned(),
    }
}

/// What the model decided.
pub fn effect(effect: &Effect) -> String {
    match effect {
        Effect::SetFrame { window, frame } => format!("set frame of {window} to {frame}"),
        Effect::Focus(window) => format!("focus {window}"),
        Effect::Close(window) => format!("close {window}"),
        Effect::Exec(line) => format!("exec {line}"),
        Effect::ToggleShortcuts => "toggle the shortcuts overlay".to_owned(),
        Effect::OpenSettings => "open the settings window".to_owned(),
        Effect::Publish(event) => {
            format!("publish {:?} at revision {}", event.kind, event.revision.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use micwm_core::{Modifier, Modifiers, Rect, SettledBy, WindowId};
    use micwm_ipc::Request;

    use super::*;
    use crate::testing::info;

    #[test]
    fn inputs_read_as_one_line_each_and_a_sweep_lists_its_windows_without_titles() {
        let (reply, _answers) = mpsc::channel();
        let cases = [
            (
                DaemonInput::Platform(Input::WindowGone(WindowId(7))),
                "window gone: window:7",
            ),
            (
                DaemonInput::Platform(Input::WindowSettled {
                    id: WindowId(7),
                    by: SettledBy::Time,
                }),
                "window:7 settled, by: Time",
            ),
            (DaemonInput::Hotkey(3), "hotkey 3 pressed"),
            (DaemonInput::Shutdown, "shutdown (signal)"),
            (
                DaemonInput::Watched(Watched::Modifiers(
                    Modifiers::NONE.with(Modifier::Alt).with(Modifier::Shift),
                )),
                "modifiers held: [Alt, Shift]",
            ),
            (
                DaemonInput::Watched(Watched::Modifiers(Modifiers::NONE)),
                "modifiers held: []",
            ),
            (
                DaemonInput::Watched(Watched::Key),
                "a key that is not bound, with a modifier held",
            ),
            (
                DaemonInput::Watched(Watched::Pointer),
                "a mouse press or drag, with a modifier held",
            ),
            (DaemonInput::HudExpired(3), "workspace strip timer 3 ended"),
            (
                DaemonInput::Request {
                    request: Request::Sync,
                    reply,
                },
                "request: Sync",
            ),
        ];
        for (case, expected) in cases {
            assert_eq!(input(&case), expected);
        }
        let sweep = DaemonInput::Platform(Input::Sweep(vec![info(1, "com.example.app")]));
        let text = input(&sweep);
        assert!(
            text.starts_with("sweep with 1 windows\n    window:1 pid "),
            "{text}"
        );
        assert!(text.contains("com.example.app Tiled at "), "{text}");
        assert!(!text.contains("title"), "{text}");
    }

    #[test]
    fn a_monitor_change_lists_every_monitor() {
        let mut second = MonitorInfo::primary(Rect::new(800, 0, 400, 300));
        second.id = micwm_core::MonitorId("B".to_owned());
        second.name = "Side".to_owned();
        second.primary = false;
        let monitors = vec![MonitorInfo::primary(Rect::new(0, 0, 800, 600)), second];
        let text = input(&DaemonInput::Platform(Input::MonitorsChanged(monitors)));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(lines[0], "monitors: 2");
        assert!(
            lines[1].starts_with("    primary \"primary\" frame "),
            "{text}"
        );
        assert!(lines[1].ends_with(" primary"), "{text}");
        assert!(lines[2].starts_with("    B \"Side\" frame "), "{text}");
        assert!(!lines[2].ends_with(" primary"), "{text}");
    }

    #[test]
    fn effects_name_the_window_and_the_frame() {
        let frame = Rect::new(8, 8, 784, 584);
        let text = effect(&Effect::SetFrame {
            window: WindowId(2),
            frame,
        });
        assert_eq!(text, format!("set frame of window:2 to {frame}"));
        assert_eq!(effect(&Effect::Focus(WindowId(2))), "focus window:2");
        assert_eq!(effect(&Effect::Close(WindowId(2))), "close window:2");
        assert_eq!(
            effect(&Effect::Exec("open -a Notes".to_owned())),
            "exec open -a Notes"
        );
    }
}
