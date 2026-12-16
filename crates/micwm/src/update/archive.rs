use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::{self, Cursor, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use zip::ZipArchive;

use super::release::Version;
use super::tools::{Fetch, Resource};

const EXPANDED: u64 = 256 << 20;
const ENTRIES: usize = 256;
const BIN: &str = "micwm.app/Contents/MacOS/micwm";
const ICON: &str = "micwm.app/Contents/Resources/micwm.icns";

pub fn download(fetch: &dyn Fetch, version: Version) -> Result<Vec<u8>> {
    let url = version.download();
    let record = fetch.get(&format!("{url}.sha256"), Resource::Checksum)?;
    let sum = checksum(&record, &version.file())?;
    let data = fetch.get(&url, Resource::Archive)?;
    let mut actual = String::new();
    for byte in Sha256::digest(&data) {
        write!(actual, "{byte:02x}")?;
    }
    ensure!(sum == actual, "SHA-256 mismatch");
    Ok(data)
}

fn checksum<'a>(record: &'a [u8], name: &str) -> Result<&'a str> {
    let text = std::str::from_utf8(record)?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let Some((sum, file)) = text.split_once("  ") else {
        bail!("invalid checksum record")
    };
    ensure!(file == name, "wrong filename in checksum");
    ensure!(
        sum.len() == 64
            && sum
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "invalid SHA-256"
    );
    Ok(sum)
}

// Only the paths that bundle.sh, codesign and stapler produce are materialized.
// Never restore metadata-supplied permissions, extended attributes or links.
fn destination(name: &str, directory: bool) -> Result<Option<&str>> {
    ensure!(
        name.is_ascii() && !name.contains(['\\', '\0']),
        "invalid ZIP name"
    );
    let clean = name.strip_suffix('/').unwrap_or(name);
    for part in clean.split('/') {
        ensure!(
            !part.is_empty() && part != "." && part != "..",
            "unsafe ZIP entry"
        );
    }
    // ditto may place AppleDouble sidecars beside each file instead of in __MACOSX.
    // These are never written, including metadata for the app directory itself.
    let sidecar = name.rsplit('/').next().is_some_and(|s| s.starts_with("._"));
    if name.starts_with("__MACOSX/")
        || name == "._micwm.app"
        || (name.starts_with("micwm.app/") && sidecar)
    {
        return Ok(None);
    }
    if directory {
        ensure!(
            [
                "micwm.app/",
                "micwm.app/Contents/",
                "micwm.app/Contents/MacOS/",
                "micwm.app/Contents/Resources/",
                "micwm.app/Contents/_CodeSignature/"
            ]
            .contains(&name),
            "unexpected ZIP directory"
        );
        return Ok(None);
    }
    ensure!(
        [
            BIN,
            ICON,
            "micwm.app/Contents/Info.plist",
            "micwm.app/Contents/CodeResources",
            "micwm.app/Contents/_CodeSignature/CodeResources"
        ]
        .contains(&name),
        "unexpected file in micwm archive"
    );
    Ok(Some(name))
}

pub fn extract(bytes: &[u8], staging: &Path) -> Result<()> {
    unpack(bytes, staging, EXPANDED)
}

fn unpack(bytes: &[u8], staging: &Path, limit: u64) -> Result<()> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))?;
    ensure!(zip.len() <= ENTRIES, "too many ZIP entries");
    zip.validate_header_consistency()?;
    ensure!(!zip.has_overlapping_entries()?, "overlapping ZIP entries");
    let root = staging.join("micwm.app");
    std::fs::create_dir(&root)?;
    let contents = root.join("Contents");
    std::fs::create_dir(&contents)?;
    for dir in ["MacOS", "Resources", "_CodeSignature"] {
        std::fs::create_dir(contents.join(dir))?;
    }
    let mut remaining = limit;
    for index in 0..zip.len() {
        let entry = zip.by_index(index)?;
        let mode = entry.unix_mode().unwrap_or_default() & 0o170_000;
        ensure!(
            [0, 0o040_000, 0o100_000].contains(&mode) && !entry.is_symlink(),
            "links and special ZIP files are forbidden"
        );
        ensure!(entry.size() <= remaining, "expanded archive too large");
        let raw = std::str::from_utf8(entry.name_raw())?;
        ensure!(raw == entry.name()?, "ambiguous ZIP entry");
        let Some(name) = destination(raw, entry.is_dir())? else {
            continue;
        };
        let mode = if name == BIN { 0o755 } else { 0o644 };
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(staging.join(name))
            .context("creating staged file")?;
        let size = entry.size();
        let written = io::copy(&mut entry.take(remaining + 1), &mut file)?;
        ensure!(written == size && written <= remaining, "invalid ZIP size");
        remaining -= written;
        file.sync_all()?;
    }
    ensure!(
        staging.join(BIN).is_file() && contents.join("Info.plist").is_file(),
        "incomplete application bundle"
    );
    for dir in [
        contents.join("MacOS"),
        contents.join("_CodeSignature"),
        contents,
        root,
    ] {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use proptest::prelude::*;
    use std::io::Write;

    struct Fixture(&'static [u8]);
    impl Fetch for Fixture {
        fn get(&self, url: &str, kind: Resource) -> Result<Vec<u8>> {
            ensure!(
                url.starts_with("https://github.com/micovi/micwm/releases/download/v1.2.3/"),
                "unexpected URL"
            );
            match kind {
                Resource::Checksum => Ok(format!(
                    "{}  micwm-1.2.3-arm64.zip\n",
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                )
                .into_bytes()),
                Resource::Archive => Ok(self.0.to_vec()),
                Resource::Metadata => bail!("unexpected metadata"),
            }
        }
    }

    #[test]
    fn download_checks_exact_bytes() -> Result<()> {
        anyhow::ensure!(download(&Fixture(b"abc"), "1.2.3".parse()?)? == b"abc");
        anyhow::ensure!(download(&Fixture(b"bad"), "1.2.3".parse()?).is_err());
        for record in ["bad", "abc  zip", "123  wrong", "a  zip\nxyz"] {
            anyhow::ensure!(checksum(record.as_bytes(), "zip").is_err());
        }
        Ok(())
    }

    proptest! {
        #[test]
        fn checksum_is_a_single_record(s in ".*") {
            if let Ok(sum)=checksum(s.as_bytes(),"a.zip") {
                prop_assert_eq!(sum.len(),64);
                prop_assert_eq!(s.trim_end(), format!("{sum}  a.zip"));
            }
        }
    }

    fn archive(names: &[&str]) -> Result<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            writer.start_file(*name, zip::write::SimpleFileOptions::default())?;
            writer.write_all(b"sample")?;
        }
        Ok(writer.finish()?.into_inner())
    }

    #[test]
    fn unpack_only_known_files() -> Result<()> {
        let dir = TempDir::new();
        let valid = archive(&[BIN, "micwm.app/Contents/Info.plist"])?;
        extract(&valid, dir.path())?;
        anyhow::ensure!(std::fs::read(dir.path().join(BIN))? == b"sample");
        anyhow::ensure!(extract(&valid, dir.path()).is_err());
        anyhow::ensure!(unpack(&valid, TempDir::new().path(), 7).is_err());
        anyhow::ensure!(extract(&archive(&[BIN])?, TempDir::new().path()).is_err());
        anyhow::ensure!(extract(b"invalid", TempDir::new().path()).is_err());
        for bad in [
            "../escape",
            "micwm.app/../a",
            "/tmp/x",
            "a\\b",
            "a//b",
            "a",
            "a\0b",
        ] {
            anyhow::ensure!(destination(bad, false).is_err());
        }
        anyhow::ensure!(destination("other/", true).is_err());
        anyhow::ensure!(destination("__MACOSX/._entry", false)? == None);
        Ok(())
    }

    #[test]
    fn duplicate_names_truncation_and_entry_limits_abort_extraction() -> Result<()> {
        let info = "micwm.app/Contents/Info.plist";
        let other = "micwm.app/Contents/Inf0.plist";
        let mut bytes = archive(&[BIN, info, other])?;
        while let Some(i) = bytes
            .windows(other.len())
            .position(|w| w == other.as_bytes())
        {
            bytes[i..i + info.len()].copy_from_slice(info.as_bytes());
        }
        ensure!(extract(&bytes, TempDir::new().path()).is_err());
        let valid = archive(&[BIN, info])?;
        ensure!(extract(&valid[..valid.len() / 2], TempDir::new().path()).is_err());
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for index in 0..=ENTRIES {
            writer.start_file(
                format!("__MACOSX/._{index}"),
                zip::write::SimpleFileOptions::default(),
            )?;
        }
        let bytes = writer.finish()?.into_inner();
        let error = extract(&bytes, TempDir::new().path())
            .err()
            .context("entry count")?;
        ensure!(error.to_string().contains("too many"));
        Ok(())
    }

    #[test]
    fn release_packager_preserves_the_stapled_layout() -> Result<()> {
        let dir = TempDir::new();
        let base = dir.path();
        let app = base.join("micwm.app");
        let archive = base.join("micwm.zip");
        for name in [
            BIN,
            "micwm.app/Contents/Info.plist",
            "micwm.app/Contents/CodeResources",
            "micwm.app/Contents/_CodeSignature/CodeResources",
            ICON,
        ] {
            let path = base.join(name);
            std::fs::create_dir_all(path.parent().context("parent")?)?;
            std::fs::write(path, b"fixture")?;
        }
        let status = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&archive)
            .status()?;
        ensure!(status.success());
        let target = TempDir::new();
        extract(&std::fs::read(archive)?, target.path())?;
        ensure!(
            std::fs::read(target.path().join("micwm.app/Contents/CodeResources"))? == b"fixture"
        );
        ensure!(std::fs::read(target.path().join(ICON))? == b"fixture");
        Ok(())
    }

    #[test]
    fn symlink_instead_of_executable_is_rejected() -> Result<()> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer.add_symlink(
            BIN,
            "../../outside",
            zip::write::SimpleFileOptions::default(),
        )?;
        let bytes = writer.finish()?.into_inner();
        let dir = TempDir::new();
        ensure!(extract(&bytes, dir.path()).is_err());
        ensure!(!dir.path().join(BIN).is_symlink());
        Ok(())
    }
}
