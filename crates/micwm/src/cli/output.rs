//! Human output: compact aligned text. Everything here builds strings; the caller
//! writes them.

use std::fmt::Write;

use micwm_ipc::{
    Event, EventKind, Frame, Layout, Listing, MonitorView, StatusView, WindowState, WindowView,
    WorkspaceView,
};

use super::args::{Detail, Scope};

/// Lays rows out in columns two spaces apart. The last column is not padded, and no
/// line ends in spaces.
#[must_use]
pub fn table(rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = Vec::new();
    for row in rows {
        for (column, cell) in row.iter().enumerate() {
            let width = cell.chars().count();
            match widths.get_mut(column) {
                Some(known) => *known = (*known).max(width),
                None => widths.push(width),
            }
        }
    }
    let mut text = String::new();
    for row in rows {
        let mut line = String::new();
        for (cell, width) in row.iter().zip(&widths) {
            line.push_str(cell);
            let padding = width.saturating_sub(cell.chars().count()) + 2;
            line.push_str(&" ".repeat(padding));
        }
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|cell| (*cell).to_owned()).collect()
}

const fn state_name(state: WindowState) -> &'static str {
    match state {
        WindowState::Tiled => "tiled",
        WindowState::Floating => "floating",
        WindowState::Fullscreen => "fullscreen",
        WindowState::Minimized => "minimized",
        WindowState::Ignored => "ignored",
    }
}

const fn layout_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Bsp => "bsp",
        Layout::Niri => "niri",
    }
}

const fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

fn window_id(id: u32) -> String {
    format!("window:{id}")
}

fn workspace_id(id: u32) -> String {
    format!("workspace:{id}")
}

fn frame(frame: Frame) -> String {
    format!("{}x{}+{}+{}", frame.w, frame.h, frame.x, frame.y)
}

fn window_list(ids: &[u32]) -> String {
    if ids.is_empty() {
        return "-".to_owned();
    }
    let names: Vec<String> = ids.iter().copied().map(window_id).collect();
    names.join(" ")
}

fn optional_window(id: Option<u32>) -> String {
    id.map_or_else(|| "-".to_owned(), window_id)
}

/// The windows as a table. `*` marks the focused window; the workspace column shows
/// the workspace name.
#[must_use]
pub fn windows(listing: &Listing) -> String {
    let mut rows = vec![row(&["ID", "WORKSPACE", "STATE", "F", "APP", "TITLE"])];
    for window in &listing.windows {
        let mut workspace = workspace_id(window.workspace);
        for known in &listing.workspaces {
            if known.id == window.workspace {
                workspace.clone_from(&known.name);
            }
        }
        rows.push(vec![
            window_id(window.id),
            workspace,
            state_name(window.state).to_owned(),
            if window.focused { "*" } else { "" }.to_owned(),
            window.app.clone(),
            window.title.clone(),
        ]);
    }
    table(&rows)
}

/// The workspaces as a table.
#[must_use]
pub fn workspaces(listing: &Listing) -> String {
    let mut rows = vec![row(&[
        "ID", "NAME", "LAYOUT", "TILED", "FLOATING", "VISIBLE", "MONITOR",
    ])];
    for workspace in &listing.workspaces {
        rows.push(vec![
            workspace_id(workspace.id),
            workspace.name.clone(),
            layout_name(workspace.layout).to_owned(),
            workspace.tiled.len().to_string(),
            workspace.floating.len().to_string(),
            yes_no(workspace.visible).to_owned(),
            workspace.monitor.clone(),
        ]);
    }
    table(&rows)
}

/// The monitors as a table: what each one shows, which one has the focus, and the
/// area layouts fill.
#[must_use]
pub fn monitors(views: &[MonitorView]) -> String {
    let mut rows = vec![row(&["NAME", "WORKSPACE", "FOCUSED", "AREA", "ID"])];
    for monitor in views {
        rows.push(vec![
            monitor.name.clone(),
            monitor.workspace.clone(),
            yes_no(monitor.focused).to_owned(),
            frame(monitor.usable),
            monitor.id.clone(),
        ]);
    }
    table(&rows)
}

/// What `ls` prints for a scope. With more than one monitor the whole listing ends
/// with the monitors.
#[must_use]
pub fn listing(listing: &Listing, scope: Scope) -> String {
    match scope {
        Scope::Windows => windows(listing),
        Scope::Workspaces => workspaces(listing),
        Scope::All => {
            let mut text = format!("{}\n{}", windows(listing), workspaces(listing));
            if listing.monitors.len() > 1 {
                text.push('\n');
                text.push_str(&monitors(&listing.monitors));
            }
            text
        }
    }
}

fn pairs(pairs: &[(&str, String)]) -> String {
    let mut rows = Vec::new();
    for (key, value) in pairs {
        rows.push(vec![(*key).to_owned(), value.clone()]);
    }
    table(&rows)
}

/// One window, a field per line.
#[must_use]
pub fn window(view: &WindowView) -> String {
    pairs(&[
        ("id", window_id(view.id)),
        ("app", view.app.clone()),
        ("title", view.title.clone()),
        ("pid", view.pid.to_string()),
        ("workspace", workspace_id(view.workspace)),
        ("state", state_name(view.state).to_owned()),
        ("focused", yes_no(view.focused).to_owned()),
        ("frame", frame(view.frame)),
    ])
}

/// One workspace, a field per line.
#[must_use]
pub fn workspace(view: &WorkspaceView) -> String {
    pairs(&[
        ("id", workspace_id(view.id)),
        ("name", view.name.clone()),
        ("layout", layout_name(view.layout).to_owned()),
        ("visible", yes_no(view.visible).to_owned()),
        ("monitor", view.monitor.clone()),
        ("focused", optional_window(view.focused)),
        ("tiled", window_list(&view.tiled)),
        ("floating", window_list(&view.floating)),
        ("zoomed", optional_window(view.zoomed)),
    ])
}

/// The daemon's status, a field per line. With [`Detail::Full`] the recent
/// Accessibility failures follow, one per line.
#[must_use]
pub fn status(view: &StatusView, revision: u64, detail: Detail) -> String {
    let accessibility = if view.accessibility {
        "granted"
    } else {
        "missing (grant it in System Settings > Privacy & Security > Accessibility; \
         no window is touched until then)"
    };
    let config = match &view.config_error {
        Some(error) => format!("error: {error}"),
        None => "ok".to_owned(),
    };
    let hotkeys = match &view.hotkey_error {
        Some(error) => error.clone(),
        None => "ok".to_owned(),
    };
    let mut ax_errors = format!(
        "{} timeouts, {} failures",
        view.ax_timeouts, view.ax_failures
    );
    let kinds = view.ax_recent_failures.len();
    match detail {
        Detail::Summary if kinds > 0 => {
            // Writing to a String cannot fail.
            let _ = write!(
                ax_errors,
                "; {kinds} recent kinds (`micwm server status -v` lists them)"
            );
        }
        Detail::Summary | Detail::Full => {}
    }
    let mut text = pairs(&[
        ("pid", view.pid.to_string()),
        ("version", view.version.clone()),
        ("revision", revision.to_string()),
        ("mode", view.mode.clone()),
        ("accessibility", accessibility.to_owned()),
        ("dry run", yes_no(view.dry_run).to_owned()),
        ("locked", yes_no(view.locked).to_owned()),
        ("config", config),
        ("hotkeys", hotkeys),
        ("ax errors", ax_errors),
    ]);
    match detail {
        Detail::Full => text.push_str(&recent_failures(&view.ax_recent_failures)),
        Detail::Summary => {}
    }
    text
}

/// The recent failures under a heading, or a line saying there are none.
fn recent_failures(failures: &[String]) -> String {
    if failures.is_empty() {
        return "\nno recent Accessibility failures\n".to_owned();
    }
    let mut text = String::from("\nrecent Accessibility failures, the latest last:\n");
    for failure in failures {
        text.push_str("  ");
        text.push_str(failure);
        text.push('\n');
    }
    text
}

/// One event on one line: revision, kind, then the IDs.
#[must_use]
pub fn event(event: &Event) -> String {
    let (name, details) = match &event.kind {
        EventKind::WindowAdded { window, workspace } => (
            "window_added",
            vec![window_id(*window), workspace_id(*workspace)],
        ),
        EventKind::WindowRemoved { window, workspace } => (
            "window_removed",
            vec![window_id(*window), workspace_id(*workspace)],
        ),
        EventKind::WindowFocused { window, workspace } => (
            "window_focused",
            vec![window_id(*window), workspace_id(*workspace)],
        ),
        EventKind::WorkspaceChanged { workspace, name } => (
            "workspace_changed",
            vec![workspace_id(*workspace), name.clone()],
        ),
        EventKind::ModeChanged { mode } => ("mode_changed", vec![mode.clone()]),
        EventKind::LayoutChanged { workspace, layout } => (
            "layout_changed",
            vec![workspace_id(*workspace), layout_name(*layout).to_owned()],
        ),
        EventKind::MonitorsChanged => ("monitors_changed", Vec::new()),
    };
    let mut parts = vec![event.revision.to_string(), name.to_owned()];
    parts.extend(details);
    format!("{}\n", parts.join("  "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_window(id: u32, focused: bool) -> WindowView {
        WindowView {
            id,
            pid: 400 + i32::try_from(id).unwrap(),
            app: "com.apple.Terminal".to_owned(),
            title: format!("zsh {id}"),
            frame: Frame {
                x: 8,
                y: 8,
                w: 700,
                h: 884,
            },
            workspace: 1,
            state: WindowState::Tiled,
            focused,
        }
    }

    fn sample_workspace() -> WorkspaceView {
        WorkspaceView {
            id: 1,
            name: "web".to_owned(),
            layout: Layout::Bsp,
            visible: true,
            monitor: "Built-in".to_owned(),
            focused: Some(12),
            tiled: vec![7, 12],
            floating: vec![],
            zoomed: None,
        }
    }

    fn sample_listing() -> Listing {
        let mut orphan = sample_window(30, false);
        orphan.workspace = 9;
        orphan.state = WindowState::Minimized;
        orphan.app = "org.mozilla.firefox".to_owned();
        Listing {
            windows: vec![sample_window(7, false), sample_window(12, true), orphan],
            workspaces: vec![sample_workspace()],
            monitors: vec![sample_monitor()],
        }
    }

    fn sample_monitor() -> MonitorView {
        MonitorView {
            id: "A".to_owned(),
            name: "Built-in".to_owned(),
            usable: Frame {
                x: 0,
                y: 25,
                w: 1440,
                h: 875,
            },
            workspace: "1".to_owned(),
            focused: true,
        }
    }

    #[test]
    fn monitors_are_listed_with_their_workspace() {
        let text = monitors(&[sample_monitor()]);
        assert!(text.contains("Built-in"));
        assert!(text.contains("1440x875+0+25"));
        assert!(text.contains("yes"));
    }

    #[test]
    fn the_whole_listing_ends_with_the_monitors_when_there_are_several() {
        let mut listing_of_two = sample_listing();
        listing_of_two.monitors.push(MonitorView {
            id: "B".to_owned(),
            name: "Studio Display".to_owned(),
            usable: Frame {
                x: 1440,
                y: -540,
                w: 2560,
                h: 1415,
            },
            workspace: "web".to_owned(),
            focused: false,
        });
        let expected = "\
NAME            WORKSPACE  FOCUSED  AREA                 ID
Built-in        1          yes      1440x875+0+25        A
Studio Display  web        no       2560x1415+1440+-540  B
";
        assert_eq!(monitors(&listing_of_two.monitors), expected);
        assert_eq!(
            listing(&listing_of_two, Scope::All),
            format!(
                "{}\n{}\n{expected}",
                windows(&listing_of_two),
                workspaces(&listing_of_two)
            )
        );
        for scope in [Scope::Windows, Scope::Workspaces] {
            assert!(!listing(&listing_of_two, scope).contains("AREA"));
        }
    }

    #[test]
    fn a_table_aligns_columns_and_leaves_no_trailing_spaces() {
        let rows = vec![
            row(&["ID", "NAME", "NOTE"]),
            row(&["1", "a-long-name", ""]),
            row(&["200", "é", "x"]),
        ];
        assert_eq!(
            table(&rows),
            "ID   NAME         NOTE\n1    a-long-name\n200  é            x\n"
        );
        assert_eq!(table(&[]), "");
    }

    #[test]
    fn windows_table() {
        assert_eq!(
            windows(&sample_listing()),
            "\
ID         WORKSPACE    STATE      F  APP                  TITLE
window:7   web          tiled         com.apple.Terminal   zsh 7
window:12  web          tiled      *  com.apple.Terminal   zsh 12
window:30  workspace:9  minimized     org.mozilla.firefox  zsh 30
"
        );
    }

    #[test]
    fn workspaces_table_and_the_combined_listing() {
        let expected = "\
ID           NAME  LAYOUT  TILED  FLOATING  VISIBLE  MONITOR
workspace:1  web   bsp     2      0         yes      Built-in
";
        assert_eq!(workspaces(&sample_listing()), expected);
        assert_eq!(listing(&sample_listing(), Scope::Workspaces), expected);
        assert_eq!(
            listing(&sample_listing(), Scope::Windows),
            windows(&sample_listing())
        );
        let all = listing(&sample_listing(), Scope::All);
        assert_eq!(all, format!("{}\n{expected}", windows(&sample_listing())));
    }

    #[test]
    fn one_window() {
        assert_eq!(
            window(&sample_window(12, true)),
            "\
id         window:12
app        com.apple.Terminal
title      zsh 12
pid        412
workspace  workspace:1
state      tiled
focused    yes
frame      700x884+8+8
"
        );
    }

    #[test]
    fn one_workspace() {
        let mut view = sample_workspace();
        view.zoomed = Some(7);
        view.layout = Layout::Niri;
        assert_eq!(
            workspace(&view),
            "\
id        workspace:1
name      web
layout    niri
visible   yes
monitor   Built-in
focused   window:12
tiled     window:7 window:12
floating  -
zoomed    window:7
"
        );
        view.focused = None;
        view.visible = false;
        assert!(workspace(&view).contains("focused   -\n"));
        assert!(workspace(&view).contains("visible   no\n"));
    }

    #[test]
    fn status_in_good_and_bad_shape() {
        let mut view = StatusView {
            update_boot: None,
            pid: 812,
            version: "0.1.0".to_owned(),
            mode: "default".to_owned(),
            accessibility: true,
            locked: false,
            config_error: None,
            hotkey_error: None,
            dry_run: false,
            ax_timeouts: 0,
            ax_failures: 3,
            ax_recent_failures: vec![],
        };
        assert_eq!(
            status(&view, 42, Detail::Summary),
            "\
pid            812
version        0.1.0
revision       42
mode           default
accessibility  granted
dry run        no
locked         no
config         ok
hotkeys        ok
ax errors      0 timeouts, 3 failures
"
        );
        view.accessibility = false;
        view.dry_run = true;
        view.hotkey_error = Some("not registered: alt-h (in use by another app)".to_owned());
        view.config_error = Some("init.lua:3: unknown command `fcus`".to_owned());
        let text = status(&view, 42, Detail::Summary);
        assert!(text.contains("accessibility  missing (grant it in System Settings"));
        assert!(text.contains("config         error: init.lua:3: unknown command `fcus`\n"));
        assert!(text.contains("dry run        yes\n"));
        assert!(text.contains("hotkeys        not registered: alt-h (in use by another app)\n"));
        assert!(status(&view, 42, Detail::Full).ends_with("\nno recent Accessibility failures\n"));
    }

    #[test]
    fn status_counts_recent_failures_and_lists_them_on_request() {
        let view = StatusView {
            update_boot: None,
            pid: 812,
            version: "0.1.0".to_owned(),
            mode: "default".to_owned(),
            accessibility: true,
            locked: false,
            config_error: None,
            hotkey_error: None,
            dry_run: false,
            ax_timeouts: 1,
            ax_failures: 15,
            ax_recent_failures: vec![
                "com.example.a: read AXWindows: kAXErrorCannotComplete (-25204) x14".to_owned(),
                "com.example.b: observe AXWindowCreated: kAXErrorFailure (-25200)".to_owned(),
            ],
        };
        let brief = status(&view, 7, Detail::Summary);
        assert!(
            brief.ends_with(
                "ax errors      1 timeouts, 15 failures; 2 recent kinds \
                 (`micwm server status -v` lists them)\n"
            ),
            "{brief}"
        );
        let full = status(&view, 7, Detail::Full);
        assert!(
            full.ends_with(
                "ax errors      1 timeouts, 15 failures

recent Accessibility failures, the latest last:
  com.example.a: read AXWindows: kAXErrorCannotComplete (-25204) x14
  com.example.b: observe AXWindowCreated: kAXErrorFailure (-25200)
"
            ),
            "{full}"
        );
    }

    #[test]
    fn every_event_kind_and_window_state_has_a_line() {
        let kinds = [
            EventKind::WindowAdded {
                window: 4,
                workspace: 2,
            },
            EventKind::WindowRemoved {
                window: 4,
                workspace: 2,
            },
            EventKind::WindowFocused {
                window: 4,
                workspace: 2,
            },
            EventKind::WorkspaceChanged {
                workspace: 2,
                name: "web".to_owned(),
            },
            EventKind::ModeChanged {
                mode: "resize".to_owned(),
            },
            EventKind::LayoutChanged {
                workspace: 2,
                layout: Layout::Bsp,
            },
            EventKind::MonitorsChanged,
        ];
        let mut text = String::new();
        for kind in kinds {
            text.push_str(&event(&Event { revision: 9, kind }));
        }
        assert_eq!(
            text,
            "\
9  window_added  window:4  workspace:2
9  window_removed  window:4  workspace:2
9  window_focused  window:4  workspace:2
9  workspace_changed  workspace:2  web
9  mode_changed  resize
9  layout_changed  workspace:2  bsp
9  monitors_changed
"
        );
        let names = [
            WindowState::Tiled,
            WindowState::Floating,
            WindowState::Fullscreen,
            WindowState::Minimized,
            WindowState::Ignored,
        ]
        .map(state_name);
        assert_eq!(
            names,
            ["tiled", "floating", "fullscreen", "minimized", "ignored"]
        );
    }
}
