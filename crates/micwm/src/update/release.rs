use std::fmt;
use std::str::FromStr;

use anyhow::{Result, bail, ensure};
use micwm_ipc::{Distribution, UpdateOutcome, UpdateView};
use serde::Deserialize;

pub const BREW: &str = "brew upgrade --cask micovi/tap/micwm";
pub const LATEST: &str = "https://api.github.com/repos/micovi/micwm/releases/latest";
const RELEASES: &str = "https://github.com/micovi/micwm/releases";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version(u64, u64, u64);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl FromStr for Version {
    type Err = anyhow::Error;
    fn from_str(raw: &str) -> Result<Self> {
        let mut parts = raw.split('.');
        let mut number = || {
            let Some(s) = parts.next() else {
                bail!("missing version component")
            };
            ensure!(
                s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()),
                "expected a stable numeric version"
            );
            let value = s.parse::<u64>()?;
            ensure!(value.to_string() == s, "non-canonical version");
            Ok(value)
        };
        let version = Self(number()?, number()?, number()?);
        ensure!(parts.next().is_none(), "expected three version components");
        Ok(version)
    }
}

impl Version {
    pub fn current() -> Result<Self> {
        env!("CARGO_PKG_VERSION").parse()
    }
    pub fn file(self) -> String {
        format!("micwm-{self}-arm64.zip")
    }
    pub fn download(self) -> String {
        format!("{RELEASES}/download/v{self}/{}", self.file())
    }
    pub fn notes(self) -> String {
        format!("{RELEASES}/tag/v{self}")
    }
    pub fn view(self, current: Self, method: Distribution) -> UpdateView {
        UpdateView {
            latest: self.to_string(),
            current: current.to_string(),
            notes: self.notes(),
            highlights: Vec::new(),
            method,
            outcome: if self > current {
                UpdateOutcome::Available
            } else {
                UpdateOutcome::Current
            },
        }
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
}

pub fn select(bytes: &[u8]) -> Result<(Version, Vec<String>)> {
    let release: Release = serde_json::from_slice(bytes)?;
    ensure!(
        !release.draft && !release.prerelease,
        "expected a published stable release"
    );
    let Some(tag) = release.tag_name.strip_prefix('v') else {
        bail!("invalid release tag")
    };
    let version: Version = tag.parse()?;
    for name in [version.file(), format!("{}.sha256", version.file())] {
        let mut found = release.assets.iter().filter(|a| a.name == name);
        ensure!(
            found.next().is_some_and(|a| a.state == "uploaded") && found.next().is_none(),
            "expected one uploaded {name}"
        );
    }
    let body = release.body.as_deref().unwrap_or_default();
    Ok((version, super::notes::highlights(body)))
}

pub(crate) fn render(view: &UpdateView) -> String {
    let current = &view.current;
    let latest = &view.latest;
    match view.outcome {
        UpdateOutcome::Current => format!("micwm {current} is up to date\n"),
        UpdateOutcome::Installed => format!("Updated micwm from {current} to {latest}\n"),
        UpdateOutcome::Available => {
            let action = match view.method {
                Distribution::Homebrew => BREW,
                Distribution::Direct => "micwm update install",
                Distribution::Manual => "Install the signed app manually",
            };
            format!(
                "micwm {latest} is available (running {current})\n{}\n{action}\n",
                view.notes
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const JSON: &str = r#"{"tag_name":"v0.10.0","draft":false,"prerelease":false,
        "assets":[{"name":"micwm-0.10.0-arm64.zip","state":"uploaded"},
        {"name":"micwm-0.10.0-arm64.zip.sha256","state":"uploaded"}]}"#;

    #[test]
    fn only_a_complete_stable_release() -> Result<()> {
        let (newest, missing) = select(JSON.as_bytes())?;
        ensure!(missing.is_empty());
        let published = JSON.replace(r#""draft""#, r#""body":"* Better focus","draft""#);
        ensure!(select(published.as_bytes())?.1 == ["Better focus"]);
        let extra = JSON.replace(
            "[{",
            r#"[{"name":"micwm-0.10.0-arm64.dmg","state":"uploaded"},{"#,
        );
        anyhow::ensure!(select(extra.as_bytes())?.0 == newest);
        anyhow::ensure!(newest > "0.9.9".parse()?);
        for (old, new) in [
            ("false", "true"),
            ("v0", "0"),
            ("v0", "v00"),
            ("uploaded", "new"),
            (".sha256", ""),
            ("arm64", "x86"),
            ("0.10.0", "0.10.0-beta"),
            ("tag_name", "x"),
        ] {
            anyhow::ensure!(select(JSON.replace(old, new).as_bytes()).is_err());
        }
        for bad in [
            "1",
            "1.2.3.4",
            "1.2.3+1",
            "18446744073709551616.0.0",
            "1..3",
        ] {
            anyhow::ensure!(bad.parse::<Version>().is_err());
        }
        let view = newest.view("0.9.9".parse()?, Distribution::Homebrew);
        anyhow::ensure!(render(&view).contains(BREW));
        anyhow::ensure!(
            newest.view(newest, Distribution::Direct).outcome == UpdateOutcome::Current
        );
        Ok(())
    }

    proptest! {
        #[test]
        fn numeric_order(a in any::<[u64;3]>(), b in any::<[u64;3]>()) {
            let parse = |v:[u64;3]| format!("{}.{}.{}",v[0],v[1],v[2]).parse::<Version>().ok();
            prop_assert_eq!(parse(a),Some(Version(a[0],a[1],a[2])));
            prop_assert_eq!(parse(a).cmp(&parse(b)),a.cmp(&b));
            let version = Version(a[0], a[1], a[2]);
            let current = Version(b[0], b[1], b[2]);
            let view = version.view(current, Distribution::Direct);
            prop_assert_eq!(view.outcome == UpdateOutcome::Available, a > b);
        }
        #[test]
        fn only_canonical_strings(s in ".*") {
            if let Ok(v) = s.parse::<Version>() { prop_assert_eq!(v.to_string(),s); }
        }
    }
}
