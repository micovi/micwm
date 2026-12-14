//! Maps the model's views, events, and errors onto the wire types of `micwm-ipc`.

use micwm_core::{Error, EventKind, LayoutKind, PlatformError, Rect, WindowState};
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

/// A workspace as clients see it.
#[must_use]
pub fn workspace(view: &micwm_core::WorkspaceView) -> micwm_ipc::WorkspaceView {
    micwm_ipc::WorkspaceView {
        id: view.id.0,
        name: view.name.clone(),
        layout: layout(view.layout),
        visible: view.visible,
        focused: view.focused.map(|id| id.0),
        tiled: view.tiled.iter().map(|id| id.0).collect(),
        floating: view.floating.iter().map(|id| id.0).collect(),
        zoomed: view.zoomed.map(|id| id.0),
    }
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
    use micwm_core::{Revision, WindowId, WorkspaceId};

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
            )
        );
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
