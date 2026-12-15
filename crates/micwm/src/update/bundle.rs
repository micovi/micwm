use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use micwm_ipc::Distribution;
use serde::Deserialize;

use super::release::{BREW, Version};
use super::tools::{Pipe, run};
use crate::{cli::BUNDLE_ID, onboarding::launch::bundle_of, sys};

pub const BINARY: &str = "Contents/MacOS/micwm";
const TEAM: &str = "2D75STN8J7";

pub fn current() -> Result<PathBuf> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let app = bundle_of(&exe).context("run the official micwm.app to install updates")?;
    ensure!(
        app.ends_with("micwm.app") && app.join(BINARY) == exe,
        "unexpected micwm location"
    );
    Ok(app)
}

fn prefixes() -> Vec<PathBuf> {
    let mut list = vec![PathBuf::from("/opt/homebrew"), PathBuf::from("/usr/local")];
    if let Some(prefix) = std::env::var_os("HOMEBREW_PREFIX") {
        list.push(prefix.into());
    }
    list
}

pub fn official(app: &Path) -> bool {
    cfg!(target_arch = "aarch64")
        && Version::current()
            .and_then(|v| verify(&Mac, app, v))
            .is_ok()
}

pub fn distribution() -> Distribution {
    let Ok(app) = current() else {
        return Distribution::Manual;
    };
    match managed(&app, &prefixes()) {
        Ok(true) => Distribution::Homebrew,
        Ok(false) if writable(&app).is_ok() && official(&app) => Distribution::Direct,
        Ok(false) | Err(_) => Distribution::Manual,
    }
}

fn managed(app: &Path, prefixes: &[PathBuf]) -> Result<bool> {
    let parent = app.parent().context("missing installation directory")?;
    let marker = parent.join(".micwm.homebrew");
    match marker.symlink_metadata() {
        Ok(_) => return Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    for prefix in prefixes {
        let cask = prefix.join("Caskroom/micwm");
        if app.starts_with(&cask) {
            return Ok(true);
        }
        if !cask.try_exists()? {
            continue;
        }
        if prefix.join("bin/micwm").canonicalize().ok() == Some(app.join(BINARY)) {
            return Ok(true);
        }
        for item in fs::read_dir(cask)? {
            let path = item?.path().join("micwm.app");
            if path.try_exists()? && path.canonicalize()? == app {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn writable(app: &Path) -> Result<()> {
    let parent = app.parent().context("missing parent directory")?;
    let meta = app.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == sys::current_uid() && sys::current_uid() != 0,
        "app must be owned by the current non-root user"
    );
    ensure!(
        app.is_absolute()
            && app.canonicalize()? == app
            && !app
                .iter()
                .any(|part| part == "AppTranslocation" || part == super::transaction::WORK),
        "unsafe application path"
    );
    let dir = parent.symlink_metadata()?;
    ensure!(
        dir.is_dir()
            && dir.mode() & 0o002 == 0
            && (dir.uid() == sys::current_uid() || dir.uid() == 0),
        "unsafe installation directory"
    );
    sys::writable_directory(parent).context("application directory is not writable")
}

pub fn eligible(app: &Path) -> Result<()> {
    ensure!(
        !managed(app, &prefixes())?,
        "managed by Homebrew, use `{BREW}`"
    );
    ensure!(
        cfg!(target_arch = "aarch64"),
        "updates require Apple Silicon"
    );
    writable(app)
}

#[derive(Deserialize)]
pub struct Info {
    #[serde(rename = "CFBundleIdentifier")]
    id: String,
    #[serde(rename = "CFBundleExecutable")]
    executable: String,
    #[serde(rename = "CFBundleVersion")]
    build: String,
    #[serde(rename = "CFBundleShortVersionString")]
    version: String,
}

pub trait Inspector {
    fn signature(&self, app: &Path) -> Result<String>;
    fn info(&self, app: &Path) -> Result<Info>;
    fn assess(&self, app: &Path) -> Result<()>;
}

pub struct Mac;
impl Inspector for Mac {
    fn signature(&self, app: &Path) -> Result<String> {
        let requirement = format!(
            concat!(
                "=anchor apple generic and identifier \"{}\" and ",
                "certificate 1[field.1.2.840.113635.100.6.2.6] exists and ",
                "certificate leaf[field.1.2.840.113635.100.6.1.13] exists and ",
                "certificate leaf[subject.OU] = \"{}\""
            ),
            BUNDLE_ID, TEAM
        );
        run(
            Command::new("/usr/bin/codesign")
                .args(["--verify", "--deep", "--strict", "-R", &requirement])
                .arg(app),
            Pipe::Output,
            8192,
            20,
        )
        .context("Developer ID signature rejected")?;
        let data = run(
            Command::new("/usr/bin/codesign")
                .args(["-d", "--verbose=4", "-r-"])
                .arg(app),
            Pipe::Diagnostic,
            32768,
            10,
        )?;
        Ok(String::from_utf8(data)?)
    }

    fn info(&self, app: &Path) -> Result<Info> {
        let bytes = run(
            Command::new("/usr/bin/plutil")
                .args(["-convert", "json", "-o", "-"])
                .arg(app.join("Contents/Info.plist")),
            Pipe::Output,
            65536,
            10,
        )?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn assess(&self, app: &Path) -> Result<()> {
        run(
            Command::new("/usr/sbin/spctl")
                .args(["--assess", "--type", "execute"])
                .arg(app),
            Pipe::Output,
            1024,
            30,
        )
        .context("Gatekeeper rejected micwm")?;
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Identity(String);

pub fn verify(inspector: &dyn Inspector, app: &Path, version: Version) -> Result<Identity> {
    let sig = inspector.signature(app)?;
    let info = inspector.info(app)?;
    ensure!(
        info.executable == "micwm" && info.id == BUNDLE_ID,
        "wrong executable or bundle ID"
    );
    ensure!(
        info.build == version.to_string() && info.version == info.build,
        "bundle version mismatch"
    );
    ensure!(
        sig.lines()
            .any(|s| s.strip_prefix("TeamIdentifier=") == Some(TEAM))
            && sig
                .lines()
                .any(|s| s.strip_prefix("Identifier=") == Some(BUNDLE_ID)),
        "wrong signing identity"
    );
    ensure!(
        sig.lines()
            .any(|s| s.starts_with("CodeDirectory ") && s.contains("runtime)")),
        "hardened runtime missing"
    );
    ensure!(
        sig.lines()
            .any(|s| s.starts_with("Format=") && s.contains("arm64")),
        "missing arm64 executable"
    );
    let Some(dr) = sig.lines().find_map(|s| s.strip_prefix("designated => ")) else {
        bail!("missing designated requirement")
    };
    ensure!(!dr.is_empty(), "empty designated requirement");
    Ok(Identity(dr.into()))
}

pub fn candidate(
    inspector: &dyn Inspector,
    app: &Path,
    version: Version,
    old: &Identity,
) -> Result<()> {
    ensure!(
        &verify(inspector, app, version)? == old,
        "designated requirement changed"
    );
    inspector.assess(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::os::unix::fs::symlink;
    #[test]
    fn the_backlink_must_point_at_this_copy() -> Result<()> {
        let dir = TempDir::new();
        let base = dir.path().canonicalize()?;
        let app = base.join("micwm.app");
        let other = base.join("elsewhere/micwm.app");
        fs::create_dir(&app)?;
        fs::create_dir_all(&other)?;
        let cask = base.join("Caskroom/micwm/0.1.0");
        fs::create_dir_all(&cask)?;
        symlink(&app, cask.join("micwm.app"))?;
        let prefixes = std::slice::from_ref(&base);
        anyhow::ensure!(managed(&app, prefixes)?);
        anyhow::ensure!(!managed(&other, prefixes)?);
        symlink(&cask, base.join(".micwm.homebrew"))?;
        anyhow::ensure!(managed(&app, &[])?);
        let staged = base
            .join(super::super::transaction::WORK)
            .join("0001/micwm.app");
        fs::create_dir_all(&staged)?;
        anyhow::ensure!(writable(&staged).is_err());
        anyhow::ensure!(writable(&base.join("missing")).is_err());
        anyhow::ensure!(writable(&cask.join("micwm.app")).is_err());
        Ok(())
    }

    const SIG: &str = "Identifier=dev.micovi.micwm\nTeamIdentifier=2D75STN8J7\n\
        CodeDirectory flags=0x10000(runtime)\nFormat=app (arm64)\ndesignated => stable";
    struct Fake(String);
    impl Inspector for Fake {
        fn signature(&self, _app: &Path) -> Result<String> {
            Ok(self.0.clone())
        }
        fn info(&self, _app: &Path) -> Result<Info> {
            Ok(Info {
                id: BUNDLE_ID.into(),
                executable: "micwm".into(),
                version: "1.2.3".into(),
                build: "1.2.3".into(),
            })
        }
        fn assess(&self, _app: &Path) -> Result<()> {
            bail!("Gatekeeper")
        }
    }

    #[test]
    fn reject_invalid_signatures_or_mismatched_signed_plists() -> Result<()> {
        struct Evidence(&'static str);
        impl Inspector for Evidence {
            fn signature(&self, _app: &Path) -> Result<String> {
                ensure!(self.0 != "signature", "invalid signature");
                Ok(SIG.into())
            }
            fn info(&self, app: &Path) -> Result<Info> {
                let mut info = Fake(String::new()).info(app)?;
                match self.0 {
                    "executable" => info.executable.clear(),
                    "id" => info.id.clear(),
                    "build" => info.build.clear(),
                    "version" => info.version.clear(),
                    "ok" => {}
                    field => bail!("unexpected field {field}"),
                }
                Ok(info)
            }
            fn assess(&self, _app: &Path) -> Result<()> {
                Ok(())
            }
        }
        let app = Path::new("fixture");
        let version = "1.2.3".parse()?;
        let identity = Identity("stable".into());
        candidate(&Evidence("ok"), app, version, &identity)?;
        for field in ["signature", "executable", "id", "build", "version"] {
            ensure!(candidate(&Evidence(field), app, version, &identity).is_err());
        }
        Ok(())
    }

    #[test]
    fn identity_and_policy_are_independent() -> Result<()> {
        let app = Path::new("fixture");
        let version = "1.2.3".parse()?;
        let good = Fake(SIG.into());
        let id = verify(&good, app, version)?;
        anyhow::ensure!(verify(&good, app, "1.2.4".parse()?).is_err());
        for token in [
            TEAM,
            BUNDLE_ID,
            "runtime",
            "arm64",
            "designated => ",
            "stable",
        ] {
            anyhow::ensure!(verify(&Fake(SIG.replace(token, "")), app, version).is_err());
        }
        anyhow::ensure!(candidate(&good, app, version, &id).is_err());
        anyhow::ensure!(candidate(&good, app, version, &Identity("other".into())).is_err());
        Ok(())
    }
}
