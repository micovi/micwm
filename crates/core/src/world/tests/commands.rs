use super::*;

const BOTTOM_RIGHT: Rect = Rect::new(500, 300, 500, 300);

fn minimize(world: &mut World, window: u32) {
    let state = NativeState::Minimized;
    world
        .apply(Input::NativeStateChanged {
            id: id(window),
            state,
        })
        .unwrap();
}

#[test]
fn focus_direction_uses_frame_geometry() {
    // 1 on the left, 2 over 3 on the right; 3 is focused.
    let mut world = world_with(3);
    let effects = run(&mut world, "focus up");
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(events(&effects), vec![focused(2, 1)]);
    assert_eq!(focus_effect(&run(&mut world, "focus left")), Some(1));
    assert_eq!(world.focused_window(), Some(id(1)));
    let revision = world.revision();
    assert_eq!(run(&mut world, "focus left"), vec![]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn focus_direction_from_a_tiled_window_skips_floating_windows() {
    // 1 on the left, 2 over 3 on the right. 4 floats left of 3 and level with it, so
    // by geometry alone it is a better match than 1.
    let mut world = world_with(3);
    let mut floating = info(4, "com.example.app4", WindowKind::Floating);
    floating.frame = Rect::new(300, 400, 300, 100);
    world.apply(Input::WindowAppeared(floating)).unwrap();
    run(&mut world, "focus window:3");
    assert_eq!(focus_effect(&run(&mut world, "focus left")), Some(1));
}

#[test]
fn focus_direction_from_a_floating_window_reaches_tiled_windows() {
    let mut world = world_with(1);
    let mut floating = info(2, "com.example.app2", WindowKind::Floating);
    floating.frame = Rect::new(1200, 100, 300, 300);
    world.apply(Input::WindowAppeared(floating)).unwrap();
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(focus_effect(&run(&mut world, "focus left")), Some(1));
    assert_eq!(run(&mut world, "focus right"), vec![]);
}

#[test]
fn focus_next_and_prev_wrap_in_layout_order() {
    let mut world = world_with(3);
    assert_eq!(focus_effect(&run(&mut world, "focus next")), Some(1));
    assert_eq!(focus_effect(&run(&mut world, "focus next")), Some(2));
    assert_eq!(focus_effect(&run(&mut world, "focus prev")), Some(1));
    assert_eq!(focus_effect(&run(&mut world, "focus prev")), Some(3));
}

#[test]
fn focusing_the_focused_window_asks_the_platform_again() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "focus next"), vec![Effect::Focus(id(1))]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn focus_without_windows_fails() {
    let mut world = world();
    for text in ["focus left", "focus next", "focus prev"] {
        assert_eq!(fail(&mut world, text), Error::NoFocusedWindow, "{text}");
    }
    assert_eq!(
        fail(&mut world, "focus focused"),
        Error::UnknownTarget("focused".to_owned())
    );
}

#[test]
fn focus_next_from_a_fullscreen_window_takes_the_first_in_order() {
    let mut world = world_with(2);
    world
        .apply(Input::NativeStateChanged {
            id: id(2),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    assert_eq!(focus_effect(&run(&mut world, "focus next")), Some(1));
}

#[test]
fn focus_direction_from_a_fullscreen_window_uses_its_observed_frame() {
    let mut world = world_with(2);
    world.apply(Input::WindowFocused(id(1))).unwrap();
    world
        .apply(Input::NativeStateChanged {
            id: id(1),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: Rect::new(-1000, 0, 1000, 600),
        })
        .unwrap();
    assert_eq!(focus_effect(&run(&mut world, "focus right")), Some(2));
}

#[test]
fn focus_target_by_id_position_and_name() {
    let mut world = world_with(3);
    assert_eq!(focus_effect(&run(&mut world, "focus window:1")), Some(1));
    assert_eq!(focus_effect(&run(&mut world, "focus #2")), Some(2));
    assert_eq!(focus_effect(&run(&mut world, "focus app3")), Some(3));
    assert_eq!(
        focus_effect(&run(&mut world, "focus com.example.APP1")),
        Some(1)
    );
}

#[test]
fn focus_target_errors() {
    let mut world = world();
    world
        .apply(Input::WindowAppeared(info(
            1,
            "org.same",
            WindowKind::Tiled,
        )))
        .unwrap();
    world
        .apply(Input::WindowAppeared(info(
            2,
            "org.same",
            WindowKind::Tiled,
        )))
        .unwrap();
    world.apply(appear(3, WindowKind::Ignored)).unwrap();
    assert_eq!(
        fail(&mut world, "focus window:9"),
        Error::UnknownTarget("window:9".to_owned())
    );
    assert_eq!(
        fail(&mut world, "focus #3"),
        Error::UnknownTarget("#3".to_owned())
    );
    assert_eq!(
        fail(&mut world, "focus workspace:1"),
        Error::UnknownTarget("workspace:1".to_owned())
    );
    assert_eq!(
        fail(&mut world, "focus same"),
        Error::AmbiguousTarget {
            target: "same".to_owned(),
            matches: 2
        }
    );
    assert_eq!(
        fail(&mut world, "focus window:3"),
        Error::NotFocusable(id(3))
    );
    minimize(&mut world, 2);
    assert_eq!(
        fail(&mut world, "focus window:2"),
        Error::NotFocusable(id(2))
    );
}

#[test]
fn focus_target_on_a_hidden_workspace_shows_it() {
    let mut world = world_with(2);
    run(&mut world, "move-to-workspace 2");
    let effects = run(&mut world, "focus window:2");
    assert_eq!(set_frames(&effects), vec![(2, SCREEN), (1, parked(SCREEN))]);
    assert_eq!(focus_effect(&effects), Some(2));
    let changed = EventKind::WorkspaceChanged {
        workspace: WorkspaceId(2),
        name: "2".to_owned(),
    };
    assert_eq!(events(&effects), vec![changed, focused(2, 2)]);
}

#[test]
fn move_exchanges_places_and_keeps_focus() {
    let mut world = world_with(2);
    let effects = run(&mut world, "move left");
    assert_eq!(set_frames(&effects), vec![(1, RIGHT), (2, LEFT)]);
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(run(&mut world, "move left"), vec![]);
}

#[test]
fn layout_commands_need_a_focused_tiled_window() {
    let mut empty = world();
    let mut floating = world();
    floating.apply(appear(1, WindowKind::Floating)).unwrap();
    for text in ["move left", "swap #1", "resize left 5", "zoom", "split up"] {
        assert_eq!(fail(&mut empty, text), Error::NoFocusedWindow, "{text}");
        assert_eq!(fail(&mut floating, text), Error::NotTiled(id(1)), "{text}");
    }
}

#[test]
fn swap_exchanges_with_the_target() {
    let mut world = world_with(3);
    let effects = run(&mut world, "swap window:1");
    assert_eq!(set_frames(&effects), vec![(1, BOTTOM_RIGHT), (3, LEFT)]);
    assert_eq!(world.focused_window(), Some(id(3)));
    assert_eq!(run(&mut world, "swap focused"), vec![]);
}

#[test]
fn swap_across_workspaces_brings_the_target_here() {
    let mut world = world_with(3);
    run(&mut world, "move-to-workspace 2");
    assert_eq!(world.focused_window(), Some(id(2)));
    let effects = run(&mut world, "swap window:3");
    assert_eq!(set_frames(&effects), vec![(3, RIGHT), (2, parked(SCREEN))]);
    assert_eq!(focus_effect(&effects), Some(3));
    assert_eq!(events(&effects), vec![focused(3, 1)]);
    assert_eq!(tiled(&world, 1), vec![1, 3]);
    assert_eq!(tiled(&world, 2), vec![2]);
    assert_eq!(
        world.workspace_by_id(WorkspaceId(2)).unwrap().focused,
        Some(id(2))
    );
}

#[test]
fn swap_target_errors() {
    let mut world = world_with(2);
    world.apply(appear(3, WindowKind::Floating)).unwrap();
    world.apply(Input::WindowFocused(id(2))).unwrap();
    assert_eq!(fail(&mut world, "swap window:3"), Error::NotTiled(id(3)));
    assert_eq!(
        fail(&mut world, "swap nothing"),
        Error::UnknownTarget("nothing".to_owned())
    );
}

#[test]
fn resize_moves_the_edge_of_the_focused_window() {
    let mut world = world_with(2);
    let effects = run(&mut world, "resize left 10");
    assert_eq!(
        set_frames(&effects),
        vec![
            (1, Rect::new(0, 0, 400, 600)),
            (2, Rect::new(400, 0, 600, 600))
        ]
    );
    assert_eq!(run(&mut world, "resize up 10"), vec![]);
}

#[test]
fn zoom_shows_the_window_over_the_whole_area_without_changing_the_tree() {
    let mut world = world_with(2);
    assert_eq!(set_frames(&run(&mut world, "zoom")), vec![(2, SCREEN)]);
    let view = world.workspace_by_id(WorkspaceId(1)).unwrap();
    assert_eq!((view.zoomed, view.tiled), (Some(id(2)), vec![id(1), id(2)]));
    assert_eq!(
        world.layout_frames(WorkspaceId(1)),
        vec![(id(1), LEFT), (id(2), SCREEN)]
    );
    assert_eq!(set_frames(&run(&mut world, "zoom")), vec![(2, RIGHT)]);
    assert_eq!(world.workspace_by_id(WorkspaceId(1)).unwrap().zoomed, None);
}

#[test]
fn zoom_ends_when_focus_moves_or_the_window_leaves() {
    let mut world = world_with(2);
    run(&mut world, "zoom");
    let effects = run(&mut world, "focus left");
    assert_eq!(set_frames(&effects), vec![(2, RIGHT)]);
    assert_eq!(focus_effect(&effects), Some(1));

    run(&mut world, "zoom");
    let effects = world.apply(Input::WindowFocused(id(2))).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, LEFT)]);

    run(&mut world, "zoom");
    run(&mut world, "float");
    assert_eq!(world.workspace_by_id(WorkspaceId(1)).unwrap().zoomed, None);
}

#[test]
fn zoom_respects_gaps() {
    let mut world = World::new(Config::default(), MonitorInfo::primary(SCREEN));
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(
        set_frames(&run(&mut world, "zoom")),
        vec![(2, Rect::new(8, 8, 984, 584))]
    );
}

#[test]
fn float_toggles_between_tiled_and_floating() {
    let mut world = world_with(2);
    let effects = run(&mut world, "float");
    let centered = Rect::new(200, 90, 600, 420);
    assert_eq!(set_frames(&effects), vec![(1, SCREEN), (2, centered)]);
    assert_eq!(state(&world, 2), WindowState::Floating);
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(
        world.layout_frames(WorkspaceId(1)),
        vec![(id(1), SCREEN), (id(2), centered)]
    );

    let effects = run(&mut world, "float");
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(state(&world, 2), WindowState::Tiled);
    assert_eq!(world.workspaces()[0].floating, vec![]);
}

#[test]
fn a_floated_window_is_centered_within_the_gaps_and_keeps_its_minimum() {
    let mut config = config();
    config.settings.gaps = 10;
    let mut world = World::new(config, MonitorInfo::primary(SCREEN));
    world.apply(appear(1, WindowKind::Tiled)).unwrap();
    // The window answers a smaller request with 700 points: that is its minimum width.
    let full = Rect::new(10, 10, 980, 580);
    world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: full,
        })
        .unwrap();
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    let left = world.window(id(1)).unwrap().frame;
    world
        .apply(Input::FrameObserved {
            id: id(1),
            frame: Rect::new(left.x, left.y, 700, left.h),
        })
        .unwrap();
    run(&mut world, "focus left");
    let effects = run(&mut world, "float");
    let floated: Vec<(u32, Rect)> = set_frames(&effects)
        .into_iter()
        .filter(|(window, _)| *window == 1)
        .collect();
    // 60% of 980 is 588, raised to the 700-point minimum; 70% of 580 is 406.
    assert_eq!(floated, vec![(1, Rect::new(150, 97, 700, 406))]);
}

#[test]
fn a_window_that_floats_from_the_start_keeps_its_frame() {
    let mut world = world();
    let effects = world.apply(appear(1, WindowKind::Floating)).unwrap();
    assert_eq!(set_frames(&effects), vec![]);
}

#[test]
fn float_needs_an_arranged_window() {
    let mut world = world_with(1);
    assert_eq!(
        fail(
            &mut World::new(config(), MonitorInfo::primary(SCREEN)),
            "float"
        ),
        Error::NoFocusedWindow
    );
    world
        .apply(Input::NativeStateChanged {
            id: id(1),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    assert_eq!(fail(&mut world, "float"), Error::NotArranged(id(1)));
}

#[test]
fn split_places_the_next_window() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "split left"), vec![]);
    assert_eq!(world.revision(), revision.next());
    let effects = world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(set_frames(&effects), vec![(1, RIGHT), (2, LEFT)]);
}

#[test]
fn close_asks_the_platform_and_keeps_the_window_until_it_is_gone() {
    let mut world = world_with(2);
    let revision = world.revision();
    assert_eq!(run(&mut world, "close"), vec![Effect::Close(id(2))]);
    assert_eq!(world.revision(), revision);
    assert!(world.window(id(2)).is_some());
    assert_eq!(
        fail(
            &mut World::new(config(), MonitorInfo::primary(SCREEN)),
            "close"
        ),
        Error::NoFocusedWindow
    );
}

#[test]
fn exec_asks_the_daemon_to_run_it_and_changes_nothing() {
    let mut world = world_with(2);
    let revision = world.revision();
    assert_eq!(
        run(&mut world, "exec open -a Terminal"),
        vec![Effect::Exec("open -a Terminal".to_owned())]
    );
    assert_eq!(world.revision(), revision);
    let mut empty = World::new(config(), MonitorInfo::primary(SCREEN));
    assert_eq!(
        run(&mut empty, "exec true"),
        vec![Effect::Exec("true".to_owned())]
    );
}

#[test]
fn shortcuts_asks_the_daemon_to_toggle_the_overlay() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "shortcuts"), vec![Effect::ToggleShortcuts]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn settings_asks_for_the_window_and_changes_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "settings"), vec![Effect::OpenSettings]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn mode_switches_to_a_known_mode() {
    let mut config = config();
    config.bind("resize", "h".parse().unwrap(), Command::Zoom);
    let mut world = World::new(config, MonitorInfo::primary(SCREEN));
    let effects = run(&mut world, "mode resize");
    let event = Event {
        revision: Revision(1),
        kind: EventKind::ModeChanged {
            mode: "resize".to_owned(),
        },
    };
    assert_eq!(effects, vec![Effect::Publish(event)]);
    assert_eq!(world.mode(), "resize");
    assert_eq!(run(&mut world, "mode resize"), vec![]);
    assert_eq!(
        fail(&mut world, "mode nope"),
        Error::UnknownMode("nope".to_owned())
    );
    assert_eq!(events(&run(&mut world, "mode default")).len(), 1);
}

#[test]
fn layout_accepts_bsp_and_rejects_niri() {
    let mut world = world_with(2);
    assert_eq!(run(&mut world, "layout bsp"), vec![]);
    assert_eq!(
        fail(&mut world, "layout niri"),
        Error::UnsupportedLayout(LayoutKind::Niri)
    );
}

fn observe(world: &mut World, window: u32, frame: Rect) {
    let input = Input::FrameObserved {
        id: id(window),
        frame,
    };
    world.apply(input).unwrap();
}

#[test]
fn retile_puts_a_window_moved_by_hand_back() {
    let mut world = world_with(2);
    settle_windows(&mut world, &[1, 2]);
    // The user dragged window 2 down by 100 points; its size did not change.
    observe(&mut world, 2, Rect::new(500, 100, 500, 600));
    assert_eq!(
        set_frames(&run(&mut world, "retile")),
        vec![(1, LEFT), (2, RIGHT)]
    );
}

#[test]
fn retile_forgets_sizes_learned_from_dragging_an_edge() {
    let mut world = world_with(2);
    settle_windows(&mut world, &[1, 2]);
    // The user widened window 2 with the mouse; the layout took that as its minimum.
    observe(&mut world, 2, Rect::new(360, 0, 640, 600));
    assert_eq!(
        world.layout_frames(WorkspaceId(1))[0],
        (id(1), Rect::new(0, 0, 360, 600))
    );
    assert_eq!(
        set_frames(&run(&mut world, "retile")),
        vec![(1, LEFT), (2, RIGHT)]
    );
}

#[test]
fn retile_leaves_floating_windows_and_hidden_workspaces_alone() {
    let mut world = world_with(1);
    world.apply(appear(2, WindowKind::Floating)).unwrap();
    run(&mut world, "focus window:1");
    run(&mut world, "move-to-workspace 2");
    // Window 1 now sits alone on workspace 2, hidden; workspace 1 has only the floating 2.
    let frames = set_frames(&run(&mut world, "retile"));
    assert_eq!(frames, vec![]);
}
