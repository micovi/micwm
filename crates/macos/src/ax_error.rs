//! Accessibility error codes and their mapping to a tri-state result.
//!
//! Every Accessibility call ends in one of three ways: it worked, it failed, or the
//! app did not answer within the messaging timeout. The distinction matters because a
//! timeout must never be read as "the window is gone".

use micwm_core::PlatformError;

/// `kAXErrorSuccess`.
pub const AX_SUCCESS: i32 = 0;
/// `kAXErrorFailure`.
pub const AX_FAILURE: i32 = -25200;
/// `kAXErrorIllegalArgument`.
pub const AX_ILLEGAL_ARGUMENT: i32 = -25201;
/// `kAXErrorInvalidUIElement`: the element no longer exists.
pub const AX_INVALID_ELEMENT: i32 = -25202;
/// `kAXErrorInvalidUIElementObserver`.
pub const AX_INVALID_OBSERVER: i32 = -25203;
/// `kAXErrorCannotComplete`: messaging failed, which is what a timeout returns.
pub const AX_CANNOT_COMPLETE: i32 = -25204;
/// `kAXErrorAttributeUnsupported`.
pub const AX_ATTRIBUTE_UNSUPPORTED: i32 = -25205;
/// `kAXErrorActionUnsupported`.
pub const AX_ACTION_UNSUPPORTED: i32 = -25206;
/// `kAXErrorNotificationUnsupported`.
pub const AX_NOTIFICATION_UNSUPPORTED: i32 = -25207;
/// `kAXErrorNotImplemented`.
pub const AX_NOT_IMPLEMENTED: i32 = -25208;
/// `kAXErrorNotificationAlreadyRegistered`.
pub const AX_ALREADY_REGISTERED: i32 = -25209;
/// `kAXErrorNotificationNotRegistered`.
pub const AX_NOT_REGISTERED: i32 = -25210;
/// `kAXErrorAPIDisabled`: the Accessibility permission is missing.
pub const AX_API_DISABLED: i32 = -25211;
/// `kAXErrorNoValue`.
pub const AX_NO_VALUE: i32 = -25212;

/// Why an Accessibility call did not produce a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AxError {
    /// The app did not answer within the messaging timeout. Nothing is known about the
    /// element; it must be assumed to still exist.
    #[error("the app did not answer in time")]
    TimedOut,
    /// The call was answered with an error.
    #[error("{0}")]
    Failed(AxFailure),
}

/// The kinds of definite failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AxFailure {
    /// The element no longer exists (`kAXErrorInvalidUIElement`).
    #[error("the element no longer exists")]
    InvalidElement,
    /// The Accessibility permission is missing (`kAXErrorAPIDisabled`).
    #[error("the Accessibility permission is not granted")]
    ApiDisabled,
    /// The attribute, action, or notification is not supported by the element.
    #[error("not supported by the element")]
    Unsupported,
    /// Any other error code.
    #[error("accessibility error {0}")]
    Other(i32),
}

/// The result of every Accessibility call in this crate: ok, failed, or timed out.
pub type AxResult<T> = Result<T, AxError>;

/// What an error code means for a read of an optional attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxStatus {
    /// The call succeeded.
    Success,
    /// The call was answered: the element has no such attribute or it has no value.
    Absent,
    /// The call failed or timed out.
    Error(AxError),
}

/// Maps a raw `AXError` code to its meaning.
#[must_use]
pub const fn ax_status(code: i32) -> AxStatus {
    match code {
        AX_SUCCESS => AxStatus::Success,
        AX_NO_VALUE | AX_ATTRIBUTE_UNSUPPORTED => AxStatus::Absent,
        AX_CANNOT_COMPLETE => AxStatus::Error(AxError::TimedOut),
        AX_INVALID_ELEMENT => AxStatus::Error(AxError::Failed(AxFailure::InvalidElement)),
        AX_API_DISABLED => AxStatus::Error(AxError::Failed(AxFailure::ApiDisabled)),
        AX_ACTION_UNSUPPORTED | AX_NOTIFICATION_UNSUPPORTED | AX_NOT_IMPLEMENTED => {
            AxStatus::Error(AxError::Failed(AxFailure::Unsupported))
        }
        other => AxStatus::Error(AxError::Failed(AxFailure::Other(other))),
    }
}

/// Maps a raw code to a result for calls where "absent" is an error too (writes and
/// actions).
///
/// # Errors
///
/// Any code other than success; an absent attribute counts as
/// [`AxFailure::Unsupported`].
pub const fn ax_check(code: i32) -> AxResult<()> {
    match ax_status(code) {
        AxStatus::Success => Ok(()),
        AxStatus::Absent => Err(AxError::Failed(AxFailure::Unsupported)),
        AxStatus::Error(error) => Err(error),
    }
}

/// Maps a raw code to a result for reads of optional attributes.
///
/// # Errors
///
/// A failure or a timeout; an absent attribute is `Ok(false)`.
pub const fn ax_present(code: i32) -> AxResult<bool> {
    match ax_status(code) {
        AxStatus::Success => Ok(true),
        AxStatus::Absent => Ok(false),
        AxStatus::Error(error) => Err(error),
    }
}

/// Maps the raw code of `AXObserverAddNotification` to whether the notification is
/// registered. A second registration counts as registered. `Ok(false)` means the
/// element answered that it does not send this notification
/// (`kAXErrorNotificationUnsupported`), which is no reason to give up on the others.
///
/// # Errors
///
/// Any other code. `kAXErrorNotImplemented` and `kAXErrorCannotComplete` stay errors:
/// an app that is still launching answers with them and must be asked again.
pub const fn ax_registered(code: i32) -> AxResult<bool> {
    match code {
        AX_ALREADY_REGISTERED => Ok(true),
        AX_NOTIFICATION_UNSUPPORTED => Ok(false),
        other => match ax_check(other) {
            Ok(()) => Ok(true),
            Err(error) => Err(error),
        },
    }
}

/// The name of a raw `AXError` code as the system headers spell it.
#[must_use]
pub const fn code_name(code: i32) -> &'static str {
    match code {
        AX_SUCCESS => "kAXErrorSuccess",
        AX_FAILURE => "kAXErrorFailure",
        AX_ILLEGAL_ARGUMENT => "kAXErrorIllegalArgument",
        AX_INVALID_ELEMENT => "kAXErrorInvalidUIElement",
        AX_INVALID_OBSERVER => "kAXErrorInvalidUIElementObserver",
        AX_CANNOT_COMPLETE => "kAXErrorCannotComplete",
        AX_ATTRIBUTE_UNSUPPORTED => "kAXErrorAttributeUnsupported",
        AX_ACTION_UNSUPPORTED => "kAXErrorActionUnsupported",
        AX_NOTIFICATION_UNSUPPORTED => "kAXErrorNotificationUnsupported",
        AX_NOT_IMPLEMENTED => "kAXErrorNotImplemented",
        AX_ALREADY_REGISTERED => "kAXErrorNotificationAlreadyRegistered",
        AX_NOT_REGISTERED => "kAXErrorNotificationNotRegistered",
        AX_API_DISABLED => "kAXErrorAPIDisabled",
        AX_NO_VALUE => "kAXErrorNoValue",
        _ => "unknown AXError",
    }
}

impl AxError {
    /// A raw code that maps to this error. [`AxFailure::Unsupported`] stands for
    /// several codes and gives `kAXErrorAttributeUnsupported`.
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::TimedOut => AX_CANNOT_COMPLETE,
            Self::Failed(AxFailure::InvalidElement) => AX_INVALID_ELEMENT,
            Self::Failed(AxFailure::ApiDisabled) => AX_API_DISABLED,
            Self::Failed(AxFailure::Unsupported) => AX_ATTRIBUTE_UNSUPPORTED,
            Self::Failed(AxFailure::Other(code)) => code,
        }
    }

    /// Whether the error proves that the element is gone. A timeout never does.
    #[must_use]
    pub const fn proves_gone(self) -> bool {
        match self {
            Self::Failed(AxFailure::InvalidElement) => true,
            Self::TimedOut
            | Self::Failed(AxFailure::ApiDisabled | AxFailure::Unsupported | AxFailure::Other(_)) => {
                false
            }
        }
    }
}

impl From<AxError> for PlatformError {
    fn from(error: AxError) -> Self {
        match error {
            AxError::TimedOut => Self::TimedOut,
            AxError::Failed(AxFailure::ApiDisabled) => Self::NotTrusted,
            AxError::Failed(
                failure
                @ (AxFailure::InvalidElement | AxFailure::Unsupported | AxFailure::Other(_)),
            ) => Self::Failed(failure.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_is_success() {
        assert_eq!(ax_status(AX_SUCCESS), AxStatus::Success);
        assert_eq!(ax_check(AX_SUCCESS), Ok(()));
        assert_eq!(ax_present(AX_SUCCESS), Ok(true));
    }

    #[test]
    fn cannot_complete_is_a_timeout_and_never_proves_gone() {
        assert_eq!(
            ax_status(AX_CANNOT_COMPLETE),
            AxStatus::Error(AxError::TimedOut)
        );
        assert_eq!(ax_check(AX_CANNOT_COMPLETE), Err(AxError::TimedOut));
        assert!(!AxError::TimedOut.proves_gone());
    }

    #[test]
    fn missing_values_are_absent_for_reads_and_errors_for_writes() {
        for code in [AX_NO_VALUE, AX_ATTRIBUTE_UNSUPPORTED] {
            assert_eq!(ax_status(code), AxStatus::Absent);
            assert_eq!(ax_present(code), Ok(false));
            assert_eq!(ax_check(code), Err(AxError::Failed(AxFailure::Unsupported)));
        }
    }

    #[test]
    fn only_an_invalid_element_proves_gone() {
        let invalid = AxError::Failed(AxFailure::InvalidElement);
        assert_eq!(ax_check(AX_INVALID_ELEMENT), Err(invalid));
        assert!(invalid.proves_gone());
        for code in [
            AX_FAILURE,
            AX_ILLEGAL_ARGUMENT,
            AX_ACTION_UNSUPPORTED,
            AX_NOTIFICATION_UNSUPPORTED,
            AX_NOT_IMPLEMENTED,
            AX_ALREADY_REGISTERED,
            AX_API_DISABLED,
            -1,
        ] {
            let error = ax_check(code).unwrap_err();
            assert!(!error.proves_gone(), "{code}");
            assert_ne!(error, AxError::TimedOut, "{code}");
        }
    }

    #[test]
    fn a_notification_is_registered_once_or_twice_and_may_be_unsupported() {
        assert_eq!(ax_registered(AX_SUCCESS), Ok(true));
        assert_eq!(ax_registered(AX_ALREADY_REGISTERED), Ok(true));
        assert_eq!(ax_registered(AX_NOTIFICATION_UNSUPPORTED), Ok(false));
    }

    #[test]
    fn an_app_that_is_not_ready_fails_the_registration() {
        assert_eq!(ax_registered(AX_CANNOT_COMPLETE), Err(AxError::TimedOut));
        assert_eq!(
            ax_registered(AX_NOT_IMPLEMENTED),
            Err(AxError::Failed(AxFailure::Unsupported))
        );
        assert_eq!(
            ax_registered(AX_INVALID_ELEMENT),
            Err(AxError::Failed(AxFailure::InvalidElement))
        );
        assert_eq!(
            ax_registered(AX_API_DISABLED),
            Err(AxError::Failed(AxFailure::ApiDisabled))
        );
    }

    #[test]
    fn unknown_codes_keep_their_number() {
        assert_eq!(
            ax_check(AX_FAILURE),
            Err(AxError::Failed(AxFailure::Other(AX_FAILURE)))
        );
        assert_eq!(
            AxError::Failed(AxFailure::Other(-7)).to_string(),
            "accessibility error -7"
        );
    }

    #[test]
    fn codes_have_their_header_names() {
        assert_eq!(code_name(AX_CANNOT_COMPLETE), "kAXErrorCannotComplete");
        assert_eq!(code_name(AX_INVALID_ELEMENT), "kAXErrorInvalidUIElement");
        assert_eq!(code_name(AX_NO_VALUE), "kAXErrorNoValue");
        assert_eq!(code_name(-1), "unknown AXError");
    }

    #[test]
    fn an_error_gives_a_code_that_maps_back_to_it() {
        for error in [
            AxError::TimedOut,
            AxError::Failed(AxFailure::InvalidElement),
            AxError::Failed(AxFailure::ApiDisabled),
            AxError::Failed(AxFailure::Unsupported),
            AxError::Failed(AxFailure::Other(AX_FAILURE)),
        ] {
            assert_eq!(ax_check(error.code()), Err(error));
        }
    }

    #[test]
    fn platform_errors_keep_the_tri_state() {
        assert_eq!(
            PlatformError::from(AxError::TimedOut),
            PlatformError::TimedOut
        );
        assert_eq!(
            PlatformError::from(AxError::Failed(AxFailure::ApiDisabled)),
            PlatformError::NotTrusted
        );
        assert_eq!(
            PlatformError::from(AxError::Failed(AxFailure::InvalidElement)),
            PlatformError::Failed("the element no longer exists".to_owned())
        );
    }
}
