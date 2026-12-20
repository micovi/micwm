use super::*;
use crate::config::Rule;

#[test]
fn first_window_fills_the_screen() {
    let mut world = world();
    let effects = world.apply(appear(1, WindowKind::Tiled)).unwrap();
    let revision = Revision(1);
    let added = EventKind::WindowAdded {
        window: id(1),
        workspace: WorkspaceId(1),
    };
    assert_eq!(
        effects,
        vec![
            Effect::SetFrame {
                window: id(1),
                frame: SCREEN
            },
            Effect::Publish(Event {
                revision,
                kind: added
            }),
            Effect::Publish(Event {
                revision,
                kind: focused(1, 1)
            }),
        ]
    );
    assert_eq!(world.revision(), revision);
    assert_eq!(world.focused_window(), Some(id(1)));
}

#[test]
fn second_window_splits_the_focused_one() {
    let mut world = world_with(1);
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(world.focused_window(), Some(id(2)));
}

#[test]
fn gaps_come_from_the_settings() {
    let mut world = World::new(Config::default(), MonitorInfo::primary(SCREEN));
    let effects = world.apply(appear(1, WindowKind::Tiled)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, Rect::new(8, 8, 984, 584))]);
}

#[test]
fn floating_window_keeps_its_frame() {
    let mut world = world_with(1);
    let effects = world.apply(appear(2, WindowKind::Floating)).unwrap();
    assert_eq!(set_frames(&effects), vec![]);
    assert_eq!(state(&world, 2), WindowState::Floating);
    assert_eq!(world.workspaces()[0].floating, vec![id(2)]);
    assert_eq!(world.focused_window(), Some(id(2)));
}

#[test]
fn ignored_window_is_tracked_and_never_touched() {
    let mut world = world_with(1);
    let effects = world.apply(appear(2, WindowKind::Ignored)).unwrap();
    assert_eq!(effects, vec![]);
    assert_eq!(state(&world, 2), WindowState::Ignored);
    assert_eq!(world.focused_window(), Some(id(1)));
    assert_eq!(world.apply(Input::WindowFocused(id(2))).unwrap(), vec![]);
    assert_eq!(world.apply(Input::WindowGone(id(2))).unwrap(), vec![]);
    assert_eq!(world.window(id(2)), None);
}

#[test]
fn ignored_window_joins_when_it_becomes_a_real_window() {
    let mut world = world_with(1);
    world.apply(appear(2, WindowKind::Ignored)).unwrap();
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    let added = EventKind::WindowAdded {
        window: id(2),
        workspace: WorkspaceId(1),
    };
    assert_eq!(events(&effects), vec![added, focused(2, 1)]);
}

#[test]
fn known_window_appearing_again_updates_its_description() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(world.apply(appear(1, WindowKind::Tiled)).unwrap(), vec![]);
    assert_eq!(world.revision(), revision);

    let mut renamed = info(1, "com.example.app1", WindowKind::Floating);
    renamed.title = "renamed".to_owned();
    assert_eq!(world.apply(Input::WindowAppeared(renamed)).unwrap(), vec![]);
    assert_eq!(world.window(id(1)).unwrap().title, "renamed");
    assert_eq!(state(&world, 1), WindowState::Tiled);
    assert_eq!(world.revision(), revision.next());
}

fn rule(app: &str, float: Option<bool>, workspace: Option<&str>) -> Rule {
    Rule {
        app: app.to_owned(),
        float,
        workspace: workspace.map(str::to_owned),
    }
}

fn world_with_rules(rules: Vec<Rule>) -> World {
    World::new(Config { rules, ..config() }, MonitorInfo::primary(SCREEN))
}

#[test]
fn rule_floats_a_window() {
    let mut world = world_with_rules(vec![rule("COM.apple.finder", Some(true), None)]);
    world
        .apply(Input::WindowAppeared(info(
            1,
            "com.apple.finder",
            WindowKind::Tiled,
        )))
        .unwrap();
    assert_eq!(state(&world, 1), WindowState::Floating);
}

#[test]
fn rule_tiles_a_floating_window_and_later_rules_win() {
    let rules = vec![
        rule("a", Some(true), Some("x")),
        rule("a", Some(false), None),
    ];
    let mut world = world_with_rules(rules);
    world
        .apply(Input::WindowAppeared(info(1, "a", WindowKind::Floating)))
        .unwrap();
    assert_eq!(state(&world, 1), WindowState::Tiled);
    assert_eq!(world.window(id(1)).unwrap().workspace, WorkspaceId(2));
}

#[test]
fn rule_does_not_revive_an_ignored_window() {
    let mut world = world_with_rules(vec![rule("a", Some(false), None)]);
    world
        .apply(Input::WindowAppeared(info(1, "a", WindowKind::Ignored)))
        .unwrap();
    assert_eq!(state(&world, 1), WindowState::Ignored);
}

#[test]
fn rule_sends_a_window_to_a_workspace_where_it_is_parked() {
    let mut world = world_with_rules(vec![rule("com.spotify.client", None, Some("media"))]);
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    let spotify = info(2, "com.spotify.client", WindowKind::Tiled);
    let effects = world.apply(Input::WindowAppeared(spotify)).unwrap();
    assert_eq!(set_frames(&effects), vec![(2, parked(SCREEN))]);
    let added = EventKind::WindowAdded {
        window: id(2),
        workspace: WorkspaceId(2),
    };
    assert_eq!(events(&effects), vec![added]);
    assert_eq!(world.focused_window(), Some(id(1)));
    let media = world.workspace_by_id(WorkspaceId(2)).unwrap();
    assert_eq!(
        (media.name.as_str(), media.visible, media.focused),
        ("media", false, Some(id(2)))
    );
}

#[test]
fn gone_window_gives_space_and_focus_to_its_neighbor() {
    let mut world = world_with(2);
    let effects = world.apply(Input::WindowGone(id(2))).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, SCREEN)]);
    assert_eq!(focus_effect(&effects), Some(1));
    let removed = EventKind::WindowRemoved {
        window: id(2),
        workspace: WorkspaceId(1),
    };
    assert_eq!(events(&effects), vec![removed, focused(1, 1)]);
    assert_eq!(world.window(id(2)), None);
}

#[test]
fn gone_unfocused_window_leaves_focus_alone() {
    let mut world = world_with(2);
    let effects = world.apply(Input::WindowGone(id(1))).unwrap();
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(world.focused_window(), Some(id(2)));
}

#[test]
fn last_window_gone_leaves_no_focus() {
    let mut world = world_with(1);
    let effects = world.apply(Input::WindowGone(id(1))).unwrap();
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(world.focused_window(), None);
}

#[test]
fn inputs_about_unknown_windows_change_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    let inputs = [
        Input::WindowGone(id(9)),
        Input::WindowFocused(id(9)),
        Input::NativeStateChanged {
            id: id(9),
            state: NativeState::Minimized,
        },
        Input::FrameObserved {
            id: id(9),
            frame: LEFT,
        },
    ];
    for input in inputs {
        assert_eq!(world.apply(input).unwrap(), vec![]);
    }
    assert_eq!(world.revision(), revision);
}

#[test]
fn nothing_is_removed_while_locked() {
    let mut world = world_with(2);
    world.apply(Input::LockChanged(LockState::Locked)).unwrap();
    assert_eq!(world.lock(), LockState::Locked);
    assert_eq!(world.apply(Input::WindowGone(id(2))).unwrap(), vec![]);
    assert_eq!(world.apply(Input::Sweep(vec![])).unwrap(), vec![]);
    assert_eq!(world.windows().len(), 2);

    world
        .apply(Input::LockChanged(LockState::Unlocked))
        .unwrap();
    let mut left = info(1, "com.example.app1", WindowKind::Tiled);
    left.frame = LEFT;
    let effects = world.apply(Input::Sweep(vec![left])).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, SCREEN)]);
    assert_eq!(world.windows().len(), 1);
}

#[test]
fn lock_change_to_the_same_state_changes_nothing() {
    let mut world = world();
    world
        .apply(Input::LockChanged(LockState::Unlocked))
        .unwrap();
    assert_eq!(world.revision(), Revision(0));
}

#[test]
fn native_focus_is_followed_without_a_focus_effect() {
    let mut world = world_with(2);
    let effects = world.apply(Input::WindowFocused(id(1))).unwrap();
    assert_eq!(effects.len(), 1);
    assert_eq!(events(&effects), vec![focused(1, 1)]);
    assert_eq!(world.focused_window(), Some(id(1)));
    assert_eq!(world.apply(Input::WindowFocused(id(1))).unwrap(), vec![]);
}

#[test]
fn native_focus_on_a_hidden_workspace_shows_it() {
    let mut world = world_with(2);
    run(&mut world, "move-to-workspace 2");
    // The focus arrives at window 1 as requested; later the user picks window 2.
    world.apply(Input::WindowFocused(id(1))).unwrap();
    let effects = world.apply(Input::WindowFocused(id(2))).unwrap();
    assert_eq!(set_frames(&effects), vec![(2, SCREEN), (1, parked(SCREEN))]);
    assert_eq!(focus_effect(&effects), None);
    let changed = EventKind::WorkspaceChanged {
        workspace: WorkspaceId(2),
        name: "2".to_owned(),
    };
    assert_eq!(events(&effects), vec![changed, focused(2, 2)]);
    assert_eq!(current(&world), WorkspaceId(2));
}

fn fullscreen(window: u32) -> Input {
    Input::NativeStateChanged {
        id: id(window),
        state: NativeState::Fullscreen,
    }
}

#[test]
fn fullscreen_window_leaves_the_layout_and_keeps_focus() {
    let mut world = world_with(2);
    let effects = world.apply(fullscreen(2)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, SCREEN)]);
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(state(&world, 2), WindowState::Fullscreen);
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(world.apply(fullscreen(2)).unwrap(), vec![]);
}

#[test]
fn window_back_from_fullscreen_is_tiled_and_written_again() {
    let mut world = world_with(2);
    world.apply(fullscreen(2)).unwrap();
    let normal = Input::NativeStateChanged {
        id: id(2),
        state: NativeState::Normal,
    };
    let effects = world.apply(normal).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(events(&effects), vec![]);
    assert_eq!(state(&world, 2), WindowState::Tiled);
}

#[test]
fn minimized_window_hands_focus_on_and_returns_focused() {
    let mut world = world_with(2);
    let minimized = Input::NativeStateChanged {
        id: id(2),
        state: NativeState::Minimized,
    };
    let effects = world.apply(minimized).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, SCREEN)]);
    assert_eq!(focus_effect(&effects), Some(1));
    assert_eq!(state(&world, 2), WindowState::Minimized);
    assert_eq!(world.apply(Input::WindowFocused(id(2))).unwrap(), vec![]);

    let normal = Input::NativeStateChanged {
        id: id(2),
        state: NativeState::Normal,
    };
    let effects = world.apply(normal).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(events(&effects), vec![focused(2, 1)]);
}

#[test]
fn fullscreen_window_that_is_minimized_hands_focus_on() {
    let mut world = world_with(2);
    world
        .apply(Input::NativeStateChanged {
            id: id(2),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    let minimized = Input::NativeStateChanged {
        id: id(2),
        state: NativeState::Minimized,
    };
    let effects = world.apply(minimized).unwrap();
    assert_eq!(focus_effect(&effects), Some(1));
    assert_eq!(world.focused_window(), Some(id(1)));
}

#[test]
fn refused_frame_is_recorded_and_not_retried() {
    let mut world = world_with(2);
    // A window that stays shorter than asked (larger ones are covered in `minimums`).
    let refused = Rect::new(0, 0, 500, 580);
    let revision = world.revision();
    let effects = world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: refused,
        })
        .unwrap();
    assert_eq!(effects, vec![]);
    assert_eq!(world.window(id(1)).unwrap().frame, refused);
    assert_eq!(world.revision(), revision.next());

    // A later relayout that wants the same frame for window 1 does not write it again.
    let effects = world.apply(appear(3, WindowKind::Tiled)).unwrap();
    assert_eq!(
        set_frames(&effects),
        vec![
            (2, Rect::new(500, 0, 500, 300)),
            (3, Rect::new(500, 300, 500, 300))
        ]
    );
    // Observing the same frame again changes nothing.
    world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: refused,
        })
        .unwrap();
    assert_eq!(world.revision(), revision.next().next());
}

#[test]
fn observed_frame_of_a_floating_window_becomes_its_place() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    let moved = Rect::new(30, 40, 300, 200);
    assert_eq!(
        world
            .apply(Input::FrameObserved {
                id: id(1),
                frame: moved
            })
            .unwrap(),
        vec![]
    );
    let effects = run(&mut world, "workspace 2");
    assert_eq!(set_frames(&effects), vec![(1, parked(moved))]);
    assert_eq!(world.restore_frames()[&id(1)], moved);

    // Reports from the parked position, also late ones, do not move its place.
    world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: parked(moved),
        })
        .unwrap();
    let effects = run(&mut world, "workspace 1");
    assert_eq!(set_frames(&effects), vec![(1, moved)]);
    assert_eq!(
        world
            .apply(Input::FrameObserved {
                id: id(1),
                frame: parked(moved)
            })
            .unwrap(),
        vec![]
    );
    assert_eq!(world.layout_frames(WorkspaceId(1)), vec![(id(1), moved)]);
}

#[test]
fn a_monitor_change_lays_out_again() {
    let mut world = world_with(2);
    let screen = Rect::new(0, 25, 800, 400);
    let effects = world
        .apply(monitors_changed(vec![MonitorInfo::primary(screen)]))
        .unwrap();
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(0, 25, 400, 400)),
            (2, Rect::new(400, 25, 400, 400))
        ]
    );
    assert_eq!(usable_of(&world), screen);
    assert_eq!(
        world
            .apply(monitors_changed(vec![MonitorInfo::primary(screen)]))
            .unwrap(),
        vec![]
    );
}

#[test]
fn sweep_adds_removes_and_corrects() {
    let mut world = world_with(2);
    let mut first = info(1, "com.example.app1", WindowKind::Tiled);
    first.frame = Rect::new(7, 7, 500, 600);
    let third = info(3, "com.example.app3", WindowKind::Tiled);
    let effects = world.apply(Input::Sweep(vec![first, third])).unwrap();
    // 2 is gone, 3 joined next to the focused window, 1 was found off its frame.
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (3, RIGHT)]);
    assert_eq!(tiled(&world, 1), vec![1, 3]);
    assert_eq!(world.window(id(2)), None);
}

#[test]
fn a_startup_sweep_writes_each_window_once_with_its_final_frame() {
    let mut world = world();
    let mut infos = Vec::new();
    for n in 1..=5 {
        infos.push(info(n, &format!("com.example.app{n}"), WindowKind::Tiled));
    }
    infos.push(info(6, "com.example.app6", WindowKind::Floating));
    let effects = world.apply(Input::Sweep(infos)).unwrap();
    let frames = set_frames(&effects);
    let mut written: Vec<u32> = frames.iter().map(|(window, _)| *window).collect();
    written.sort_unstable();
    written.dedup();
    assert_eq!(written.len(), frames.len(), "a window was written twice");
    // Every tiled window gets its final frame; the floating one stays where it is.
    let expected: Vec<(u32, Rect)> = world
        .layout_frames(WorkspaceId(1))
        .into_iter()
        .filter(|(window, frame)| window.0 != 6 && *frame != INITIAL)
        .map(|(window, frame)| (window.0, frame))
        .collect();
    let mut sorted = frames.clone();
    sorted.sort_unstable_by_key(|(window, _)| *window);
    assert_eq!(sorted, expected);
    assert_eq!(tiled(&world, 1), vec![1, 2, 3, 4, 5]);
    assert_eq!(focus_effect(&effects), None);
}

#[test]
fn sweep_takes_the_frame_of_a_floating_window_as_its_place() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    let mut moved = info(1, "com.example.app1", WindowKind::Floating);
    moved.frame = Rect::new(5, 5, 200, 200);
    assert_eq!(
        set_frames(&world.apply(Input::Sweep(vec![moved])).unwrap()),
        vec![]
    );
    assert_eq!(
        world.layout_frames(WorkspaceId(1)),
        vec![(id(1), Rect::new(5, 5, 200, 200))]
    );
}

#[test]
fn new_config_applies_gaps_and_drops_a_missing_mode() {
    let mut with_mode = config();
    with_mode.bind("resize", "h".parse().unwrap(), Command::Zoom);
    let mut world = World::new(with_mode, MonitorInfo::primary(SCREEN));
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    run(&mut world, "mode resize");

    let effects = world.apply(Input::ConfigLoaded(Config::default())).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, Rect::new(8, 8, 984, 584))]);
    assert_eq!(
        events(&effects),
        vec![EventKind::ModeChanged {
            mode: "default".to_owned()
        }]
    );
    assert_eq!(world.mode(), "default");
    assert_eq!(world.config(), &Config::default());
}

#[test]
fn sweep_that_removes_every_window_asks_for_no_focus() {
    let mut world = world_with(2);
    let effects = world.apply(Input::Sweep(vec![])).unwrap();
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(set_frames(&effects), vec![]);
    assert!(world.windows().is_empty());
}

#[test]
fn ignored_window_stays_ignored_in_any_native_state() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Ignored)).unwrap();
    world
        .apply(Input::NativeStateChanged {
            id: id(1),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    assert_eq!(state(&world, 1), WindowState::Ignored);
    assert_eq!(world.apply(Input::WindowFocused(id(1))).unwrap(), vec![]);
    assert_eq!(world.focused_window(), None);
}
