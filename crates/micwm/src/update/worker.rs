//! A single worker owns scheduling and downloads. The main thread owns the
//! active operation, presentation and the decision to begin clean shutdown.
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use micwm_core::UpdateCheck;
use micwm_ipc::{Reply, UpdateAction, UpdateView};
use serde::{Deserialize, Serialize};

use super::install::{Notice, Origin, Session};
use super::operation::{self, Operation};
use super::{Version, bundle, tools::Curl, transaction};
use crate::cli::args::Writes;
use crate::queue::{DaemonInput, DaemonSender};
use crate::seams::UpdateDisplay;

pub type Handoff = Rc<RefCell<Option<(Session, bool)>>>;

#[derive(Debug)]
pub enum Event {
    Due,
    Cached(UpdateView),
    Progress(String),
    Ready(Session),
    Finished(Result<UpdateView>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Automatic,
    Manual,
}

#[derive(Debug, Clone)]
struct Job {
    action: UpdateAction,
    origin: Origin,
    offer: Option<String>,
    operation: Operation,
    source: Source,
}

enum Message {
    Policy(UpdateCheck),
    Run(Job),
}

pub struct Controller {
    tx: Sender<Message>,
    busy: Option<Job>,
    pub display: UpdateDisplay,
    pub handoff: Handoff,
    writes: Writes,
    policy: UpdateCheck,
}

impl Controller {
    pub fn start(
        daemon: DaemonSender,
        path: PathBuf,
        handoff: Handoff,
        writes: Writes,
        policy: UpdateCheck,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("micwm-update".into())
            .spawn(move || {
                Worker::new(daemon, path, writes).run(&rx);
            })?;
        tx.send(Message::Policy(policy))?;
        Ok(Self {
            tx,
            busy: None,
            display: UpdateDisplay::default(),
            handoff,
            writes,
            policy,
        })
    }

    pub fn policy(&mut self, policy: UpdateCheck) {
        self.policy = policy;
        let _ = self.tx.send(Message::Policy(policy));
    }

    pub fn request(
        &mut self,
        action: UpdateAction,
        origin: Origin,
        offer: Option<String>,
        revision: u64,
    ) -> Result<Reply> {
        if self.writes == Writes::DryRun && action == UpdateAction::Install {
            bail!("cannot install in a dry run")
        }
        if let Some(active) = &mut self.busy {
            ensure!(
                active.action == action && action == UpdateAction::Check,
                "update in progress"
            );
            active.source = Source::Manual;
            self.display = UpdateDisplay::Busy("Checking for Updates…".into());
            return Ok(active.operation.pending());
        }
        let job = Job {
            action,
            origin,
            offer,
            operation: Operation::new(revision),
            source: Source::Manual,
        };
        self.enqueue(job)
    }

    fn enqueue(&mut self, job: Job) -> Result<Reply> {
        let reply = job.operation.pending();
        self.tx
            .send(Message::Run(job.clone()))
            .context("update worker unavailable")?;
        if job.source == Source::Manual {
            self.display = match job.action {
                UpdateAction::Check => UpdateDisplay::Busy("Checking for Updates…".into()),
                UpdateAction::Install => {
                    let view = if let UpdateDisplay::Result(offer) = &self.display
                        && job.offer.as_ref() == Some(&offer.latest)
                    {
                        Some(offer.clone())
                    } else {
                        None
                    };
                    UpdateDisplay::Installing(view, "Preparing update…".into())
                }
            };
        }
        self.busy = Some(job);
        Ok(reply)
    }

    pub fn observe(&mut self, event: Event) {
        match event {
            Event::Due => {
                if self.busy.is_none() && self.policy == UpdateCheck::Daily {
                    let job = Job {
                        action: UpdateAction::Check,
                        operation: Operation::new(0),
                        origin: Origin::Stopped,
                        offer: None,
                        source: Source::Automatic,
                    };
                    if let Err(e) = self.enqueue(job) {
                        operation::report_error(&e);
                    }
                }
            }
            Event::Cached(view) => {
                if self.busy.is_none() {
                    self.display = UpdateDisplay::Result(view);
                }
            }
            Event::Progress(text) => {
                if let UpdateDisplay::Installing(_, step) = &mut self.display {
                    *step = text;
                }
            }
            Event::Ready(session) => *self.handoff.borrow_mut() = Some((session, false)),
            Event::Finished(result) => {
                let Some(job) = self.busy.take() else { return };
                match result {
                    Ok(view) => self.display = UpdateDisplay::Result(view),
                    Err(error) => {
                        operation::report_error(&error);
                        if job.source == Source::Manual {
                            self.display = UpdateDisplay::Failed(job.action, format!("{error:#}"));
                        }
                    }
                }
            }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    schema: u8,
    attempt: Option<u64>,
    latest: Option<String>,
    #[serde(default)]
    highlights: Vec<String>,
}

impl Cache {
    fn due(&self, now: u64) -> bool {
        self.attempt
            .is_none_or(|last| last > now || now - last >= 86400)
    }

    fn read(path: &std::path::Path) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 16384 {
            return None;
        }
        let cache: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        (cache.schema == 1).then_some(cache)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

struct Worker {
    daemon: DaemonSender,
    path: PathBuf,
    policy: UpdateCheck,
    cache: Cache,
    scheduled: bool,
    writes: Writes,
}

impl Worker {
    fn new(daemon: DaemonSender, path: PathBuf, writes: Writes) -> Self {
        let mut cache = Cache::default();
        let mut scheduled = false;
        if writes == Writes::Real {
            cache = Cache::read(&path).unwrap_or_default();
            if let (Ok(app), Ok(current)) = (bundle::current(), Version::current()) {
                scheduled = bundle::official(&app);
                let last = cache
                    .latest
                    .as_ref()
                    .and_then(|v| v.parse::<Version>().ok());
                if let Some(latest) = last.filter(|v| scheduled && *v > current) {
                    let mut view = latest.view(current, bundle::distribution());
                    view.highlights = super::notes::highlights(&cache.highlights.join("\n"));
                    let _ = daemon.send(DaemonInput::Update(Event::Cached(view)));
                }
            }
        }
        Self {
            daemon,
            path,
            policy: UpdateCheck::Manual,
            cache,
            scheduled,
            writes,
        }
    }

    fn run(mut self, rx: &Receiver<Message>) {
        loop {
            match rx.recv_timeout(Duration::from_secs(60)) {
                Ok(Message::Policy(policy)) => self.policy = policy,
                Ok(Message::Run(job)) => self.execute(&job),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.scheduled && self.policy == UpdateCheck::Daily && self.cache.due(now()) {
                let _ = self.daemon.send(DaemonInput::Update(Event::Due));
            }
        }
    }

    fn save(&self) {
        if self.writes == Writes::DryRun {
            return;
        }
        if let Some(parent) = self.path.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            operation::report_error(&e.into());
            return;
        }
        if let Err(e) = transaction::publish(&self.path, &self.cache) {
            operation::report_error(&e);
        }
    }

    fn execute(&mut self, job: &Job) {
        self.cache.attempt = Some(now());
        self.cache.schema = 1;
        self.save();
        let result = match job.action {
            UpdateAction::Check => operation::check(&Curl).map(|mut view| {
                if self.writes == Writes::DryRun {
                    view.method = micwm_ipc::Distribution::Manual;
                }
                view
            }),
            UpdateAction::Install => {
                let mut stage = "prepare";
                match self.install(job, &mut stage) {
                    Ok(Some(view)) => Ok(view),
                    Ok(None) => return,
                    Err(error) => {
                        crate::telemetry::update_failed(stage, &format!("{error:#}"));
                        Err(error)
                    }
                }
            }
        };
        if let Ok(view) = &result {
            self.cache.latest = Some(view.latest.clone());
            self.cache.highlights.clone_from(&view.highlights);
            self.save();
        }
        let copy = result
            .as_ref()
            .cloned()
            .map_err(|e| anyhow::anyhow!("{e:#}"));
        if let Err(e) = job.operation.publish(copy) {
            operation::report_error(&e);
        }
        let _ = self
            .daemon
            .send(DaemonInput::Update(Event::Finished(result)));
    }

    /// Runs the installer; `stage` follows its progress, for telemetry.
    fn install(&self, job: &Job, stage: &mut &'static str) -> Result<Option<UpdateView>> {
        let mut session = Session::start(job.operation, job.origin, job.offer.clone())?;
        loop {
            match session.next()? {
                Notice::Ready => {
                    self.daemon
                        .send(DaemonInput::Update(Event::Ready(session)))?;
                    return Ok(None);
                }
                Notice::Done => {
                    *stage = "install";
                    let answer = job.operation.wait()?.into_result()?;
                    let Reply::Update(view) = answer else {
                        bail!("unexpected update response")
                    };
                    return Ok(Some(view));
                }
                Notice::Progress(text) => {
                    *stage = super::install::stage(&text);
                    self.daemon
                        .send(DaemonInput::Update(Event::Progress(text)))?;
                }
                Notice::Restart(_) => bail!("unexpected restart request"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    #[test]
    fn one_attempt_a_day_across_restarts() -> Result<()> {
        let dir = TempDir::new();
        let path = dir.path().join("updates.json");
        let mut cache = Cache::default();
        anyhow::ensure!(cache.due(3));
        cache.schema = 1;
        cache.attempt = Some(5);
        transaction::publish(&path, &cache)?;
        let saved = Cache::read(&path).context("cache")?;
        anyhow::ensure!(!saved.due(5 + 86399));
        anyhow::ensure!(saved.due(5 + 86400));
        anyhow::ensure!(saved.due(4));
        fs::write(&path, "bad")?;
        anyhow::ensure!(Cache::read(&path).is_none());
        Ok(())
    }

    #[test]
    fn release_text_survives_restart_and_verification() -> Result<()> {
        let dir = TempDir::new();
        let path = dir.path().join("updates.json");
        let mut view = "0.2.0"
            .parse::<Version>()?
            .view("0.1.0".parse()?, micwm_ipc::Distribution::Direct);
        view.highlights = vec!["Keyboard navigation".into()];
        let cache = Cache {
            schema: 1,
            attempt: Some(5),
            latest: Some(view.latest.clone()),
            highlights: view.highlights.clone(),
        };
        transaction::publish(&path, &cache)?;
        ensure!(Cache::read(&path).context("cache")?.highlights == view.highlights);
        fs::write(&path, r#"{"schema":1,"attempt":5,"latest":"0.2.0"}"#)?;
        ensure!(
            Cache::read(&path)
                .context("old cache")?
                .highlights
                .is_empty()
        );

        let (tx, rx) = mpsc::channel();
        let mut controller = Controller {
            tx,
            busy: None,
            display: UpdateDisplay::Result(view.clone()),
            handoff: Handoff::default(),
            writes: Writes::Real,
            policy: UpdateCheck::Daily,
        };
        controller.request(
            UpdateAction::Install,
            Origin::Stopped,
            Some(view.latest.clone()),
            1,
        )?;
        let Message::Run(job) = rx.try_recv()? else {
            bail!("missing request")
        };
        ensure!(job.offer.as_ref() == Some(&view.latest));
        controller.observe(Event::Progress("Verifying…".into()));
        ensure!(controller.display == UpdateDisplay::Installing(Some(view), "Verifying…".into()));
        ensure!(
            controller
                .request(UpdateAction::Install, Origin::Stopped, None, 1)
                .is_err()
        );
        controller.observe(Event::Finished(Err(anyhow::anyhow!("changed"))));
        ensure!(
            controller.display == UpdateDisplay::Failed(UpdateAction::Install, "changed".into())
        );
        Ok(())
    }

    #[test]
    fn manual_requests_share_a_check_and_dry_run_never_installs() -> Result<()> {
        let (tx, rx) = mpsc::channel();
        let mut controller = Controller {
            tx,
            busy: None,
            display: UpdateDisplay::Idle,
            handoff: Handoff::default(),
            writes: Writes::DryRun,
            policy: UpdateCheck::Manual,
        };
        controller.observe(Event::Due);
        anyhow::ensure!(rx.try_recv().is_err());
        let check = controller.request(UpdateAction::Check, Origin::Stopped, None, 0)?;
        anyhow::ensure!(
            controller.request(UpdateAction::Check, Origin::Stopped, None, 0)? == check
        );
        anyhow::ensure!(rx.try_iter().count() == 1);
        anyhow::ensure!(
            controller
                .request(UpdateAction::Install, Origin::Stopped, None, 0)
                .is_err()
        );
        controller.observe(Event::Finished(Err(anyhow::anyhow!("offline"))));
        let UpdateDisplay::Failed(UpdateAction::Check, reason) = controller.display else {
            bail!("missing error")
        };
        anyhow::ensure!(reason == "offline");
        Ok(())
    }
}
