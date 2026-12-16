//! The one request: a POST of the body to Aptabase with `/usr/bin/curl`.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::update::tools;

/// Aptabase's events endpoint, EU region.
pub const URL: &str = "https://eu.aptabase.com/api/v0/events";

/// The seconds curl may take; the runner allows one more.
const SECONDS: u64 = 10;

/// Delivers a body.
pub trait Transport {
    /// Posts `body` with the app key.
    ///
    /// # Errors
    ///
    /// When the request fails or the answer is not 2xx.
    fn post(&self, key: &str, body: &[u8]) -> Result<()>;
}

/// `/usr/bin/curl`, run through the updater's bounded runner.
pub struct Curl {
    program: PathBuf,
}

impl Curl {
    /// The system's curl.
    #[must_use]
    pub fn new() -> Self {
        Self {
            program: PathBuf::from("/usr/bin/curl"),
        }
    }
}

impl Transport for Curl {
    fn post(&self, key: &str, body: &[u8]) -> Result<()> {
        let mut command = Command::new(&self.program);
        command.args([
            "--disable",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            &SECONDS.to_string(),
            "--user-agent",
            concat!("micwm/", env!("CARGO_PKG_VERSION")),
            "--header",
            "Content-Type: application/json",
            "--header",
            &format!("App-Key: {key}"),
            "--data-binary",
            "@-",
            "--output",
            "/dev/null",
            "--write-out",
            "%{http_code}",
            "--url",
            URL,
        ]);
        let answer = tools::run_input(&mut command, body, 16, SECONDS + 1)
            .context("sending telemetry failed")?;
        accepted(&answer)
    }
}

/// Whether curl's `%{http_code}` is a 2xx.
///
/// # Errors
///
/// For any other status, or output that is not one.
pub fn accepted(code: &[u8]) -> Result<()> {
    let code = std::str::from_utf8(code)
        .context("invalid HTTP status")?
        .trim();
    ensure!(
        code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit()),
        "invalid HTTP status"
    );
    ensure!(code.starts_with('2'), "telemetry refused with HTTP {code}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_2xx_is_accepted() {
        assert!(accepted(b"200").is_ok());
        assert!(accepted(b"204").is_ok());
        for code in [
            &b"400"[..],
            b"429",
            b"500",
            b"000",
            b"",
            b"20",
            b"2000",
            b"abc",
        ] {
            assert!(accepted(code).is_err(), "{code:?}");
        }
    }

    #[test]
    fn a_missing_curl_is_an_error() {
        let curl = Curl {
            program: PathBuf::from("/nonexistent/curl"),
        };
        let error = curl.post("A-EU-0", b"[]").unwrap_err();
        assert!(
            format!("{error:#}").contains("starting /nonexistent/curl"),
            "{error:#}"
        );
    }
}
