//! Run one fixed system tool with a bounded pipe and deadline.
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Copy)]
pub enum Pipe {
    Output,
    Diagnostic,
}

pub fn run(command: &mut Command, pipe: Pipe, limit: u64, seconds: u64) -> Result<Vec<u8>> {
    run_with(command, pipe, (limit, seconds), None)
}

/// The most a tool may be given on stdin: it is written before the output is read,
/// so it has to fit the pipe's buffer (16 KiB on macOS) and never block.
pub const INPUT_LIMIT: usize = 16 << 10;

/// Like [`run`], with `input` on the tool's stdin instead of `/dev/null`.
pub fn run_input(command: &mut Command, input: &[u8], limit: u64, seconds: u64) -> Result<Vec<u8>> {
    ensure!(input.len() <= INPUT_LIMIT, "input exceeds size limit");
    run_with(command, Pipe::Output, (limit, seconds), Some(input))
}

fn run_with(
    command: &mut Command,
    pipe: Pipe,
    (limit, seconds): (u64, u64),
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let program = command.get_program().to_string_lossy().into_owned();
    command
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (reader, writer) = std::io::pipe()?;
    if let Pipe::Diagnostic = pipe {
        command.stderr(writer.try_clone()?);
    }
    command.stdout(writer);
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let spawned = command.spawn();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = spawned.with_context(|| format!("starting {program}"))?;
    let result = feed(&mut child, input)
        .and_then(|()| collect(&mut child, reader, limit, Duration::from_secs(seconds)));
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result.with_context(|| format!("running {program}"))
}

/// Writes the input and closes stdin, so the tool sees its end.
fn feed(child: &mut std::process::Child, input: Option<&[u8]>) -> Result<()> {
    let Some(input) = input else { return Ok(()) };
    let mut stdin = child.stdin.take().context("missing stdin")?;
    stdin.write_all(input).context("writing the input")
}

fn collect(
    child: &mut std::process::Child,
    pipe: std::io::PipeReader,
    limit: u64,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("micwm-read".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = pipe.take(limit + 1).read_to_end(&mut bytes);
            let _ = tx.send(read.map(|_| bytes));
        })?;
    let bytes = rx.recv_timeout(timeout).context("tool timed out")??;
    ensure!(bytes.len() as u64 <= limit, "response exceeds size limit");
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "tool exited with {status}");
            return Ok(bytes);
        }
        ensure!(Instant::now() < deadline, "tool timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

pub enum Resource {
    Metadata,
    Checksum,
    Archive,
}

pub trait Fetch {
    fn get(&self, url: &str, kind: Resource) -> Result<Vec<u8>>;
}

pub struct Curl;
impl Fetch for Curl {
    fn get(&self, url: &str, kind: Resource) -> Result<Vec<u8>> {
        let (limit, seconds) = match kind {
            Resource::Metadata => (1 << 20, 15),
            Resource::Checksum => (1024, 15),
            Resource::Archive => (64 << 20, 120),
        };
        let mut command = Command::new("/usr/bin/curl");
        command.args([
            "--disable",
            "--silent",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            &seconds.to_string(),
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            concat!("micwm/", env!("CARGO_PKG_VERSION")),
            "--write-out",
            "%{http_code}",
        ]);
        if let Resource::Archive | Resource::Checksum = kind {
            command.args(["--location", "--max-redirs", "4"]);
        }
        let bytes = run(
            command.arg("--url").arg(url),
            Pipe::Output,
            limit + 3,
            seconds + 1,
        )
        .context("HTTPS download failed (check network, TLS or response size)")?;
        http(bytes)
    }
}

fn http(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    let len = bytes.len().checked_sub(3).context("missing HTTP status")?;
    match &bytes[len..] {
        b"200" => {
            bytes.truncate(len);
            Ok(bytes)
        }
        b"404" => {
            bail!("No public release or asset is available. The repository may still be private.")
        }
        b"403" | b"429" => bail!("GitHub denied or rate-limited the request, try again later"),
        code => {
            ensure!(code.iter().all(u8::is_ascii_digit), "invalid HTTP status");
            bail!("GitHub returned HTTP {}", std::str::from_utf8(code)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_errors_hide_the_body() -> Result<()> {
        anyhow::ensure!(http(b"abc200".to_vec())? == b"abc");
        for code in ["404", "403", "429", "502", "301", "bad"] {
            let error = http(format!("secret{code}").into_bytes())
                .err()
                .context("HTTP failure")?;
            anyhow::ensure!(!error.to_string().contains("secret"));
        }
        anyhow::ensure!(http(vec![]).is_err());
        Ok(())
    }
    #[test]
    fn tool_limits_and_exit_status() -> Result<()> {
        anyhow::ensure!(run(Command::new("/bin/echo").arg("a"), Pipe::Output, 2, 2)? == b"a\n");
        anyhow::ensure!(run(Command::new("/bin/echo").arg("aa"), Pipe::Output, 2, 2).is_err());
        anyhow::ensure!(run(Command::new("/bin/sleep").arg("1"), Pipe::Output, 2, 0).is_err());
        anyhow::ensure!(run(&mut Command::new("/usr/bin/false"), Pipe::Diagnostic, 10, 1).is_err());
        anyhow::ensure!(run(&mut Command::new("/no-such-tool"), Pipe::Output, 1, 1).is_err());
        Ok(())
    }
    #[test]
    fn input_reaches_stdin_and_is_bounded() -> Result<()> {
        anyhow::ensure!(run_input(&mut Command::new("/bin/cat"), b"[1]", 8, 2)? == b"[1]");
        let big = vec![b'a'; INPUT_LIMIT + 1];
        anyhow::ensure!(run_input(&mut Command::new("/bin/cat"), &big, 8, 2).is_err());
        anyhow::ensure!(run_input(&mut Command::new("/no-such-tool"), b"x", 8, 2).is_err());
        Ok(())
    }
}
