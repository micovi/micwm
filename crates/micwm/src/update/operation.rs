//! A short IPC request returns an opaque ID. Its answer outlives the daemon.
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use micwm_ipc::{ErrorKind, Reply, Request, Response, UpdateAction, UpdateView};
use serde::{Deserialize, Serialize};

use super::tools::{Curl, Fetch, Resource};
use super::{bundle, health, install, release, transaction};
use crate::cli::client::{Client, ClientError};
use crate::{log, sys};

#[derive(Serialize, Deserialize)]
struct Completion {
    id: u64,
    response: Response,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Operation {
    pub id: u64,
    pub revision: u64,
}

impl Operation {
    pub fn new(revision: u64) -> Self {
        Self {
            id: sys::operation_id(),
            revision,
        }
    }

    pub fn pending(self) -> Reply {
        Reply::UpdatePending { id: self.id }
    }

    pub fn answer(self, result: Result<UpdateView>) -> Response {
        match result {
            Ok(view) => Response::ok(self.revision, Reply::Update(view)),
            Err(error) => {
                Response::error(self.revision, ErrorKind::InvalidState, format!("{error:#}"))
            }
        }
    }

    fn path(self, dir: &Path) -> PathBuf {
        dir.join(format!("{:016x}.json", self.id))
    }

    pub fn publish(self, result: Result<UpdateView>) -> Result<()> {
        let dir = health::runtime()?;
        if let Err(e) = prune(&dir) {
            report_error(&e);
        }
        let completion = Completion {
            id: self.id,
            response: self.answer(result),
        };
        transaction::publish(&self.path(&dir), &completion)
    }

    pub fn wait(self) -> Result<Response> {
        self.follow(&health::runtime()?, Duration::from_secs(600))
    }

    fn follow(self, dir: &Path, timeout: Duration) -> Result<Response> {
        let path = self.path(dir);
        let deadline = Instant::now() + timeout;
        while !path.try_exists()? {
            ensure!(
                Instant::now() < deadline,
                "no update result, check the installed version"
            );
            thread::sleep(Duration::from_millis(100));
        }
        let m = path.symlink_metadata()?;
        ensure!(
            m.uid() == sys::current_uid() && m.is_file() && m.len() <= 65536,
            "invalid result"
        );
        let mut answer: Completion = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(answer.id == self.id, "wrong operation result");
        // A manual check can join an existing check after a layout change.
        answer.response.revision = self.revision;
        Ok(answer.response)
    }
}

fn prune(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if path.extension().is_none_or(|s| s != "json")
            || name.len() != 16
            || !name.bytes().all(|c| c.is_ascii_hexdigit())
        {
            continue;
        }
        let Ok(m) = path.symlink_metadata() else {
            continue;
        };
        if m.is_file()
            && m.modified()?
                .elapsed()
                .is_ok_and(|age| age.as_secs() > 3600)
        {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

pub fn check(fetch: &dyn Fetch) -> Result<UpdateView> {
    let bytes = fetch.get(release::LATEST, Resource::Metadata)?;
    let (newest, highlights) = release::select(&bytes).context("invalid micwm release")?;
    let mut view = newest.view(release::Version::current()?, bundle::distribution());
    view.highlights = highlights;
    Ok(view)
}

fn remote(mut client: Client, action: UpdateAction) -> Result<Response> {
    let pid = client.update_peer()?;
    if action == UpdateAction::Install {
        let target = sys::executable(pid).context("cannot identify the running daemon")?;
        if let Ok(ours) = bundle::current() {
            ensure!(
                ours.join(bundle::BINARY) == target,
                "CLI and daemon belong to different apps"
            );
        }
    }
    let response = client.request(&Request::Update {
        action,
        caller: None,
    })?;
    if let Ok(Reply::UpdatePending { id }) = response.clone().into_result() {
        return Operation {
            id,
            revision: response.revision,
        }
        .wait();
    }
    Ok(response)
}

fn offline(action: UpdateAction, operation: Operation) -> Result<Response> {
    match action {
        UpdateAction::Check => Ok(operation.answer(check(&Curl))),
        UpdateAction::Install => {
            let mut session = install::Session::start(operation, install::Origin::Stopped, None)?;
            loop {
                match session.next()? {
                    install::Notice::Progress(_) => {}
                    install::Notice::Done => return operation.wait(),
                    install::Notice::Ready | install::Notice::Restart(_) => {
                        bail!("unexpected live handoff")
                    }
                }
            }
        }
    }
}

pub fn execute(socket: &Path, action: UpdateAction) -> Response {
    let operation = Operation::new(0);
    let result = match Client::connect(socket) {
        Ok(client) => remote(client, action),
        Err(ClientError::NotRunning(_)) => offline(action, operation),
        Err(error) => Err(error.into()),
    };
    result.unwrap_or_else(|e| operation.answer(Err(e)))
}

pub fn report_error(error: &anyhow::Error) {
    log::warn(&format!("update failed: {error:#}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn checks_use_only_public_metadata_and_do_not_hide_failures() -> Result<()> {
        struct Source(Option<Vec<u8>>);
        impl Fetch for Source {
            fn get(&self, url: &str, kind: Resource) -> Result<Vec<u8>> {
                ensure!(url == release::LATEST);
                let Resource::Metadata = kind else {
                    bail!("unexpected download")
                };
                self.0.clone().context("no public release")
            }
        }
        let release = br#"{"tag_name":"v42.0.0","draft":false,"prerelease":false,
          "assets":[{"name":"micwm-42.0.0-arm64.zip","state":"uploaded"},
          {"name":"micwm-42.0.0-arm64.zip.sha256","state":"uploaded"}]}"#;
        let view = check(&Source(Some(release.to_vec())))?;
        ensure!(view.latest == "42.0.0");
        ensure!(view.notes == "https://github.com/micovi/micwm/releases/tag/v42.0.0");
        ensure!(check(&Source(None)).is_err());
        ensure!(check(&Source(Some(b"{}".to_vec()))).is_err());
        Ok(())
    }

    #[test]
    fn completion_is_bound_to_the_operation_even_after_reload() -> Result<()> {
        let dir = TempDir::new();
        let op = Operation::new(4);
        let path = op.path(dir.path());
        ensure!(op.follow(dir.path(), Duration::ZERO).is_err());
        let mut answer = Completion {
            id: op.id + 1,
            response: op.answer(Err(anyhow::anyhow!("offline"))),
        };
        transaction::publish(&path, &answer)?;
        ensure!(op.follow(dir.path(), Duration::ZERO).is_err());
        answer.id = op.id;
        transaction::publish(&path, &answer)?;
        let joined = Operation { revision: 12, ..op };
        let result = joined.follow(dir.path(), Duration::ZERO)?;
        ensure!(result.revision == 12 && result.into_result().is_err());
        fs::write(&path, "bad")?;
        ensure!(op.follow(dir.path(), Duration::ZERO).is_err());
        Ok(())
    }
}
