//! The real binary, end to end: main loop, socket, signals, config, shutdown.
//!
//! Every daemon started here runs with `--dry-run --no-hotkeys` on a socket, a state
//! file, and a config inside a fresh temp directory, so no window is moved, focused, or
//! closed, no hotkey is registered, and a daemon the user runs is left alone. A dry
//! run never asks for the Accessibility permission. Without that permission (the usual
//! case for a test run) the backend reads nothing at all.

#[cfg(test)]
mod lifecycle {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitStatus, Output, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    const BINARY: &str = env!("CARGO_BIN_EXE_micwm");
    /// The only way a daemon is ever started from this file.
    const SAFE_RUN: [&str; 5] = ["server", "run", "--dry-run", "--no-hotkeys", "--verbose"];
    const PATIENCE: Duration = Duration::from_secs(20);

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    /// A daemon in its own temp directory. Dropping it kills the process, by the handle
    /// it was started with, and deletes the directory.
    struct Daemon {
        dir: PathBuf,
        child: Child,
    }

    impl Daemon {
        fn start() -> Self {
            let unique = NEXT.fetch_add(1, Ordering::SeqCst);
            let name = format!("micwm-it-{}-{unique}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir_all(&dir).unwrap();
            let mut command = Command::new(BINARY);
            command.args(SAFE_RUN).stdin(Stdio::null());
            command.stdout(Stdio::null());
            command.stderr(fs::File::create(dir.join("daemon.log")).unwrap());
            point_at(&mut command, &dir);
            let child = command.spawn().unwrap();
            let daemon = Self { dir, child };
            daemon.wait_until("the socket exists", || daemon.socket().exists());
            daemon
        }

        fn socket(&self) -> PathBuf {
            self.dir.join("d.sock")
        }

        fn config(&self) -> PathBuf {
            self.dir.join("init.lua")
        }

        fn log(&self) -> String {
            fs::read_to_string(self.dir.join("daemon.log")).unwrap_or_default()
        }

        fn wait_until(&self, what: &str, done: impl Fn() -> bool) {
            let deadline = Instant::now() + PATIENCE;
            while !done() {
                assert!(
                    Instant::now() < deadline,
                    "gave up waiting until {what}; daemon log:\n{}",
                    self.log()
                );
                thread::sleep(Duration::from_millis(20));
            }
        }

        /// Runs the client against this daemon.
        fn cli(&self, args: &[&str]) -> Output {
            let mut command = Command::new(BINARY);
            command.args(args).stdin(Stdio::null());
            point_at(&mut command, &self.dir);
            command.output().unwrap()
        }

        fn ok(&self, args: &[&str]) -> String {
            let output = self.cli(args);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{args:?}: {stderr}");
            String::from_utf8(output.stdout).unwrap()
        }

        fn fails(&self, args: &[&str]) -> String {
            let output = self.cli(args);
            assert_eq!(output.status.code(), Some(1), "{args:?}");
            String::from_utf8(output.stderr).unwrap()
        }

        /// Waits for the process to end by itself.
        fn exit_status(&mut self) -> ExitStatus {
            let deadline = Instant::now() + PATIENCE;
            loop {
                if let Some(status) = self.child.try_wait().unwrap() {
                    return status;
                }
                assert!(
                    Instant::now() < deadline,
                    "the daemon did not exit; log:\n{}",
                    self.log()
                );
                thread::sleep(Duration::from_millis(20));
            }
        }

        fn assert_clean_exit(&mut self) {
            let status = self.exit_status();
            assert!(status.success(), "{status}; log:\n{}", self.log());
            assert!(!self.socket().exists(), "the socket is removed");
            let mut left = Vec::new();
            for entry in fs::read_dir(&self.dir).unwrap() {
                left.push(entry.unwrap().file_name().to_string_lossy().into_owned());
            }
            left.sort();
            // The layout stays for the next start; a dry run keeps its own. Whether it
            // was written depends on the permission: without it no window list comes.
            left.retain(|name| name != "init.lua" && name != "layout.json.dry-run");
            assert_eq!(
                left,
                vec!["daemon.log"],
                "no state file and no real layout file is left behind"
            );
            let log = self.log();
            assert!(log.contains("starting as a DRY RUN"), "{log}");
            assert!(log.trim_end().ends_with("stopped"), "{log}");
        }
    }

    impl Drop for Daemon {
        fn drop(&mut self) {
            // Only reached with a live process when a test failed half way.
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// Keeps a process away from the user's daemon, state, and config.
    fn point_at(command: &mut Command, dir: &Path) {
        command
            .env("MICWM_SOCKET", dir.join("d.sock"))
            .env("MICWM_STATE", dir.join("state.json"))
            .env("MICWM_CONFIG", dir.join("init.lua"))
            .env_remove("__CFBundleIdentifier");
    }

    #[track_caller]
    fn assert_contains(text: &str, part: &str) {
        assert!(text.contains(part), "`{part}` is missing in:\n{text}");
    }

    #[test]
    fn a_dry_run_answers_the_client_and_stops_cleanly_on_server_stop() {
        let mut daemon = Daemon::start();

        let status = daemon.ok(&["server", "status", "--json"]);
        assert_contains(&status, "\"dry_run\":true");
        assert_contains(&status, "\"hotkey_error\":\"off (--dry-run)\"");
        assert_contains(&status, "\"mode\":\"default\"");

        assert_contains(&daemon.ok(&["ls", "workspaces"]), "workspace:1  1     bsp");
        daemon.ok(&["workspace", "2"]);
        assert_contains(&daemon.ok(&["ls", "--json"]), "\"name\":\"2\"");
        assert_contains(&daemon.fails(&["mode", "nowhere"]), "micwm: ");

        // A second daemon on the same socket is refused and leaves the first alone.
        let second = daemon.cli(&SAFE_RUN);
        assert_eq!(second.status.code(), Some(1));
        let refusal = String::from_utf8_lossy(&second.stderr).into_owned();
        assert_contains(&refusal, "another micwm daemon is already running");

        daemon.ok(&["server", "stop"]);
        daemon.assert_clean_exit();
        assert_contains(
            &daemon.fails(&["server", "status"]),
            "the daemon is not running",
        );
    }

    #[test]
    fn reload_reports_a_broken_config_with_its_line_and_takes_a_fixed_one() {
        let mut daemon = Daemon::start();
        fs::write(
            daemon.config(),
            "local m = require('micwm')\nm.bind('alt-h', 'fcus left')\n",
        )
        .unwrap();
        let error = daemon.fails(&["reload"]);
        assert!(
            error.contains("init.lua:2: invalid command `fcus left`"),
            "{error}"
        );
        let status = daemon.ok(&["server", "status"]);
        assert!(status.contains("config         error: "), "{status}");

        let fixed = "local m = require('micwm')\nm.bind('alt-h', 'focus left')\n\
                     m.mode('resize', function() m.bind('escape', 'mode default') end)\n";
        fs::write(daemon.config(), fixed).unwrap();
        daemon.ok(&["reload"]);
        let status = daemon.ok(&["server", "status"]);
        assert!(status.contains("config         ok\n"), "{status}");
        daemon.ok(&["mode", "resize"]);

        daemon.ok(&["server", "stop"]);
        daemon.assert_clean_exit();
    }

    #[test]
    fn sigterm_sigint_and_sighup_stop_the_daemon_cleanly() {
        for signal in ["-TERM", "-INT", "-HUP"] {
            let mut daemon = Daemon::start();
            daemon.ok(&["server", "status"]);
            let pid = daemon.child.id().to_string();
            let sent = Command::new("kill").args([signal, &pid]).status().unwrap();
            assert!(sent.success(), "{signal}");
            daemon.assert_clean_exit();
            let log = daemon.log();
            assert!(log.contains("shutdown (signal)"), "{signal}: {log}");
        }
    }
}
