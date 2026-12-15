//! Which Accessibility calls did not succeed: a short record for `server status` and
//! `debug windows`.
//!
//! A count alone does not say what to fix. The record keeps, for the most recent
//! distinct failures, the app, the call, and the error code. It holds no window title
//! or other content of a window.

use std::cell::Cell;
use std::collections::VecDeque;
use std::fmt;

use crate::ax_error::{AxError, ax_check, code_name};

/// How many distinct failures a [`FailureLog`] keeps.
pub const CAPACITY: usize = 32;

/// The kind of Accessibility call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AxCall {
    /// Reading an attribute.
    Read,
    /// Writing an attribute.
    Write,
    /// Performing an action.
    Action,
    /// Creating the observer of an app.
    CreateObserver,
    /// Registering a notification.
    Observe,
    /// Asking for the window ID behind an element.
    WindowId,
    /// Setting the messaging timeout.
    SetTimeout,
}

impl AxCall {
    /// A short verb for listings.
    #[must_use]
    pub const fn verb(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Action => "perform",
            Self::CreateObserver => "create observer",
            Self::Observe => "observe",
            Self::WindowId => "window id",
            Self::SetTimeout => "set timeout",
        }
    }
}

/// One call that did not succeed: what was called, on what, and the raw `AXError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fault {
    /// The kind of call.
    pub call: AxCall,
    /// The attribute, action, or notification name; empty when the call has none.
    pub name: &'static str,
    /// The raw `AXError` code.
    pub code: i32,
}

impl Fault {
    /// A fault for an error whose call is not known.
    const fn unknown(error: AxError) -> Self {
        Self {
            call: AxCall::Read,
            name: "?",
            code: error.code(),
        }
    }
}

thread_local! {
    /// The last call on this thread that did not succeed.
    static LAST: Cell<Option<Fault>> = const { Cell::new(None) };
}

/// Remembers how the last Accessibility call on this thread went: the fault when it
/// failed, `None` when it succeeded. The wrappers of the Accessibility API call this
/// after every call, so that the code that later decides an error is worth noting can
/// say which call it was, and a success in between forgets an older failure.
pub fn trace(fault: Option<Fault>) {
    LAST.with(|last| last.set(fault));
}

/// The call behind `error`: the last one traced on this thread when it produced this
/// error, else a fault that only carries the error's code. Forgets the traced call.
#[must_use]
pub fn fault_of(error: AxError) -> Fault {
    let traced = LAST.with(Cell::take);
    match traced {
        Some(fault) if ax_check(fault.code) == Err(error) => fault,
        Some(_) | None => Fault::unknown(error),
    }
}

/// A distinct failure and how often it happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureRecord {
    /// The bundle ID of the app that was asked; empty for a call about no app.
    pub bundle_id: String,
    /// The kind of call.
    pub call: AxCall,
    /// The attribute, action, or notification name.
    pub name: &'static str,
    /// The raw `AXError` code; see [`code_name`].
    pub code: i32,
    /// How often this failure was seen.
    pub count: u64,
}

impl FailureRecord {
    /// The name of the error code, such as `kAXErrorCannotComplete`.
    #[must_use]
    pub const fn code_name(&self) -> &'static str {
        code_name(self.code)
    }
}

impl fmt::Display for FailureRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let app = if self.bundle_id.is_empty() {
            "(no app)"
        } else {
            &self.bundle_id
        };
        write!(
            f,
            "{app}: {} {}: {} ({})",
            self.call.verb(),
            self.name,
            self.code_name(),
            self.code
        )?;
        if self.count > 1 {
            write!(f, " x{}", self.count)?;
        }
        Ok(())
    }
}

/// The most recent distinct failures, oldest first. Bounded by [`CAPACITY`].
#[derive(Debug, Default)]
pub struct FailureLog {
    records: VecDeque<FailureRecord>,
}

impl FailureLog {
    /// Records a failure. One that is already known is counted and becomes the most
    /// recent; a new one pushes out the one seen longest ago when the log is full.
    pub fn note(&mut self, bundle_id: &str, fault: Fault) {
        let known = self.records.iter().position(|record| {
            record.bundle_id == bundle_id
                && record.call == fault.call
                && record.name == fault.name
                && record.code == fault.code
        });
        let record = match known.and_then(|index| self.records.remove(index)) {
            Some(mut record) => {
                record.count += 1;
                record
            }
            None => FailureRecord {
                bundle_id: bundle_id.to_owned(),
                call: fault.call,
                name: fault.name,
                code: fault.code,
                count: 1,
            },
        };
        if self.records.len() >= CAPACITY {
            self.records.pop_front();
        }
        self.records.push_back(record);
    }

    /// The records, the most recent last.
    #[must_use]
    pub fn snapshot(&self) -> Vec<FailureRecord> {
        self.records.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ax_error::{AX_CANNOT_COMPLETE, AX_FAILURE, AX_INVALID_ELEMENT, AxFailure};

    const fn read(name: &'static str, code: i32) -> Fault {
        Fault {
            call: AxCall::Read,
            name,
            code,
        }
    }

    #[test]
    fn a_repeated_failure_is_counted_not_listed_twice() {
        let mut log = FailureLog::default();
        log.note("a", read("AXWindows", AX_FAILURE));
        log.note("a", read("AXWindows", AX_FAILURE));
        log.note("a", read("AXWindows", AX_FAILURE));
        let records = log.snapshot();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].count, 3);
    }

    #[test]
    fn app_call_name_and_code_each_make_a_failure_distinct() {
        let mut log = FailureLog::default();
        log.note("a", read("AXWindows", AX_FAILURE));
        log.note("b", read("AXWindows", AX_FAILURE));
        log.note("a", read("AXTitle", AX_FAILURE));
        log.note("a", read("AXWindows", AX_CANNOT_COMPLETE));
        let observe = Fault {
            call: AxCall::Observe,
            name: "AXWindows",
            code: AX_FAILURE,
        };
        log.note("a", observe);
        assert_eq!(log.snapshot().len(), 5);
    }

    #[test]
    fn a_failure_seen_again_becomes_the_most_recent() {
        let mut log = FailureLog::default();
        log.note("a", read("AXRole", AX_FAILURE));
        log.note("b", read("AXRole", AX_FAILURE));
        log.note("a", read("AXRole", AX_FAILURE));
        let apps: Vec<String> = log
            .snapshot()
            .into_iter()
            .map(|record| record.bundle_id)
            .collect();
        assert_eq!(apps, vec!["b".to_owned(), "a".to_owned()]);
    }

    #[test]
    fn a_full_log_forgets_the_failure_seen_longest_ago() {
        let mut log = FailureLog::default();
        for index in 0..=CAPACITY {
            log.note(&format!("app{index}"), read("AXRole", AX_FAILURE));
        }
        let records = log.snapshot();
        assert_eq!(records.len(), CAPACITY);
        assert_eq!(records[0].bundle_id, "app1");
        assert_eq!(records[CAPACITY - 1].bundle_id, format!("app{CAPACITY}"));
    }

    #[test]
    fn a_full_log_still_counts_a_known_failure() {
        let mut log = FailureLog::default();
        for index in 0..CAPACITY {
            log.note(&format!("app{index}"), read("AXRole", AX_FAILURE));
        }
        log.note("app0", read("AXRole", AX_FAILURE));
        let records = log.snapshot();
        assert_eq!(records.len(), CAPACITY);
        assert_eq!(records[CAPACITY - 1].bundle_id, "app0");
        assert_eq!(records[CAPACITY - 1].count, 2);
        assert_eq!(records[0].bundle_id, "app1");
    }

    #[test]
    fn a_record_reads_as_app_call_and_named_code() {
        let mut log = FailureLog::default();
        log.note("com.example.app", read("AXWindows", AX_CANNOT_COMPLETE));
        log.note("com.example.app", read("AXWindows", AX_CANNOT_COMPLETE));
        log.note("", read("AXRole", -7));
        let records = log.snapshot();
        assert_eq!(
            records[0].to_string(),
            "com.example.app: read AXWindows: kAXErrorCannotComplete (-25204) x2"
        );
        assert_eq!(
            records[1].to_string(),
            "(no app): read AXRole: unknown AXError (-7)"
        );
    }

    #[test]
    fn the_traced_call_explains_the_error_it_produced() {
        let fault = read("AXRole", AX_INVALID_ELEMENT);
        trace(Some(fault));
        let error = AxError::Failed(AxFailure::InvalidElement);
        assert_eq!(fault_of(error), fault);
        // Taken: the next error has no traced call.
        assert_eq!(fault_of(error).name, "?");
        assert_eq!(fault_of(error).code, AX_INVALID_ELEMENT);
    }

    #[test]
    fn a_traced_call_does_not_explain_another_error() {
        trace(Some(read("AXRole", AX_INVALID_ELEMENT)));
        let fault = fault_of(AxError::TimedOut);
        assert_eq!(fault.name, "?");
        assert_eq!(fault.code, AX_CANNOT_COMPLETE);
    }

    #[test]
    fn a_success_in_between_forgets_an_older_failure() {
        trace(Some(read("AXRole", AX_INVALID_ELEMENT)));
        trace(None);
        let fault = fault_of(AxError::Failed(AxFailure::InvalidElement));
        assert_eq!(fault.name, "?");
    }

    #[test]
    fn every_call_has_a_verb() {
        for call in [
            AxCall::Read,
            AxCall::Write,
            AxCall::Action,
            AxCall::CreateObserver,
            AxCall::Observe,
            AxCall::WindowId,
            AxCall::SetTimeout,
        ] {
            assert!(!call.verb().is_empty());
        }
    }
}
