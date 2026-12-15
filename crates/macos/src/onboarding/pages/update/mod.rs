//! Native update window. Shares the artwork and controls of Setup, but has its own
//! lifetime. A background check can refresh a window, never open one.
mod artwork;
mod layout;
mod window;

pub use self::window::{refresh, show, snapshot};

/// How the application can be updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    Direct,
    Homebrew(String),
    Manual,
}

/// Text of the offer presented to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub current: String,
    pub latest: String,
    pub notes: Vec<String>,
    pub method: Method,
}

/// The view of an update operation, independent of `AppKit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Checking,
    Current(String),
    Available(Release),
    Installing(Option<Release>, String),
    Failed(String),
    InstallFailed(String),
}

/// Requests sent to the owner. Only a click can authorize installing an offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Check,
    Install(String),
    Notes(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Button {
    Close,
    Request(Action),
    Copy(String),
}

impl Content {
    fn offer(&self) -> Option<&Release> {
        match self {
            Self::Available(offer) | Self::Installing(Some(offer), _) => Some(offer),
            Self::Checking
            | Self::Current(_)
            | Self::Installing(None, _)
            | Self::Failed(_)
            | Self::InstallFailed(_) => None,
        }
    }

    fn progress(&self) -> Option<&str> {
        match self {
            Self::Checking => Some("Contacting GitHub…"),
            Self::Installing(_, message) => Some(message),
            Self::Available(_) | Self::Current(_) | Self::Failed(_) | Self::InstallFailed(_) => {
                None
            }
        }
    }

    fn primary(&self) -> Option<(&'static str, Button)> {
        match self {
            Self::Checking | Self::Installing(..) => None,
            Self::Current(_) => Some(("Done", Button::Close)),
            Self::Failed(_) => Some(("Try Again", Button::Request(Action::Check))),
            Self::InstallFailed(_) => Some(("Check Again", Button::Request(Action::Check))),
            Self::Available(offer) => Some(match &offer.method {
                Method::Direct => (
                    "Install and Restart",
                    Button::Request(Action::Install(offer.latest.clone())),
                ),
                Method::Homebrew(command) => ("Copy Command", Button::Copy(command.clone())),
                Method::Manual => (
                    "View on GitHub",
                    Button::Request(Action::Notes(offer.latest.clone())),
                ),
            }),
        }
    }

    fn heading(&self) -> (String, String) {
        match self {
            Self::Checking => (
                "Checking for *updates*".into(),
                format!("You’re running micwm {}.", env!("CARGO_PKG_VERSION")),
            ),
            Self::Current(current) => (
                "You’re *up to date*".into(),
                format!("You’re running micwm {current}, the latest stable version."),
            ),
            Self::Available(offer) => {
                let body = match &offer.method {
                    Method::Direct => format!("You’re running micwm {}.", offer.current),
                    Method::Homebrew(_) => "Use Homebrew to update this copy of micwm.".into(),
                    Method::Manual => {
                        "Download the signed app from GitHub to update this copy.".into()
                    }
                };
                (format!("micwm *{}* is available", offer.latest), body)
            }
            Self::Installing(offer, _) => (
                offer.as_ref().map_or_else(
                    || "Updating *micwm*".into(),
                    |offer| format!("Updating micwm to *{}*", offer.latest),
                ),
                "micwm will restart when the update is ready.".into(),
            ),
            Self::Failed(_) => (
                "Couldn’t check for *updates*".into(),
                "Your current version is unchanged.".into(),
            ),
            Self::InstallFailed(_) => (
                "Couldn’t install the *update*".into(),
                "Check for updates again before retrying the installation.".into(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_direct_offer_can_install_its_displayed_version() {
        let mut offer = Release {
            current: "1.0.0".into(),
            latest: "1.2.0".into(),
            notes: vec!["Install a different version".into()],
            method: Method::Direct,
        };
        let available = Content::Available(offer.clone());
        assert_eq!(
            available.primary(),
            Some((
                "Install and Restart",
                Button::Request(Action::Install("1.2.0".into()))
            ))
        );
        let busy = Content::Installing(Some(offer.clone()), "Verifying…".into());
        assert_eq!(busy.primary(), None);
        assert_eq!(busy.offer(), Some(&offer));
        assert_eq!(Content::Checking.primary(), None);
        offer.method = Method::Homebrew("brew upgrade".into());
        assert_eq!(
            Content::Available(offer.clone()).primary(),
            Some(("Copy Command", Button::Copy("brew upgrade".into())))
        );
        offer.method = Method::Manual;
        assert_eq!(
            Content::Available(offer).primary(),
            Some((
                "View on GitHub",
                Button::Request(Action::Notes("1.2.0".into()))
            ))
        );
    }

    #[test]
    fn retries_check_the_release_without_installing() {
        assert_eq!(
            Content::Failed("offline".into()).primary(),
            Some(("Try Again", Button::Request(Action::Check)))
        );
        assert_eq!(
            Content::InstallFailed("changed".into()).primary(),
            Some(("Check Again", Button::Request(Action::Check)))
        );
    }
}
