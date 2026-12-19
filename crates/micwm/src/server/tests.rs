//! End to end: a daemon with the fake platform on a socket in a temp directory, driven
//! by the real client.

use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::bail;
use micwm_core::{Input, Rect};
use micwm_ipc::{Event, EventKind, Listing, Reply, Request, Response, decode};

use super::*;
use crate::cli::client::Client;
use crate::cli::{self, Context, Seams};
use crate::daemon::Flow;
use crate::queue::queue_with_waker;
use crate::testing::{Call, FakeConfig, FakeHotkeys, FakePlatform, TempDir, config, info};

/// Larger than any process ID macOS hands out, so `whoami` finds no parent for it.
const NO_SUCH_PID: i32 = i32::MAX;

fn no_server(_: cli::args::RunOptions) -> anyhow::Result<()> {
    bail!("not in tests")
}

fn no_windows(_: cli::args::Format) -> Result<String, String> {
    Err("not in tests".to_owned())
}

fn no_dump(_: &[String]) -> Result<String, String> {
    Err("not in tests".to_owned())
}

fn no_start(_socket: &std::path::Path) -> Result<String, String> {
    Err("not wired in tests".to_owned())
}

fn no_onboarding(_: cli::args::Place) -> Result<String, String> {
    Err("not in tests".to_owned())
}

fn no_service(_: cli::args::ServiceCommand) -> Result<crate::service::Report, String> {
    Err("not in tests".to_owned())
}

fn no_open() -> Result<String, String> {
    Err("not in tests".to_owned())
}

const SEAMS: Seams<'static> = Seams {
    server: &no_server,
    start: &no_start,
    list_windows: &no_windows,
    dump_window: &no_dump,
    onboarding: &no_onboarding,
    service: &no_service,
    open: &no_open,
};

struct Running {
    paths: ServerPaths,
    platform: FakePlatform,
    hotkeys: FakeHotkeys,
    sender: DaemonSender,
    thread: Option<JoinHandle<()>>,
    _dir: TempDir,
}

fn paths(dir: &TempDir) -> ServerPaths {
    ServerPaths::with_state(
        dir.path().join("d.sock"),
        dir.path().join("state/state.json"),
    )
}

fn setup(platform: &FakePlatform, hotkeys: &FakeHotkeys) -> ServerSetup<FakePlatform> {
    let keymap = config(&[
        ("default", "alt-2", "workspace 2"),
        ("default", "alt-r", "mode resize"),
        ("resize", "escape", "mode default"),
    ]);
    ServerSetup {
        platform: platform.clone(),
        config: Box::new(FakeConfig::new(keymap)),
        hotkeys: Box::new(hotkeys.clone()),
    }
}

/// Starts a server on its own thread, the way `run_server` does minus the signals.
fn start() -> Running {
    let dir = TempDir::new();
    let paths = paths(&dir);
    let platform = FakePlatform::new();
    platform.state().windows = vec![info(1, "com.example.one"), info(2, "com.example.two")];
    let hotkeys = FakeHotkeys::default();
    let (sender, inputs) = queue();
    let bound = Bound::bind(&paths, &sender, inputs).unwrap();
    let thread = {
        let platform = platform.clone();
        let hotkeys = hotkeys.clone();
        thread::spawn(move || bound.start(setup(&platform, &hotkeys)).run())
    };
    Running {
        paths,
        platform,
        hotkeys,
        sender,
        thread: Some(thread),
        _dir: dir,
    }
}

impl Running {
    /// Runs the command line client against this server.
    fn cli(&self, line: &str) -> (u8, String, String) {
        let context = Context {
            socket: self.paths.socket.clone(),
            pid: NO_SUCH_PID,
            seams: SEAMS,
        };
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = cli::run(&args, &context, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn ok(&self, line: &str) -> String {
        let (code, out, err) = self.cli(line);
        assert_eq!((code, err.as_str()), (0, ""), "{line}");
        out
    }

    fn join(&mut self) {
        self.thread.take().unwrap().join().unwrap();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Ends the server thread when a test failed before stopping it.
        let _ = self.sender.shutdown();
    }
}

#[test]
fn queries_print_tables_and_details() {
    let mut server = start();
    assert_eq!(server.ok("focus left"), "", "a command prints nothing");
    assert_eq!(
        server.ok("ls windows"),
        "\
ID        WORKSPACE  STATE  F  APP              TITLE
window:1  1          tiled  *  com.example.one  title 1
window:2  1          tiled     com.example.two  title 2
"
    );
    assert_eq!(
        server.ok("ls workspaces"),
        "\
ID           NAME  LAYOUT  TILED  FLOATING  VISIBLE  MONITOR
workspace:1  1     bsp     2      0         yes      primary
"
    );
    let details = [
        ("inspect two", "id         window:2\n"),
        ("inspect workspace:1", "tiled     window:1 window:2\n"),
        ("server status", "accessibility  granted\n"),
    ];
    for (line, expected) in details {
        let out = server.ok(line);
        assert!(out.contains(expected), "{line}: {out}");
    }
    assert_eq!(server.ok("sync") + &server.ok("reload"), "");
    server.ok("server stop");
    server.join();
}

#[test]
fn ls_json_is_the_response_on_one_line() {
    let mut server = start();
    let json = server.ok("ls --json");
    assert!(
        json.ends_with('\n') && json.matches('\n').count() == 1,
        "{json}"
    );
    let response: Response = decode(&json).unwrap();
    assert!(response.revision > 0);
    let Reply::Listing(Listing {
        windows,
        workspaces,
        monitors,
    }) = response.into_result().unwrap()
    else {
        panic!("not a listing: {json}");
    };
    assert_eq!(windows.len(), 2);
    assert_eq!(workspaces[0].tiled, vec![1, 2]);
    assert_eq!(monitors.len(), 1);
    assert_eq!(workspaces[0].monitor, monitors[0].name);
    server.ok("server stop");
    server.join();
}

#[test]
fn stop_restores_parked_windows_and_removes_socket_and_state_file() {
    let mut server = start();
    server.ok("workspace 2");
    assert!(server.paths.state.exists(), "parked frames are on disk");
    server.platform.take_calls();

    assert_eq!(server.ok("server stop"), "");
    server.join();
    assert_eq!(
        server.platform.take_calls(),
        vec![
            Call::SetFrame(1, Rect::new(8, 8, 388, 584)),
            Call::SetFrame(2, Rect::new(404, 8, 388, 584)),
        ]
    );
    assert!(!server.paths.state.exists(), "the state file is gone");
    assert!(!server.paths.socket.exists(), "the socket is gone");
    let (code, _, err) = server.cli("ls");
    assert_eq!(code, cli::EXIT_FAILURE);
    assert!(err.starts_with("micwm: the daemon is not running"), "{err}");
}

#[test]
fn errors_come_back_on_stderr_and_in_json() {
    let mut server = start();
    let cases = [
        ("fcus left", "micwm: unknown command `fcus`\n"),
        ("inspect example", "micwm: no match for target `example`\n"),
        (
            "whoami",
            "micwm: no window belongs to process 2147483647 or its ancestors\n",
        ),
    ];
    for (line, expected) in cases {
        let (code, out, err) = server.cli(line);
        assert_eq!((code, out.as_str()), (cli::EXIT_FAILURE, ""), "{line}");
        assert_eq!(err, expected, "{line}");
    }

    let (code, out, err) = server.cli("--json mode nope");
    assert_eq!(code, cli::EXIT_FAILURE);
    assert_eq!(err, "micwm: unknown mode `nope`\n");
    let response: Response = decode(&out).unwrap();
    let error = response.into_result().unwrap_err();
    assert_eq!(error.kind, micwm_ipc::ErrorKind::UnknownMode);

    server.ok("server stop");
    server.join();
}

#[test]
fn the_event_stream_follows_commands_hotkeys_and_platform_inputs() {
    let mut server = start();
    let mut subscriber = Client::connect(&server.paths.socket).unwrap();
    let subscribed = subscriber.request(&Request::Events).unwrap();
    assert_eq!(subscribed.result, micwm_ipc::Outcome::Ok(Reply::Done));

    server.ok("workspace web");
    server.sender.hotkey(server.hotkeys.id_of("alt-r")).unwrap();
    server
        .sender
        .platform(Input::WindowAppeared(info(3, "com.example.three")))
        .unwrap();

    let mut events: Vec<Event> = Vec::new();
    while events.len() < 4 {
        events.push(subscriber.next_event().unwrap().unwrap());
    }
    let kinds: Vec<EventKind> = events.iter().map(|event| event.kind.clone()).collect();
    assert_eq!(
        kinds,
        vec![
            EventKind::WorkspaceChanged {
                workspace: 2,
                name: "web".to_owned()
            },
            EventKind::ModeChanged {
                mode: "resize".to_owned()
            },
            EventKind::WindowAdded {
                window: 3,
                workspace: 2
            },
            EventKind::WindowFocused {
                window: 3,
                workspace: 2
            },
        ]
    );
    assert!(events[0].revision > subscribed.revision);
    assert!(
        events
            .windows(2)
            .all(|pair| pair[0].revision <= pair[1].revision)
    );
    assert_eq!(server.hotkeys.chords(), vec!["escape"]);

    server.ok("server stop");
    assert!(
        subscriber.next_event().unwrap().is_none(),
        "stop ends the stream"
    );
    server.join();
}

#[test]
fn the_events_subcommand_prints_lines_until_the_daemon_stops() {
    let mut server = start();
    let (lines, printed) = mpsc::channel();
    let follower = {
        let socket = server.paths.socket.clone();
        thread::spawn(move || {
            let context = Context {
                socket,
                pid: 1,
                seams: SEAMS,
            };
            let mut out = ChannelWriter(lines);
            let mut err = Vec::new();
            let args = vec!["events".to_owned(), "--json".to_owned()];
            cli::run(&args, &context, &mut out, &mut err)
        })
    };
    // The follower subscribes at its own pace; repeat a mode change until it sees one.
    let mut seen = None;
    for _ in 0..200 {
        server.ok("mode resize");
        server.ok("mode default");
        if let Ok(line) = printed.recv_timeout(Duration::from_millis(20)) {
            seen = Some(line);
            break;
        }
    }
    let event: Event = decode(&seen.unwrap()).unwrap();
    let EventKind::ModeChanged { .. } = event.kind else {
        panic!("not a mode change: {event:?}");
    };
    server.ok("server stop");
    assert_eq!(follower.join().unwrap(), 0);
    server.join();
}

struct ChannelWriter(mpsc::Sender<String>);

impl std::io::Write for ChannelWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _ = self.0.send(String::from_utf8_lossy(bytes).into_owned());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_second_server_on_the_same_socket_is_refused_and_touches_nothing() {
    let mut server = start();
    server.ok("ls");
    let (sender, inputs) = queue();
    let error = Bound::bind(&server.paths, &sender, inputs).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("another micwm daemon is already running"),
        "{error}"
    );
    assert!(
        server.paths.socket.exists(),
        "the first daemon keeps its socket"
    );
    server.ok("server stop");
    server.join();
}

#[test]
fn a_shutdown_input_stops_the_server_like_a_signal_would() {
    let mut server = start();
    server.ok("workspace 2");
    server.platform.take_calls();
    server.sender.shutdown().unwrap();
    server.join();
    assert_eq!(
        server.platform.take_calls().len(),
        2,
        "both windows restored"
    );
    assert!(!server.paths.socket.exists());
    assert!(!server.paths.state.exists());
}

#[test]
fn a_pumped_server_is_driven_by_its_waker() {
    let dir = TempDir::new();
    let paths = paths(&dir);
    let platform = FakePlatform::new();
    let hotkeys = FakeHotkeys::default();
    let (wakes, woken) = mpsc::channel();
    let (sender, inputs) = queue_with_waker(move || {
        let _ = wakes.send(());
    });
    let bound = Bound::bind(&paths, &sender, inputs).unwrap();
    let mut server = bound.start(setup(&platform, &hotkeys));
    assert_eq!(
        server.pump(),
        Flow::Continue,
        "nothing queued, nothing blocks"
    );

    let client = {
        let socket = paths.socket.clone();
        thread::spawn(move || {
            let mut client = Client::connect(&socket).unwrap();
            let status = client.request(&Request::Status).unwrap();
            let stop = client.request(&Request::Stop).unwrap();
            (status, stop)
        })
    };
    let mut flow = Flow::Continue;
    while flow == Flow::Continue {
        woken.recv_timeout(Duration::from_secs(10)).unwrap();
        flow = server.pump();
    }
    let (status, stop) = client.join().unwrap();
    let Ok(Reply::Status(view)) = status.into_result() else {
        panic!("not a status");
    };
    assert_eq!(view.mode, "default");
    assert_eq!(stop.into_result().unwrap(), Reply::Done);
    assert!(!paths.socket.exists());
    assert_eq!(server.pump(), Flow::Stop, "a stopped server stays stopped");
    server
        .daemon_mut()
        .set_parent_lookup(Box::new(crate::whoami::ProcParents));
    assert_eq!(server.daemon().subscriber_count(), 0);
}

#[test]
fn run_server_fails_before_building_the_platform_when_a_daemon_is_running() {
    let mut server = start();
    let result = run_server::<FakePlatform>(&server.paths, |_| {
        panic!("the platform must not be built");
    });
    let error = result.unwrap_err();
    assert!(
        error.to_string().starts_with("another micwm daemon"),
        "{error}"
    );
    server.ok("server stop");
    server.join();
}

#[test]
fn the_real_paths_are_derived_from_the_environment() {
    // Reads the environment and builds paths; creates nothing and connects nowhere.
    let paths = ServerPaths::for_current_user().unwrap();
    assert!(paths.socket.to_string_lossy().ends_with(".sock"));
    let state = paths.state.to_string_lossy().into_owned();
    assert!(state.ends_with("state.json"), "{state}");
    assert_eq!(paths.layout, paths.state.with_file_name("layout.json"));
}

#[test]
fn the_state_path_can_be_named_and_an_empty_name_counts_as_unset() {
    let os = |text: &str| Some(OsString::from(text));
    let (xdg, home) = (Some(OsStr::new("/xdg")), Some(OsStr::new("/home/u")));
    let named = ServerPaths::state_from(os("/t/s.json"), xdg, home).unwrap();
    assert_eq!(named, PathBuf::from("/t/s.json"));
    let unset = ServerPaths::state_from(os(""), xdg, home).unwrap();
    assert_eq!(unset, PathBuf::from("/xdg/micwm/state.json"));
    let error = ServerPaths::state_from(None, None, None).unwrap_err();
    assert_eq!(
        error.to_string(),
        "cannot place the state file: set HOME, XDG_STATE_HOME, or MICWM_STATE"
    );
    assert_eq!(path_from(None), None);
}

#[test]
fn a_dry_run_keeps_its_state_next_to_the_real_file_under_another_name() {
    let paths = ServerPaths::with_state(
        PathBuf::from("/t/d.sock"),
        PathBuf::from("/t/state/state.json"),
    );
    assert_eq!(paths.layout, PathBuf::from("/t/state/layout.json"));
    let dry = paths.clone().for_dry_run();
    assert_eq!(dry.socket, paths.socket);
    assert_eq!(dry.state, PathBuf::from("/t/state/state.json.dry-run"));
    assert_eq!(dry.layout, PathBuf::from("/t/state/layout.json.dry-run"));
}
