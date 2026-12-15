//! An explicit menu choice opens the panel. The indicator refresh path only
//! updates an existing panel. The window never owns network or installer work.
use micwm_ipc::{Distribution, UpdateAction, UpdateOutcome, UpdateView};
use micwm_macos::onboarding::update::{self, Action, Content, Method, Release};

use super::{DaemonInput, DaemonSender, open_in_background};
use crate::log;
use crate::seams::UpdateDisplay;
use crate::update::{BREW, Version};

fn offer(view: &UpdateView) -> Release {
    Release {
        current: view.current.clone(),
        latest: view.latest.clone(),
        notes: view.highlights.clone(),
        method: match view.method {
            Distribution::Homebrew => Method::Homebrew(BREW.to_owned()),
            Distribution::Direct => Method::Direct,
            Distribution::Manual => Method::Manual,
        },
    }
}

fn content(display: &UpdateDisplay) -> Option<Content> {
    Some(match display {
        UpdateDisplay::Idle => return None,
        UpdateDisplay::Busy(_) => Content::Checking,
        UpdateDisplay::Installing(view, step) => {
            Content::Installing(view.as_ref().map(offer), step.clone())
        }
        UpdateDisplay::Result(view) => match view.outcome {
            UpdateOutcome::Available => Content::Available(offer(view)),
            UpdateOutcome::Current => Content::Current(view.current.clone()),
            UpdateOutcome::Installed => Content::Current(view.latest.clone()),
        },
        UpdateDisplay::Failed(action, why) => {
            let details: String = why.chars().take(1200).collect();
            match action {
                UpdateAction::Check => Content::Failed(details),
                UpdateAction::Install => Content::InstallFailed(details),
            }
        }
    })
}

pub(crate) fn refresh(display: &UpdateDisplay) {
    if let Some(state) = content(display) {
        update::refresh(state);
    }
}

fn dispatch(daemon: &DaemonSender, action: Action) {
    let event = match action {
        Action::Notes(version) => {
            // Derive the link again. Release text can never supply an open target.
            if let Ok(version) = version.parse::<Version>() {
                open_in_background(vec![vec![version.notes().into()]]);
            }
            return;
        }
        Action::Check => DaemonInput::CheckUpdates,
        Action::Install(version) => DaemonInput::Install(version),
    };
    if let Err(error) = daemon.send(event) {
        update::refresh(Content::Failed(error.to_string()));
    }
}

fn open(daemon: &DaemonSender, state: Content) {
    let queue = daemon.clone();
    if let Err(error) = update::show(state, move |action| dispatch(&queue, action)) {
        log::warn(&format!("cannot open the update window: {error}"));
    }
}

pub(super) fn check(daemon: &DaemonSender) {
    open(daemon, Content::Checking);
    dispatch(daemon, Action::Check);
}

pub(super) fn review(daemon: &DaemonSender, display: &UpdateDisplay) {
    if let Some(state) = content(display) {
        open(daemon, state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Result, bail, ensure};

    #[test]
    fn menu_and_progress_share_the_pinned_release() -> Result<()> {
        let version: Version = "0.2.0".parse()?;
        let mut view = version.view("0.1.0".parse()?, Distribution::Direct);
        view.highlights.push("Keep the current layout".to_owned());
        let shown = content(&UpdateDisplay::Result(view.clone()));
        let Some(Content::Available(offer)) = shown else {
            bail!("missing release")
        };
        ensure!(offer.latest == "0.2.0" && offer.notes == view.highlights);
        ensure!(offer.method == Method::Direct);
        let busy = UpdateDisplay::Installing(Some(view.clone()), "Verifying…".into());
        ensure!(content(&busy) == Some(Content::Installing(Some(offer), "Verifying…".into())));
        view.method = Distribution::Homebrew;
        ensure!(super::offer(&view).method == Method::Homebrew(BREW.into()));
        view.method = Distribution::Manual;
        ensure!(super::offer(&view).method == Method::Manual);
        Ok(())
    }

    #[test]
    fn review_never_chooses_a_different_version() -> Result<()> {
        let (sender, events) = crate::queue::queue();
        dispatch(&sender, Action::Check);
        dispatch(&sender, Action::Install("1.2.3".into()));
        let DaemonInput::CheckUpdates = events.try_recv()? else {
            bail!("missing check")
        };
        let DaemonInput::Install(version) = events.try_recv()? else {
            bail!("missing install")
        };
        ensure!(version == "1.2.3");
        dispatch(&sender, Action::Notes("https://example.org".into()));
        ensure!(events.try_recv().is_err());
        Ok(())
    }
}
