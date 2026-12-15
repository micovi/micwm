//! A lock, two directory identities and one durable decision. Never infer the
//! direction of an exchange from which line of the installer ran last.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use super::release::Version;
use crate::sys;

pub const WORK: &str = ".micwm.update";
const APP: &str = "micwm.app";
const RECORD: &str = "transaction.json";

pub fn private(dir: &Path) -> Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let metadata = dir.symlink_metadata()?;
    ensure!(
        metadata.is_dir()
            && metadata.uid() == sys::current_uid()
            && metadata.mode() & 0o777 == 0o700,
        "unsafe update directory {}",
        dir.display()
    );
    Ok(())
}

pub fn publish(path: &Path, record: &impl Serialize) -> Result<()> {
    let tmp = path.with_extension(format!("{:016x}.tmp", sys::operation_id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(&serde_json::to_vec(record)?)?;
    file.sync_all()?;
    fs::rename(tmp, path)?;
    File::open(path.parent().context("missing record parent")?)?.sync_all()?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Key {
    volume: u64,
    inode: u64,
}
impl Key {
    fn of(dir: &Path) -> Result<Self> {
        let m = dir.symlink_metadata()?;
        ensure!(
            m.is_dir() && m.uid() == sys::current_uid(),
            "unsafe bundle {}",
            dir.display()
        );
        Ok(Self {
            volume: m.dev(),
            inode: m.ino(),
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Decision {
    Pending,
    Confirmed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Journal {
    pub id: u64,
    old: Key,
    new: Key,
    pub original: String,
    pub offered: String,
    decision: Decision,
}

impl Journal {
    fn validate(&self) -> Result<()> {
        ensure!(
            self.old.volume == self.new.volume && self.new != self.old,
            "staging must be separate and on the target volume"
        );
        ensure!(
            self.offered.parse::<Version>()? > self.original.parse::<Version>()?,
            "transaction must offer a newer version"
        );
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Position {
    Original,
    Trial,
    Confirmed,
}

pub struct Lock {
    parent: File,
    root: File,
    work: PathBuf,
    target: PathBuf,
}

impl Lock {
    pub fn acquire(app: &Path) -> Result<Self> {
        let lock = Self::open(app)?;
        lock.root.try_lock().context("an update is in progress")?;
        Ok(lock)
    }

    fn open(app: &Path) -> Result<Self> {
        ensure!(
            app.ends_with(APP) && app.canonicalize()? == app,
            "invalid target"
        );
        let parent = app.parent().context("no application directory")?;
        let work = parent.join(WORK);
        private(&work)?;
        let root = File::open(&work)?;
        Ok(Self {
            parent: File::open(parent)?,
            root,
            work,
            target: app.to_owned(),
        })
    }

    pub fn stage(&self, id: u64) -> PathBuf {
        self.work.join(format!("{id:016x}"))
    }

    pub fn record(&self) -> Result<Option<Journal>> {
        let path = self.work.join(RECORD);
        if !path.try_exists()? {
            return Ok(None);
        }
        let m = path.symlink_metadata()?;
        ensure!(
            m.is_file() && m.len() < 4096 && m.uid() == sys::current_uid(),
            "unsafe update record"
        );
        let journal: Journal = serde_json::from_slice(&fs::read(path)?)?;
        journal.validate()?;
        Ok(Some(journal))
    }

    pub fn prepare(&self, id: u64, original: String, offered: String) -> Result<Journal> {
        ensure!(self.record()?.is_none(), "unfinished update");
        let staged = self.stage(id);
        File::open(&staged)?.sync_all()?;
        let journal = Journal {
            id,
            old: Key::of(&self.target)?,
            new: Key::of(&staged.join(APP))?,
            original,
            offered,
            decision: Decision::Pending,
        };
        journal.validate()?;
        publish(&self.work.join(RECORD), &journal)?;
        self.parent.sync_all()?;
        Ok(journal)
    }

    pub fn position(&self, record: &Journal) -> Result<Position> {
        let parent = self
            .work
            .parent()
            .context("missing installation directory")?;
        for (dir, handle) in [(parent, &self.parent), (&self.work, &self.root)] {
            let path = dir.symlink_metadata()?;
            let held = handle.metadata()?;
            ensure!(
                path.dev() == held.dev() && path.ino() == held.ino(),
                "installation directory changed"
            );
        }
        let target = Key::of(&self.target)?;
        let dir = self.stage(record.id);
        let stage = dir.symlink_metadata()?;
        ensure!(
            stage.is_dir() && stage.mode() & 0o777 == 0o700 && stage.uid() == sys::current_uid(),
            "unsafe transaction directory"
        );
        let other = Key::of(&dir.join(APP))?;
        if target == record.old && other == record.new {
            return Ok(Position::Original);
        }
        ensure!(
            target == record.new && other == record.old,
            "unexpected bundle identities, keeping both copies in {}",
            self.work.display()
        );
        match record.decision {
            Decision::Pending => Ok(Position::Trial),
            Decision::Confirmed => Ok(Position::Confirmed),
        }
    }

    fn swap(&self, record: &Journal) -> Result<()> {
        let dir = File::open(self.stage(record.id))?;
        sys::exchange(&self.parent, &dir).context("cannot exchange apps atomically")?;
        self.parent.sync_all()?;
        dir.sync_all()?;
        Ok(())
    }

    pub fn trial(
        &self,
        record: &mut Journal,
        start_and_check: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.activate(record)?;
        start_and_check()?;
        self.confirm(record)
    }

    fn activate(&self, record: &Journal) -> Result<()> {
        ensure!(
            self.position(record)? == Position::Original,
            "already exchanged"
        );
        self.swap(record)?;
        ensure!(self.position(record)? == Position::Trial, "exchange failed");
        Ok(())
    }

    fn confirm(&self, record: &mut Journal) -> Result<()> {
        ensure!(
            self.position(record)? == Position::Trial,
            "no candidate to confirm"
        );
        let confirmed = Journal {
            decision: Decision::Confirmed,
            ..record.clone()
        };
        publish(&self.work.join(RECORD), &confirmed)?;
        *record = confirmed;
        Ok(())
    }

    // A missing journal cannot cause a second exchange. Remove the journal only
    // after syncing a completed swap, then clean only the recorded private stage.
    pub fn finish(&self, record: &Journal) -> Result<()> {
        ensure!(
            self.position(record)? != Position::Trial,
            "unconfirmed candidate"
        );
        fs::remove_file(self.work.join(RECORD))?;
        self.root.sync_all()?;
        fs::remove_dir_all(self.stage(record.id))?;
        Ok(())
    }

    pub fn restore(
        &self,
        record: &Journal,
        verify: impl FnOnce(&Path, &Journal) -> Result<()>,
    ) -> Result<()> {
        match self.position(record)? {
            Position::Trial => {
                verify(&self.stage(record.id).join(APP), record)?;
                ensure!(self.position(record)? == Position::Trial, "backup changed");
                self.swap(record)?;
            }
            Position::Original => {}
            Position::Confirmed => bail!("already committed"),
        }
        ensure!(
            self.position(record)? == Position::Original,
            "failed to restore the previous app"
        );
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Startup {
    Normal,
    Trial(u64),
    Restored,
}

pub fn recover(app: &Path, verify: impl FnOnce(&Path, &Journal) -> Result<()>) -> Result<Startup> {
    let parent = app.parent().context("no parent")?;
    if !parent.join(WORK).join(RECORD).try_exists()? {
        return Ok(Startup::Normal);
    }
    let lock = Lock::open(app)?;
    let held = match lock.root.try_lock() {
        Ok(()) => false,
        Err(fs::TryLockError::WouldBlock) => true,
        Err(fs::TryLockError::Error(e)) => return Err(e.into()),
    };
    let Some(journal) = lock.record()? else {
        return Ok(Startup::Normal);
    };
    let position = lock.position(&journal)?;
    if held {
        // The same helper may be monitoring the restored original during rollback.
        return Ok(Startup::Trial(journal.id));
    }
    let result = if position == Position::Trial {
        lock.restore(&journal, verify)?;
        Startup::Restored
    } else {
        Startup::Normal
    };
    lock.finish(&journal)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    fn fixture(dir: &TempDir) -> Result<(PathBuf, Lock, Journal)> {
        let app = dir.path().canonicalize()?.join(APP);
        fs::create_dir(&app)?;
        fs::write(app.join("version"), "old")?;
        let lock = Lock::acquire(&app)?;
        private(&lock.stage(1))?;
        fs::create_dir(lock.stage(1).join(APP))?;
        fs::write(lock.stage(1).join(APP).join("version"), "new")?;
        let journal = lock.prepare(1, "1.0.0".into(), "2.0.0".into())?;
        Ok((app, lock, journal))
    }

    #[test]
    fn interrupted_exchange_recovers_exactly_once() -> Result<()> {
        let dir = TempDir::new();
        let (app, lock, journal) = fixture(&dir)?;
        anyhow::ensure!(Lock::acquire(&app).is_err());
        anyhow::ensure!(lock.prepare(1, String::new(), String::new()).is_err());
        lock.activate(&journal)?;
        anyhow::ensure!(lock.activate(&journal).is_err());
        anyhow::ensure!(lock.finish(&journal).is_err());
        anyhow::ensure!(fs::read(app.join("version"))? == b"new");
        anyhow::ensure!(recover(&app, |_, _| bail!("busy"))? == Startup::Trial(1));
        drop(lock);
        anyhow::ensure!(recover(&app, |_, _| bail!("invalid old copy")).is_err());
        anyhow::ensure!(recover(&app, |_, _| Ok(()))? == Startup::Restored);
        anyhow::ensure!(recover(&app, |_, _| bail!("double recovery"))? == Startup::Normal);
        anyhow::ensure!(fs::read(app.join("version"))? == b"old");
        Ok(())
    }

    #[test]
    fn pre_swap_and_post_commit_recovery() -> Result<()> {
        for commit in [false, true] {
            let dir = TempDir::new();
            let (app, lock, mut journal) = fixture(&dir)?;
            anyhow::ensure!(lock.confirm(&mut journal).is_err());
            if commit {
                lock.activate(&journal)?;
                lock.confirm(&mut journal)?;
                anyhow::ensure!(lock.restore(&journal, |_, _| Ok(())).is_err());
            }
            drop(lock);
            anyhow::ensure!(recover(&app, |_, _| bail!("already settled"))? == Startup::Normal);
            anyhow::ensure!(
                fs::read_to_string(app.join("version"))? == if commit { "new" } else { "old" }
            );
        }
        Ok(())
    }

    #[test]
    fn failed_restart_retains_both_copies_until_verified_rollback() -> Result<()> {
        for failure in ["spawn failed", "timeout", "wrong daemon", "permission lost"] {
            let dir = TempDir::new();
            let (app, lock, mut journal) = fixture(&dir)?;
            let trial = lock.trial(&mut journal, || {
                ensure!(fs::read(app.join("version"))? == b"new");
                bail!("{failure}")
            });
            ensure!(trial.err().context("must fail")?.to_string() == failure);
            ensure!(
                lock.restore(&journal, |_, _| bail!("bad signature"))
                    .is_err()
            );
            ensure!(lock.finish(&journal).is_err());
            ensure!(lock.position(&journal)? == Position::Trial);
            lock.restore(&journal, |backup, _| {
                ensure!(fs::read(backup.join("version"))? == b"old");
                Ok(())
            })?;
            ensure!(fs::read(app.join("version"))? == b"old");
            lock.restore(&journal, |_, _| bail!("already restored"))?;
            lock.finish(&journal)?;
            ensure!(lock.record()?.is_none());
        }
        Ok(())
    }

    #[test]
    fn malformed_records_and_downgrades_cannot_authorize_exchange() -> Result<()> {
        let dir = TempDir::new();
        let (app, lock, mut journal) = fixture(&dir)?;
        let path = lock.work.join(RECORD);
        for bad in ["0.9.9", "1.0.0", "v2", ""] {
            journal.offered = bad.into();
            publish(&path, &journal)?;
            ensure!(lock.record().is_err());
        }
        fs::write(&path, "{")?;
        ensure!(lock.record().is_err());
        fs::write(&path, [0; 4096])?;
        ensure!(lock.record().is_err());
        ensure!(fs::read(app.join("version"))? == b"old");
        Ok(())
    }

    #[test]
    fn failed_confirmation_write_does_not_discard_the_original() -> Result<()> {
        let dir = TempDir::new();
        let (app, lock, mut journal) = fixture(&dir)?;
        let path = lock.work.join(RECORD);
        let saved = path.with_extension("saved");
        let result = lock.trial(&mut journal, || {
            fs::rename(&path, &saved)?;
            fs::create_dir(&path)?;
            Ok(())
        });
        ensure!(result.is_err());
        ensure!(lock.position(&journal)? == Position::Trial);
        fs::remove_dir(&path)?;
        fs::rename(&saved, &path)?;
        drop(lock);
        ensure!(recover(&app, |_, _| Ok(()))? == Startup::Restored);
        ensure!(fs::read(app.join("version"))? == b"old");
        Ok(())
    }

    #[test]
    fn external_change_blocks_swap_and_cleanup() -> Result<()> {
        let dir = TempDir::new();
        let (app, lock, journal) = fixture(&dir)?;
        let backup = app.with_extension("other");
        fs::rename(&app, &backup)?;
        fs::create_dir(&app)?;
        anyhow::ensure!(lock.activate(&journal).is_err());
        anyhow::ensure!(lock.finish(&journal).is_err());
        anyhow::ensure!(lock.restore(&journal, |_, _| Ok(())).is_err());
        anyhow::ensure!(lock.stage(1).join(APP).is_dir());
        Ok(())
    }
}
