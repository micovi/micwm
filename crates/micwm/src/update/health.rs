//! An open socket is not evidence that the window manager finished startup.
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

use anyhow::{Context, Result, bail, ensure};
use micwm_ipc::{Reply, Request, StatusView};

use super::{bundle::BINARY, release::Version, transaction::private};
use crate::cli::client::{Client, ClientError};
use crate::sys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Probe(u32),
    Live,
    Trusted,
}

pub struct Expected<'a> {
    pub app: &'a Path,
    pub version: Version,
    pub mode: Mode,
    pub transaction: Option<u64>,
}

impl Expected<'_> {
    fn accepts(&self, status: &StatusView, peer: u32, exe: &Path) -> bool {
        if self.transaction.is_some() && self.transaction != status.update_boot {
            return false;
        }
        if status.pid != peer
            || status.version != self.version.to_string()
            || exe != self.app.join(BINARY)
        {
            return false;
        }
        match self.mode {
            Mode::Probe(pid) => pid == peer && status.dry_run,
            Mode::Live => !status.dry_run,
            Mode::Trusted => !status.dry_run && status.accessibility,
        }
    }

    pub fn ping(&self, socket: &Path) -> Result<u32> {
        let mut client = Client::connect(socket)?;
        client.probe_timeout()?;
        let peer = client.update_peer()?;
        let Reply::Status(view) = client.request(&Request::Status)?.into_result()? else {
            bail!("missing daemon status")
        };
        let exe = sys::executable(peer).context("cannot identify daemon")?;
        ensure!(self.accepts(&view, peer, &exe), "unexpected daemon");
        Ok(peer)
    }

    pub fn wait(&self, socket: &Path, mut probe: Option<&mut Child>) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(30);
        confirm_start(
            || {
                if let Some(child) = probe.as_mut() {
                    ensure!(child.try_wait()?.is_none(), "startup probe exited early");
                }
                Ok(self.ping(socket).ok())
            },
            |pause| {
                thread::sleep(pause);
                Instant::now() < deadline
            },
        )
        .with_context(|| format!("checking startup of micwm {}", self.version))
    }
}

// A socket can appear before startup finishes. Once the daemon has answered,
// a crash followed by a fast launchd respawn must still fail the trial.
fn confirm_start(
    mut status: impl FnMut() -> Result<Option<u32>>,
    mut wait: impl FnMut(Duration) -> bool,
) -> Result<()> {
    let pid = loop {
        if let Some(pid) = status()? {
            break pid;
        }
        ensure!(wait(Duration::from_millis(150)), "startup timed out");
    };
    ensure!(wait(Duration::from_secs(2)), "startup timed out");
    let next = status()?.context("daemon failed during trial")?;
    ensure!(pid == next, "daemon restarted during trial");
    Ok(())
}

pub fn absent(socket: &Path) -> Result<()> {
    match Client::connect(socket) {
        Err(ClientError::NotRunning(_)) => Ok(()),
        Ok(_) => bail!("a daemon is already running"),
        Err(error) => Err(error.into()),
    }
}

pub fn stop_candidate(socket: &Path, expected: &Expected<'_>) -> Result<()> {
    let pid = expected.ping(socket)?;
    let mut client = Client::connect(socket)?;
    ensure!(client.update_peer()? == pid, "daemon changed before stop");
    client.request(&Request::Stop)?.into_result()?;
    Ok(())
}

pub fn runtime() -> Result<PathBuf> {
    let dir = sys::user_temp_dir()
        .context("missing user temp directory")?
        .join("micwm-updates");
    private(&dir)?;
    Ok(dir)
}

pub fn probe(app: &Path, version: Version) -> Result<()> {
    let dir = runtime()?.join(format!("{:016x}", sys::operation_id()));
    fs::DirBuilder::new().create(&dir)?;
    let socket = dir.join("s");
    let child = Command::new(app.join(BINARY))
        .args(["server", "run", "--dry-run", "--no-hotkeys"])
        .env("MICWM_SOCKET", &socket)
        .env("MICWM_STATE", dir.join("state"))
        .env("MICWM_CONFIG", dir.join("config"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let result = child
        .context("starting isolated probe")
        .and_then(|mut process| {
            let expected = Expected {
                app,
                version,
                mode: Mode::Probe(process.id()),
                transaction: None,
            };
            let result = probe_child(&expected, &socket, &mut process);
            if result.is_err() {
                let _ = process.kill();
                let _ = process.wait();
            }
            result
        });
    let _ = fs::remove_dir_all(dir);
    result
}

fn probe_child(expected: &Expected<'_>, socket: &Path, child: &mut Child) -> Result<()> {
    expected.wait(socket, Some(child))?;
    stop_candidate(socket, expected)?;
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "isolated probe failed");
            return Ok(());
        }
        ensure!(Instant::now() < end, "isolated probe did not exit");
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_start_must_settle_before_the_deadline() -> Result<()> {
        let mut responses = [None, None, Some(11), Some(11)].into_iter();
        let mut waits = Vec::new();
        confirm_start(
            || responses.next().context("unexpected retry"),
            |d| {
                waits.push(d);
                true
            },
        )?;
        ensure!(waits == [150, 150, 2000].map(Duration::from_millis));
        ensure!(confirm_start(|| Ok(None), |_| false).is_err());
        ensure!(confirm_start(|| Ok(Some(2)), |_| false).is_err());
        ensure!(confirm_start(|| bail!("exited"), |_| true).is_err());
        for last in [None, Some(10)] {
            let mut replies = [Some(9), last].into_iter();
            ensure!(
                confirm_start(|| replies.next().context("unexpected retry"), |_| true).is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn exact_process_version_mode_and_permission_are_required() -> Result<()> {
        let app = Path::new("/app");
        let binary = app.join(BINARY);
        let mut status = StatusView {
            update_boot: None,
            pid: 8,
            version: "1.2.3".into(),
            accessibility: true,
            mode: "default".into(),
            locked: false,
            config_error: None,
            hotkey_error: None,
            dry_run: false,
            ax_timeouts: 0,
            ax_failures: 0,
            ax_recent_failures: vec![],
        };
        let mut expected = Expected {
            app,
            version: "1.2.3".parse()?,
            mode: Mode::Trusted,
            transaction: Some(71),
        };
        anyhow::ensure!(!expected.accepts(&status, 8, &binary));
        status.update_boot = Some(71);
        anyhow::ensure!(expected.accepts(&status, 8, &binary));
        anyhow::ensure!(!expected.accepts(&status, 7, &binary));
        anyhow::ensure!(!expected.accepts(&status, 8, app));
        status.accessibility = false;
        anyhow::ensure!(!expected.accepts(&status, 8, &binary));
        expected.mode = Mode::Live;
        anyhow::ensure!(expected.accepts(&status, 8, &binary));
        expected.mode = Mode::Probe(8);
        anyhow::ensure!(!expected.accepts(&status, 8, &binary));
        status.dry_run = true;
        anyhow::ensure!(expected.accepts(&status, 8, &binary));
        status.version = "1.2.2".into();
        anyhow::ensure!(!expected.accepts(&status, 8, &binary));
        Ok(())
    }
}
