//! Every message survives a trip through JSON, and the wire format is pinned.

use std::fmt::Debug;
use std::io::{BufReader, Cursor};

use crate::{
    CodecError, ErrorKind, ErrorReply, Event, EventKind, Frame, Layout, Listing, MAX_MESSAGE_BYTES,
    MonitorView, Reply, Request, Response, StatusView, WindowState, WindowView, WorkspaceView,
    decode, encode, read_message, write_message,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(message: &T) -> String {
    let line = encode(message).unwrap();
    assert!(line.ends_with('\n'));
    assert_eq!(
        line.matches('\n').count(),
        1,
        "one line per message: {line:?}"
    );
    assert_eq!(&decode::<T>(&line).unwrap(), message);
    line.trim_end().to_owned()
}

fn kind(error: &CodecError) -> &'static str {
    match error {
        CodecError::Json(_) => "json",
        CodecError::Io(_) => "io",
        CodecError::TooLong => "too long",
    }
}

fn window(state: WindowState) -> WindowView {
    WindowView {
        id: 42,
        pid: 913,
        app: "com.apple.Terminal".to_owned(),
        title: "zsh \"quoted\"\nsecond line".to_owned(),
        frame: Frame {
            x: -8,
            y: 30,
            w: 720,
            h: 860,
        },
        workspace: 1,
        state,
        focused: true,
    }
}

fn workspace() -> WorkspaceView {
    WorkspaceView {
        id: 2,
        name: "web".to_owned(),
        layout: Layout::Bsp,
        visible: false,
        monitor: "Studio Display".to_owned(),
        focused: Some(42),
        tiled: vec![42, 43],
        floating: vec![50],
        zoomed: None,
    }
}

fn monitor() -> MonitorView {
    MonitorView {
        id: "37D8832A-2D66-02CA-B9F7-8F30A301B230".to_owned(),
        name: "Studio Display".to_owned(),
        usable: Frame {
            x: 0,
            y: 25,
            w: 2560,
            h: 1415,
        },
        workspace: "1".to_owned(),
        focused: true,
    }
}

#[test]
fn a_monitor_view_round_trips() {
    let view = monitor();
    let text = serde_json::to_string(&view).unwrap();
    assert_eq!(serde_json::from_str::<MonitorView>(&text).unwrap(), view);
    assert_eq!(
        text,
        concat!(
            r#"{"id":"37D8832A-2D66-02CA-B9F7-8F30A301B230","name":"Studio Display","#,
            r#""usable":{"x":0,"y":25,"w":2560,"h":1415},"workspace":"1","focused":true}"#
        )
    );
}

#[test]
fn a_listing_without_monitors_and_a_workspace_without_a_monitor_are_rejected() {
    for line in [
        r#"{"windows":[],"workspaces":[]}"#,
        concat!(
            r#"{"windows":[],"monitors":[],"workspaces":[{"id":2,"name":"web","layout":"bsp","#,
            r#""visible":false,"focused":null,"tiled":[],"floating":[],"zoomed":null}]}"#
        ),
    ] {
        assert_eq!(
            kind(&decode::<Listing>(line).unwrap_err()),
            "json",
            "{line}"
        );
    }
}

fn status() -> StatusView {
    StatusView {
        update_boot: None,
        pid: 700,
        version: "0.1.0".to_owned(),
        mode: "default".to_owned(),
        accessibility: false,
        locked: true,
        config_error: Some("init.lua:3: unknown command `exec`".to_owned()),
        hotkey_error: Some("not registered: alt-h (taken by another app)".to_owned()),
        dry_run: true,
        ax_timeouts: 2,
        ax_failures: u64::MAX,
        ax_recent_failures: vec![
            "com.example.app: read AXWindows: kAXErrorCannotComplete (-25204) x3".to_owned(),
        ],
    }
}

#[test]
fn every_request_round_trips() {
    let requests = [
        Request::Command {
            text: "resize left 5".to_owned(),
        },
        Request::Ls,
        Request::Inspect {
            target: "focused".to_owned(),
        },
        Request::Whoami { pid: 4242 },
        Request::Events,
        Request::Sync,
        Request::Reload,
        Request::Status,
        Request::Stop,
    ];
    let mut lines = Vec::new();
    for request in &requests {
        lines.push(round_trip(request));
    }
    assert_eq!(
        lines,
        vec![
            r#"{"type":"command","text":"resize left 5"}"#,
            r#"{"type":"ls"}"#,
            r#"{"type":"inspect","target":"focused"}"#,
            r#"{"type":"whoami","pid":4242}"#,
            r#"{"type":"events"}"#,
            r#"{"type":"sync"}"#,
            r#"{"type":"reload"}"#,
            r#"{"type":"status"}"#,
            r#"{"type":"stop"}"#,
        ]
    );
}

#[test]
fn every_reply_round_trips() {
    let listing = Listing {
        windows: vec![window(WindowState::Tiled)],
        workspaces: vec![workspace()],
        monitors: vec![monitor()],
    };
    let replies = [
        Reply::Done,
        Reply::Listing(listing),
        Reply::Listing(Listing {
            windows: vec![],
            workspaces: vec![],
            monitors: vec![],
        }),
        Reply::Window(window(WindowState::Floating)),
        Reply::Workspace(workspace()),
        Reply::Status(status()),
        Reply::Status(StatusView {
            config_error: None,
            hotkey_error: None,
            ..status()
        }),
    ];
    for reply in replies {
        round_trip(&Response::ok(9, reply));
    }
}

#[test]
fn a_status_without_the_failure_list_still_decodes() {
    let mut line = encode(&status()).unwrap();
    let field = line.find(",\"ax_recent_failures\"").unwrap();
    line.replace_range(field..line.len() - 2, "");
    let decoded: StatusView = decode(&line).unwrap();
    assert_eq!(
        decoded,
        StatusView {
            ax_recent_failures: vec![],
            ..status()
        }
    );
}

#[test]
fn every_window_state_and_layout_round_trips() {
    let states = [
        (WindowState::Tiled, "\"tiled\""),
        (WindowState::Floating, "\"floating\""),
        (WindowState::Fullscreen, "\"fullscreen\""),
        (WindowState::Minimized, "\"minimized\""),
        (WindowState::Ignored, "\"ignored\""),
    ];
    for (state, text) in states {
        assert_eq!(round_trip(&state), text);
        round_trip(&window(state));
    }
    assert_eq!(round_trip(&Layout::Bsp), "\"bsp\"");
    assert_eq!(round_trip(&Layout::Niri), "\"niri\"");
}

#[test]
fn every_error_kind_round_trips() {
    let kinds = [
        (ErrorKind::Protocol, "protocol"),
        (ErrorKind::Parse, "parse"),
        (ErrorKind::UnknownTarget, "unknown_target"),
        (ErrorKind::AmbiguousTarget, "ambiguous_target"),
        (ErrorKind::UnknownMode, "unknown_mode"),
        (ErrorKind::InvalidState, "invalid_state"),
        (ErrorKind::Unsupported, "unsupported"),
        (ErrorKind::Config, "config"),
        (ErrorKind::Platform, "platform"),
        (ErrorKind::Internal, "internal"),
    ];
    for (kind, text) in kinds {
        let line = round_trip(&Response::error(3, kind, "what went wrong"));
        let expected = format!(
            r#"{{"revision":3,"result":{{"error":{{"kind":"{text}","message":"what went wrong"}}}}}}"#
        );
        assert_eq!(line, expected);
    }
}

#[test]
fn every_event_round_trips() {
    let kinds = [
        EventKind::WindowAdded {
            window: 42,
            workspace: 1,
        },
        EventKind::WindowRemoved {
            window: 42,
            workspace: 1,
        },
        EventKind::WindowFocused {
            window: 43,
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
            layout: Layout::Niri,
        },
        EventKind::MonitorsChanged,
    ];
    let mut lines = Vec::new();
    for (revision, kind) in (1..).zip(kinds) {
        lines.push(round_trip(&Event { revision, kind }));
    }
    assert_eq!(
        lines,
        vec![
            r#"{"revision":1,"event":"window_added","window":42,"workspace":1}"#,
            r#"{"revision":2,"event":"window_removed","window":42,"workspace":1}"#,
            r#"{"revision":3,"event":"window_focused","window":43,"workspace":2}"#,
            r#"{"revision":4,"event":"workspace_changed","workspace":2,"name":"web"}"#,
            r#"{"revision":5,"event":"mode_changed","mode":"resize"}"#,
            r#"{"revision":6,"event":"layout_changed","workspace":2,"layout":"niri"}"#,
            r#"{"revision":7,"event":"monitors_changed"}"#,
        ]
    );
}

#[test]
fn events_need_a_revision_and_a_known_kind() {
    for line in [
        r#"{"event":"mode_changed","mode":"x"}"#,
        r#"{"revision":1,"event":"boom"}"#,
    ] {
        assert_eq!(kind(&decode::<Event>(line).unwrap_err()), "json", "{line}");
    }
}

#[test]
fn response_wire_format_is_stable() {
    assert_eq!(
        round_trip(&Response::ok(7, Reply::Done)),
        r#"{"revision":7,"result":{"ok":{"type":"done"}}}"#
    );
    let line = round_trip(&Response::ok(7, Reply::Workspace(workspace())));
    assert_eq!(
        line,
        concat!(
            r#"{"revision":7,"result":{"ok":{"type":"workspace","id":2,"name":"web","#,
            r#""layout":"bsp","visible":false,"monitor":"Studio Display","focused":42,"#,
            r#""tiled":[42,43],"floating":[50],"zoomed":null}}}"#
        )
    );
}

#[test]
fn response_turns_into_a_result() {
    assert_eq!(Response::ok(1, Reply::Done).into_result(), Ok(Reply::Done));
    let error = Response::error(1, ErrorKind::UnknownMode, "unknown mode `x`")
        .into_result()
        .unwrap_err();
    assert_eq!(
        error,
        ErrorReply {
            kind: ErrorKind::UnknownMode,
            message: "unknown mode `x`".to_owned()
        }
    );
    assert_eq!(error.to_string(), "unknown mode `x`");
}

#[test]
fn invalid_lines_are_json_errors() {
    for line in [
        "",
        "not json",
        "{\"type\":\"launch\"}",
        "{\"type\":\"whoami\"}",
        "[]",
    ] {
        let error = decode::<Request>(line).unwrap_err();
        assert_eq!(kind(&error), "json", "{line:?}");
        assert!(error.to_string().starts_with("invalid message: "));
    }
}

#[test]
fn unknown_fields_are_ignored() {
    let request: Request = decode(r#"{"type":"ls","future":true}"#).unwrap();
    assert_eq!(request, Request::Ls);
}

#[test]
fn messages_stream_one_per_line() {
    let mut buffer = Vec::new();
    write_message(&mut buffer, &Request::Ls).unwrap();
    write_message(&mut buffer, &Request::Whoami { pid: 1 }).unwrap();
    let mut reader = BufReader::new(Cursor::new(buffer));
    assert_eq!(
        read_message::<_, Request>(&mut reader).unwrap(),
        Some(Request::Ls)
    );
    assert_eq!(
        read_message::<_, Request>(&mut reader).unwrap(),
        Some(Request::Whoami { pid: 1 })
    );
    assert_eq!(read_message::<_, Request>(&mut reader).unwrap(), None);
}

#[test]
fn last_line_may_lack_a_newline() {
    let mut reader = Cursor::new(b"{\"type\":\"stop\"}".to_vec());
    assert_eq!(
        read_message::<_, Request>(&mut reader).unwrap(),
        Some(Request::Stop)
    );
}

#[test]
fn oversized_lines_are_rejected() {
    let text = "x".repeat(usize::try_from(MAX_MESSAGE_BYTES).unwrap());
    let line = encode(&Request::Command { text }).unwrap();
    let error = read_message::<_, Request>(&mut Cursor::new(line.into_bytes())).unwrap_err();
    assert_eq!(kind(&error), "too long");
    assert_eq!(error.to_string(), "message is longer than 1048576 bytes");
}

struct Broken;

impl std::io::Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("reset"))
    }
}

impl std::io::Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("reset"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn io_failures_are_reported() {
    let error = read_message::<_, Request>(&mut BufReader::new(Broken)).unwrap_err();
    assert_eq!(kind(&error), "io");
    assert_eq!(error.to_string(), "connection error: reset");
    let error = write_message(&mut Broken, &Request::Ls).unwrap_err();
    assert_eq!(kind(&error), "io");
}
