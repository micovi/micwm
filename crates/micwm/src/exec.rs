//! Runs the shell command lines of `exec`.
//!
//! A line runs with `/bin/sh -c` in the home folder, in a process group of its own so
//! that stopping the daemon leaves it running. The daemon does not wait for it: a
//! thread does, so it leaves no zombie, and logs what went wrong when it fails.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;

use crate::log;

/// The shell that runs `exec` lines.
const SHELL: &str = "/bin/sh";

/// At most this much of what a failed line wrote to stderr is logged.
const STDERR_LIMIT: u64 = 2048;

/// Starts `line` and returns at once.
///
/// # Errors
///
/// Why the shell could not be started.
pub fn run(line: &str) -> Result<(), String> {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    let child = spawn(Path::new(SHELL), line, &home)?;
    let owned = line.to_owned();
    thread::Builder::new()
        .name("exec".to_owned())
        .spawn(move || {
            if let Some(message) = outcome(child, &owned) {
                log::warn(&message);
            }
        })
        .map_err(|error| format!("cannot watch `{line}`: {error}"))?;
    Ok(())
}

fn spawn(shell: &Path, line: &str, dir: &Path) -> Result<Child, String> {
    Command::new(shell)
        .arg("-c")
        .arg(line)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", shell.display()))
}

/// Waits for the line to end. `None` when it succeeded; otherwise what to log, with
/// the start of what it wrote to stderr.
fn outcome(mut child: Child, line: &str) -> Option<String> {
    let mut stderr = String::new();
    if let Some(pipe) = child.stderr.take() {
        let mut limited = pipe.take(STDERR_LIMIT);
        let mut bytes = Vec::new();
        // Best effort: a line whose stderr cannot be read is still waited for.
        let _ = limited.read_to_end(&mut bytes);
        // Drain the rest so the line never blocks on a full pipe.
        let _ = io::copy(&mut limited.into_inner(), &mut io::sink());
        String::from_utf8_lossy(&bytes)
            .trim()
            .clone_into(&mut stderr);
    }
    let ended = match child.wait() {
        Ok(status) if status.success() => return None,
        Ok(status) => status.to_string(),
        Err(error) => format!("could not be waited for: {error}"),
    };
    if stderr.is_empty() {
        Some(format!("exec `{line}`: {ended}"))
    } else {
        Some(format!("exec `{line}`: {ended}: {stderr}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_here(line: &str) -> Option<String> {
        let child = spawn(Path::new(SHELL), line, Path::new("/")).unwrap();
        outcome(child, line)
    }

    #[test]
    fn a_line_that_succeeds_reports_nothing() {
        assert_eq!(run_here("true"), None);
    }

    #[test]
    fn a_failing_line_reports_its_status_and_stderr() {
        let message = run_here("echo oops >&2; exit 3").unwrap();
        assert!(
            message.starts_with("exec `echo oops >&2; exit 3`: "),
            "{message}"
        );
        assert!(message.contains("exit status: 3"), "{message}");
        assert!(message.ends_with(": oops"), "{message}");
    }

    #[test]
    fn a_silent_failure_reports_only_its_status() {
        assert_eq!(
            run_here("exit 1"),
            Some("exec `exit 1`: exit status: 1".to_owned())
        );
    }

    #[test]
    fn the_line_runs_in_the_given_folder_through_the_shell() {
        let message = run_here("pwd >&2; false").unwrap();
        assert!(message.ends_with(": /"), "{message}");
    }

    #[test]
    fn long_stderr_is_cut_and_does_not_block_the_line() {
        let message = run_here("yes x | head -c 100000 >&2; exit 2").unwrap();
        assert!(message.contains("exit status: 2"), "{message}");
        assert!(message.len() < 2200, "{}", message.len());
    }

    #[test]
    fn a_missing_shell_is_an_error() {
        let error = spawn(Path::new("/nonexistent/sh"), "true", Path::new("/")).unwrap_err();
        assert!(
            error.starts_with("cannot start /nonexistent/sh: "),
            "{error}"
        );
    }
}
