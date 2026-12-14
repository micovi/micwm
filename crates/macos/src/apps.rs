//! Which running apps the backend talks to.

/// The bundle ID of the lock screen and login window app.
pub const LOGIN_WINDOW: &str = "com.apple.loginwindow";

/// How an app takes part in the user interface (`NSApplication.ActivationPolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationPolicy {
    /// An ordinary app with a Dock icon.
    Regular,
    /// An agent app without a Dock icon, such as a menu bar tool.
    Accessory,
    /// A background process without user interface.
    Prohibited,
}

/// What is known about a running app without asking it anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    /// The process ID.
    pub pid: i32,
    /// The bundle ID; empty when the app has none.
    pub bundle_id: String,
    /// The activation policy.
    pub policy: ActivationPolicy,
}

/// Whether the backend sends Accessibility requests to an app.
///
/// Never to the daemon itself (`own_pid`), never to the lock screen, and only to
/// regular apps: the windows of agents and background processes are panels and
/// overlays that manage themselves.
#[must_use]
pub fn should_manage(app: &AppInfo, own_pid: i32) -> bool {
    if app.pid <= 0 || app.pid == own_pid {
        return false;
    }
    if app.bundle_id.eq_ignore_ascii_case(LOGIN_WINDOW) {
        return false;
    }
    match app.policy {
        ActivationPolicy::Regular => true,
        ActivationPolicy::Accessory | ActivationPolicy::Prohibited => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(pid: i32, bundle_id: &str, policy: ActivationPolicy) -> AppInfo {
        AppInfo {
            pid,
            bundle_id: bundle_id.to_owned(),
            policy,
        }
    }

    #[test]
    fn a_regular_app_is_managed() {
        let safari = app(500, "com.apple.Safari", ActivationPolicy::Regular);
        assert!(should_manage(&safari, 100));
    }

    #[test]
    fn our_own_process_is_never_managed() {
        let own = app(100, "dev.micovi.micwm", ActivationPolicy::Regular);
        assert!(!should_manage(&own, 100));
    }

    #[test]
    fn the_lock_screen_is_never_managed() {
        for id in ["com.apple.loginwindow", "com.apple.LoginWindow"] {
            assert!(!should_manage(&app(77, id, ActivationPolicy::Regular), 100));
        }
    }

    #[test]
    fn agents_and_background_processes_are_skipped() {
        let agent = app(5, "com.example.menubar", ActivationPolicy::Accessory);
        let background = app(6, "com.example.helper", ActivationPolicy::Prohibited);
        assert!(!should_manage(&agent, 100));
        assert!(!should_manage(&background, 100));
    }

    #[test]
    fn invalid_pids_are_skipped() {
        assert!(!should_manage(&app(0, "a", ActivationPolicy::Regular), 100));
        assert!(!should_manage(
            &app(-1, "a", ActivationPolicy::Regular),
            100
        ));
    }

    #[test]
    fn an_app_without_bundle_id_is_managed() {
        assert!(should_manage(&app(9, "", ActivationPolicy::Regular), 100));
    }
}
