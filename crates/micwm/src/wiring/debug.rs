//! `micwm debug windows` and `micwm debug dump-window`: read-only looks at the real
//! desktop that need no daemon. Neither asks for the Accessibility permission.

use std::fmt::Write;

use micwm_core::{NativeState, Pid, PlatformError, WindowKind};
use micwm_macos::AxAttributes;
use micwm_macos::probe::{self, ExplainedReport, ProbedWindow};
use serde::Serialize;

use crate::cli::args::Format;

/// What to tell someone whose terminal lacks the permission.
pub const GRANT_HINT: &str = "\
the Accessibility permission is not granted to the app this command runs in.
  From a terminal that app is the terminal itself; for micwm.app it is micwm.
  Grant it in System Settings > Privacy & Security > Accessibility (on macOS 27 the
  pane may be named \"Device Control and Data Access\"), then run this again.
  This command never asks for the permission and never changes a window.";

fn explain(error: &PlatformError) -> String {
    match error {
        PlatformError::NotTrusted => GRANT_HINT.to_owned(),
        PlatformError::TimedOut | PlatformError::NoSuchWindow(_) | PlatformError::Failed(_) => {
            error.to_string()
        }
    }
}

const fn kind_name(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::Tiled => "tiled",
        WindowKind::Floating => "floating",
        WindowKind::Ignored => "ignored",
    }
}

const fn native_name(native: NativeState) -> &'static str {
    match native {
        NativeState::Normal => "normal",
        NativeState::Fullscreen => "fullscreen",
        NativeState::Minimized => "minimized",
    }
}

#[derive(Debug, Serialize)]
struct FrameJson {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[derive(Debug, Serialize)]
struct WindowJson<'a> {
    id: u32,
    pid: i32,
    app: &'a str,
    kind: &'static str,
    native: &'static str,
    frame: FrameJson,
    attributes: &'a AxAttributes,
}

#[derive(Debug, Serialize)]
struct ReportJson<'a> {
    screen: Option<FrameJson>,
    apps: usize,
    timeouts: usize,
    failures: usize,
    /// One line per distinct call that failed or timed out.
    failed: Vec<String>,
    windows: Vec<WindowJson<'a>>,
}

fn frame_json(rect: micwm_core::Rect) -> FrameJson {
    FrameJson {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
    }
}

fn window_json(window: &ProbedWindow) -> WindowJson<'_> {
    WindowJson {
        id: window.id.0,
        pid: window.pid.0,
        app: &window.attributes.bundle_id,
        kind: kind_name(window.kind),
        native: native_name(window.native),
        frame: frame_json(window.frame),
        attributes: &window.attributes,
    }
}

/// Pads the cells of each column to the widest one. The last column is not padded.
fn table(rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = Vec::new();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            let width = cell.chars().count();
            match widths.get_mut(index) {
                Some(widest) => *widest = (*widest).max(width),
                None => widths.push(width),
            }
        }
    }
    let mut text = String::new();
    for row in rows {
        let mut line = String::new();
        for (cell, width) in row.iter().zip(&widths) {
            // Writing to a String cannot fail.
            let _ = write!(line, "{cell:<width$}  ");
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

/// The listing for people: one row per window, then what could not be read and why.
fn render_human(explained: &ExplainedReport, screen: Option<micwm_core::Rect>) -> String {
    let report = &explained.report;
    let mut rows = vec![
        ["ID", "PID", "KIND", "NATIVE", "FRAME", "APP"]
            .map(str::to_owned)
            .to_vec(),
    ];
    for window in &report.windows {
        rows.push(vec![
            window.id.to_string(),
            window.pid.0.to_string(),
            kind_name(window.kind).to_owned(),
            native_name(window.native).to_owned(),
            window.frame.to_string(),
            window.attributes.bundle_id.clone(),
        ]);
    }
    let mut text = table(&rows);
    let screen = screen.map_or_else(|| "unknown".to_owned(), |screen| screen.to_string());
    let _ = writeln!(
        text,
        "\n{} windows in {} apps; {} timeouts, {} failures; usable screen {screen}",
        report.windows.len(),
        report.apps,
        report.timeouts,
        report.failures,
    );
    for record in &explained.failed {
        let _ = writeln!(text, "  failed: {record}");
    }
    text.push_str(
        "tiled windows get a place in the layout, floating ones are left where they are,\n\
         ignored ones are never touched. `micwm debug dump-window --pid <PID>` shows why.\n",
    );
    text
}

fn render(
    explained: &ExplainedReport,
    screen: Option<micwm_core::Rect>,
    format: Format,
) -> Result<String, String> {
    let report = &explained.report;
    match format {
        Format::Human => Ok(render_human(explained, screen)),
        Format::Json => {
            let mut windows = Vec::new();
            for window in &report.windows {
                windows.push(window_json(window));
            }
            let json = ReportJson {
                screen: screen.map(frame_json),
                apps: report.apps,
                timeouts: report.timeouts,
                failures: report.failures,
                failed: explained.failed.iter().map(ToString::to_string).collect(),
                windows,
            };
            serde_json::to_string(&json).map_err(|error| error.to_string())
        }
    }
}

/// The usable area of the primary monitor, when the displays can be read.
fn primary_usable() -> Option<micwm_core::Rect> {
    let monitors = probe::monitors().ok()?;
    let primary = micwm_core::monitor::primary(&monitors);
    monitors.get(primary).map(|monitor| monitor.usable)
}

/// `micwm debug windows`: every window of every app the daemon would manage, with its
/// classification, and the reason for each call that failed. Reads only.
///
/// # Errors
///
/// What to do about a missing Accessibility permission.
pub fn list_windows(format: Format) -> Result<String, String> {
    let explained = probe::list_windows_explained().map_err(|error| explain(&error))?;
    render(&explained, primary_usable(), format)
}

/// Which process `debug dump-window` looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DumpTarget {
    Frontmost,
    Process(Pid),
}

fn parse_dump_args(args: &[String]) -> Result<DumpTarget, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let pid = match words.as_slice() {
        [] => return Ok(DumpTarget::Frontmost),
        ["--pid", pid] | [pid] => *pid,
        _ => return Err("usage: micwm debug dump-window [--pid <pid>]".to_owned()),
    };
    match pid.parse::<i32>() {
        Ok(pid) if pid > 0 => Ok(DumpTarget::Process(Pid(pid))),
        Ok(_) | Err(_) => Err(format!("`{pid}` is not a process ID")),
    }
}

/// `micwm debug dump-window [--pid <pid>]`: the attributes classification looks at, for
/// the focused window of the frontmost app or of the given process, as fixture JSON.
///
/// # Errors
///
/// Bad arguments, no frontmost app, a missing permission, or an app that does not
/// answer or has no focused window.
pub fn dump_window(args: &[String]) -> Result<String, String> {
    let pid = match parse_dump_args(args)? {
        DumpTarget::Process(pid) => pid,
        DumpTarget::Frontmost => {
            probe::frontmost_pid().ok_or_else(|| "no app is frontmost".to_owned())?
        }
    };
    probe::dump_window(pid).map_err(|error| explain(&error))
}

#[cfg(test)]
mod tests {
    use micwm_core::{Rect, WindowId};
    use micwm_macos::probe::ProbeReport;
    use micwm_macos::{AxCall, Button, FailureRecord};

    use super::*;

    fn report() -> ExplainedReport {
        let safari = ProbedWindow {
            pid: Pid(412),
            id: WindowId(77),
            attributes: AxAttributes {
                bundle_id: "com.apple.Safari".to_owned(),
                role: Some("AXWindow".to_owned()),
                subrole: Some("AXStandardWindow".to_owned()),
                fullscreen_button: Button::Enabled,
                layer: Some(0),
                ..AxAttributes::default()
            },
            kind: WindowKind::Tiled,
            frame: Rect::new(0, 25, 1280, 775),
            native: NativeState::Normal,
        };
        let panel = ProbedWindow {
            pid: Pid(9),
            id: WindowId(1203),
            attributes: AxAttributes {
                bundle_id: "com.example.tool".to_owned(),
                ..AxAttributes::default()
            },
            kind: WindowKind::Ignored,
            frame: Rect::new(10, 10, 200, 100),
            native: NativeState::Minimized,
        };
        ExplainedReport {
            report: ProbeReport {
                windows: vec![safari, panel],
                apps: 5,
                timeouts: 1,
                failures: 2,
            },
            failed: vec![FailureRecord {
                bundle_id: "com.example.tool".to_owned(),
                call: AxCall::Read,
                name: "AXWindows",
                code: -25204,
                count: 2,
            }],
        }
    }

    #[test]
    fn the_human_listing_is_an_aligned_table_with_a_summary() {
        let screen = Rect::new(0, 25, 1280, 775);
        let text = render(&report(), Some(screen), Format::Human).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let frame = Rect::new(0, 25, 1280, 775).to_string();
        let small = Rect::new(10, 10, 200, 100).to_string();
        let pad = " ".repeat(frame.len() - "FRAME".len());
        assert_eq!(
            lines[0],
            format!("ID           PID  KIND     NATIVE     FRAME{pad}  APP")
        );
        assert_eq!(
            lines[1],
            format!("window:77    412  tiled    normal     {frame}  com.apple.Safari")
        );
        let pad = " ".repeat(frame.len() - small.len());
        assert_eq!(
            lines[2],
            format!("window:1203  9    ignored  minimized  {small}{pad}  com.example.tool")
        );
        assert_eq!(
            lines[4],
            format!("2 windows in 5 apps; 1 timeouts, 2 failures; usable screen {screen}")
        );

        let unknown = render(&report(), None, Format::Human).unwrap();
        assert!(unknown.contains("usable screen unknown\n"), "{unknown}");
    }

    #[test]
    fn the_human_listing_gives_a_reason_line_per_failure() {
        let text = render(&report(), None, Format::Human).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[5],
            "  failed: com.example.tool: read AXWindows: kAXErrorCannotComplete (-25204) x2"
        );
        assert!(lines[6].starts_with("tiled windows get"), "{text}");
        let mut clean = report();
        clean.failed.clear();
        let text = render(&clean, None, Format::Human).unwrap();
        assert!(!text.contains("failed:"), "{text}");
    }

    #[test]
    fn the_json_listing_is_one_line_with_the_attributes() {
        let text = render(&report(), Some(Rect::new(0, 25, 1280, 775)), Format::Json).unwrap();
        assert!(!text.contains('\n'));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let expected = serde_json::json!({
            "screen": {"x": 0, "y": 25, "w": 1280, "h": 775},
            "apps": 5,
            "timeouts": 1,
            "failures": 2,
            "failed": [
                "com.example.tool: read AXWindows: kAXErrorCannotComplete (-25204) x2"
            ],
            "windows": [
                {
                    "id": 77,
                    "pid": 412,
                    "app": "com.apple.Safari",
                    "kind": "tiled",
                    "native": "normal",
                    "frame": {"x": 0, "y": 25, "w": 1280, "h": 775},
                    "attributes": {
                        "bundle_id": "com.apple.Safari",
                        "role": "AXWindow",
                        "subrole": "AXStandardWindow",
                        "identifier": null,
                        "close_button": "absent",
                        "fullscreen_button": "enabled",
                        "minimize_button": "absent",
                        "zoom_button": "absent",
                        "layer": 0
                    }
                },
                {
                    "id": 1203,
                    "pid": 9,
                    "app": "com.example.tool",
                    "kind": "ignored",
                    "native": "minimized",
                    "frame": {"x": 10, "y": 10, "w": 200, "h": 100},
                    "attributes": {
                        "bundle_id": "com.example.tool",
                        "role": null,
                        "subrole": null,
                        "identifier": null,
                        "close_button": "absent",
                        "fullscreen_button": "absent",
                        "minimize_button": "absent",
                        "zoom_button": "absent",
                        "layer": null
                    }
                }
            ]
        });
        assert_eq!(value, expected);
    }

    #[test]
    fn dump_arguments_name_a_process_or_nothing() {
        let parse = |line: &str| {
            let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
            parse_dump_args(&args)
        };
        assert_eq!(parse(""), Ok(DumpTarget::Frontmost));
        assert_eq!(parse("412"), Ok(DumpTarget::Process(Pid(412))));
        assert_eq!(parse("--pid 412"), Ok(DumpTarget::Process(Pid(412))));
        for bad in ["--pid safari", "0", "-4"] {
            let error = parse(bad).unwrap_err();
            assert!(error.ends_with("is not a process ID"), "{bad}: {error}");
        }
        for bad in ["--pid", "1 2", "--window 3"] {
            let expected = "usage: micwm debug dump-window [--pid <pid>]";
            let error = parse(bad).unwrap_err();
            assert!(
                error == expected || error.ends_with("is not a process ID"),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_missing_permission_is_explained_and_other_errors_are_passed_on() {
        assert_eq!(explain(&PlatformError::NotTrusted), GRANT_HINT);
        assert_eq!(
            explain(&PlatformError::Failed("no focused window".to_owned())),
            PlatformError::Failed("no focused window".to_owned()).to_string()
        );
    }
}
