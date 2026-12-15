//! Updates use the same response envelope as other commands.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateAction {
    Check,
    Install,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    Direct,
    Homebrew,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateOutcome {
    Current,
    Available,
    Installed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateView {
    pub current: String,
    pub latest: String,
    pub notes: String,
    /// Plain text excerpts for the native window, never actions or URLs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<String>,
    pub method: Distribution,
    pub outcome: UpdateOutcome,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Reply, Request, Response, decode, encode};

    #[test]
    fn updates_round_trip() {
        for action in [UpdateAction::Check, UpdateAction::Install] {
            let request = Request::Update {
                action,
                caller: None,
            };
            assert_eq!(
                encode(&request)
                    .and_then(|line| decode::<Request>(&line))
                    .ok(),
                Some(request)
            );
        }
        let view = UpdateView {
            current: "0.1.0".into(),
            latest: "0.2.0".into(),
            notes: "url".into(),
            highlights: vec!["Improved keyboard navigation".into()],
            method: Distribution::Homebrew,
            outcome: UpdateOutcome::Available,
        };
        for reply in [Reply::UpdatePending { id: 17 }, Reply::Update(view)] {
            let response = Response::ok(5, reply);
            assert_eq!(
                encode(&response)
                    .and_then(|line| decode::<Response>(&line))
                    .ok(),
                Some(response)
            );
        }
    }
}
