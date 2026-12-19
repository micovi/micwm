//! Maps the model's views, events, and errors onto the wire types of `micwm-ipc`.

use micwm_core::{
    Error, EventKind, LayoutKind, Monitor, MonitorId, PlatformError, Rect, WindowState, World,
};
use micwm_ipc::{ErrorKind, ErrorReply, Frame, Layout};

/// A rectangle as clients see it.
#[must_use]
pub const fn frame(rect: Rect) -> Frame {
    Frame {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
    }
}

const fn state(state: WindowState) -> micwm_ipc::WindowState {
    match state {
        WindowState::Tiled => micwm_ipc::WindowState::Tiled,
        WindowState::Floating => micwm_ipc::WindowState::Floating,
        WindowState::Fullscreen => micwm_ipc::WindowState::Fullscreen,
        WindowState::Minimized => micwm_ipc::WindowState::Minimized,
        WindowState::Ignored => micwm_ipc::WindowState::Ignored,
    }
}

const fn layout(kind: LayoutKind) -> Layout {
    match kind {
        LayoutKind::Bsp => Layout::Bsp,
        LayoutKind::Niri => Layout::Niri,
    }
}

/// A window as clients see it.
#[must_use]
pub fn window(view: &micwm_core::WindowView) -> micwm_ipc::WindowView {
    micwm_ipc::WindowView {
        id: view.id.0,
        pid: view.pid.0,
        app: view.app_id.clone(),
        title: view.title.clone(),
        frame: frame(view.frame),
        workspace: view.workspace.0,
        state: state(view.state),
        focused: view.focused,
    }
}

/// The name of a monitor of the world; the ID for one that is not connected.
fn monitor_name(world: &World, id: &MonitorId) -> String {
    world
        .monitors()
        .iter()
        .find(|monitor| monitor.info.id == *id)
        .map_or_else(|| id.to_string(), |monitor| monitor.info.name.clone())
}

/// A workspace of the world as clients see it.
#[must_use]
pub fn workspace(world: &World, view: &micwm_core::WorkspaceView) -> micwm_ipc::WorkspaceView {
    micwm_ipc::WorkspaceView {
        id: view.id.0,
        name: view.name.clone(),
        layout: layout(view.layout),
        visible: view.visible,
        monitor: monitor_name(world, &view.monitor),
        focused: view.focused.map(|id| id.0),
        tiled: view.tiled.iter().map(|id| id.0).collect(),
        floating: view.floating.iter().map(|id| id.0).collect(),
        zoomed: view.zoomed.map(|id| id.0),
    }
}

/// A monitor of the world as clients see it.
#[must_use]
pub fn monitor(world: &World, monitor: &Monitor) -> micwm_ipc::MonitorView {
    micwm_ipc::MonitorView {
        id: monitor.info.id.to_string(),
        name: monitor.info.name.clone(),
        usable: frame(monitor.info.usable),
        workspace: world
            .workspace_by_id(monitor.visible)
            .map_or_else(|| monitor.visible.to_string(), |view| view.name),
        focused: world.focused_monitor().info.id == monitor.info.id,
    }
}

/// The monitors of the world from left to right, then top to bottom.
#[must_use]
pub fn monitors(world: &World) -> Vec<micwm_ipc::MonitorView> {
    let connected = world.monitors();
    let infos: Vec<micwm_core::MonitorInfo> = connected
        .iter()
        .map(|monitor| monitor.info.clone())
        .collect();
    let mut views = Vec::with_capacity(connected.len());
    for index in micwm_core::monitor::ordered(&infos) {
        if let Some(found) = connected.get(index) {
            views.push(monitor(world, found));
        }
    }
    views
}

/// An event as subscribers see it.
#[must_use]
pub fn event(event: &micwm_core::Event) -> micwm_ipc::Event {
    let kind = match &event.kind {
        EventKind::WindowAdded { window, workspace } => micwm_ipc::EventKind::WindowAdded {
            window: window.0,
            workspace: workspace.0,
        },
        EventKind::WindowRemoved { window, workspace } => micwm_ipc::EventKind::WindowRemoved {
            window: window.0,
            workspace: workspace.0,
        },
        EventKind::WindowFocused { window, workspace } => micwm_ipc::EventKind::WindowFocused {
            window: window.0,
            workspace: workspace.0,
        },
        EventKind::WorkspaceChanged { workspace, name } => micwm_ipc::EventKind::WorkspaceChanged {
            workspace: workspace.0,
            name: name.clone(),
        },
        EventKind::ModeChanged { mode } => micwm_ipc::EventKind::ModeChanged { mode: mode.clone() },
        EventKind::LayoutChanged {
            workspace,
            layout: kind,
        } => micwm_ipc::EventKind::LayoutChanged {
            workspace: workspace.0,
            layout: layout(*kind),
        },
        EventKind::MonitorsChanged => micwm_ipc::EventKind::MonitorsChanged,
    };
    micwm_ipc::Event {
        revision: event.revision.0,
        kind,
    }
}

/// A model error as clients see it.
#[must_use]
pub fn error(error: &Error) -> ErrorReply {
    let kind = match error {
        Error::Parse(_) => ErrorKind::Parse,
        Error::UnknownTarget(_) => ErrorKind::UnknownTarget,
        Error::AmbiguousTarget { .. } => ErrorKind::AmbiguousTarget,
        Error::UnknownMode(_) => ErrorKind::UnknownMode,
        Error::NoFocusedWindow
        | Error::NotTiled(_)
        | Error::NotArranged(_)
        | Error::NotFocusable(_) => ErrorKind::InvalidState,
        Error::UnsupportedLayout(_) => ErrorKind::Unsupported,
    };
    ErrorReply {
        kind,
        message: error.to_string(),
    }
}

/// A platform error as clients see it.
#[must_use]
pub fn platform_error(error: &PlatformError) -> ErrorReply {
    ErrorReply {
        kind: ErrorKind::Platform,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::{Input, MonitorInfo, Revision, WindowId, WorkspaceId};

    use super::*;

    #[test]
    fn every_model_error_has_a_kind() {
        let cases = [
            (
                Error::UnknownTarget("x".to_owned()),
                ErrorKind::UnknownTarget,
            ),
            (
                Error::AmbiguousTarget {
                    target: "x".to_owned(),
                    matches: 2,
                },
                ErrorKind::AmbiguousTarget,
            ),
            (Error::UnknownMode("m".to_owned()), ErrorKind::UnknownMode),
            (Error::NoFocusedWindow, ErrorKind::InvalidState),
            (Error::NotTiled(WindowId(1)), ErrorKind::InvalidState),
            (Error::NotArranged(WindowId(1)), ErrorKind::InvalidState),
            (Error::NotFocusable(WindowId(1)), ErrorKind::InvalidState),
            (
                Error::UnsupportedLayout(LayoutKind::Niri),
                ErrorKind::Unsupported,
            ),
        ];
        for (model, kind) in cases {
            let reply = error(&model);
            assert_eq!(reply.kind, kind, "{model}");
            assert_eq!(reply.message, model.to_string());
        }
        let parse = "bogus".parse::<micwm_core::Command>().unwrap_err();
        assert_eq!(error(&Error::Parse(parse)).kind, ErrorKind::Parse);
        assert_eq!(
            platform_error(&PlatformError::TimedOut).kind,
            ErrorKind::Platform
        );
    }

    #[test]
    fn every_event_kind_maps_with_its_ids_and_revision() {
        let window = WindowId(4);
        let workspace = WorkspaceId(2);
        let kinds = [
            EventKind::WindowAdded { window, workspace },
            EventKind::WindowRemoved { window, workspace },
            EventKind::WindowFocused { window, workspace },
            EventKind::WorkspaceChanged {
                workspace,
                name: "web".to_owned(),
            },
            EventKind::ModeChanged {
                mode: "resize".to_owned(),
            },
            EventKind::LayoutChanged {
                workspace,
                layout: LayoutKind::Bsp,
            },
            EventKind::MonitorsChanged,
        ];
        let mut lines = Vec::new();
        for kind in kinds {
            let mapped = event(&micwm_core::Event {
                revision: Revision(9),
                kind,
            });
            lines.push(micwm_ipc::encode(&mapped).unwrap());
        }
        assert_eq!(
            lines.concat(),
            concat!(
                "{\"revision\":9,\"event\":\"window_added\",\"window\":4,\"workspace\":2}\n",
                "{\"revision\":9,\"event\":\"window_removed\",\"window\":4,\"workspace\":2}\n",
                "{\"revision\":9,\"event\":\"window_focused\",\"window\":4,\"workspace\":2}\n",
                "{\"revision\":9,\"event\":\"workspace_changed\",\"workspace\":2,\"name\":\"web\"}\n",
                "{\"revision\":9,\"event\":\"mode_changed\",\"mode\":\"resize\"}\n",
                "{\"revision\":9,\"event\":\"layout_changed\",\"workspace\":2,\"layout\":\"bsp\"}\n",
                "{\"revision\":9,\"event\":\"monitors_changed\"}\n",
            )
        );
    }

    fn side() -> MonitorInfo {
        MonitorInfo {
            id: MonitorId("B".to_owned()),
            name: "Side".to_owned(),
            frame: Rect::new(-400, 0, 400, 300),
            usable: Rect::new(-400, 25, 400, 275),
            primary: false,
        }
    }

    fn two_monitors() -> World {
        let main = MonitorInfo::primary(Rect::new(0, 0, 800, 600));
        let mut world = World::new(micwm_core::Config::default(), main.clone());
        world
            .apply(Input::MonitorsChanged(vec![main, side()]))
            .unwrap();
        world
    }

    #[test]
    fn monitors_are_listed_from_left_to_right_with_what_they_show() {
        let world = two_monitors();
        let views = monitors(&world);
        let shown: Vec<String> = world
            .monitors()
            .iter()
            .map(|monitor| world.workspace_by_id(monitor.visible).unwrap().name)
            .collect();
        assert_eq!(
            views,
            vec![
                micwm_ipc::MonitorView {
                    id: "B".to_owned(),
                    name: "Side".to_owned(),
                    usable: frame(Rect::new(-400, 25, 400, 275)),
                    workspace: shown[1].clone(),
                    focused: false,
                },
                micwm_ipc::MonitorView {
                    id: "primary".to_owned(),
                    name: "primary".to_owned(),
                    usable: frame(Rect::new(0, 0, 800, 600)),
                    workspace: shown[0].clone(),
                    focused: true,
                },
            ]
        );
        assert_ne!(shown[0], shown[1]);
    }

    #[test]
    fn a_workspace_names_its_monitor_and_falls_back_to_the_id() {
        let world = two_monitors();
        let names: Vec<String> = world
            .workspaces()
            .iter()
            .map(|view| workspace(&world, view).monitor)
            .collect();
        assert_eq!(names, vec!["primary".to_owned(), "Side".to_owned()]);
        let mut view = world.workspaces().remove(0);
        view.monitor = MonitorId("gone".to_owned());
        assert_eq!(workspace(&world, &view).monitor, "gone");
    }

    #[test]
    fn every_window_state_and_layout_maps() {
        let pairs = [
            (WindowState::Tiled, micwm_ipc::WindowState::Tiled),
            (WindowState::Floating, micwm_ipc::WindowState::Floating),
            (WindowState::Fullscreen, micwm_ipc::WindowState::Fullscreen),
            (WindowState::Minimized, micwm_ipc::WindowState::Minimized),
            (WindowState::Ignored, micwm_ipc::WindowState::Ignored),
        ];
        for (model, wire) in pairs {
            assert_eq!(state(model), wire);
        }
        assert_eq!(layout(LayoutKind::Niri), Layout::Niri);
        assert_eq!(
            frame(Rect::new(1, 2, 3, 4)),
            Frame {
                x: 1,
                y: 2,
                w: 3,
                h: 4
            }
        );
    }
}
