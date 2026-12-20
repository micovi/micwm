use std::collections::BTreeMap;

use super::*;

fn changed(workspace: u32, name: &str) -> EventKind {
    EventKind::WorkspaceChanged {
        workspace: WorkspaceId(workspace),
        name: name.to_owned(),
    }
}

#[test]
fn leaving_a_workspace_parks_its_windows() {
    let mut world = world_with(2);
    let effects = run(&mut world, "workspace 2");
    assert_eq!(
        set_frames(&effects),
        vec![(1, parked(LEFT)), (2, parked(RIGHT))]
    );
    assert_eq!(parked(LEFT), Rect::new(999, 599, 500, 600));
    assert_eq!(focus_effect(&effects), None);
    assert_eq!(events(&effects), vec![changed(2, "2")]);
    assert_eq!(world.focused_window(), None);
    assert_eq!(
        world.restore_frames(),
        BTreeMap::from([(id(1), LEFT), (id(2), RIGHT)])
    );
}

#[test]
fn returning_brings_windows_back_and_focuses() {
    let mut world = world_with(2);
    run(&mut world, "workspace 2");
    let effects = run(&mut world, "workspace 1");
    assert_eq!(set_frames(&effects), vec![(1, LEFT), (2, RIGHT)]);
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(events(&effects), vec![changed(1, "1"), focused(2, 1)]);
    assert!(world.restore_frames().is_empty());
}

#[test]
fn showing_the_visible_workspace_changes_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "workspace 1"), vec![]);
    assert_eq!(world.revision(), revision);
}

#[test]
fn windows_come_on_screen_before_others_are_parked() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    let effects = run(&mut world, "workspace 1");
    assert_eq!(set_frames(&effects), vec![(1, SCREEN), (2, parked(SCREEN))]);
    let effects = run(&mut world, "workspace 2");
    assert_eq!(set_frames(&effects), vec![(2, SCREEN), (1, parked(SCREEN))]);
}

#[test]
fn workspaces_are_created_on_demand_and_kept() {
    let mut world = world();
    run(&mut world, "workspace web");
    run(&mut world, "workspace 1");
    let names: Vec<(u32, String, bool)> = world
        .workspaces()
        .into_iter()
        .map(|ws| (ws.id.0, ws.name, ws.visible))
        .collect();
    assert_eq!(
        names,
        vec![(1, "1".to_owned(), true), (2, "web".to_owned(), false)]
    );
    assert_eq!(
        events(&run(&mut world, "workspace web")),
        vec![changed(2, "web")]
    );
}

#[test]
fn move_to_workspace_parks_the_window_and_stays() {
    let mut world = world_with(2);
    let effects = run(&mut world, "move-to-workspace web");
    assert_eq!(set_frames(&effects), vec![(1, SCREEN), (2, parked(SCREEN))]);
    assert_eq!(focus_effect(&effects), Some(1));
    assert_eq!(events(&effects), vec![focused(1, 1)]);
    assert_eq!(current(&world), WorkspaceId(1));
    let web = world.workspace_by_id(WorkspaceId(2)).unwrap();
    assert_eq!(
        (web.tiled, web.focused, web.visible),
        (vec![id(2)], Some(id(2)), false)
    );
    assert_eq!(world.window(id(2)).unwrap().workspace, WorkspaceId(2));
}

#[test]
fn move_to_the_same_workspace_changes_nothing() {
    let mut world = world_with(1);
    assert_eq!(run(&mut world, "move-to-workspace 1"), vec![]);
    assert_eq!(
        fail(
            &mut World::new(config(), MonitorInfo::primary(SCREEN)),
            "move-to-workspace 2"
        ),
        Error::NoFocusedWindow
    );
}

#[test]
fn moved_window_joins_next_to_the_focus_of_its_new_workspace() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    world.apply(appear(3, WindowKind::Tiled)).unwrap();
    world.apply(Input::WindowFocused(id(2))).unwrap();
    run(&mut world, "workspace 1");
    run(&mut world, "move-to-workspace 2");
    // 1 split window 2, the focus of workspace 2: (2 over 1) | 3.
    assert_eq!(tiled(&world, 2), vec![2, 1, 3]);
    assert_eq!(world.restore_frames()[&id(1)], Rect::new(0, 300, 500, 300));
}

#[test]
fn floating_window_keeps_its_place_across_workspaces() {
    let mut world = world();
    world.apply(appear(1, WindowKind::Floating)).unwrap();
    let effects = run(&mut world, "move-to-workspace 2");
    assert_eq!(set_frames(&effects), vec![(1, parked(INITIAL))]);
    assert_eq!(world.restore_frames(), BTreeMap::from([(id(1), INITIAL)]));
    assert_eq!(
        set_frames(&run(&mut world, "workspace 2")),
        vec![(1, INITIAL)]
    );
}

#[test]
fn fullscreen_window_moves_without_frames_and_tiles_on_return() {
    let mut world = world_with(1);
    world
        .apply(Input::NativeStateChanged {
            id: id(1),
            state: NativeState::Fullscreen,
        })
        .unwrap();
    let effects = run(&mut world, "move-to-workspace 2");
    assert_eq!(effects, vec![]);
    assert_eq!(world.window(id(1)).unwrap().workspace, WorkspaceId(2));
    assert!(world.restore_frames().is_empty());
    let normal = Input::NativeStateChanged {
        id: id(1),
        state: NativeState::Normal,
    };
    assert_eq!(
        set_frames(&world.apply(normal).unwrap()),
        vec![(1, parked(SCREEN))]
    );
}

#[test]
fn a_monitor_change_moves_parked_windows_to_the_new_corner() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    let effects = world
        .apply(monitors_changed(vec![MonitorInfo::primary(Rect::new(
            0, 0, 800, 500,
        ))]))
        .unwrap();
    assert_eq!(
        set_frames(&effects),
        vec![(1, Rect::new(799, 499, 800, 500))]
    );
}

#[test]
fn a_layout_without_an_engine_falls_back_to_bsp() {
    let settings = Settings {
        gaps: 0,
        default_layout: LayoutKind::Niri,
        ..Settings::default()
    };
    let world = World::new(
        Config {
            settings,
            ..Config::default()
        },
        MonitorInfo::primary(SCREEN),
    );
    assert_eq!(world.workspaces()[0].layout, LayoutKind::Bsp);
}

fn visible_after(world: &mut World, text: &str) -> u32 {
    run(world, text);
    current(world).0
}

#[test]
fn workspace_back_toggles_between_the_last_two() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    run(&mut world, "workspace 3");
    let effects = run(&mut world, "workspace back");
    assert_eq!(events(&effects), vec![changed(2, "2")]);
    assert_eq!(visible_after(&mut world, "workspace back"), 3);
    assert_eq!(visible_after(&mut world, "workspace 1"), 1);
    assert_eq!(visible_after(&mut world, "workspace back"), 3);
}

#[test]
fn workspace_back_focuses_and_brings_back_windows() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    let effects = run(&mut world, "workspace back");
    assert_eq!(current(&world), WorkspaceId(1));
    assert_eq!(focus_effect(&effects), Some(1));
    assert_eq!(set_frames(&effects), vec![(1, SCREEN)]);
}

#[test]
fn workspace_back_without_a_previous_one_does_nothing() {
    let mut world = world_with(1);
    let revision = world.revision();
    assert_eq!(run(&mut world, "workspace back"), vec![]);
    assert_eq!(world.revision(), revision);
    assert_eq!(current(&world), WorkspaceId(1));
}

#[test]
fn workspace_back_follows_a_switch_made_by_native_focus() {
    let mut world = world_with(1);
    run(&mut world, "workspace 2");
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    run(&mut world, "workspace 1");
    world.apply(Input::WindowFocused(id(1))).unwrap();
    world.apply(Input::WindowFocused(id(2))).unwrap();
    assert_eq!(current(&world), WorkspaceId(2));
    run(&mut world, "workspace back");
    assert_eq!(current(&world), WorkspaceId(1));
}

#[test]
fn a_workspace_named_back_is_not_reached_by_workspace_back() {
    let mut world = world_with(1);
    world
        .apply(Input::ConfigLoaded(Config {
            rules: vec![crate::config::Rule {
                app: "com.example.app2".to_owned(),
                float: None,
                workspace: Some("back".to_owned()),
            }],
            ..config()
        }))
        .unwrap();
    world.apply(appear(2, WindowKind::Tiled)).unwrap();
    assert_eq!(world.window(id(2)).unwrap().workspace, WorkspaceId(2));
    assert_eq!(run(&mut world, "workspace back"), vec![]);
    assert_eq!(current(&world), WorkspaceId(1));
    run(&mut world, "focus window:2");
    assert_eq!(current(&world), WorkspaceId(2));
}

#[test]
fn move_to_workspace_with_follow_shows_it_and_keeps_the_focus() {
    let mut world = world_with(2);
    let effects = run(&mut world, "move-to-workspace web --follow");
    assert_eq!(current(&world), WorkspaceId(2));
    assert_eq!(world.focused_window(), Some(id(2)));
    assert_eq!(world.window(id(2)).unwrap().workspace, WorkspaceId(2));
    assert_eq!(set_frames(&effects), vec![(2, SCREEN), (1, parked(SCREEN))]);
    assert_eq!(focus_effect(&effects), Some(2));
    assert_eq!(events(&effects), vec![changed(2, "web"), focused(2, 2)]);
}

#[test]
fn after_a_move_with_follow_the_old_workspace_keeps_its_focus() {
    let mut world = world_with(2);
    run(&mut world, "move-to-workspace web --follow");
    let one = world.workspace_by_id(WorkspaceId(1)).unwrap();
    assert_eq!(one.focused, Some(id(1)));
    assert_eq!(visible_after(&mut world, "workspace back"), 1);
}

#[test]
fn move_to_the_same_workspace_with_follow_changes_nothing() {
    let mut world = world_with(1);
    assert_eq!(run(&mut world, "move-to-workspace --follow 1"), vec![]);
    assert_eq!(
        fail(
            &mut World::new(config(), MonitorInfo::primary(SCREEN)),
            "move-to-workspace 2 --follow"
        ),
        Error::NoFocusedWindow
    );
}
