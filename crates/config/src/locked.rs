//! What a load returns besides the config: what `init.lua` set by itself.

use std::collections::BTreeSet;

use micwm_core::Config;

/// A setting that both `settings.json` and `m.set` can assign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingKey {
    /// `gaps`.
    Gaps,
    /// `default_layout`.
    DefaultLayout,
    /// `update_check`.
    UpdateCheck,
    /// `border`.
    Border,
    /// `hud`.
    Hud,
}

/// What `init.lua` set, and `settings.json` therefore cannot change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Locked {
    /// The settings an `m.set` call assigned.
    pub settings: BTreeSet<SettingKey>,
    /// The lower-cased bundle IDs of the apps an `m.rule` call sent to a workspace.
    pub apps: BTreeSet<String>,
}

/// A loaded configuration and what `init.lua` locked in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// The configuration.
    pub config: Config,
    /// What `init.lua` set.
    pub locked: Locked,
}
