//! An installer is another invocation of the old executable. Its stdin is a
//! private full-duplex Unix socket inherited from the authorizing process.
mod lifecycle;
use std::io::{self, BufReader};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, Stdio};
use std::time::Duration;
use std::{fs, thread};

use anyhow::{Context, Result, bail, ensure};
use micwm_ipc::{Distribution, UpdateOutcome, UpdateView, read_message, write_message};
use serde::{Deserialize, Serialize};

use super::operation::Operation;
use super::release::Version;
use super::tools::Curl;
use super::transaction::{Journal, Lock};
use super::{archive, bundle, health, operation, transaction};
use crate::{log, sys};

pub const INTERNAL: &str = "--micwm-update-helper";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Origin {
    Stopped,
    Running { caller: Option<u32>, grant: bool },
}

#[derive(Debug, Serialize, Deserialize)]
struct Authorization {
    operation: Operation,
    origin: Origin,
    offer: Option<String>,
    parent: u32,
    args: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Restart {
    Exec,
    Respawn,
    HandOff,
}

/// The progress line while the archive downloads.
pub const DOWNLOADING: &str = "Downloading update…";
/// The progress line while the download is checked.
pub const VERIFYING: &str = "Verifying update…";

/// The stage a progress line starts, as telemetry names it.
pub fn stage(progress: &str) -> &'static str {
    match progress {
        DOWNLOADING => "download",
        VERIFYING => "verify",
        _ => "install",
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Notice {
    Progress(String),
    Ready,
    Restart(Restart),
    Done,
}

#[derive(Debug)]
pub struct Session {
    channel: BufReader<UnixStream>,
    exe: PathBuf,
    child: Option<Child>,
}

impl Session {
    pub fn start(operation: Operation, origin: Origin, offer: Option<String>) -> Result<Self> {
        let app = bundle::current()?;
        bundle::eligible(&app)?;
        health::runtime()?;
        bundle::verify(&bundle::Mac, &app, Version::current()?)?;
        let exe = app.join(bundle::BINARY);
        let (reader, child) = UnixStream::pair()?;
        reader.set_read_timeout(Some(Duration::from_secs(300)))?;
        reader.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut channel = BufReader::new(reader);
        let args = std::env::args_os()
            .skip(1)
            .map(|arg| {
                arg.into_string()
                    .map_err(|_| anyhow::anyhow!("non-UTF-8 argument"))
            })
            .collect::<Result<_>>()?;
        let auth = Authorization {
            operation,
            origin,
            offer,
            parent: process::id(),
            args,
        };
        let child = Command::new(&exe)
            .arg(INTERNAL)
            .stdin(Stdio::from(OwnedFd::from(child)))
            .process_group(0)
            .spawn()
            .context("starting the installer")?;
        write_message(channel.get_mut(), &auth)?;
        Ok(Self {
            channel,
            exe,
            child: Some(child),
        })
    }

    pub fn next(&mut self) -> Result<Notice> {
        read_message(&mut self.channel)?.context("installer disconnected")
    }

    // Only after the socket, hotkeys and window system have been released.
    pub fn restart(mut self, saved: bool) -> Result<()> {
        self.channel
            .get_mut()
            .set_read_timeout(Some(Duration::from_secs(60)))?;
        let result = write_message(self.channel.get_mut(), &saved)
            .map_err(anyhow::Error::from)
            .and_then(|()| self.next());
        match result {
            Ok(Notice::Restart(plan)) => {
                use crate::wiring::restart::{RestartPlan, with_plan};
                return match plan {
                    Restart::Exec => with_plan(&self.exe, RestartPlan::Exec),
                    Restart::Respawn => with_plan(&self.exe, RestartPlan::Launchd),
                    Restart::HandOff => Ok(()),
                };
            }
            Ok(Notice::Done) => {}
            Ok(Notice::Ready | Notice::Progress(_)) => log::warn("unexpected update response"),
            Err(e) => operation::report_error(&e),
        }
        crate::wiring::restart::at(&self.exe)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = thread::Builder::new()
                .name("micwm-reap".into())
                .spawn(move || {
                    let _ = child.wait();
                });
        }
    }
}

struct Installer {
    auth: Authorization,
    channel: BufReader<UnixStream>,
    app: PathBuf,
    socket: PathBuf,
}

pub fn helper() -> Result<()> {
    let stream = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut channel = BufReader::new(stream);
    let auth: Authorization =
        read_message(&mut channel)?.context("missing update authorization")?;
    let app = bundle::current()?;
    let pid = i32::try_from(process::id())?;
    ensure!(
        sys::parent_pid(pid) == Some(i32::try_from(auth.parent)?)
            && sys::executable(auth.parent) == Some(app.join(bundle::BINARY)),
        "invalid updater parent"
    );
    let socket = crate::server::ServerPaths::socket_for_current_user();
    let mut install = Installer {
        auth,
        channel,
        app,
        socket,
    };
    let result = install.perform();
    if let Err(e) = &result {
        operation::report_error(e);
    }
    install.auth.operation.publish(result)?;
    let _ = install.send(&Notice::Done);
    Ok(())
}

impl Installer {
    fn send(&mut self, notice: &Notice) -> Result<()> {
        Ok(write_message(self.channel.get_mut(), notice)?)
    }

    fn perform(&mut self) -> Result<UpdateView> {
        bundle::eligible(&self.app)?;
        let lock = Lock::acquire(&self.app)?;
        ensure!(
            lock.record()?.is_none(),
            "pending transaction, recover it first"
        );
        let launch = self.launch()?;
        let current = Version::current()?;
        let identity = bundle::verify(&bundle::Mac, &self.app, current)?;
        let mut view = operation::check(&Curl)?;
        ensure!(
            view.method == Distribution::Direct,
            "installation ownership changed"
        );
        if let Some(offer) = &self.auth.offer {
            ensure!(
                offer == &view.latest,
                "The release changed. Review the new version before installing."
            );
        }
        let version: Version = view.latest.parse()?;
        if version <= current {
            return Ok(view);
        }
        self.send(&Notice::Progress(DOWNLOADING.into()))?;
        let bytes = archive::download(&Curl, version)?;
        self.send(&Notice::Progress(VERIFYING.into()))?;
        let id = self.auth.operation.id;
        let dir = lock.stage(id);
        ensure!(!dir.try_exists()?, "update stage already exists");
        transaction::private(&dir)?;
        let result = self
            .prepare(&dir, &bytes, version, &identity)
            .and_then(|()| {
                ensure!(launch == self.launch()?, "launch context changed");
                Ok(())
            });
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
        let mut record = lock.prepare(id, current.to_string(), version.to_string())?;
        if let Origin::Running { .. } = self.auth.origin {
            match self.ready() {
                Ok(true) => {}
                Ok(false) => {
                    self.send(&Notice::Restart(launch.restart()))?;
                    launch.start_idle()?;
                    lock.finish(&record)?;
                    bail!("clean shutdown failed, keeping the previous version")
                }
                Err(error) => {
                    lock.finish(&record)?;
                    return Err(error.context("update cancelled before the exchange"));
                }
            }
        }
        let result = self.exchange(&lock, &mut record, &launch, version);
        if let Err(error) = result {
            return self.revert(&lock, &record, &launch, &error);
        }
        if let Err(error) = lock.finish(&record) {
            operation::report_error(&error);
        }
        view.outcome = UpdateOutcome::Installed;
        Ok(view)
    }

    fn prepare(
        &self,
        dir: &Path,
        bytes: &[u8],
        version: Version,
        old: &bundle::Identity,
    ) -> Result<()> {
        archive::extract(bytes, dir)?;
        let candidate = dir.join("micwm.app");
        bundle::candidate(&bundle::Mac, &candidate, version, old)?;
        health::probe(&candidate, version)?;
        bundle::eligible(&self.app)?;
        let active = bundle::verify(&bundle::Mac, &self.app, Version::current()?)?;
        ensure!(&active == old, "installed identity changed");
        bundle::candidate(&bundle::Mac, &candidate, version, old)
    }

    fn ready(&mut self) -> Result<bool> {
        self.send(&Notice::Ready)?;
        read_message(&mut self.channel)?.context("handoff cancelled")
    }

    fn exchange(
        &mut self,
        lock: &Lock,
        record: &mut Journal,
        launch: &lifecycle::Launch,
        version: Version,
    ) -> Result<()> {
        bundle::eligible(&self.app)?;
        health::absent(&self.socket)?;
        let id = record.id;
        lock.trial(record, || {
            if let Origin::Running { .. } = self.auth.origin {
                self.send(&Notice::Restart(launch.restart()))?;
                launch.start_idle()?;
            }
            launch.confirm(&self.app, &self.socket, version, id)
        })
    }

    fn revert(
        &mut self,
        lock: &Lock,
        record: &Journal,
        launch: &lifecycle::Launch,
        error: &anyhow::Error,
    ) -> Result<UpdateView> {
        let stage = lock.stage(record.id);
        let result = self.restore(lock, record, launch);
        if let Err(why) = result {
            bail!(
                "{error:#}. Recovery incomplete: {why:#}. Keep {} and {}",
                self.app.display(),
                stage.display()
            );
        }
        lock.finish(record)?;
        bail!("{error:#}. The previous version was retained or restored")
    }

    fn restore(&mut self, lock: &Lock, record: &Journal, launch: &lifecycle::Launch) -> Result<()> {
        lock.restore(record, verify_backup)?;
        if let Origin::Running { .. } = self.auth.origin {
            let _ = self.send(&Notice::Restart(launch.restart()));
        }
        launch.restore(&self.app, &self.socket, &self.auth, record)
    }
}

pub fn startup() -> Result<transaction::Startup> {
    let Ok(app) = bundle::current() else {
        return Ok(transaction::Startup::Normal);
    };
    ensure!(
        !app.iter().any(|part| part == transaction::WORK),
        "recovery copy, use update recover"
    );
    reconcile(&app)
}

fn verify_backup(backup: &Path, record: &Journal) -> Result<()> {
    bundle::verify(&bundle::Mac, backup, record.original.parse()?)?;
    Ok(())
}

fn reconcile(app: &Path) -> Result<transaction::Startup> {
    transaction::recover(app, |backup, record| {
        health::absent(&crate::server::ServerPaths::socket_for_current_user())?;
        bundle::eligible(app)?;
        verify_backup(backup, record)
    })
}

pub fn recover_backup() -> Result<()> {
    let app = bundle::current()?;
    let stage = app.parent().context("not a recovery copy")?;
    let work = stage.parent().context("missing update directory")?;
    ensure!(
        work.ends_with(transaction::WORK),
        "use the retained recovery copy"
    );
    let target = work
        .parent()
        .context("missing install directory")?
        .join("micwm.app");
    let lock = Lock::acquire(&target)?;
    let journal = lock.record()?.context("no pending transaction")?;
    ensure!(lock.stage(journal.id) == stage, "wrong recovery copy");
    ensure!(
        lock.position(&journal)? == transaction::Position::Trial,
        "nothing to revert"
    );
    health::absent(&crate::server::ServerPaths::socket_for_current_user())?;
    bundle::eligible(&target)?;
    lock.restore(&journal, verify_backup)?;
    lock.finish(&journal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Shutdown;

    #[test]
    fn progress_names_the_stage_for_telemetry() {
        assert_eq!(stage(DOWNLOADING), "download");
        assert_eq!(stage(VERIFYING), "verify");
        assert_eq!(stage("Installing…"), "install");
    }

    #[test]
    fn handoff_requires_an_explicit_successful_shutdown() -> Result<()> {
        for saved in [Some(false), Some(true), None] {
            let (mut client, stream) = UnixStream::pair()?;
            if let Some(answer) = saved {
                write_message(&mut client, &answer)?;
            }
            client.shutdown(Shutdown::Write)?;
            let mut installer = Installer {
                auth: Authorization {
                    operation: Operation::new(1),
                    parent: 1,
                    offer: None,
                    origin: Origin::Running {
                        caller: None,
                        grant: true,
                    },
                    args: vec![],
                },
                channel: BufReader::new(stream),
                app: PathBuf::new(),
                socket: PathBuf::new(),
            };
            let result = installer.ready();
            let Some(Notice::Ready) = read_message(&mut BufReader::new(client))? else {
                bail!("expected a handoff request")
            };
            ensure!(result.ok() == saved);
        }
        Ok(())
    }
}
