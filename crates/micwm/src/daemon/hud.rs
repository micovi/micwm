//! The workspace strip: the daemon's side of [`crate::hud`].

use micwm_core::{BorderColor, Config, Modifiers, WorkspaceView, World};
use micwm_macos::Watched;
use micwm_macos::hud::{Pill, PillApp, Strip};

use super::{Daemon, indicator};
use crate::hud::{self, Event};
use crate::log;
use crate::seams::Desktop;

/// What the config says about the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wanted {
    /// The `hud` setting is off.
    Off,
    /// The setting is on, and the workspace bindings share no modifier or there are
    /// none.
    Unshared,
    /// Holding these modifiers calls the strip up.
    On(Modifiers),
}

/// What `config` says about the strip.
pub(super) fn wanted(config: &Config) -> Wanted {
    if !config.settings.hud {
        return Wanted::Off;
    }
    match hud::trigger(config) {
        Some(held) => Wanted::On(held),
        None => Wanted::Unshared,
    }
}

impl<P: Desktop> Daemon<P> {
    /// Takes in what the monitor saw.
    pub(super) fn watched(&mut self, watched: Watched) {
        let event = match watched {
            Watched::Modifiers(held) => Event::Modifiers(held),
            Watched::Key => Event::Key,
            Watched::Pointer => Event::Pointer,
        };
        self.feed_hud(event);
    }

    /// Takes in the end of a timer: the wait before the strip shows, or a check of
    /// the strip on screen.
    ///
    /// The monitor reports nothing while a micwm window has the keyboard, so a
    /// release can go unseen. Before the timer counts, the keyboard is asked what is
    /// held now and the answer goes to the machine like a report of the monitor: with
    /// the trigger no longer held, the strip does not show, or goes away. A stale
    /// timer asks nothing, so it can never start a hold the monitor did not see.
    pub(super) fn hud_expired(&mut self, generation: u64) {
        if self.hud.awaits(generation)
            && let Some(held) = self.platform.modifiers_held()
        {
            self.feed_hud(Event::Modifiers(held));
        }
        self.feed_hud(Event::Expired(generation));
    }

    fn feed_hud(&mut self, event: Event) {
        if let Some(generation) = self.hud.feed(event) {
            self.platform.hud_timer(generation);
        }
    }

    /// Has the platform watch the keyboard, or stop, when that is a change: nothing
    /// is watched while no modifier can call the strip up.
    pub(super) fn watch_keyboard(&mut self, on: bool) {
        if self.hud_watching != on {
            self.hud_watching = on;
            self.platform.watch_keyboard(on);
        }
    }

    /// Brings the trigger in line with the config, then the screen in line with the
    /// machine. Called after every input.
    pub(super) fn refresh_hud(&mut self) {
        self.refresh_hud_trigger();
        let shown = (self.hud.is_shown() && self.shortcuts.is_none())
            .then(|| (strip(&self.world), self.world.focused_monitor().info.usable));
        if shown != self.hud_shown {
            let strip = shown.as_ref().map(|(strip, area)| (strip, *area));
            self.platform.show_hud(strip);
            self.hud_shown = shown;
        }
    }

    /// Gives the machine the trigger the config asks for when that changed, starts or
    /// stops watching the keyboard to match, and says
    /// in the log when the strip is on and no modifier can call it up. The first call
    /// counts as a change, so a config that starts that way is reported too.
    fn refresh_hud_trigger(&mut self) {
        let wanted = wanted(self.world.config());
        if self.hud_wanted == Some(wanted) {
            return;
        }
        self.hud_wanted = Some(wanted);
        let trigger = match wanted {
            Wanted::Off => None,
            Wanted::Unshared => {
                log::info("the workspace strip is off: the workspace bindings share no modifier");
                None
            }
            Wanted::On(held) => Some(held),
        };
        self.watch_keyboard(trigger.is_some());
        // Setting a trigger takes the strip down, so the same one is left alone.
        if trigger != self.hud.trigger() {
            self.hud.set_trigger(trigger);
        }
    }
}

/// The strip for a world: the workspaces the menu bar item lists, in its order. The
/// focused one has the colour of the focus border, and the system's accent colour
/// when no border is configured.
fn strip(world: &World) -> Strip {
    let mut pills = Vec::new();
    let focused = world.focused_monitor().visible;
    for (_, workspace) in indicator::listed(world) {
        let apps = apps_of(world, &workspace);
        pills.push(Pill {
            visible: workspace.id == focused,
            name: workspace.name,
            apps,
        });
    }
    let accent = match world.config().settings.border {
        Some(style) => style.color,
        None => BorderColor::Accent,
    };
    Strip { pills, accent }
}

/// The apps of a workspace, each once, tiled windows first, with the number of their
/// windows; the app of the workspace's focused window is marked.
fn apps_of(world: &World, workspace: &WorkspaceView) -> Vec<PillApp> {
    let mut apps: Vec<PillApp> = Vec::new();
    for id in workspace.tiled.iter().chain(&workspace.floating) {
        let Some(window) = world.window(*id) else {
            continue;
        };
        let focused = workspace.focused == Some(*id);
        if let Some(app) = apps.iter_mut().find(|app| app.app_id == window.app_id) {
            app.windows += 1;
            app.focused |= focused;
            continue;
        }
        apps.push(PillApp {
            app_id: window.app_id,
            windows: 1,
            focused,
        });
    }
    apps
}

#[cfg(test)]
mod tests {
    use micwm_core::Modifier;

    use super::*;
    use crate::testing::config;

    #[test]
    fn the_shared_modifiers_of_the_workspace_bindings_call_the_strip_up() {
        let both = config(&[
            ("default", "ctrl-alt-1", "workspace 1"),
            ("default", "ctrl-alt-shift-2", "workspace 2"),
        ]);
        let held = Modifiers::NONE.with(Modifier::Ctrl).with(Modifier::Alt);
        assert_eq!(wanted(&both), Wanted::On(held));
    }

    #[test]
    fn workspace_bindings_that_share_nothing_are_told_apart_from_the_setting() {
        let unshared = config(&[
            ("default", "alt-1", "workspace 1"),
            ("default", "cmd-2", "workspace 2"),
        ]);
        assert_eq!(wanted(&unshared), Wanted::Unshared);
        assert_eq!(wanted(&Config::default()), Wanted::Unshared);

        let mut off = unshared;
        off.settings.hud = false;
        assert_eq!(wanted(&off), Wanted::Off);
        let mut off = config(&[("default", "alt-1", "workspace 1")]);
        off.settings.hud = false;
        assert_eq!(wanted(&off), Wanted::Off);
    }
}
