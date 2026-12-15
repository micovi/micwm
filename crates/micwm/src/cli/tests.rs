//! The client's behavior without a daemon. Runs against a daemon are in
//! `server::tests`.

use anyhow::bail;

use super::*;
use crate::cli::args::{Place, ServiceCommand};
use crate::testing::TempDir;

fn fail_to_serve(_: RunOptions) -> anyhow::Result<()> {
    bail!("no backend")
}

fn windows(format: Format) -> Result<String, String> {
    match format {
        Format::Human => Ok("ID  APP\n".to_owned()),
        Format::Json => Err("the Accessibility permission is not granted".to_owned()),
    }
}

fn dump(args: &[String]) -> Result<String, String> {
    match args.first() {
        Some(pid) => Ok(format!("{{\"pid\":{pid}}}")),
        None => Err("no window under the pointer".to_owned()),
    }
}

/// Runs the client against a socket path where nothing listens.
fn run_offline(line: &str, seams: Seams<'_>) -> (u8, String, String) {
    let dir = TempDir::new();
    let context = Context {
        socket: dir.path().join("d.sock"),
        pid: 1,
        seams,
    };
    let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(&args, &context, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn no_start(_socket: &std::path::Path) -> Result<String, String> {
    Err("not wired in tests".to_owned())
}

#[expect(clippy::unnecessary_wraps, reason = "the signature of the seam")]
fn onboarding(place: Place) -> Result<String, String> {
    match place {
        Place::Auto => Ok("shown".to_owned()),
        Place::Here => Ok("shown here".to_owned()),
    }
}

fn service(command: ServiceCommand) -> Result<Report, String> {
    let state = crate::service::State {
        installed: true,
        loaded: true,
        pid: Some(7),
        plist: PathBuf::from("/h/a.plist"),
    };
    match command {
        ServiceCommand::Install => Ok(Report {
            message: "installed".to_owned(),
            state,
        }),
        ServiceCommand::Status => Ok(Report {
            message: "line 1\nline 2".to_owned(),
            state,
        }),
        ServiceCommand::Uninstall => Err("cannot remove /h/a.plist".to_owned()),
    }
}

#[expect(clippy::unnecessary_wraps, reason = "the signature of the seam")]
fn open() -> Result<String, String> {
    Ok("opened".to_owned())
}

const UNWIRED: Seams<'static> = Seams {
    server: &fail_to_serve,
    start: &no_start,
    list_windows: &windows,
    dump_window: &dump,
    onboarding: &onboarding,
    service: &service,
    open: &open,
};

#[test]
fn update_error_is_one_json_line_and_bad_usage_is_two() -> anyhow::Result<()> {
    let (code, out, err) = run_offline("update install --json", UNWIRED);
    anyhow::ensure!(code == EXIT_FAILURE);
    anyhow::ensure!(out.lines().count() == 1);
    anyhow::ensure!(micwm_ipc::decode::<Response>(&out)?.into_result().is_err());
    anyhow::ensure!(err.contains("official micwm.app"));
    anyhow::ensure!(run_offline("update beta", UNWIRED).0 == EXIT_USAGE);
    Ok(())
}

#[test]
fn help_and_version_need_no_daemon() {
    let (code, out, err) = run_offline("--help", UNWIRED);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.starts_with("micwm - a minimalist tiling window manager"));
    let (code, out, _) = run_offline("--version", UNWIRED);
    assert_eq!(code, 0);
    assert_eq!(out, format!("micwm {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn a_bad_command_line_exits_with_two_and_a_hint() {
    let (code, out, err) = run_offline("ls doors", UNWIRED);
    assert_eq!(code, EXIT_USAGE);
    assert_eq!(out, "");
    assert_eq!(
        err,
        "micwm: `ls` takes `windows`, `workspaces`, or nothing\nTry `micwm --help`.\n"
    );
}

#[test]
fn every_daemon_request_says_clearly_when_the_daemon_is_not_running() {
    for line in [
        "focus left",
        "ls",
        "inspect focused",
        "whoami",
        "events",
        "sync",
        "reload",
        "server status",
        "server stop",
        "--json ls",
    ] {
        let (code, out, err) = run_offline(line, UNWIRED);
        assert_eq!(code, EXIT_FAILURE, "{line}");
        assert_eq!(out, "", "{line}");
        assert!(
            err.starts_with("micwm: the daemon is not running"),
            "{line}: {err}"
        );
        assert!(
            err.ends_with("start it with `micwm server start`\n"),
            "{line}"
        );
    }
}

#[test]
fn server_run_goes_through_the_seam_with_its_options() {
    let (code, _, err) = run_offline("server run", UNWIRED);
    assert_eq!((code, err.as_str()), (EXIT_FAILURE, "micwm: no backend\n"));
    let seen = std::cell::Cell::new(None);
    let record = |options: RunOptions| {
        seen.set(Some(options));
        Ok(())
    };
    let wired = Seams {
        server: &record,
        ..UNWIRED
    };
    assert_eq!(run_offline("server run --dry-run -v", wired).0, 0);
    assert_eq!(
        seen.get(),
        Some(RunOptions {
            writes: args::Writes::DryRun,
            hotkeys: args::HotkeyMode::Off,
            verbosity: args::Verbosity::Verbose,
        })
    );
}

#[test]
fn the_debug_commands_go_through_their_seams_without_a_daemon() {
    let (code, out, _) = run_offline("debug dump-window 412", UNWIRED);
    assert_eq!((code, out.as_str()), (0, "{\"pid\":412}\n"));
    let (code, _, err) = run_offline("debug dump-window", UNWIRED);
    assert_eq!(
        (code, err.as_str()),
        (EXIT_FAILURE, "micwm: no window under the pointer\n")
    );
    let (code, out, _) = run_offline("debug windows", UNWIRED);
    assert_eq!((code, out.as_str()), (0, "ID  APP\n"));
    let (code, out, err) = run_offline("debug windows --json", UNWIRED);
    assert_eq!((code, out.as_str()), (EXIT_FAILURE, ""));
    assert_eq!(err, "micwm: the Accessibility permission is not granted\n");
}

#[test]
fn only_a_start_without_arguments_and_terminal_is_the_app_opened() {
    assert!(opened_as_app(&[], false));
    assert!(!opened_as_app(&[], true));
    let ls = vec!["ls".to_owned()];
    assert!(!opened_as_app(&ls, false));
    assert!(!opened_as_app(&ls, true));
}

#[test]
fn service_prints_the_report_or_its_state_as_json() {
    let (code, out, err) = run_offline("service install", UNWIRED);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "installed\n", ""));
    let (code, out, _) = run_offline("service status", UNWIRED);
    assert_eq!((code, out.as_str()), (0, "line 1\nline 2\n"));
    let (code, out, _) = run_offline("service status --json", UNWIRED);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "{\"installed\":true,\"loaded\":true,\"pid\":7,\"plist\":\"/h/a.plist\"}\n"
    );
}

#[test]
fn a_failed_service_command_exits_one() {
    for line in ["service uninstall", "service uninstall --json"] {
        let (code, out, err) = run_offline(line, UNWIRED);
        assert_eq!(
            (code, out.as_str(), err.as_str()),
            (EXIT_FAILURE, "", "micwm: cannot remove /h/a.plist\n"),
            "{line}"
        );
    }
}

#[test]
fn the_app_opened_runs_its_seam() {
    let context = Context {
        socket: PathBuf::from("/nonexistent/d.sock"),
        pid: 1,
        seams: UNWIRED,
    };
    let open = Invocation {
        action: Action::Open,
        format: Format::Human,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(finish(execute(&open, &context, &mut out), &mut err), 0);
    assert_eq!(String::from_utf8(out).unwrap(), "opened\n");
    let failing = Context {
        seams: Seams {
            open: &|| Err("no".to_owned()),
            ..UNWIRED
        },
        ..context
    };
    let mut out = Vec::new();
    assert_eq!(
        finish(execute(&open, &failing, &mut out), &mut err),
        EXIT_FAILURE
    );
    assert_eq!(String::from_utf8(err).unwrap(), "micwm: no\n");
}

struct ClosedPipe;

impl Write for ClosedPipe {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FullDisk;

impl Write for FullDisk {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::StorageFull))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_reader_that_went_away_is_not_an_error_and_other_write_failures_are() {
    let context = Context {
        socket: PathBuf::from("/nonexistent/d.sock"),
        pid: 1,
        seams: UNWIRED,
    };
    let args = vec!["--help".to_owned()];
    let mut err = Vec::new();
    assert_eq!(run(&args, &context, &mut ClosedPipe, &mut err), 0);
    assert_eq!(run(&args, &context, &mut FullDisk, &mut err), EXIT_FAILURE);
    let err = String::from_utf8(err).unwrap();
    assert!(err.starts_with("micwm: cannot write the answer:"), "{err}");
}

#[test]
fn onboarding_prints_what_the_seam_says() {
    let (code, out, err) = run_offline("onboarding", UNWIRED);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "shown\n", ""));
    let (code, out, err) = run_offline("onboarding --here", UNWIRED);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "shown here\n", ""));
}

#[test]
fn onboarding_with_nothing_to_say_prints_nothing() {
    let quiet = Seams {
        onboarding: &|_| Ok(String::new()),
        ..UNWIRED
    };
    let (code, out, err) = run_offline("onboarding", quiet);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "", ""));
}

#[test]
fn onboarding_failure_exits_one() {
    let failing = Seams {
        onboarding: &|_| Err("no window".to_owned()),
        ..UNWIRED
    };
    let (code, out, err) = run_offline("onboarding", failing);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (1, "", "micwm: no window\n")
    );
}
