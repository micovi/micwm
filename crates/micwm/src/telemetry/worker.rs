//! The thread that decides what to send and sends it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::crash;
use super::event::{self, Event, System, clean};
use super::schedule::{Start, active_due};
use super::send::Transport;
use super::settings::{self, Env, Settings};
use super::time;
use crate::log;

/// How often `active` is looked at while the daemon runs.
const HOUR: Duration = Duration::from_secs(3600);

/// The version of this build.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the rest of the daemon reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// An update install failed.
    UpdateFailed {
        /// Where.
        stage: &'static str,
        /// Why.
        reason: String,
    },
}

/// The files beside the state file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    /// `telemetry.json`.
    pub settings: PathBuf,
    /// `crash.json`.
    pub crash: PathBuf,
}

impl Files {
    /// The files in the state file's directory.
    #[must_use]
    pub fn beside(state: &Path) -> Self {
        Self {
            settings: settings::path(state),
            crash: crash::path(state),
        }
    }
}

/// Sends what consent allows. The settings file is read before every send, so a
/// change from the CLI, the menu or the setup window counts at once.
pub struct Worker<T> {
    /// The app key.
    pub key: String,
    /// Where the settings and the crash record are.
    pub files: Files,
    /// The `systemProps`.
    pub system: System,
    /// Whether the environment refuses.
    pub env: Env,
    /// Delivers a body.
    pub transport: T,
    /// The Unix time now, in seconds.
    pub clock: Box<dyn Fn() -> u64 + Send>,
    /// A random number for the session ID.
    pub random: Box<dyn Fn() -> u64 + Send>,
}

impl<T: Transport> Worker<T> {
    /// Starts, then checks `active` every hour and handles messages until every
    /// sender is gone.
    pub fn run(self, messages: &Receiver<Message>) {
        self.begin();
        let mut next = Instant::now() + HOUR;
        loop {
            let wait = next.saturating_duration_since(Instant::now());
            match messages.recv_timeout(wait) {
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {
                    self.hourly();
                    next = Instant::now() + HOUR;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// At daemon start: the crash record, then `first_run`, `updated` and `active`,
    /// in one request.
    pub fn begin(&self) {
        let settings = settings::read(&self.files.settings);
        let consent = settings.consent(self.env);
        let mut events = Vec::new();
        // Taken also without consent: an unsent record is deleted.
        if let Some(crash) = crash::take(&self.files.crash)
            && consent.crashes
        {
            events.push(Event::Crash(crash));
        }
        let now = (self.clock)();
        let start = Start::plan(&settings, consent, VERSION, now);
        events.extend(start.events.iter().cloned());
        let accepted = !events.is_empty() && self.send(&events, now);
        self.save(|settings| start.record(settings, VERSION, accepted, now));
    }

    /// Sends `active` when a day has passed since it was last accepted.
    pub fn hourly(&self) {
        let settings = settings::read(&self.files.settings);
        let now = (self.clock)();
        if !settings.consent(self.env).usage || !active_due(settings.last_active.as_deref(), now) {
            return;
        }
        if self.send(&[Event::Active], now) {
            self.save(|settings| settings.last_active = Some(time::utc(now)));
        }
    }

    /// Sends what was reported, when crash reports are on.
    pub fn handle(&self, message: Message) {
        let settings = settings::read(&self.files.settings);
        if !settings.consent(self.env).crashes {
            return;
        }
        let event = match message {
            Message::UpdateFailed { stage, reason } => Event::UpdateFailed {
                stage,
                reason: clean(&reason),
            },
        };
        self.send(&[event], (self.clock)());
    }

    /// Whether the events were accepted. A failure is logged at debug level only.
    fn send(&self, events: &[Event], now: u64) -> bool {
        let result = event::body(events, &self.system, now, (self.random)())
            .map_err(anyhow::Error::from)
            .and_then(|body| self.transport.post(&self.key, &body));
        match result {
            Ok(()) => true,
            Err(error) => {
                log::debug(|| format!("telemetry not sent: {error:#}"));
                false
            }
        }
    }

    fn save(&self, change: impl FnOnce(&mut Settings)) {
        if let Err(error) = settings::update(&self.files.settings, change) {
            log::warn(&format!(
                "cannot write {}: {error:#}",
                self.files.settings.display()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    use anyhow::bail;
    use serde_json::Value;

    use super::*;
    use crate::telemetry::crash::Crash;
    use crate::testing::TempDir;

    const NOW: u64 = 1_797_412_245;

    /// Records each body; refuses when `refuse` is set.
    #[derive(Clone, Default)]
    struct Fake {
        sent: Arc<Mutex<Vec<Vec<String>>>>,
        refuse: Arc<Mutex<bool>>,
    }

    impl Transport for Fake {
        fn post(&self, key: &str, body: &[u8]) -> anyhow::Result<()> {
            anyhow::ensure!(key == "A-EU-1", "wrong key");
            let value: Value = serde_json::from_slice(body)?;
            let names = value
                .as_array()
                .unwrap()
                .iter()
                .map(|event| event["eventName"].as_str().unwrap().to_owned())
                .collect();
            self.sent.lock().unwrap().push(names);
            if *self.refuse.lock().unwrap() {
                bail!("HTTP 500");
            }
            Ok(())
        }
    }

    impl Fake {
        fn take(&self) -> Vec<Vec<String>> {
            std::mem::take(&mut *self.sent.lock().unwrap())
        }
        fn refuse(&self, refuse: bool) {
            *self.refuse.lock().unwrap() = refuse;
        }
    }

    fn setup(dir: &TempDir, env: Env) -> (Worker<Fake>, Fake, Arc<AtomicU64>) {
        let fake = Fake::default();
        let clock = Arc::new(AtomicU64::new(NOW));
        let time = Arc::clone(&clock);
        let worker = Worker {
            key: "A-EU-1".to_owned(),
            files: Files::beside(&dir.path().join("state.json")),
            system: System::new("26.2".to_owned(), "en".to_owned()),
            env,
            transport: fake.clone(),
            clock: Box::new(move || time.load(Ordering::SeqCst)),
            random: Box::new(|| 7),
        };
        (worker, fake, clock)
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_first_start_sends_once_and_the_day_after_again() {
        let dir = TempDir::new();
        let (worker, fake, clock) = setup(&dir, Env::Allowed);
        worker.begin();
        assert_eq!(fake.take(), [names(&["first_run", "active"])]);
        worker.begin();
        worker.hourly();
        assert!(fake.take().is_empty());
        clock.store(NOW + time::DAY, Ordering::SeqCst);
        worker.hourly();
        assert_eq!(fake.take(), [names(&["active"])]);
    }

    #[test]
    fn a_refused_active_is_tried_again_at_the_next_hour() {
        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Allowed);
        fake.refuse(true);
        worker.begin();
        worker.hourly();
        fake.refuse(false);
        worker.hourly();
        worker.hourly();
        assert_eq!(
            fake.take(),
            [
                names(&["first_run", "active"]),
                names(&["active"]),
                names(&["active"])
            ]
        );
    }

    #[test]
    fn usage_off_or_the_environment_sends_nothing() {
        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Refused);
        settings::update(&worker.files.settings, |s| s.crashes = true).unwrap();
        crash::write(&worker.files.crash, &Crash::new(None, None)).unwrap();
        worker.begin();
        worker.hourly();
        worker.handle(Message::UpdateFailed {
            stage: "verify",
            reason: "x".to_owned(),
        });
        assert!(fake.take().is_empty());
        assert!(!worker.files.crash.exists(), "deleted unsent");

        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Allowed);
        settings::update(&worker.files.settings, |s| s.usage = false).unwrap();
        worker.begin();
        worker.hourly();
        assert!(fake.take().is_empty());
    }

    #[test]
    fn a_crash_is_sent_only_with_consent_and_deleted_either_way() {
        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Allowed);
        settings::update(&worker.files.settings, |s| {
            s.first_run_sent = true;
            s.last_active = Some(time::utc(NOW));
        })
        .unwrap();
        crash::write(&worker.files.crash, &Crash::new(None, None)).unwrap();
        worker.begin();
        assert!(fake.take().is_empty());
        assert!(!worker.files.crash.exists());

        settings::update(&worker.files.settings, |s| s.crashes = true).unwrap();
        crash::write(&worker.files.crash, &Crash::new(None, None)).unwrap();
        fake.refuse(true);
        worker.begin();
        assert_eq!(fake.take(), [names(&["crash"])]);
        assert!(!worker.files.crash.exists(), "dropped after one try");
    }

    #[test]
    fn update_failures_need_crash_reports() {
        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Allowed);
        let failed = || Message::UpdateFailed {
            stage: "download",
            reason: "timed out".to_owned(),
        };
        worker.handle(failed());
        assert!(fake.take().is_empty());
        settings::update(&worker.files.settings, |s| s.crashes = true).unwrap();
        worker.handle(failed());
        assert_eq!(fake.take(), [names(&["update_failed"])]);
    }

    #[test]
    fn a_new_version_is_reported_once() {
        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Allowed);
        settings::update(&worker.files.settings, |s| {
            s.first_run_sent = true;
            s.last_active = Some(time::utc(NOW));
            s.last_version = Some("0.0.1".to_owned());
        })
        .unwrap();
        worker.begin();
        worker.begin();
        assert_eq!(fake.take(), [names(&["updated"])]);
    }

    #[test]
    fn a_settings_file_that_cannot_be_written_is_logged_and_sending_goes_on() {
        let dir = TempDir::new();
        let (mut worker, fake, _clock) = setup(&dir, Env::Allowed);
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "").unwrap();
        worker.files.settings = blocker.join(settings::FILE);
        worker.begin();
        worker.hourly();
        assert_eq!(
            fake.take(),
            [names(&["first_run", "active"]), names(&["active"])]
        );
    }

    #[test]
    fn the_loop_starts_handles_messages_and_ends_with_its_senders() {
        let dir = TempDir::new();
        let (worker, fake, _clock) = setup(&dir, Env::Allowed);
        settings::update(&worker.files.settings, |s| s.crashes = true).unwrap();
        let (tx, rx) = mpsc::channel();
        tx.send(Message::UpdateFailed {
            stage: "install",
            reason: "no".to_owned(),
        })
        .unwrap();
        drop(tx);
        worker.run(&rx);
        assert_eq!(
            fake.take(),
            [names(&["first_run", "active"]), names(&["update_failed"])]
        );
    }
}
