//! The workspace strip: when the daemon shows it, redraws it and hides it.

use micwm_core::{BorderColor, BorderStyle, Config, Input, Modifier, Modifiers};
use micwm_ipc::{Outcome, Reply, Request};
use micwm_macos::Watched;
use micwm_macos::hud::{Pill, PillApp, Strip};

use super::Rig;
use crate::queue::DaemonInput;
use crate::testing::{FakeConfig, FakePlatform, TempDir, config, floating, info};

const ALT: Modifiers = Modifiers::NONE.with(Modifier::Alt);

/// Workspaces on `alt`, and the shortcuts overlay.
fn keys() -> Config {
    config(&[
        ("default", "alt-1", "workspace 1"),
        ("default", "alt-2", "workspace 2"),
        ("default", "alt-slash", "shortcuts"),
    ])
}

fn pill(name: &str, visible: bool, apps: &[(&str, usize, bool)]) -> Pill {
    let mut shown = Vec::new();
    for (app_id, windows, focused) in apps {
        shown.push(PillApp {
            app_id: (*app_id).to_owned(),
            windows: *windows,
            focused: *focused,
        });
    }
    Pill {
        name: name.to_owned(),
        visible,
        apps: shown,
    }
}

fn strip(pills: Vec<Pill>) -> Strip {
    Strip {
        pills,
        ..Strip::default()
    }
}

impl Rig {
    fn watch(&mut self, watched: Watched) {
        self.daemon.handle(DaemonInput::Watched(watched));
    }

    /// Holds `alt` and returns the generation of the timer that started.
    fn hold(&mut self) -> u64 {
        self.watch(Watched::Modifiers(ALT));
        let timers = self.platform.take_hud_timers();
        assert_eq!(timers.len(), 1, "one timer: {timers:?}");
        timers[0]
    }

    fn expire(&mut self, generation: u64) {
        self.daemon.handle(DaemonInput::HudExpired(generation));
    }

    fn press(&mut self, chord: &str) {
        let id = self.hotkeys.id_of(chord);
        self.daemon.handle(DaemonInput::Hotkey(id));
    }

    fn reload(&mut self, config: Config) {
        self.source.set(Ok(config));
        assert_eq!(
            self.request(Request::Reload).result,
            Outcome::Ok(Reply::Done)
        );
    }

    /// A daemon with [`keys`] whose strip is on screen; the records of strips and of
    /// timers are empty.
    fn showing() -> Self {
        let (rig, _) = Self::watched();
        rig
    }

    /// As [`Rig::showing`], with the generation of the timer that checks the strip.
    fn watched() -> (Self, u64) {
        let mut rig = Self::started(keys());
        let generation = rig.hold();
        rig.expire(generation);
        assert_eq!(rig.platform.take_huds().len(), 1);
        let check = rig.check_timer();
        (rig, check)
    }

    /// The one timer started since the last look.
    fn check_timer(&mut self) -> u64 {
        let timers = self.platform.take_hud_timers();
        assert_eq!(timers.len(), 1, "one timer: {timers:?}");
        timers[0]
    }

    /// What the keyboard says is held when the daemon asks.
    fn keyboard(&mut self, held: Modifiers) {
        self.platform.state().modifiers_held = Some(held);
    }
}

#[test]
fn holding_the_modifier_starts_the_timer_and_its_end_shows_the_strip() {
    let mut rig = Rig::started(keys());
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
    let generation = rig.hold();
    assert_eq!(
        rig.platform.take_huds(),
        vec![],
        "not before the timer ends"
    );
    rig.expire(generation);
    assert_eq!(
        rig.platform.take_huds(),
        vec![Some(strip(vec![pill("1", true, &[])]))]
    );
}

#[test]
fn without_a_report_from_the_monitor_nothing_shows() {
    // A monitor that could not be installed sends nothing.
    let mut rig = Rig::started(keys());
    rig.expire(1);
    rig.input(Input::WindowAppeared(info(1, "com.example.a")));
    rig.press("alt-2");
    assert_eq!(rig.platform.take_huds(), vec![]);
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
}

#[test]
fn a_key_before_the_timer_ends_keeps_the_strip_away() {
    for interruption in [Watched::Key, Watched::Pointer] {
        let mut rig = Rig::started(keys());
        let generation = rig.hold();
        rig.watch(interruption);
        rig.expire(generation);
        assert_eq!(rig.platform.take_huds(), vec![], "{interruption:?}");
    }
}

#[test]
fn a_key_hides_the_strip() {
    for interruption in [Watched::Key, Watched::Pointer] {
        let mut rig = Rig::showing();
        rig.watch(interruption);
        assert_eq!(rig.platform.take_huds(), vec![None], "{interruption:?}");
        rig.watch(Watched::Modifiers(ALT));
        assert_eq!(
            rig.platform.take_hud_timers(),
            Vec::<u64>::new(),
            "still held"
        );
        assert_eq!(rig.platform.take_huds(), vec![]);
    }
}

#[test]
fn releasing_hides_the_strip() {
    let mut rig = Rig::showing();
    rig.watch(Watched::Modifiers(Modifiers::NONE));
    assert_eq!(rig.platform.take_huds(), vec![None]);
    rig.watch(Watched::Modifiers(Modifiers::NONE));
    assert_eq!(rig.platform.take_huds(), vec![], "hidden once");
}

#[test]
fn a_timer_of_an_earlier_hold_shows_nothing() {
    let mut rig = Rig::started(keys());
    let first = rig.hold();
    rig.watch(Watched::Modifiers(Modifiers::NONE));
    let second = rig.hold();
    assert_ne!(first, second);
    rig.expire(first);
    assert_eq!(rig.platform.take_huds(), vec![]);
    rig.expire(second);
    assert_eq!(rig.platform.take_huds().len(), 1);
}

#[test]
fn a_workspace_switch_redraws_the_strip() {
    let mut rig = Rig::showing();
    rig.input(Input::WindowAppeared(info(1, "com.example.a")));
    let one = [("com.example.a", 1, true)];
    assert_eq!(
        rig.platform.take_huds(),
        vec![Some(strip(vec![pill("1", true, &one)]))],
        "a new window redraws it"
    );
    rig.press("alt-2");
    assert_eq!(
        rig.platform.take_huds(),
        vec![Some(strip(vec![
            pill("1", false, &one),
            pill("2", true, &[])
        ]))]
    );
}

#[test]
fn an_input_that_changes_nothing_does_not_redraw() {
    let mut rig = Rig::showing();
    rig.watch(Watched::Modifiers(ALT.with(Modifier::Shift)));
    rig.watch(Watched::Modifiers(ALT));
    rig.expire(99);
    rig.press("alt-1");
    rig.ok("mode default");
    assert_eq!(rig.platform.take_huds(), vec![]);
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
}

#[test]
fn the_strip_stays_away_while_the_shortcuts_show() {
    let mut rig = Rig::showing();
    rig.press("alt-slash");
    assert_eq!(rig.platform.take_huds(), vec![None]);
    rig.press("alt-slash");
    assert_eq!(
        rig.platform.take_huds().len(),
        1,
        "back when the overlay closes with the modifier still held"
    );

    let mut rig = Rig::started(keys());
    rig.ok("shortcuts");
    let generation = rig.hold();
    rig.expire(generation);
    assert_eq!(rig.platform.take_huds(), vec![]);
}

#[test]
fn the_setting_turns_it_off() {
    let mut off = keys();
    off.settings.hud = false;
    let mut rig = Rig::started(off);
    rig.watch(Watched::Modifiers(ALT));
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
    rig.expire(1);
    assert_eq!(rig.platform.take_huds(), vec![]);
}

#[test]
fn bindings_without_a_shared_modifier_turn_it_off() {
    let unshared = config(&[
        ("default", "alt-1", "workspace 1"),
        ("default", "cmd-2", "workspace 2"),
    ]);
    let mut rig = Rig::started(unshared);
    rig.watch(Watched::Modifiers(ALT));
    rig.watch(Watched::Modifiers(Modifiers::NONE.with(Modifier::Cmd)));
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());

    let mut rig = Rig::started(config(&[("default", "alt-h", "focus left")]));
    rig.watch(Watched::Modifiers(ALT));
    assert_eq!(
        rig.platform.take_hud_timers(),
        Vec::<u64>::new(),
        "no workspace binding"
    );
}

#[test]
fn a_reload_that_turns_it_off_hides_the_strip() {
    let mut rig = Rig::showing();
    let mut off = keys();
    off.settings.hud = false;
    rig.reload(off);
    assert_eq!(rig.platform.take_huds(), vec![None]);
    rig.watch(Watched::Modifiers(Modifiers::NONE));
    rig.watch(Watched::Modifiers(ALT));
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());

    rig.reload(keys());
    rig.watch(Watched::Modifiers(Modifiers::NONE));
    let generation = rig.hold();
    rig.expire(generation);
    assert_eq!(rig.platform.take_huds().len(), 1, "on again");
}

#[test]
fn a_reload_that_changes_the_trigger_hides_the_strip() {
    let mut rig = Rig::showing();
    rig.reload(config(&[("default", "ctrl-alt-1", "workspace 1")]));
    assert_eq!(rig.platform.take_huds(), vec![None]);
    rig.watch(Watched::Modifiers(ALT));
    assert_eq!(
        rig.platform.take_hud_timers(),
        Vec::<u64>::new(),
        "alt alone no more"
    );
    rig.watch(Watched::Modifiers(ALT.with(Modifier::Ctrl)));
    assert_eq!(rig.platform.take_hud_timers().len(), 1);
}

#[test]
fn a_reload_that_keeps_the_trigger_keeps_the_strip() {
    let mut rig = Rig::showing();
    let mut same = keys();
    same.settings.gaps = 0;
    rig.reload(same);
    assert_eq!(rig.platform.take_huds(), vec![]);
}

#[test]
fn stopping_hides_the_strip() {
    let mut rig = Rig::showing();
    rig.daemon.shutdown();
    assert_eq!(rig.platform.take_huds(), vec![None]);

    let mut rig = Rig::started(keys());
    rig.daemon.shutdown();
    assert_eq!(rig.platform.take_huds(), vec![], "nothing to hide");
}

#[test]
fn the_strip_counts_windows_and_marks_the_focused_app() {
    let mut rig = Rig::started(keys());
    rig.input(Input::WindowAppeared(info(1, "com.example.a")));
    rig.input(Input::WindowAppeared(floating(2, "com.example.a")));
    rig.input(Input::WindowAppeared(info(3, "com.example.b")));
    let generation = rig.hold();
    rig.expire(generation);
    assert_eq!(
        rig.platform.take_huds(),
        vec![Some(strip(vec![pill(
            "1",
            true,
            &[("com.example.a", 2, false), ("com.example.b", 1, true)]
        )]))]
    );
}

#[test]
fn the_strip_lists_the_workspaces_of_the_menu_bar_item_in_its_order() {
    let mut rig = Rig::started(keys());
    rig.input(Input::WindowAppeared(info(1, "com.example.a")));
    rig.ok("move-to-workspace web");
    rig.ok("workspace 10");
    rig.input(Input::WindowAppeared(info(2, "com.example.b")));
    rig.ok("workspace 2");
    let generation = rig.hold();
    rig.expire(generation);
    assert_eq!(
        rig.platform.take_huds(),
        vec![Some(strip(vec![
            pill("2", true, &[]),
            pill("10", false, &[("com.example.b", 1, true)]),
            pill("web", false, &[("com.example.a", 1, true)]),
        ]))],
        "workspace 1 is empty and hidden, so it is left out"
    );
}

#[test]
fn the_visible_pill_has_the_colour_of_the_focus_border() {
    let rig = Rig::showing();
    let (shown, _) = rig.daemon.hud_shown.clone().unwrap();
    assert_eq!(shown.accent, BorderColor::Accent, "no border: the system's");

    let orange = BorderColor::Rgb {
        red: 255,
        green: 140,
        blue: 0,
    };
    let mut bordered = keys();
    bordered.settings.border = Some(BorderStyle {
        color: orange,
        ..BorderStyle::default()
    });
    let mut rig = Rig::showing();
    rig.reload(bordered);
    let mut expected = strip(vec![pill("1", true, &[])]);
    expected.accent = orange;
    assert_eq!(
        rig.platform.take_huds(),
        vec![Some(expected)],
        "redrawn in the new colour"
    );
}

#[test]
fn a_release_the_monitor_missed_keeps_the_strip_away() {
    // A hotkey opened a micwm window during the wait; the monitor saw no release.
    let mut rig = Rig::started(keys());
    let generation = rig.hold();
    rig.keyboard(Modifiers::NONE);
    rig.expire(generation);
    assert_eq!(rig.platform.take_huds(), vec![]);
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
    assert_eq!(rig.hold(), generation + 1, "idle again: a new hold arms");
}

#[test]
fn a_release_the_monitor_missed_hides_the_strip_at_the_next_check() {
    let (mut rig, check) = Rig::watched();
    rig.keyboard(Modifiers::NONE);
    rig.expire(check);
    assert_eq!(rig.platform.take_huds(), vec![None]);
    assert_eq!(
        rig.platform.take_hud_timers(),
        Vec::<u64>::new(),
        "nothing left to check"
    );
}

#[test]
fn a_strip_still_held_stays_and_is_checked_again() {
    let (mut rig, mut check) = Rig::watched();
    rig.keyboard(ALT);
    for _ in 0..3 {
        rig.expire(check);
        let next = rig.check_timer();
        assert_ne!(next, check);
        check = next;
    }
    rig.keyboard(ALT.with(Modifier::Shift));
    rig.expire(check);
    rig.check_timer();
    assert_eq!(rig.platform.take_huds(), vec![], "never hidden or redrawn");
}

#[test]
fn a_keyboard_that_cannot_be_read_changes_nothing() {
    let (mut rig, check) = Rig::watched();
    rig.expire(check);
    rig.check_timer();
    assert_eq!(rig.platform.take_huds(), vec![]);
}

#[test]
fn a_check_of_an_earlier_hold_does_nothing() {
    let (mut rig, stale) = Rig::watched();
    rig.watch(Watched::Modifiers(Modifiers::NONE));
    assert_eq!(rig.platform.take_huds(), vec![None]);
    let generation = rig.hold();
    assert_ne!(generation, stale);

    // Armed again: the old check neither shows the strip nor asks the keyboard.
    rig.keyboard(Modifiers::NONE);
    rig.expire(stale);
    assert_eq!(rig.platform.take_huds(), vec![]);
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());

    rig.keyboard(ALT);
    rig.expire(generation);
    assert_eq!(
        rig.platform.take_huds().len(),
        1,
        "the new hold still shows"
    );
    let check = rig.check_timer();
    rig.expire(stale);
    rig.expire(generation);
    assert_eq!(
        rig.platform.take_hud_timers(),
        Vec::<u64>::new(),
        "one check outstanding"
    );
    rig.expire(check);
    rig.check_timer();
}

#[test]
fn a_stale_timer_does_not_arm_from_the_keyboard() {
    // Idle, and the keyboard says alt is held (a micwm window has the keyboard).
    let mut rig = Rig::started(keys());
    rig.keyboard(ALT);
    rig.expire(7);
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
    assert_eq!(rig.platform.take_huds(), vec![]);
}

#[test]
fn a_key_ends_the_checks() {
    let (mut rig, check) = Rig::watched();
    rig.keyboard(ALT);
    rig.watch(Watched::Key);
    assert_eq!(rig.platform.take_huds(), vec![None]);
    rig.expire(check);
    assert_eq!(rig.platform.take_hud_timers(), Vec::<u64>::new());
    assert_eq!(rig.platform.take_huds(), vec![]);
}

/// A daemon built on `config` and started; the fake's records are left as they are.
fn start(config: Config) -> Rig {
    let mut rig = Rig::build(FakeConfig::new(config), FakePlatform::new(), TempDir::new());
    rig.daemon.start();
    rig
}

fn hud_off() -> Config {
    let mut off = keys();
    off.settings.hud = false;
    off
}

fn unshared() -> Config {
    config(&[
        ("default", "alt-1", "workspace 1"),
        ("default", "cmd-2", "workspace 2"),
    ])
}

#[test]
fn the_keyboard_is_watched_from_the_start_while_the_strip_is_on() {
    let mut rig = start(keys());
    assert_eq!(rig.platform.take_keyboard_watches(), vec![true]);
    rig.watch(Watched::Modifiers(ALT));
    rig.input(Input::WindowAppeared(info(1, "com.example.a")));
    assert_eq!(
        rig.platform.take_keyboard_watches(),
        Vec::<bool>::new(),
        "asked once"
    );
}

#[test]
fn the_keyboard_is_not_watched_while_the_strip_is_off() {
    let mut rig = start(hud_off());
    rig.input(Input::WindowAppeared(info(1, "com.example.a")));
    assert_eq!(rig.platform.take_keyboard_watches(), Vec::<bool>::new());
    rig.daemon.shutdown();
    assert_eq!(
        rig.platform.take_keyboard_watches(),
        Vec::<bool>::new(),
        "never on"
    );
}

#[test]
fn bindings_without_a_shared_modifier_leave_the_keyboard_alone() {
    let mut rig = start(unshared());
    rig.reload(hud_off());
    rig.reload(unshared());
    rig.reload(config(&[("default", "alt-h", "focus left")]));
    assert_eq!(rig.platform.take_keyboard_watches(), Vec::<bool>::new());
}

#[test]
fn a_reload_starts_and_stops_watching_the_keyboard() {
    let mut rig = start(keys());
    rig.platform.take_keyboard_watches();
    rig.reload(hud_off());
    assert_eq!(rig.platform.take_keyboard_watches(), vec![false]);
    rig.reload(unshared());
    assert_eq!(
        rig.platform.take_keyboard_watches(),
        Vec::<bool>::new(),
        "still off"
    );
    rig.reload(keys());
    assert_eq!(rig.platform.take_keyboard_watches(), vec![true]);
}

#[test]
fn a_reload_that_keeps_the_strip_on_does_not_ask_again() {
    let mut rig = start(keys());
    rig.platform.take_keyboard_watches();
    let mut same = keys();
    same.settings.gaps = 0;
    rig.reload(same);
    rig.reload(keys());
    // Another trigger, still on: the monitor reports every modifier anyway.
    rig.reload(config(&[("default", "ctrl-alt-1", "workspace 1")]));
    assert_eq!(rig.platform.take_keyboard_watches(), Vec::<bool>::new());
}

#[test]
fn stopping_stops_watching_the_keyboard() {
    let mut rig = start(keys());
    rig.platform.take_keyboard_watches();
    rig.daemon.shutdown();
    assert_eq!(rig.platform.take_keyboard_watches(), vec![false]);
    rig.daemon.shutdown();
    assert_eq!(
        rig.platform.take_keyboard_watches(),
        Vec::<bool>::new(),
        "once"
    );
}

#[test]
fn the_strip_follows_the_focused_monitor_and_marks_its_workspace() {
    use micwm_core::{MonitorId, MonitorInfo, Rect};

    let left = Rect::new(0, 0, 1000, 600);
    let right = Rect::new(1000, 0, 800, 600);
    let monitor = |id: &str, frame: Rect, primary: bool| MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary,
    };
    let mut rig = Rig::showing();
    rig.input(Input::MonitorsChanged(vec![
        monitor("left", left, true),
        monitor("right", right, false),
    ]));
    rig.platform.take_huds();
    rig.platform.state().hud_areas.clear();

    rig.ok("focus-monitor right");
    let huds = rig.platform.take_huds();
    assert_eq!(huds.len(), 1, "drawn again on the other monitor: {huds:?}");
    assert_eq!(rig.platform.state().hud_areas, vec![right]);
    let Some(Some(shown)) = huds.first() else {
        panic!("the strip stays up: {huds:?}");
    };
    let mut marked = Vec::new();
    for pill in &shown.pills {
        marked.push(pill.visible);
    }
    assert_eq!(marked, vec![false, true], "only the focused workspace");
}
