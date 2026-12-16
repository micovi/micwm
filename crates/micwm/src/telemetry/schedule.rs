//! What a start sends, and when `active` is due.

use super::event::{Event, plain_version};
use super::settings::{Consent, Settings};
use super::time::{self, DAY};

/// Whether `active` is due: never accepted, accepted a day or more ago, or the clock
/// went back since.
#[must_use]
pub fn active_due(last: Option<&str>, now: u64) -> bool {
    last.and_then(time::parse)
        .is_none_or(|last| last > now || now - last >= DAY)
}

/// What a daemon start sends, and what it records afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// The usage events, in order.
    pub events: Vec<Event>,
    first_run: bool,
    active: bool,
}

impl Start {
    /// The usage events of a start on `version` at `now`.
    #[must_use]
    pub fn plan(settings: &Settings, consent: Consent, version: &str, now: u64) -> Self {
        let mut events = Vec::new();
        if !consent.usage {
            return Self {
                events,
                first_run: false,
                active: false,
            };
        }
        let first_run = !settings.first_run_sent;
        if first_run {
            events.push(Event::FirstRun);
        }
        if let Some(from) = &settings.last_version
            && from != version
            && plain_version(from)
        {
            events.push(Event::Updated { from: from.clone() });
        }
        let active = active_due(settings.last_active.as_deref(), now);
        if active {
            events.push(Event::Active);
        }
        Self {
            events,
            first_run,
            active,
        }
    }

    /// Records the start: `first_run` is never tried twice, the version is kept, and
    /// `active` counts only when it was `accepted`.
    pub fn record(&self, settings: &mut Settings, version: &str, accepted: bool, now: u64) {
        if self.first_run {
            settings.first_run_sent = true;
        }
        settings.last_version = Some(version.to_owned());
        if self.active && accepted {
            settings.last_active = Some(time::utc(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Consent = Consent {
        usage: true,
        crashes: false,
    };
    const OFF: Consent = Consent {
        usage: false,
        crashes: false,
    };
    const NOW: u64 = 1_797_412_245;

    #[test]
    fn active_is_due_once_a_day() {
        let stamp = time::utc(NOW);
        assert!(active_due(None, NOW));
        assert!(active_due(Some("garbage"), NOW));
        assert!(!active_due(Some(&stamp), NOW));
        assert!(!active_due(Some(&stamp), NOW + DAY - 1));
        assert!(active_due(Some(&stamp), NOW + DAY));
        assert!(active_due(Some(&stamp), NOW - 1));
    }

    #[test]
    fn the_first_start_sends_first_run_and_active() {
        let mut settings = Settings::default();
        let start = Start::plan(&settings, ON, "0.1.6", NOW);
        assert_eq!(start.events, [Event::FirstRun, Event::Active]);
        start.record(&mut settings, "0.1.6", true, NOW);
        assert!(settings.first_run_sent);
        assert_eq!(settings.last_version.as_deref(), Some("0.1.6"));
        assert_eq!(settings.last_active, Some(time::utc(NOW)));
        let again = Start::plan(&settings, ON, "0.1.6", NOW + 60);
        assert!(again.events.is_empty());
    }

    #[test]
    fn a_new_version_sends_updated_with_the_old_one() {
        let settings = Settings {
            first_run_sent: true,
            last_active: Some(time::utc(NOW)),
            last_version: Some("0.1.5".to_owned()),
            ..Settings::default()
        };
        let start = Start::plan(&settings, ON, "0.1.6", NOW + 5);
        assert_eq!(
            start.events,
            [Event::Updated {
                from: "0.1.5".to_owned()
            }]
        );
        let odd = Settings {
            last_version: Some("/Users/me".to_owned()),
            ..settings
        };
        assert!(Start::plan(&odd, ON, "0.1.6", NOW + 5).events.is_empty());
    }

    #[test]
    fn a_refused_active_is_tried_again_and_first_run_is_not() {
        let mut settings = Settings::default();
        let start = Start::plan(&settings, ON, "0.1.6", NOW);
        start.record(&mut settings, "0.1.6", false, NOW);
        assert!(settings.first_run_sent);
        assert_eq!(settings.last_active, None);
        assert_eq!(
            Start::plan(&settings, ON, "0.1.6", NOW).events,
            [Event::Active]
        );
    }

    #[test]
    fn without_usage_nothing_is_sent_but_the_version_is_kept() {
        let mut settings = Settings::default();
        let start = Start::plan(&settings, OFF, "0.1.6", NOW);
        assert!(start.events.is_empty());
        start.record(&mut settings, "0.1.6", true, NOW);
        assert!(!settings.first_run_sent);
        assert_eq!(settings.last_active, None);
        assert_eq!(settings.last_version.as_deref(), Some("0.1.6"));
    }
}
