//! What the window shows and how it moves between steps: plain data the pages draw
//! from and the window changes.

use std::cell::{Cell, RefCell};

use crate::onboarding::style;
use crate::onboarding::{ConfigFile, Content};

/// One screen of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// What micwm does.
    Tiling,
    /// Workspaces and the menu bar.
    Workspaces,
    /// The Accessibility permission.
    Permission,
    /// The key bindings.
    Keys,
    /// The config file and autostart.
    Config,
}

impl Step {
    /// The steps in order.
    pub const ALL: [Self; 5] = [
        Self::Tiling,
        Self::Workspaces,
        Self::Permission,
        Self::Keys,
        Self::Config,
    ];

    /// The position, from 0.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Tiling => 0,
            Self::Workspaces => 1,
            Self::Permission => 2,
            Self::Keys => 3,
            Self::Config => 4,
        }
    }

    /// The step after this one; `None` for the last.
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Tiling => Some(Self::Workspaces),
            Self::Workspaces => Some(Self::Permission),
            Self::Permission => Some(Self::Keys),
            Self::Keys => Some(Self::Config),
            Self::Config => None,
        }
    }
}

/// What the footer shows for a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footer {
    /// Whether "Later" is there.
    pub later: bool,
    /// The primary button's label.
    pub primary: &'static str,
    /// Whether the primary button works.
    pub enabled: bool,
    /// Whether it is green.
    pub accent: bool,
}

/// The footer of a step, given whether the permission is there.
#[must_use]
pub const fn footer(step: Step, trusted: bool) -> Footer {
    match step {
        Step::Permission => Footer {
            later: true,
            primary: "Continue",
            enabled: trusted,
            accent: trusted,
        },
        Step::Config => Footer {
            later: false,
            primary: "Done",
            enabled: true,
            accent: false,
        },
        Step::Tiling | Step::Workspaces | Step::Keys => Footer {
            later: false,
            primary: "Continue",
            enabled: true,
            accent: false,
        },
    }
}

/// Which "Copy" button was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    /// `micwm reload`.
    Reload,
    /// The install command.
    Install,
}

/// What the user did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The primary button, or Return.
    Primary,
    /// "Later".
    Later,
    /// "Open System Settings".
    OpenSettings,
    /// "Show in Finder".
    ShowInFinder,
    /// "Reveal" or "Create from defaults".
    ConfigButton,
    /// A "Copy" button.
    Copy(Copied),
}

/// One tick of the "Copied" countdown: `None` once it runs out.
#[must_use]
pub fn count_down(copied: Option<(Copied, u32)>) -> Option<(Copied, u32)> {
    let (which, left) = copied?;
    (left > 1).then(|| (which, left - 1))
}

/// What the pages draw from; changed by the window.
pub struct State {
    /// What the window shows.
    pub content: Content,
    /// The visible step.
    pub step: Cell<Step>,
    /// Whether the permission is there.
    pub trusted: Cell<bool>,
    /// Timer ticks so far.
    pub tick: Cell<u64>,
    /// The tick the visible step appeared at.
    pub since: Cell<u64>,
    /// Whether the config file exists, updated after "Create from defaults".
    pub config: Cell<ConfigFile>,
    /// Why "Create from defaults" failed.
    pub config_error: RefCell<Option<String>>,
    /// The "Copy" button showing "Copied", and for how many more ticks.
    pub copied: Cell<Option<(Copied, u32)>>,
}

impl State {
    /// Seconds since the visible step appeared.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        let ticks = self.tick.get().saturating_sub(self.since.get());
        #[expect(clippy::cast_precision_loss, reason = "ticks stay far below 2^52")]
        let ticks = ticks as f64;
        ticks * style::TICK
    }

    /// Whether a "Copy" button shows "Copied".
    #[must_use]
    pub fn copied(&self, which: Copied) -> bool {
        self.copied.get().is_some_and(|(shown, _)| shown == which)
    }
}

/// Whether a step's page redraws on every tick: the moving illustrations, and the
/// spinner while the permission is missing.
#[must_use]
pub const fn animates(step: Step, trusted: bool) -> bool {
    match step {
        Step::Tiling | Step::Workspaces => true,
        Step::Permission => !trusted,
        Step::Keys | Step::Config => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_in_order_and_end_at_the_config() {
        let mut step = Step::Tiling;
        let mut seen = vec![step];
        while let Some(next) = step.next() {
            step = next;
            seen.push(step);
        }
        assert_eq!(seen, Step::ALL);
        for (i, step) in Step::ALL.iter().enumerate() {
            assert_eq!(step.index(), i);
        }
    }

    #[test]
    fn the_permission_step_waits_for_the_permission() {
        let waiting = footer(Step::Permission, false);
        assert!(waiting.later);
        assert!(!waiting.enabled);
        assert!(!waiting.accent);
        let granted = footer(Step::Permission, true);
        assert!(granted.later);
        assert!(granted.enabled);
        assert!(granted.accent);
    }

    #[test]
    fn only_the_permission_step_has_later_and_the_last_says_done() {
        for step in Step::ALL {
            for trusted in [false, true] {
                let footer = footer(step, trusted);
                assert_eq!(footer.later, step == Step::Permission);
                let done = step == Step::Config;
                assert_eq!(footer.primary, if done { "Done" } else { "Continue" });
                if step != Step::Permission {
                    assert!(footer.enabled);
                }
            }
        }
    }

    #[test]
    fn copied_counts_down_to_nothing() {
        assert_eq!(count_down(None), None);
        assert_eq!(
            count_down(Some((Copied::Reload, 3))),
            Some((Copied::Reload, 2))
        );
        assert_eq!(count_down(Some((Copied::Install, 1))), None);
    }

    #[test]
    fn only_the_illustrations_and_the_waiting_spinner_animate() {
        assert!(animates(Step::Tiling, false));
        assert!(animates(Step::Workspaces, true));
        assert!(animates(Step::Permission, false));
        assert!(!animates(Step::Permission, true));
        assert!(!animates(Step::Keys, false));
        assert!(!animates(Step::Config, false));
    }
}
