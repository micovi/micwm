use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::Receiver;

use micwm_core::{BorderStyle, LayoutKind, UpdateCheck};

use super::*;
use crate::onboarding::keys;
use crate::testing::TempDir;
use crate::wiring::restart::AfterStop;

fn files(dir: &TempDir) -> Files {
    Files {
        init_lua: dir.path().join("init.lua"),
        settings: dir.path().join("settings.json"),
    }
}

/// Everything in the queue, in order, as short words.
fn sent(inputs: &Receiver<DaemonInput>) -> Vec<String> {
    let mut seen = Vec::new();
    for input in inputs.try_iter() {
        seen.push(match input {
            DaemonInput::Request { request, .. } => format!("request {request:?}"),
            DaemonInput::Command(command) => format!("command {command}"),
            other => format!("{other:?}"),
        });
    }
    seen
}

/// Makes the directory of the files read-only for the time of `act`.
fn read_only<T>(dir: &TempDir, act: impl FnOnce() -> T) -> T {
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = act();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    result
}

#[test]
fn the_files_are_the_two_the_daemon_loads() {
    let dir = TempDir::new();
    let files = files(&dir);
    let config = FileConfig::at(Some(OsString::from(&files.init_lua)));
    assert_eq!(Files::of(&config), files);
}

#[test]
fn a_snapshot_has_the_values_in_effect_and_what_init_lua_locks() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(
        &files.settings,
        r#"{ "version": 1, "gaps": 20,
             "app_workspaces": { "enabled": true, "apps": { "a.one": "2" } } }"#,
    )
    .unwrap();
    fs::write(
        &files.init_lua,
        "local m = require('micwm')\n\
         m.set { default_layout = 'niri' }\n\
         m.rule { app = 'A.Two', workspace = 'web' }\n\
         m.rule { app = 'a.three', float = true }\n",
    )
    .unwrap();
    let defaults = micwm_config::default_config().settings;
    let expected = Snapshot {
        values: Values {
            gaps: 20,
            default_layout: LayoutKind::Niri,
            update_check: defaults.update_check,
            border: defaults.border,
            hud: defaults.hud,
            assignments_enabled: true,
            assignments: BTreeMap::from([("a.one".to_owned(), "2".to_owned())]),
        },
        locks: Locks {
            default_layout: true,
            apps: BTreeMap::from([("a.two".to_owned(), "web".to_owned())]),
            ..Locks::default()
        },
        workspaces: Vec::new(),
        file_error: None,
    };
    assert_eq!(snapshot(&files), expected);
}

#[test]
fn a_snapshot_has_the_workspaces_the_bindings_name_in_every_mode() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(
        &files.init_lua,
        "local m = require('micwm')\n\
         m.bind('alt-c', 'workspace C')\n\
         m.bind('alt-2', 'workspace 2')\n\
         m.bind('alt-shift-w', 'move-to-workspace web')\n\
         m.bind('alt-shift-m', 'move-to-workspace mail --follow')\n\
         m.bind('alt-n', 'move-app com.apple.notes notes')\n\
         m.bind('alt-tab', 'workspace back')\n\
         m.bind('alt-r', 'mode resize')\n\
         m.bind('alt-f', 'zoom')\n\
         m.mode('resize', function()\n\
           m.bind('c', 'workspace C')\n\
           m.bind('t', 'workspace term')\n\
         end)\n",
    )
    .unwrap();
    let wanted = ["2", "C", "mail", "notes", "term", "web"];
    assert_eq!(snapshot(&files).workspaces, wanted);
}

#[test]
fn only_the_commands_that_name_a_workspace_give_one() {
    let texts = [
        "focus left",
        "focus next",
        "move left",
        "swap focused",
        "resize left 10",
        "zoom",
        "float",
        "split right",
        "workspace back",
        "layout niri",
        "close",
        "retile",
        "mode resize",
        "shortcuts",
        "settings",
        "exec open -a Notes",
    ];
    for text in texts {
        let command: Command = text.parse().unwrap();
        assert_eq!(workspace_of(&command), None, "{text}");
    }
    let naming = [
        "workspace C",
        "move-to-workspace C",
        "move-to-workspace C --follow",
        "move-app a.one C",
    ];
    for text in naming {
        let command: Command = text.parse().unwrap();
        assert_eq!(workspace_of(&command), Some("C"), "{text}");
    }
}

#[test]
fn a_broken_init_lua_gives_the_workspaces_of_the_built_in_keys() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.init_lua, "this is not lua").unwrap();
    let fallback = bound_workspaces(&micwm_config::default_config());
    assert!(fallback.contains(&"1".to_owned()));
    assert_eq!(snapshot(&files).workspaces, fallback);
}

#[test]
fn a_broken_settings_file_still_gives_the_workspaces_of_init_lua() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, "{").unwrap();
    fs::write(
        &files.init_lua,
        "local m = require('micwm')\nm.bind('alt-c', 'workspace C')\n",
    )
    .unwrap();
    let snapshot = snapshot(&files);
    assert!(snapshot.file_error.is_some());
    assert_eq!(snapshot.workspaces, ["C"]);
}

#[test]
fn a_locked_app_shows_the_workspace_of_the_last_rule_in_init_lua() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(
        &files.settings,
        r#"{ "version": 1,
             "app_workspaces": { "enabled": true, "apps": { "a.one": "2", "a.two": "3" } } }"#,
    )
    .unwrap();
    fs::write(
        &files.init_lua,
        "local m = require('micwm')\n\
         m.rule { app = 'a.one', workspace = 'web' }\n\
         m.rule { app = 'A.One', workspace = 'mail' }\n",
    )
    .unwrap();
    let snapshot = snapshot(&files);
    assert_eq!(snapshot.locks.apps.len(), 1);
    assert_eq!(snapshot.locks.apps["a.one"], "mail");
    assert_eq!(snapshot.values.assignments["a.one"], "2");
    assert_eq!(snapshot.values.assignments["a.two"], "3");
}

#[test]
fn without_either_file_the_built_in_defaults_are_shown_unlocked() {
    let dir = TempDir::new();
    let snapshot = snapshot(&files(&dir));
    let defaults = micwm_config::default_config().settings;
    assert_eq!(snapshot.file_error, None);
    assert_eq!(snapshot.values.gaps, defaults.gaps);
    assert_eq!(snapshot.values.default_layout, defaults.default_layout);
    assert!(!snapshot.values.assignments_enabled);
    assert!(snapshot.values.assignments.is_empty());
    assert_eq!(snapshot.locks, Locks::default());
}

#[test]
fn a_broken_settings_file_is_reported_with_the_defaults() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, "{").unwrap();
    let snapshot = snapshot(&files);
    assert!(snapshot.file_error.unwrap().contains("settings.json"));
    assert_eq!(snapshot.values.gaps, 8);
    assert!(snapshot.values.assignments.is_empty());
}

#[test]
fn a_broken_settings_file_is_reported_with_the_values_of_init_lua() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, r#"{ "version": 1, "gap": 20 }"#).unwrap();
    fs::write(&files.init_lua, "require('micwm').set { gaps = 3 }\n").unwrap();
    let snapshot = snapshot(&files);
    let error = snapshot.file_error.unwrap();
    assert!(error.contains("settings.json"), "{error}");
    assert!(error.contains("unknown field `gap`"), "{error}");
    assert_eq!(snapshot.values.gaps, 3);
    assert!(snapshot.locks.gaps);
}

#[test]
fn a_broken_init_lua_is_not_a_file_error_and_the_settings_file_still_counts() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, r#"{ "version": 1, "gaps": 20 }"#).unwrap();
    fs::write(&files.init_lua, "this is not lua").unwrap();
    let snapshot = snapshot(&files);
    assert_eq!(snapshot.file_error, None);
    assert_eq!(snapshot.values.gaps, 20);
    assert_eq!(snapshot.locks, Locks::default());
}

#[test]
fn with_both_files_broken_the_built_in_defaults_are_shown() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, "{").unwrap();
    // A directory cannot be read as a file.
    fs::create_dir(&files.init_lua).unwrap();
    let snapshot = snapshot(&files);
    assert!(snapshot.file_error.is_some());
    assert_eq!(snapshot.values.gaps, 8);
    assert_eq!(snapshot.locks, Locks::default());
}

#[test]
fn a_change_is_written_and_the_daemon_is_told_to_reload() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    let snapshot = change(&files, &sender, Change::Gaps(12)).unwrap();
    assert_eq!(snapshot.values.gaps, 12);
    let file = SettingsFile::load(&files.settings).unwrap();
    assert_eq!(file.gaps, Some(12));
    let DaemonInput::Request { request, .. } = inputs.try_recv().unwrap() else {
        panic!("not a request");
    };
    assert_eq!(request, Request::Reload);
    assert!(inputs.try_recv().is_err());
}

#[test]
fn every_setting_is_written_under_its_own_key() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    change(&files, &sender, Change::DefaultLayout(LayoutKind::Niri)).unwrap();
    change(&files, &sender, Change::UpdateCheck(UpdateCheck::Manual)).unwrap();
    let snapshot = change(&files, &sender, Change::AssignmentsEnabled(true)).unwrap();
    assert_eq!(snapshot.values.default_layout, LayoutKind::Niri);
    assert_eq!(snapshot.values.update_check, UpdateCheck::Manual);
    assert!(snapshot.values.assignments_enabled);
    let file = SettingsFile::load(&files.settings).unwrap();
    assert_eq!(file.default_layout, Some(LayoutKind::Niri));
    assert_eq!(file.update_check, Some(UpdateCheck::Manual));
    assert_eq!(file.gaps, None);
    assert_eq!(sent(&inputs), ["request Reload"; 3]);
}

#[test]
fn turning_the_strip_off_is_written_and_the_daemon_is_told_to_reload() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    assert!(snapshot(&files).values.hud);
    let snapshot = change(&files, &sender, Change::Hud(false)).unwrap();
    assert!(!snapshot.values.hud);
    assert!(!snapshot.locks.hud);
    let file = SettingsFile::load(&files.settings).unwrap();
    assert_eq!(file.hud, Some(false));
    let text = fs::read_to_string(&files.settings).unwrap();
    assert!(text.contains("\"hud\": false"), "{text}");
    assert_eq!(sent(&inputs), ["request Reload"]);
}

#[test]
fn a_strip_setting_of_init_lua_is_locked_and_wins_over_the_file() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, r#"{ "version": 1, "hud": true }"#).unwrap();
    fs::write(
        &files.init_lua,
        "local m = require('micwm')\nm.set { hud = false }\n",
    )
    .unwrap();
    let snapshot = snapshot(&files);
    assert!(snapshot.locks.hud);
    assert!(!snapshot.values.hud);
}

#[test]
fn assigning_writes_the_app_reloads_and_then_moves_its_windows() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    let assign = Change::Assign {
        app: "Com.Example.App".to_owned(),
        workspace: "3".to_owned(),
    };
    let snapshot = change(&files, &sender, assign).unwrap();
    assert_eq!(snapshot.values.assignments["com.example.app"], "3");
    let mut seen = Vec::new();
    for input in inputs.try_iter() {
        seen.push(input);
    }
    assert_eq!(seen.len(), 2);
    let DaemonInput::Request { request, .. } = &seen[0] else {
        panic!("the reload does not come first: {:?}", seen[0]);
    };
    assert_eq!(request, &Request::Reload);
    let DaemonInput::Command(command) = &seen[1] else {
        panic!("not a command: {:?}", seen[1]);
    };
    let moved = Command::MoveApp {
        app: "com.example.app".to_owned(),
        workspace: "3".to_owned(),
    };
    assert_eq!(command, &moved);
}

#[test]
fn an_assignment_to_no_workspace_name_changes_nothing_and_says_why() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    let assign = Change::Assign {
        app: "a.one".to_owned(),
        workspace: "two words".to_owned(),
    };
    let error = change(&files, &sender, assign).unwrap_err();
    assert!(error.contains("two words"), "{error}");
    assert!(error.contains("a workspace name"), "{error}");
    assert!(sent(&inputs).is_empty());
    assert!(!files.settings.exists());
}

#[test]
fn unassigning_removes_the_app_and_moves_nothing() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    let assign = Change::Assign {
        app: "a.one".to_owned(),
        workspace: "3".to_owned(),
    };
    change(&files, &sender, assign).unwrap();
    assert_eq!(sent(&inputs).len(), 2);
    let unassign = Change::Unassign {
        app: "A.One".to_owned(),
    };
    let snapshot = change(&files, &sender, unassign).unwrap();
    assert!(snapshot.values.assignments.is_empty());
    assert_eq!(sent(&inputs), ["request Reload"]);
}

#[test]
fn a_change_that_cannot_be_written_changes_nothing_and_says_why() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    // The file is missing, which reads as an empty one, and the save fails.
    let result = read_only(&dir, || change(&files, &sender, Change::Gaps(12)));
    let Err(error) = result else {
        // Root writes anywhere; there is nothing to check then.
        return;
    };
    assert!(error.contains("cannot write the file"), "{error}");
    assert!(error.contains("settings.json"), "{error}");
    assert!(inputs.try_recv().is_err());
    assert!(!files.settings.exists());
}

#[test]
fn a_change_to_a_file_that_cannot_be_read_writes_nothing_and_reports_the_file() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, "{").unwrap();
    let (sender, inputs) = crate::queue::queue();
    let snapshot = change(&files, &sender, Change::Gaps(12)).unwrap();
    let error = snapshot.file_error.unwrap();
    assert!(error.contains("settings.json"), "{error}");
    assert_eq!(snapshot.values.gaps, 8);
    assert_eq!(fs::read_to_string(&files.settings).unwrap(), "{");
    assert!(inputs.try_recv().is_err());
}

#[test]
fn a_reset_replaces_a_file_that_cannot_be_read() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, "{").unwrap();
    let (sender, inputs) = crate::queue::queue();
    let snapshot = reset(&files, &sender).unwrap();
    assert_eq!(snapshot.file_error, None);
    assert_eq!(
        fs::read_to_string(&files.settings).unwrap(),
        "{\n  \"version\": 1\n}\n"
    );
    assert_eq!(sent(&inputs), ["request Reload"]);
}

#[test]
fn a_reset_leaves_a_file_that_has_been_repaired() {
    let dir = TempDir::new();
    let files = files(&dir);
    let repaired = r#"{ "version": 1, "gaps": 20 }"#;
    fs::write(&files.settings, repaired).unwrap();
    let (sender, inputs) = crate::queue::queue();
    let snapshot = reset(&files, &sender).unwrap();
    assert_eq!(snapshot.file_error, None);
    assert_eq!(snapshot.values.gaps, 20);
    assert_eq!(fs::read_to_string(&files.settings).unwrap(), repaired);
    assert!(sent(&inputs).is_empty());
}

#[test]
fn a_reset_that_cannot_be_written_leaves_the_file_and_says_why() {
    let dir = TempDir::new();
    let files = files(&dir);
    fs::write(&files.settings, "{").unwrap();
    let (sender, inputs) = crate::queue::queue();
    let result = read_only(&dir, || reset(&files, &sender));
    let Err(error) = result else {
        // Root writes anywhere; there is nothing to check then.
        return;
    };
    assert!(error.contains("cannot write the file"), "{error}");
    assert_eq!(fs::read_to_string(&files.settings).unwrap(), "{");
    assert!(inputs.try_recv().is_err());
}

#[test]
fn a_change_is_still_written_after_the_daemon_stopped() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, inputs) = crate::queue::queue();
    drop(inputs);
    let assign = Change::Assign {
        app: "a.one".to_owned(),
        workspace: "3".to_owned(),
    };
    let snapshot = change(&files, &sender, assign).unwrap();
    assert_eq!(snapshot.values.assignments["a.one"], "3");
}

#[test]
fn turning_the_border_on_and_off_round_trips() {
    let dir = TempDir::new();
    let files = files(&dir);
    let (sender, _inputs) = crate::queue::queue();
    let on = change(
        &files,
        &sender,
        Change::Border(Some(BorderStyle::default())),
    )
    .unwrap();
    assert_eq!(on.values.border, Some(BorderStyle::default()));
    let off = change(&files, &sender, Change::Border(None)).unwrap();
    assert_eq!(off.values.border, None);
}

/// An opener on the files of `dir`, the receiving end of its queue, and the calls
/// of its login setter, which writes or removes the plist unless `login_fails`.
fn opener(
    dir: &TempDir,
    login_fails: bool,
) -> (Opener, Receiver<DaemonInput>, Rc<RefCell<Vec<Login>>>) {
    let (daemon, inputs) = crate::queue::queue();
    let files = files(dir);
    let plist = dir.path().join("a.plist");
    let calls = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&calls);
    let written = plist.clone();
    let menu = MenuContext {
        daemon: daemon.clone(),
        config: files.init_lua.clone(),
        log: dir.path().join("micwm.log"),
        after_stop: Rc::new(Cell::new(AfterStop::Exit)),
        plist,
        set_login: Box::new(move |login| {
            seen.borrow_mut().push(login);
            if login_fails {
                return Err("no launchd here".to_owned());
            }
            match login {
                Login::On => fs::write(&written, "").map_err(|error| error.to_string()),
                Login::Off => fs::remove_file(&written).map_err(|error| error.to_string()),
            }
        }),
        telemetry: dir.path().join("telemetry.json"),
        telemetry_env: Env::Allowed,
        open_settings: Rc::new(|| {}),
        refresh_menu: MenuRefresh::default(),
    };
    let opener = Opener {
        files,
        daemon,
        menu: Rc::new(menu),
    };
    (opener, inputs, calls)
}

#[test]
fn without_files_the_content_is_the_defaults() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let expected = Content {
        snapshot: snapshot(&opener.files),
        keys: keys::key_rows(&micwm_config::default_config()),
        keys_note: "Built-in defaults; no init.lua yet".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        login: false,
        telemetry: Telemetry {
            usage: true,
            crashes: false,
        },
        telemetry_allowed: true,
    };
    assert_eq!(content(&opener, Some(dir.path())), expected);
}

#[test]
fn the_content_is_read_from_the_files_the_menu_reads() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let before = content(&opener, Some(dir.path()));
    fs::write(
        &opener.files.init_lua,
        "require('micwm').bind('alt-q', 'close')\n",
    )
    .unwrap();
    fs::write(&opener.files.settings, r#"{ "version": 1, "gaps": 20 }"#).unwrap();
    fs::write(&opener.menu.plist, "").unwrap();
    let after = content(&opener, Some(dir.path()));
    assert_eq!(after.keys_note, "Read from ~/init.lua");
    assert_ne!(after.keys, before.keys);
    assert!(after.login);
    assert_eq!(after.snapshot.values.gaps, 20);
}

#[test]
fn an_environment_that_refuses_telemetry_is_shown_as_such() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let Ok(mut menu) = Rc::try_unwrap(opener.menu) else {
        panic!("the context is shared");
    };
    menu.telemetry_env = Env::Refused;
    let opener = Opener {
        menu: Rc::new(menu),
        ..opener
    };
    let shown = content(&opener, None);
    assert!(!shown.telemetry_allowed);
    let nothing = Telemetry {
        usage: false,
        crashes: false,
    };
    assert_eq!(shown.telemetry, nothing);
}

#[test]
fn the_window_changes_the_files_through_its_actions() {
    let dir = TempDir::new();
    let (opener, inputs, _logins) = opener(&dir, false);
    let called = actions(&opener);
    let changed = (called.change)(Change::Gaps(12)).unwrap();
    assert_eq!(changed.values.gaps, 12);
    assert_eq!(sent(&inputs), ["request Reload"]);

    fs::write(&opener.files.settings, "{").unwrap();
    let refused = (called.change)(Change::Gaps(4)).unwrap();
    let error = refused.file_error.unwrap();
    assert!(error.contains("settings.json"), "{error}");
    assert!(sent(&inputs).is_empty());
    let reset = (called.reset)().unwrap();
    assert_eq!(reset.file_error, None);
    assert_eq!(reset.values.gaps, 8);
    assert_eq!(sent(&inputs), ["request Reload"]);
}

#[test]
fn the_window_reads_everything_again_through_its_reload() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let called = actions(&opener);
    let before = (called.reload)();
    assert_eq!(before, read_all(&opener));
    assert_eq!((before.snapshot.values.gaps, before.login), (8, false));
    fs::write(&opener.files.settings, r#"{ "version": 1, "gaps": 20 }"#).unwrap();
    fs::write(
        &opener.files.init_lua,
        "require('micwm').bind('alt-q', 'close')\n",
    )
    .unwrap();
    fs::write(&opener.menu.plist, "").unwrap();
    let after = (called.reload)();
    assert_eq!(after, read_all(&opener));
    assert_eq!((after.snapshot.values.gaps, after.login), (20, true));
    assert_ne!(after.keys, before.keys);
}

#[test]
fn a_reload_reports_a_file_that_broke_meanwhile() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let called = actions(&opener);
    assert_eq!((called.reload)().snapshot.file_error, None);
    fs::write(&opener.files.settings, "{").unwrap();
    assert!((called.reload)().snapshot.file_error.is_some());
}

#[test]
fn the_login_switch_calls_the_menus_setter_and_the_menu_sees_it() {
    let dir = TempDir::new();
    let (opener, _inputs, logins) = opener(&dir, false);
    let called = actions(&opener);
    (called.set_login)(true).unwrap();
    assert_eq!(opener.menu.files().login, Login::On);
    assert!(content(&opener, None).login);
    (called.set_login)(false).unwrap();
    assert_eq!(opener.menu.files().login, Login::Off);
    assert_eq!(*logins.borrow(), [Login::On, Login::Off]);
}

#[test]
fn a_login_switch_that_fails_says_why() {
    let dir = TempDir::new();
    let (opener, _inputs, logins) = opener(&dir, true);
    let called = actions(&opener);
    assert_eq!((called.set_login)(true), Err("no launchd here".to_owned()));
    assert_eq!(*logins.borrow(), [Login::On]);
    assert!(!content(&opener, None).login);
}

/// How often the menu of `opener` was built again from now on.
fn menu_refreshes(opener: &Opener) -> Rc<Cell<u32>> {
    let count = Rc::new(Cell::new(0));
    let counted = Rc::clone(&count);
    let rebuild = Rc::new(move || counted.set(counted.get() + 1));
    opener.menu.refresh_menu.set(rebuild);
    count
}

#[test]
fn the_menu_is_built_again_after_a_switch_of_the_window_worked() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let refreshes = menu_refreshes(&opener);
    let called = actions(&opener);
    (called.set_login)(true).unwrap();
    assert_eq!(refreshes.get(), 1);
    let wanted = Telemetry {
        usage: false,
        crashes: true,
    };
    (called.set_telemetry)(wanted).unwrap();
    assert_eq!(refreshes.get(), 2);
}

#[test]
fn the_menu_is_left_alone_after_a_switch_of_the_window_failed() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, true);
    let Ok(mut menu) = Rc::try_unwrap(opener.menu) else {
        panic!("the context is shared");
    };
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "").unwrap();
    menu.telemetry = blocker.join("telemetry.json");
    let opener = Opener {
        menu: Rc::new(menu),
        ..opener
    };
    let refreshes = menu_refreshes(&opener);
    let called = actions(&opener);
    let wanted = Telemetry {
        usage: false,
        crashes: false,
    };
    assert!((called.set_login)(true).is_err());
    assert!((called.set_telemetry)(wanted).is_err());
    assert_eq!(refreshes.get(), 0);
}

#[test]
fn a_window_without_a_menu_bar_item_still_switches() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    assert_eq!((actions(&opener).set_login)(true), Ok(()));
}

#[test]
fn the_telemetry_switches_write_the_file_the_menu_reads() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let called = actions(&opener);
    let wanted = Telemetry {
        usage: false,
        crashes: true,
    };
    (called.set_telemetry)(wanted).unwrap();
    let consent = opener.menu.files().telemetry.consent;
    assert!(!consent.usage && consent.crashes);
    assert_eq!(content(&opener, None).telemetry, wanted);
}

#[test]
fn a_telemetry_switch_that_cannot_write_says_why() {
    let dir = TempDir::new();
    let (opener, _inputs, _logins) = opener(&dir, false);
    let Ok(mut menu) = Rc::try_unwrap(opener.menu) else {
        panic!("the context is shared");
    };
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "").unwrap();
    menu.telemetry = blocker.join("telemetry.json");
    let opener = Opener {
        menu: Rc::new(menu),
        ..opener
    };
    let wanted = Telemetry {
        usage: false,
        crashes: false,
    };
    let error = (actions(&opener).set_telemetry)(wanted).unwrap_err();
    assert!(error.starts_with("cannot write"), "{error}");
    assert!(opener.menu.files().telemetry.consent.usage);
}
