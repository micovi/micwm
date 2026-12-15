//! Capture the launcher before the old daemon relinquishes its socket.
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

use super::{Installer, Journal, Origin, Version, bundle, health, sys};
use crate::cli::BUNDLE_ID;
use crate::update::tools::{Pipe, run};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Launch {
    Stopped,
    Agent(String, health::Mode),
    Direct(health::Mode),
    Idle(String, PathBuf, health::Mode),
}

impl Installer {
    pub(super) fn launch(&self) -> Result<Launch> {
        let parent = self.auth.parent;
        let exe = self.app.join(bundle::BINARY);
        let mut allowed = vec![parent, process::id()];
        let job = format!("gui/{}/{BUNDLE_ID}", sys::current_uid());
        let plan = match self.auth.origin {
            Origin::Stopped => {
                health::absent(&self.socket)?;
                check_stopped(&job, &exe)?;
                Launch::Stopped
            }
            Origin::Running { grant, caller } => {
                if let Some(pid) = caller {
                    allowed.push(pid);
                }
                let mode = if grant {
                    health::Mode::Trusted
                } else {
                    health::Mode::Live
                };
                let mut client = crate::cli::client::Client::connect(&self.socket)?;
                ensure!(
                    client.update_peer()? == parent,
                    "daemon changed before install"
                );
                let micwm_ipc::Reply::Status(status) =
                    client.request(&micwm_ipc::Request::Status)?.into_result()?
                else {
                    bail!("no status")
                };
                ensure!(
                    !status.dry_run && status.pid == parent,
                    "live daemon required"
                );
                running(job, &exe, parent, mode)?
            }
        };
        for pid in sys::user_pids()? {
            if !allowed.contains(&pid) && sys::executable(pid).as_deref() == Some(&exe) {
                bail!("another micwm process uses this installation");
            }
        }
        Ok(plan)
    }
}

fn plist(exe: &Path) -> Result<Option<PathBuf>> {
    let Some(home) = std::env::var_os("HOME") else {
        return Ok(None);
    };
    let path = PathBuf::from(home).join(format!("Library/LaunchAgents/{BUNDLE_ID}.plist"));
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        path.symlink_metadata()?.is_file(),
        "unexpected agent symlink"
    );
    let bytes = run(
        Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-"])
            .arg(&path),
        Pipe::Output,
        65536,
        5,
    )?;
    validate_plist(&bytes, exe)?;
    Ok(Some(path))
}

fn validate_plist(bytes: &[u8], exe: &Path) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Agent {
        label: String,
        program: Option<PathBuf>,
        program_arguments: Vec<String>,
    }
    let agent: Agent = serde_json::from_slice(bytes)?;
    ensure!(
        agent.label == BUNDLE_ID && agent.program.as_deref().is_none_or(|p| p == exe),
        "unexpected LaunchAgent program or label"
    );
    let [path, server, run, ..] = agent.program_arguments.as_slice() else {
        bail!("missing LaunchAgent arguments")
    };
    ensure!(
        Path::new(path) == exe && server == "server" && run == "run",
        "the installed LaunchAgent targets a different app"
    );
    Ok(())
}

fn inspect(job: &str) -> Result<String> {
    let data = run(
        Command::new("/bin/launchctl").args(["print", job]),
        Pipe::Output,
        1 << 20,
        5,
    )?;
    Ok(String::from_utf8(data)?)
}

fn check_stopped(job: &str, exe: &Path) -> Result<()> {
    plist(exe)?;
    if let Ok(data) = inspect(job) {
        check_idle(&data, exe)?;
    }
    Ok(())
}

fn check_idle(data: &str, exe: &Path) -> Result<()> {
    ensure!(
        !data.lines().any(|line| line.trim().starts_with("pid = ")),
        "agent still running"
    );
    ensure!(
        !data.contains("state = spawn scheduled") && !data.contains("state = running"),
        "agent is restarting"
    );
    let program = format!("program = {}", exe.display());
    ensure!(
        data.lines().any(|line| line.trim() == program),
        "mismatched launchd job"
    );
    Ok(())
}

fn running(job: String, exe: &Path, parent: u32, mode: health::Mode) -> Result<Launch> {
    let installed = plist(exe)?;
    let own = std::env::var_os("XPC_SERVICE_NAME").as_deref() == Some(BUNDLE_ID.as_ref());
    let data = inspect(&job);
    if own {
        check_job(&data?, parent, exe)?;
        return Ok(Launch::Agent(job, mode));
    }
    if let Ok(data) = data {
        if data.lines().any(|line| line.trim().starts_with("pid = ")) {
            check_job(&data, parent, exe)?;
            return Ok(Launch::Agent(job, mode));
        }
        check_idle(&data, exe)?;
    }
    if let Some(path) = installed {
        return Ok(Launch::Idle(job, path, mode));
    }
    Ok(Launch::Direct(mode))
}

fn check_job(data: &str, pid: u32, exe: &Path) -> Result<()> {
    let identity = format!("pid = {pid}");
    let path = format!("program = {}", exe.display());
    ensure!(
        data.lines().any(|line| line.trim() == identity)
            && data.lines().any(|line| line.trim() == path),
        "LaunchAgent pid or executable differs"
    );
    Ok(())
}

impl Launch {
    pub(super) fn restart(&self) -> super::Restart {
        match self {
            Self::Stopped | Self::Direct(_) => super::Restart::Exec,
            Self::Agent(..) => super::Restart::Respawn,
            Self::Idle(..) => super::Restart::HandOff,
        }
    }

    pub(super) fn start_idle(&self) -> Result<()> {
        if let Self::Idle(job, path, _) = self {
            if inspect(job).is_ok() {
                kickstart(job)?;
            } else {
                let domain = format!("gui/{}", sys::current_uid());
                run(
                    Command::new("/bin/launchctl")
                        .args(["bootstrap", &domain])
                        .arg(path),
                    Pipe::Output,
                    4096,
                    10,
                )?;
                if let Ok(info) = inspect(job)
                    && !info.lines().any(|s| s.trim().starts_with("pid = "))
                {
                    kickstart(job)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn confirm(
        &self,
        app: &Path,
        socket: &Path,
        version: Version,
        id: u64,
    ) -> Result<()> {
        match self {
            Self::Stopped => health::probe(app, version),
            Self::Idle(_, _, mode) | Self::Agent(_, mode) | Self::Direct(mode) => {
                health::Expected {
                    app,
                    version,
                    mode: *mode,
                    transaction: Some(id),
                }
                .wait(socket, None)
            }
        }
    }

    pub(super) fn restore(
        &self,
        app: &Path,
        socket: &Path,
        auth: &super::Authorization,
        record: &Journal,
    ) -> Result<()> {
        if let Self::Stopped = self {
            return Ok(());
        }
        let args = &auth.args;
        let old = record.original.parse()?;
        let expected = health::Expected {
            app,
            version: old,
            mode: health::Mode::Live,
            transaction: Some(record.id),
        };
        let moved = app
            .parent()
            .context("missing installation directory")?
            .join(super::transaction::WORK)
            .join(format!("{:016x}", record.id))
            .join("micwm.app");
        let bad = health::Expected {
            app: &moved,
            version: record.offered.parse()?,
            mode: health::Mode::Live,
            transaction: Some(record.id),
        };
        let end = Instant::now() + Duration::from_secs(6);
        while Instant::now() < end {
            if expected.ping(socket).is_ok() {
                return self.confirm(app, socket, old, record.id);
            }
            if bad.ping(socket).is_ok() {
                health::stop_candidate(socket, &bad)?;
            }
            thread::sleep(Duration::from_millis(150));
        }
        health::absent(socket)?;
        ensure!(
            !other_instance(app, &moved, auth.origin)?,
            "previous process still active"
        );
        match self {
            Self::Stopped => return Ok(()),
            Self::Agent(job, _) => kickstart(job)?,
            Self::Idle(..) => self.start_idle()?,
            Self::Direct(_) => {
                let mut command = Command::new(app.join(bundle::BINARY));
                if args.is_empty() {
                    command.args(["server", "run"]);
                } else {
                    command.args(args);
                }
                command
                    .stdin(Stdio::null())
                    .spawn()
                    .context("restarting old version")?;
            }
        }
        self.confirm(app, socket, old, record.id)
    }
}

fn kickstart(job: &str) -> Result<()> {
    run(
        Command::new("/bin/launchctl").args(["kickstart", job]),
        Pipe::Output,
        4096,
        10,
    )?;
    Ok(())
}

fn other_instance(app: &Path, moved: &Path, origin: Origin) -> Result<bool> {
    let caller = match origin {
        Origin::Stopped => None,
        Origin::Running { caller, .. } => caller,
    };
    let bins = [app.join(bundle::BINARY), moved.join(bundle::BINARY)];
    Ok(sys::user_pids()?.into_iter().any(|pid| {
        Some(pid) != caller
            && pid != process::id()
            && sys::executable(pid).is_some_and(|p| bins.contains(&p))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stopped_install_rules_out_a_pending_respawn_or_another_app() {
        let exe = Path::new("/x/micwm");
        let job = "program = /x/micwm\n";
        assert!(check_idle(job, exe).is_ok());
        assert!(check_idle(job, Path::new("/y/micwm")).is_err());
        for line in ["pid = 42", "state = spawn scheduled", "state = running"] {
            assert!(check_idle(&format!("{job}{line}"), exe).is_err());
        }
    }

    #[test]
    fn verify_both_pid_and_program() {
        let data = "  pid = 123\n program = /path with spaces/micwm";
        let exe = Path::new("/path with spaces/micwm");
        assert!(check_job(data, 123, exe).is_ok());
        assert!(check_job(data, 12, exe).is_err());
        assert!(check_job(data, 123, Path::new("other")).is_err());
    }

    #[test]
    fn an_installed_agent_must_launch_this_app() {
        let path = Path::new("/x/micwm.app/Contents/MacOS/micwm");
        let text = r#"{"Label":"dev.micovi.micwm",
            "ProgramArguments":["/x/micwm.app/Contents/MacOS/micwm","server","run"]}"#;
        assert!(validate_plist(text.as_bytes(), path).is_ok());
        for (old, new) in [
            ("/x/", "/y/"),
            ("dev.", "com."),
            ("server", "service"),
            ("run", "stop"),
            (",\"run\"", ""),
        ] {
            assert!(validate_plist(text.replace(old, new).as_bytes(), path).is_err());
        }
        let mode = health::Mode::Live;
        assert_eq!(
            Launch::Agent("job".into(), mode).restart(),
            super::super::Restart::Respawn
        );
        assert_eq!(Launch::Direct(mode).restart(), super::super::Restart::Exec);
        let idle = Launch::Idle("job".into(), path.into(), mode);
        assert_eq!(idle.restart(), super::super::Restart::HandOff);
    }
}
