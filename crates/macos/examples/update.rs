//! Render update states with sample notes. No system changes or network calls.
//! Run `cargo run -p micwm-macos --example update -- <output-directory>`.
use std::io;
use std::path::PathBuf;

use micwm_macos::onboarding::update::{Content, Method, Release, snapshot};

fn main() -> io::Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("usage: update <output-directory>"))?;
    std::fs::create_dir_all(&dir)?;
    let mut offer = Release {
        current: "0.1.0".into(),
        latest: "0.2.0".into(),
        notes: vec![
            "Click a workspace in the menu bar to switch to it.".into(),
            "See your keyboard shortcuts in Setup.".into(),
            "Check for updates automatically each day.".into(),
        ],
        method: Method::Direct,
    };
    snapshot(Content::Available(offer.clone()), &dir, "available")?;
    let installing = Content::Installing(Some(offer.clone()), "Verifying update…".into());
    snapshot(installing, &dir, "installing")?;
    snapshot(Content::Current(offer.current.clone()), &dir, "current")?;
    snapshot(Content::Checking, &dir, "checking")?;
    snapshot(
        Content::Failed(
            "No public release is available. The repository may still be private.".into(),
        ),
        &dir,
        "error",
    )?;
    snapshot(
        Content::InstallFailed(
            "The release changed. Review the new version before installing.".into(),
        ),
        &dir,
        "install-error",
    )?;
    offer.method = Method::Homebrew("brew upgrade --cask micovi/tap/micwm".into());
    snapshot(Content::Available(offer.clone()), &dir, "brew")?;
    offer.method = Method::Direct;
    offer.notes.insert(
        0,
        "Move windows between workspaces without losing track of your focused window, \
         even after reconnecting an external display."
            .into(),
    );
    offer.notes.extend(offer.notes.clone());
    snapshot(Content::Available(offer.clone()), &dir, "long")?;
    offer.method = Method::Manual;
    offer.notes.clear();
    snapshot(Content::Available(offer), &dir, "manual")
}
