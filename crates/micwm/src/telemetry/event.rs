//! The events and the JSON body Aptabase takes.

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::crash::Crash;
use super::time;

/// The most events in one request, by Aptabase's limit.
pub const BATCH_LIMIT: usize = 25;
/// The longest free text sent, in characters.
pub const TEXT_LIMIT: usize = 180;
/// What stands in for a path in free text.
const PATH: &str = "<path>";

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The first daemon start with usage on.
    FirstRun,
    /// The daemon runs, at most once a day.
    Active,
    /// The first start on a new version.
    Updated {
        /// The version before.
        from: String,
    },
    /// The daemon panicked before this start.
    Crash(Crash),
    /// An update install failed.
    UpdateFailed {
        /// Where it failed: `prepare`, `download`, `verify` or `install`.
        stage: &'static str,
        /// Why, cut and without paths.
        reason: String,
    },
}

impl Event {
    /// The event's name on the wire.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::FirstRun => "first_run",
            Self::Active => "active",
            Self::Updated { .. } => "updated",
            Self::Crash(_) => "crash",
            Self::UpdateFailed { .. } => "update_failed",
        }
    }

    fn props(&self) -> Value {
        match self {
            Self::FirstRun | Self::Active => Value::Object(Map::new()),
            Self::Updated { from } => json!({ "from": from }),
            Self::Crash(crash) => json!({
                "location": crash.location,
                "message": clean(&crash.message),
                "version": crash.version,
            }),
            Self::UpdateFailed { stage, reason } => json!({
                "stage": stage,
                "reason": clean(reason),
            }),
        }
    }
}

/// The `systemProps` of every event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct System {
    is_debug: bool,
    os_name: &'static str,
    os_version: String,
    locale: String,
    app_version: &'static str,
    app_build_number: &'static str,
    sdk_version: &'static str,
    device_model: &'static str,
}

impl System {
    /// The props of this build on a macOS version, with a language code.
    #[must_use]
    pub fn new(os_version: String, locale: String) -> Self {
        let version = env!("CARGO_PKG_VERSION");
        Self {
            is_debug: false,
            os_name: "macOS",
            os_version,
            locale,
            app_version: version,
            app_build_number: version,
            sdk_version: "micwm-raw@1",
            device_model: if cfg!(target_arch = "aarch64") {
                "arm64"
            } else {
                std::env::consts::ARCH
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Wire<'a> {
    timestamp: &'a str,
    session_id: &'a str,
    event_name: &'static str,
    system_props: &'a System,
    props: Value,
}

/// A session ID as Aptabase's SDKs make them: the Unix time in seconds followed by
/// eight random digits.
#[must_use]
pub fn session_id(now: u64, random: u64) -> String {
    now.saturating_mul(100_000_000)
        .saturating_add(random % 100_000_000)
        .to_string()
}

/// The request body: at most [`BATCH_LIMIT`] events, all stamped `now` and in one
/// fresh session.
///
/// # Errors
///
/// When the JSON cannot be written, which does not happen for these types.
pub fn body(
    events: &[Event],
    system: &System,
    now: u64,
    random: u64,
) -> serde_json::Result<Vec<u8>> {
    let timestamp = time::utc(now);
    let session = session_id(now, random);
    let wire: Vec<Wire<'_>> = events
        .iter()
        .take(BATCH_LIMIT)
        .map(|event| Wire {
            timestamp: &timestamp,
            session_id: &session,
            event_name: event.name(),
            system_props: system,
            props: event.props(),
        })
        .collect();
    serde_json::to_vec(&wire)
}

/// Free text as it may be sent: on one line, every word with a `/` replaced by
/// `<path>`, and cut to [`TEXT_LIMIT`] characters.
#[must_use]
pub fn clean(text: &str) -> String {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|word| if word.contains('/') { PATH } else { word })
        .collect();
    words.join(" ").chars().take(TEXT_LIMIT).collect()
}

/// The language code of a language tag such as `en-US` or `zh_Hans`: its first part,
/// lowercased, when it is two or three letters; `en` otherwise.
#[must_use]
pub fn language(tag: Option<&str>) -> String {
    let first = tag
        .and_then(|tag| tag.split(['-', '_', '.', '@']).next())
        .unwrap_or_default();
    let fits = (2..=3).contains(&first.len()) && first.bytes().all(|b| b.is_ascii_alphabetic());
    if fits {
        first.to_ascii_lowercase()
    } else {
        "en".to_owned()
    }
}

/// The macOS version `sw_vers -productVersion` printed, when it looks like one.
#[must_use]
pub fn os_version(output: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(output).ok()?.trim();
    let fits = !text.is_empty()
        && text.len() <= 16
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    fits.then(|| text.to_owned())
}

/// Whether a version read back from the file may be sent: digits, letters, dots,
/// dashes and plus signs, at most 32 of them.
#[must_use]
pub fn plain_version(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 32
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn system() -> System {
        System::new("26.2".to_owned(), "de".to_owned())
    }

    #[test]
    fn the_body_has_every_field_aptabase_wants() {
        let events = [
            Event::FirstRun,
            Event::Updated {
                from: "0.1.5".to_owned(),
            },
        ];
        let body = body(&events, &system(), 1_797_412_245, 123_456_789).unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        let version = env!("CARGO_PKG_VERSION");
        let expected = json!([
            {
                "timestamp": "2026-12-16T09:10:45Z",
                "sessionId": "179741224523456789",
                "eventName": "first_run",
                "systemProps": {
                    "isDebug": false,
                    "osName": "macOS",
                    "osVersion": "26.2",
                    "locale": "de",
                    "appVersion": version,
                    "appBuildNumber": version,
                    "sdkVersion": "micwm-raw@1",
                    "deviceModel": if cfg!(target_arch = "aarch64") { "arm64" } else { std::env::consts::ARCH },
                },
                "props": {},
            },
            {
                "timestamp": "2026-12-16T09:10:45Z",
                "sessionId": "179741224523456789",
                "eventName": "updated",
                "systemProps": value[0]["systemProps"].clone(),
                "props": { "from": "0.1.5" },
            },
        ]);
        assert_eq!(value, expected);
    }

    #[test]
    fn crash_and_update_failure_props() {
        let crash = Event::Crash(Crash {
            location: "src/daemon/mod.rs:12".to_owned(),
            message: "index out of bounds".to_owned(),
            version: "0.1.6".to_owned(),
        });
        let failed = Event::UpdateFailed {
            stage: "verify",
            reason: "cannot open /Users/me/x: denied".to_owned(),
        };
        let body = body(&[crash, failed], &system(), 0, 0).unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value[0]["eventName"], "crash");
        assert_eq!(
            value[0]["props"],
            json!({"location": "src/daemon/mod.rs:12", "message": "index out of bounds", "version": "0.1.6"})
        );
        assert_eq!(value[1]["eventName"], "update_failed");
        assert_eq!(
            value[1]["props"],
            json!({"stage": "verify", "reason": "cannot open <path> denied"})
        );
    }

    #[test]
    fn a_batch_stops_at_the_limit() {
        let events = vec![Event::Active; BATCH_LIMIT + 3];
        let body = body(&events, &system(), 0, 0).unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value.as_array().unwrap().len(), BATCH_LIMIT);
    }

    #[test]
    fn session_ids_put_eight_random_digits_after_the_time() {
        assert_eq!(session_id(1, 0), "100000000");
        assert_eq!(session_id(1, 199_999_999), "199999999");
        assert_eq!(session_id(u64::MAX, 5), u64::MAX.to_string());
    }

    #[test]
    fn free_text_loses_paths_and_length() {
        assert_eq!(clean("a\n  b"), "a b");
        assert_eq!(clean("open ~/x/y failed"), "open <path> failed");
        assert_eq!(clean(&"é".repeat(400)).chars().count(), TEXT_LIMIT);
    }

    #[test]
    fn languages_fall_back_to_english() {
        let cases = [
            (Some("en-US"), "en"),
            (Some("zh-Hans-CN"), "zh"),
            (Some("DE_de.UTF-8"), "de"),
            (Some("fil"), "fil"),
            (Some("C"), "en"),
            (Some(""), "en"),
            (Some("x1-y"), "en"),
            (None, "en"),
        ];
        for (tag, code) in cases {
            assert_eq!(language(tag), code, "{tag:?}");
        }
    }

    #[test]
    fn os_versions_must_look_like_one() {
        assert_eq!(os_version(b"26.2\n").as_deref(), Some("26.2"));
        assert_eq!(os_version(b"15.7.1").as_deref(), Some("15.7.1"));
        assert_eq!(os_version(b""), None);
        assert_eq!(os_version(b"26.2 beta"), None);
        assert_eq!(os_version(&[0xff]), None);
    }

    #[test]
    fn only_plain_versions_are_sent_back() {
        assert!(plain_version("0.1.6"));
        assert!(plain_version("1.0.0-rc.1+abc"));
        assert!(!plain_version(""));
        assert!(!plain_version("0.1 /Users/me"));
        assert!(!plain_version(&"1".repeat(33)));
    }

    proptest! {
        #[test]
        fn clean_text_is_short_and_has_no_slash(text in "\\PC{0,400}") {
            let cleaned = clean(&text);
            prop_assert!(cleaned.chars().count() <= TEXT_LIMIT);
            prop_assert!(!cleaned.contains('/'));
            prop_assert!(!cleaned.contains('\n'));
        }
    }
}
