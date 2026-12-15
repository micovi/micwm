//! Whether an app lets `AXEnhancedUserInterface` be switched off around frame writes.
//!
//! Apps with the attribute on animate or delay frame changes, so it is switched off
//! while writing and back on after. Some apps report it on but refuse to have it
//! changed: Chrome answers `kAXErrorNotImplemented`. Such an app is not asked again,
//! and its refusal is not a failure: the frames are written anyway.

use crate::ax_error::{AxError, AxFailure, AxResult};

/// What is known about one app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Toggle {
    /// Not tried yet.
    #[default]
    Untried,
    /// The app accepted a change.
    Works,
    /// The app refuses changes; do not ask again.
    Refused,
}

/// What to do with the answer to switching the attribute off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// What is known about the app afterwards.
    pub toggle: Toggle,
    /// Whether the attribute must be switched on again after the writes.
    pub restore: bool,
    /// The error to record as a failure, if any.
    pub failure: Option<AxError>,
}

/// Whether to try switching the attribute off before writing, given what is known
/// and whether the app reports it on.
#[must_use]
pub fn should_switch_off(toggle: Toggle, reported_on: bool) -> bool {
    reported_on && toggle != Toggle::Refused
}

/// Interprets the answer to switching the attribute off.
#[must_use]
pub fn switched_off(toggle: Toggle, result: AxResult<()>) -> Outcome {
    match result {
        Ok(()) => Outcome {
            toggle: Toggle::Works,
            restore: true,
            failure: None,
        },
        Err(AxError::Failed(AxFailure::Unsupported)) => Outcome {
            toggle: Toggle::Refused,
            restore: false,
            failure: None,
        },
        Err(error) => Outcome {
            toggle,
            restore: false,
            failure: Some(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_app_that_reports_it_on_and_has_not_refused_is_asked() {
        assert!(should_switch_off(Toggle::Untried, true));
        assert!(should_switch_off(Toggle::Works, true));
        assert!(!should_switch_off(Toggle::Refused, true));
        assert!(!should_switch_off(Toggle::Untried, false));
    }

    #[test]
    fn an_accepted_change_is_undone_after_the_writes() {
        let outcome = switched_off(Toggle::Untried, Ok(()));
        assert_eq!(outcome.toggle, Toggle::Works);
        assert!(outcome.restore);
        assert_eq!(outcome.failure, None);
    }

    #[test]
    fn a_refusal_is_remembered_and_is_not_a_failure() {
        let refused = Err(AxError::Failed(AxFailure::Unsupported));
        let outcome = switched_off(Toggle::Untried, refused);
        assert_eq!(outcome.toggle, Toggle::Refused);
        assert!(!outcome.restore);
        assert_eq!(outcome.failure, None);
    }

    #[test]
    fn a_timeout_is_a_failure_and_changes_nothing_known() {
        let outcome = switched_off(Toggle::Works, Err(AxError::TimedOut));
        assert_eq!(outcome.toggle, Toggle::Works);
        assert!(!outcome.restore);
        assert_eq!(outcome.failure, Some(AxError::TimedOut));
    }

    #[test]
    fn not_implemented_reads_as_a_refusal() {
        let code = crate::ax_error::AX_NOT_IMPLEMENTED;
        let outcome = switched_off(Toggle::Untried, crate::ax_error::ax_check(code));
        assert_eq!(outcome.toggle, Toggle::Refused);
        assert_eq!(outcome.failure, None);
    }
}
