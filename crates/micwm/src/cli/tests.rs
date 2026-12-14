//! The client's behavior without a daemon. Runs against a daemon are in
//! `server::tests`.

use anyhow::bail;

use super::*;
use crate::testing::TempDir;

fn fail_to_serve() -> anyhow::Result<()> {
    bail!("no backend")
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

const UNWIRED: Seams<'static> = Seams {
    server: &fail_to_serve,
    dump_window: None,
};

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
            err.ends_with("start it with `micwm server run`\n"),
            "{line}"
        );
    }
}

#[test]
fn server_run_goes_through_the_seam() {
    let (code, _, err) = run_offline("server run", UNWIRED);
    assert_eq!((code, err.as_str()), (EXIT_FAILURE, "micwm: no backend\n"));
    let wired = Seams {
        server: &|| Ok(()),
        dump_window: None,
    };
    assert_eq!(run_offline("server run", wired).0, 0);
}

#[test]
fn dump_window_goes_through_the_seam_or_says_it_is_not_available() {
    let (code, out, err) = run_offline("debug dump-window", UNWIRED);
    assert_eq!(code, EXIT_FAILURE);
    assert_eq!(out, "");
    assert_eq!(
        err,
        "micwm: debug dump-window is not available: this build has no window system backend\n"
    );
    let wired = Seams {
        server: &fail_to_serve,
        dump_window: Some(&dump),
    };
    let (code, out, _) = run_offline("debug dump-window 412", wired);
    assert_eq!((code, out.as_str()), (0, "{\"pid\":412}\n"));
    let (code, _, err) = run_offline("debug dump-window", wired);
    assert_eq!(
        (code, err.as_str()),
        (EXIT_FAILURE, "micwm: no window under the pointer\n")
    );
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
