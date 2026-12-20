//! `micwm server run --dry-run`: a window system that is read and never changed.

use std::time::Duration;

use micwm_core::{Modifiers, MonitorInfo, Platform, PlatformError, Rect, WindowId, WindowInfo};
use micwm_macos::hud::Strip;

use crate::log;
use crate::seams::{
    Border, Desktop, DesktopStatus, Indicator, PlatformFailure, SweepReason, Swept,
};

/// Wraps a window system so that everything the daemon would change is logged instead:
/// frame writes, focus changes, and closes report success without reaching `inner`.
/// Reading (windows, screen, status) goes through unchanged, so the model follows the
/// real desktop and the log shows what a real run would do to it.
#[derive(Debug)]
pub struct DryRun<P> {
    inner: P,
}

impl<P> DryRun<P> {
    /// Wraps `inner`.
    pub const fn new(inner: P) -> Self {
        Self { inner }
    }
}

impl<P: Platform> Platform for DryRun<P> {
    fn set_frame(&mut self, window: WindowId, frame: Rect) -> Result<(), PlatformError> {
        log::info(&format!("dry run: would set frame of {window} to {frame}"));
        Ok(())
    }

    fn focus(&mut self, window: WindowId) -> Result<(), PlatformError> {
        log::info(&format!("dry run: would focus {window}"));
        Ok(())
    }

    fn close(&mut self, window: WindowId) -> Result<(), PlatformError> {
        log::info(&format!("dry run: would close {window}"));
        Ok(())
    }

    fn sweep(&mut self) -> Result<Vec<WindowInfo>, PlatformError> {
        self.inner.sweep()
    }

    fn monitors(&self) -> Result<Vec<MonitorInfo>, PlatformError> {
        self.inner.monitors()
    }
}

impl<P: Desktop> Desktop for DryRun<P> {
    fn exec(&mut self, line: &str) -> Result<(), String> {
        log::info(&format!("dry run: would run `{line}`"));
        Ok(())
    }

    fn status(&self) -> DesktopStatus {
        DesktopStatus {
            dry_run: true,
            ..self.inner.status()
        }
    }

    fn failures(&self) -> Vec<PlatformFailure> {
        self.inner.failures()
    }

    fn list_windows(&mut self, reason: SweepReason) -> Result<Swept, PlatformError> {
        self.inner.list_windows(reason)
    }

    /// Nothing was written, so there is nothing to wait for.
    fn flush(&mut self, _timeout: Duration) -> bool {
        true
    }

    /// A dry run draws no border: like frames, it would only mirror the real daemon.
    fn show_border(&mut self, _border: Option<&Border>) {}

    /// Shown for real: the text touches no window.
    fn show_indicator(&mut self, indicator: &Indicator) {
        self.inner.show_indicator(indicator);
    }

    /// Opened for real, like the menu of a dry run. Only window moves are held back:
    /// the window writes the real `settings.json` and `telemetry.json` and can change
    /// the login item.
    fn show_settings(&mut self) {
        self.inner.show_settings();
    }

    /// Shown for real: the strip moves no window.
    fn show_hud(&mut self, strip: Option<(&Strip, Rect)>) {
        self.inner.show_hud(strip);
    }

    /// Started for real, so the strip of a dry run shows like any other.
    fn hud_timer(&mut self, generation: u64) {
        self.inner.hud_timer(generation);
    }

    /// Watched for real: the monitor only looks.
    fn watch_keyboard(&mut self, on: bool) {
        self.inner.watch_keyboard(on);
    }

    /// Read for real: looking at the keyboard changes nothing.
    fn modifiers_held(&self) -> Option<Modifiers> {
        self.inner.modifiers_held()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Call, FakePlatform, SCREEN, info};

    #[test]
    fn writes_report_success_and_never_reach_the_window_system() {
        let fake = FakePlatform::new();
        // A real platform would fail these; a dry run must not even ask.
        fake.state().hung.insert(1);
        fake.state().missing.insert(2);
        let mut dry = DryRun::new(fake.clone());
        for id in [1, 2, 3] {
            let window = WindowId(id);
            assert_eq!(dry.set_frame(window, SCREEN), Ok(()));
            assert_eq!(dry.focus(window), Ok(()));
            assert_eq!(dry.close(window), Ok(()));
        }
        assert!(dry.flush(Duration::ZERO));
        assert_eq!(fake.take_calls(), vec![]);
        assert_eq!(fake.state().flushes, 0);
    }

    #[test]
    fn the_settings_window_opens_for_real() {
        let fake = FakePlatform::new();
        DryRun::new(fake.clone()).show_settings();
        assert_eq!(fake.take_settings(), 1);
    }

    #[test]
    fn the_workspace_strip_and_its_timer_are_real() {
        let fake = FakePlatform::new();
        let mut dry = DryRun::new(fake.clone());
        let strip = Strip::default();
        assert_eq!(dry.modifiers_held(), None);
        fake.state().modifiers_held = Some(Modifiers::NONE);
        assert_eq!(dry.modifiers_held(), Some(Modifiers::NONE));
        dry.watch_keyboard(true);
        dry.watch_keyboard(false);
        assert_eq!(fake.take_keyboard_watches(), vec![true, false]);
        dry.hud_timer(4);
        dry.show_hud(Some((&strip, Rect::new(0, 0, 800, 600))));
        dry.show_hud(None);
        assert_eq!(fake.take_hud_timers(), vec![4]);
        assert_eq!(fake.take_huds(), vec![Some(strip), None]);
    }

    #[test]
    fn failures_go_through() {
        let fake = FakePlatform::new();
        let failure = PlatformFailure {
            what: "com.example.app: read AXWindows: kAXErrorFailure (-25200)".to_owned(),
            count: 2,
        };
        fake.state().failures = vec![failure.clone()];
        assert_eq!(DryRun::new(fake).failures(), vec![failure]);
    }

    #[test]
    fn reads_go_through_and_the_status_says_dry_run() {
        let fake = FakePlatform::new();
        fake.state().windows = vec![info(7, "com.example.app")];
        fake.state().status.accessibility = false;
        fake.state().status.timeouts = 4;
        let mut dry = DryRun::new(fake.clone());
        assert_eq!(dry.sweep().unwrap().len(), 1);
        assert_eq!(dry.monitors(), Ok(vec![MonitorInfo::primary(SCREEN)]));
        assert_eq!(
            dry.status(),
            DesktopStatus {
                accessibility: false,
                dry_run: true,
                timeouts: 4,
                failures: 0,
            }
        );
        assert!(!fake.status().dry_run);
        fake.state().background_sweeps = true;
        assert_eq!(dry.list_windows(SweepReason::Sync), Ok(Swept::Queued));
        assert_eq!(fake.take_calls(), vec![Call::Sweep]);
        assert_eq!(fake.state().sweep_reasons, vec![SweepReason::Sync]);
    }
}
