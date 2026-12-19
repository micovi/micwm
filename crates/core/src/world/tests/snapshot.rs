//! Keeping the arrangement across a restart of the daemon.

use proptest::prelude::*;

use super::*;
use crate::geometry::{Orientation, Ratio, Size};
use crate::ids::Pid;
use crate::layout::LayoutTree;
use crate::snapshot::{SNAPSHOT_VERSION, Snapshot, SnapshotError};

/// The description of every window the world knows, as a sweep would list it.
fn present(world: &World) -> Vec<WindowInfo> {
    world
        .windows
        .values()
        .map(|window| window.info.clone())
        .collect()
}

/// Workspaces, their frames, and each window's workspace and state.
type Arrangement = (
    Vec<WorkspaceView>,
    Vec<Vec<(WindowId, Rect)>>,
    Vec<(WindowId, WorkspaceId, WindowState)>,
);

/// Everything restore must bring back.
fn arrangement(world: &World) -> Arrangement {
    let workspaces = world.workspaces();
    let mut frames = Vec::new();
    for workspace in &workspaces {
        frames.push(world.layout_frames(workspace.id));
    }
    let mut windows = Vec::new();
    for view in world.windows() {
        // An ignored window is on no workspace that matters.
        let workspace = match view.state {
            WindowState::Ignored => WorkspaceId(0),
            WindowState::Tiled
            | WindowState::Floating
            | WindowState::Fullscreen
            | WindowState::Minimized => view.workspace,
        };
        windows.push((view.id, workspace, view.state));
    }
    (workspaces, frames, windows)
}

fn restored(snapshot: &Snapshot, present: &[WindowInfo]) -> (World, Vec<Effect>) {
    let mut world = world();
    let effects = world.restore(snapshot, present).unwrap();
    (world, effects)
}

/// 1 | (2 over 3) on workspace 1 with a resized split, a floating window 4 and a tiled
/// window 5 on workspace web, and workspace 1 visible after web.
fn arranged() -> World {
    let mut world = world_with(3);
    run(&mut world, "resize left 10");
    world.apply(appear(4, WindowKind::Floating)).unwrap();
    run(&mut world, "move-to-workspace web");
    world.apply(appear(5, WindowKind::Tiled)).unwrap();
    run(&mut world, "move-to-workspace web --follow");
    run(&mut world, "workspace 1");
    world
}

#[test]
fn restore_with_the_same_windows_brings_back_the_arrangement() {
    let world = arranged();
    let snapshot = world.snapshot();
    assert_eq!(snapshot.version, SNAPSHOT_VERSION);
    let (back, _) = restored(&snapshot, &present(&world));
    assert_eq!(arrangement(&back), arrangement(&world));
    assert_eq!(current(&back), current(&world));
    assert_eq!(back.snapshot(), snapshot);
}

#[test]
fn restore_keeps_the_previous_workspace() {
    let world = arranged();
    let (mut back, _) = restored(&world.snapshot(), &present(&world));
    run(&mut back, "workspace back");
    assert_eq!(current(&back), WorkspaceId(2));
}

#[test]
fn restore_writes_frames_on_screen_and_parks_hidden_windows() {
    let world = arranged();
    let (back, effects) = restored(&world.snapshot(), &present(&world));
    let frames = set_frames(&effects);
    let mut expected = Vec::new();
    for (window, frame) in world.layout_frames(WorkspaceId(1)) {
        if world.windows[&window].info.frame != frame {
            expected.push((window.0, frame));
        }
    }
    for (window, frame) in world.layout_frames(WorkspaceId(2)) {
        expected.push((window.0, parked(frame)));
    }
    assert_eq!(frames, expected);
    assert_eq!(back.restore_frames(), world.restore_frames());
    assert_eq!(focus_effect(&effects), None);
}

#[test]
fn a_window_that_is_gone_collapses_its_split() {
    let world = arranged();
    let mut windows = present(&world);
    windows.retain(|info| info.id != id(2));
    let (back, _) = restored(&world.snapshot(), &windows);
    assert_eq!(tiled(&back, 1), vec![1, 3]);
    assert_eq!(back.window(id(2)), None);
    // 3 takes the place of the split it shared with 2.
    let frames = back.layout_frames(WorkspaceId(1));
    assert_eq!(frames[1], (id(3), Rect::new(400, 0, 600, 600)));
}

#[test]
fn a_reused_window_id_of_another_app_is_a_new_window() {
    let world = arranged();
    let mut windows = present(&world);
    for info in &mut windows {
        if info.id == id(5) {
            info.pid = Pid(4242);
        }
    }
    let (back, _) = restored(&world.snapshot(), &windows);
    // Window 5 was on web; now it is new and joins the visible workspace.
    assert_eq!(back.window(id(5)).unwrap().workspace, WorkspaceId(1));
    assert_eq!(tiled(&back, 2), Vec::<u32>::new());
}

#[test]
fn windows_missing_from_the_snapshot_join_as_new_windows() {
    let world = arranged();
    let mut windows = present(&world);
    windows.push(info(9, "com.example.app9", WindowKind::Tiled));
    let (back, effects) = restored(&world.snapshot(), &windows);
    assert_eq!(back.window(id(9)).unwrap().workspace, WorkspaceId(1));
    assert!(tiled(&back, 1).contains(&9));
    assert!(events(&effects).contains(&EventKind::WindowAdded {
        window: id(9),
        workspace: WorkspaceId(1),
    }));
}

#[test]
fn a_window_minimized_at_the_snapshot_comes_back_tiled() {
    let mut world = arranged();
    world
        .apply(Input::NativeStateChanged {
            id: id(3),
            state: NativeState::Minimized,
        })
        .unwrap();
    let (back, _) = restored(&world.snapshot(), &present(&world));
    // The platform reports it minimized again if it still is.
    assert_eq!(state(&back, 3), WindowState::Tiled);
    assert_eq!(back.window(id(3)).unwrap().workspace, WorkspaceId(1));
}

#[test]
fn minimum_sizes_are_kept() {
    let mut world = world_with(2);
    world
        .apply(Input::FrameObserved {
            id: id(2),
            frame: Rect::new(500, 0, 640, 600),
        })
        .unwrap();
    let snapshot = world.snapshot();
    assert_eq!(snapshot.windows[1].minimum, Size::new(640, 0));
    let (back, _) = restored(&snapshot, &present(&world));
    assert_eq!(
        back.layout_frames(WorkspaceId(1)),
        world.layout_frames(WorkspaceId(1))
    );
}

#[test]
fn a_snapshot_survives_json() {
    let snapshot = arranged().snapshot();
    let text = serde_json::to_string(&snapshot).unwrap();
    assert_eq!(serde_json::from_str::<Snapshot>(&text).unwrap(), snapshot);
}

#[test]
fn a_ratio_out_of_range_does_not_parse() {
    let mut snapshot = world_with(2).snapshot();
    snapshot.workspaces[0].tree = Some(LayoutTree::Split {
        orientation: Orientation::Horizontal,
        ratio: Ratio::HALF,
        first: Box::new(LayoutTree::Window(id(1))),
        second: Box::new(LayoutTree::Window(id(2))),
    });
    let text = serde_json::to_string(&snapshot).unwrap();
    assert!(text.contains("\"ratio\":500"), "{text}");
    let broken = text.replace("\"ratio\":500", "\"ratio\":5000");
    assert!(serde_json::from_str::<Snapshot>(&broken).is_err());
}

fn rejected(snapshot: &Snapshot, present: &[WindowInfo]) -> SnapshotError {
    let mut world = arranged();
    let before = arrangement(&world);
    let revision = world.revision();
    let error = world.restore(snapshot, present).unwrap_err();
    assert_eq!(arrangement(&world), before);
    assert_eq!(world.revision(), revision);
    error
}

#[test]
fn an_unknown_version_is_rejected() {
    let world = arranged();
    let mut snapshot = world.snapshot();
    snapshot.version = 99;
    assert_eq!(
        rejected(&snapshot, &present(&world)),
        SnapshotError::UnsupportedVersion(99)
    );
}

fn malformed(change: impl Fn(&mut Snapshot)) {
    let world = arranged();
    let mut snapshot = world.snapshot();
    change(&mut snapshot);
    let error = rejected(&snapshot, &present(&world));
    assert!(matches_malformed(&error), "{error:?}");
}

fn matches_malformed(error: &SnapshotError) -> bool {
    match error {
        SnapshotError::Malformed(_) => true,
        SnapshotError::UnsupportedVersion(_) => false,
    }
}

#[test]
fn malformed_snapshots_are_rejected() {
    malformed(|s| s.visible = "nowhere".to_owned());
    malformed(|s| s.previous = Some("nowhere".to_owned()));
    malformed(|s| s.workspaces.clear());
    malformed(|s| s.workspaces[1].name = "1".to_owned());
    malformed(|s| s.workspaces[1].name = "a:b".to_owned());
    malformed(|s| s.workspaces[0].layout = LayoutKind::Niri);
    malformed(|s| s.windows[0].workspace = "nowhere".to_owned());
    malformed(|s| s.windows[0].kind = WindowKind::Ignored);
    malformed(|s| {
        let first = s.windows[0].clone();
        s.windows.push(first);
    });
    malformed(|s| s.windows.retain(|window| window.id != id(1)));
    malformed(|s| s.workspaces[1].floating.push(id(1)));
    malformed(|s| s.workspaces[0].floating.push(id(1)));
    malformed(|s| s.workspaces[0].focused = Some(id(5)));
    malformed(|s| s.workspaces[0].zoomed = Some(id(4)));
    malformed(|s| {
        s.workspaces[0].tree = Some(LayoutTree::Split {
            orientation: Orientation::Vertical,
            ratio: Ratio::HALF,
            first: Box::new(LayoutTree::Window(id(1))),
            second: Box::new(LayoutTree::Window(id(1))),
        });
    });
}

/// Inputs for one monitor: a snapshot does not hold the monitors.
fn no_native_changes() -> impl Strategy<Value = Vec<Input>> {
    use super::invariants::{input_with, one_monitor};
    prop::collection::vec(input_with(one_monitor()), 0..60).prop_map(|inputs| {
        let mut kept = Vec::new();
        for input in inputs {
            match input {
                Input::NativeStateChanged { .. } => {}
                Input::WindowAppeared(_)
                | Input::WindowGone(_)
                | Input::WindowFocused(_)
                | Input::FrameObserved { .. }
                | Input::MonitorsChanged(_)
                | Input::Sweep(_)
                | Input::LockChanged(_)
                | Input::Command(_)
                | Input::ConfigLoaded(_) => kept.push(input),
            }
        }
        kept
    })
}

proptest! {
    #[test]
    fn snapshot_and_restore_round_trip(inputs in no_native_changes()) {
        let mut world = world();
        for input in inputs {
            let _ = world.apply(input);
        }
        let snapshot = world.snapshot();
        let text = serde_json::to_string(&snapshot).unwrap();
        let snapshot: Snapshot = serde_json::from_str(&text).unwrap();
        let mut back = World::new(world.config().clone(), MonitorInfo::primary(screen_of(&world)));
        back.restore(&snapshot, &present(&world)).unwrap();
        prop_assert_eq!(super::invariants::check(&back), Ok(()));
        // An ignored window joins again as new and its rule may create a workspace
        // that it never was on; such a workspace stays empty.
        let created = back.workspaces.len() - world.workspaces.len();
        for _ in 0..created {
            let Some((_, extra)) = back.workspaces.pop_last() else { break };
            prop_assert!(extra.order().is_empty());
        }
        prop_assert_eq!(arrangement(&back), arrangement(&world));
        prop_assert_eq!(current(&back), current(&world));
    }
}
