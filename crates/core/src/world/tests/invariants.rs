use proptest::prelude::*;

use super::*;
use crate::config::Rule;
use crate::geometry::Size;
use crate::monitor::MonitorId;
use crate::testing::check_tiling;

fn windows_in(world: &World, workspace: WorkspaceId, state: WindowState) -> Vec<WindowId> {
    let mut ids = Vec::new();
    for window in world.windows.values() {
        if window.workspace == workspace && window.state() == state {
            ids.push(window.info.id);
        }
    }
    ids
}

fn sorted(mut ids: Vec<WindowId>) -> Vec<WindowId> {
    ids.sort();
    ids
}

fn check_workspace(world: &World, workspace: &Workspace) -> Result<(), String> {
    let (screen, gaps) = (world.area_of(workspace.id), world.gaps());
    let tiled = workspace.engine.windows();
    if sorted(tiled.clone()) != windows_in(world, workspace.id, WindowState::Tiled) {
        return Err(format!("{}: tree holds {tiled:?}", workspace.id));
    }
    let floating = sorted(workspace.floating.clone());
    if floating != windows_in(world, workspace.id, WindowState::Floating) {
        return Err(format!("{}: floating list is {floating:?}", workspace.id));
    }
    let frames = workspace.tree_frames(screen, gaps, &world.minimums());
    if frames.len() != tiled.len() {
        return Err(format!(
            "{}: a window appears twice in the tree",
            workspace.id
        ));
    }
    check_tiling(&frames, screen, gaps)?;
    if let Some(focused) = workspace.focused {
        let window = world
            .windows
            .get(&focused)
            .ok_or("focus on an unknown window")?;
        let fine = match window.state() {
            WindowState::Tiled | WindowState::Floating | WindowState::Fullscreen => true,
            WindowState::Minimized | WindowState::Ignored => false,
        };
        if !fine || window.workspace != workspace.id {
            return Err(format!(
                "{}: focus on {focused} which cannot have it",
                workspace.id
            ));
        }
    }
    if workspace.zoomed.is_some() && (workspace.zoomed != workspace.focused) {
        return Err(format!("{}: zoomed window is not focused", workspace.id));
    }
    if workspace.zoomed.is_some_and(|id| !tiled.contains(&id)) {
        return Err(format!("{}: zoomed window is not tiled", workspace.id));
    }
    Ok(())
}

/// Every monitor shows one workspace that exists and is hosted there, no workspace is
/// shown twice, and the focused monitor is connected.
fn check_monitors(world: &World) -> Result<(), String> {
    if world.monitors.is_empty() {
        return Err("no monitor".to_owned());
    }
    if !world.monitors.iter().any(|m| m.info.id == world.focused) {
        return Err("the focused monitor is not connected".to_owned());
    }
    let mut shown = std::collections::BTreeSet::new();
    for (index, monitor) in world.monitors.iter().enumerate() {
        if !world.workspaces.contains_key(&monitor.visible) {
            return Err(format!("{} shows an unknown workspace", monitor.info.id));
        }
        if world.host(monitor.visible) != index {
            return Err(format!(
                "{} shows a workspace hosted elsewhere",
                monitor.info.id
            ));
        }
        if !shown.insert(monitor.visible) {
            return Err(format!("{} is shown twice", monitor.visible));
        }
    }
    for gone in world.last_visible.keys() {
        if world.connected(gone).is_some() {
            return Err(format!("{gone} is connected and remembered as gone"));
        }
    }
    if let Some(previous) = world.previous {
        if !world.workspaces.contains_key(&previous) {
            return Err(format!("the previous workspace {previous} is unknown"));
        }
        if previous == world.current() {
            return Err(format!(
                "the previous workspace {previous} is the current one"
            ));
        }
    }
    Ok(())
}

pub(super) fn check(world: &World) -> Result<(), String> {
    check_monitors(world)?;
    let mut arranged = 0;
    for workspace in world.workspaces.values() {
        check_workspace(world, workspace)?;
        let on_screen = world.on_screen_frames(workspace);
        arranged += on_screen.len();
        for (id, frame) in on_screen {
            let window = world
                .windows
                .get(&id)
                .ok_or("frame for an unknown window")?;
            let hidden = !world.is_shown(workspace.id);
            let expected = if hidden {
                let size = Size::new(frame.w, frame.h);
                crate::monitor::park_frame(&world.monitors, world.host(workspace.id), size)
                    .ok_or("no parking place")?
            } else {
                frame
            };
            if window.requested != Some(expected) {
                return Err(format!(
                    "{id} was asked for {:?} not {expected}",
                    window.requested
                ));
            }
            if hidden != world.restore_frames().contains_key(&id) {
                return Err(format!("{id} is wrong in restore_frames"));
            }
        }
    }
    let mut expected = 0;
    for window in world.windows.values() {
        if !world.workspaces.contains_key(&window.workspace) {
            return Err(format!("{} is on an unknown workspace", window.info.id));
        }
        if window.state().is_arranged() {
            expected += 1;
        }
    }
    if arranged != expected {
        return Err(format!(
            "{arranged} windows have frames, {expected} are arranged"
        ));
    }
    Ok(())
}

fn rect() -> impl Strategy<Value = Rect> {
    (-200i32..2000, -200i32..2000, 0i32..1500, 0i32..1500)
        .prop_map(|(x, y, w, h)| Rect::new(x, y, w, h))
}

fn window_info() -> impl Strategy<Value = WindowInfo> {
    let kind = prop_oneof![
        4 => Just(WindowKind::Tiled),
        2 => Just(WindowKind::Floating),
        1 => Just(WindowKind::Ignored),
    ];
    (0u32..7, 0u32..3, kind, rect()).prop_map(|(id, app, kind, frame)| WindowInfo {
        frame,
        ..info(id, &format!("com.example.app{app}"), kind)
    })
}

fn command_text() -> impl Strategy<Value = String> {
    let direction = prop::sample::select(vec!["left", "right", "up", "down"]);
    let target = prop_oneof![
        Just("focused".to_owned()),
        (0u32..7).prop_map(|id| format!("window:{id}")),
        (1usize..5).prop_map(|n| format!("#{n}")),
        (0u32..3).prop_map(|app| format!("app{app}")),
    ];
    let name = prop::sample::select(vec!["1", "2", "web"]);
    let mode = prop::sample::select(vec!["default", "resize", "nope"]);
    let monitor = prop::sample::select(vec!["left", "right", "up", "down", "next", "prev"]);
    prop_oneof![
        3 => direction.clone().prop_map(|d| format!("focus {d}")),
        1 => Just("focus next".to_owned()),
        1 => Just("focus prev".to_owned()),
        2 => target.clone().prop_map(|t| format!("focus {t}")),
        3 => direction.clone().prop_map(|d| format!("move {d}")),
        2 => target.prop_map(|t| format!("swap {t}")),
        3 => (direction.clone(), 1i32..60).prop_map(|(d, p)| format!("resize {d} {p}")),
        1 => (direction.clone(), 1i32..60).prop_map(|(d, p)| format!("resize {d} -{p}")),
        2 => Just("zoom".to_owned()),
        2 => Just("float".to_owned()),
        1 => direction.prop_map(|d| format!("split {d}")),
        3 => name.clone().prop_map(|n| format!("workspace {n}")),
        1 => Just("workspace back".to_owned()),
        3 => name.clone().prop_map(|n| format!("move-to-workspace {n}")),
        1 => name.prop_map(|n| format!("move-to-workspace {n} --follow")),
        2 => monitor.clone().prop_map(|m| format!("focus-monitor {m}")),
        2 => monitor.clone().prop_map(|m| format!("move-to-monitor {m}")),
        2 => monitor.prop_map(|m| format!("move-workspace-to-monitor {m}")),
        1 => Just("layout bsp".to_owned()),
        1 => Just("layout niri".to_owned()),
        1 => Just("close".to_owned()),
        1 => mode.prop_map(|m| format!("mode {m}")),
    ]
}

fn config_input() -> impl Strategy<Value = Config> {
    (0u32..30, any::<bool>(), any::<bool>()).prop_map(|(gaps, with_mode, with_rules)| {
        let mut config = Config {
            settings: Settings {
                gaps,
                ..Settings::default()
            },
            ..config()
        };
        if with_mode {
            config.bind("resize", "h".parse().unwrap(), Command::Zoom);
        }
        if with_rules {
            let app = |n: u32| format!("com.example.app{n}");
            config.rules.push(Rule {
                app: app(0),
                float: Some(true),
                workspace: None,
            });
            config.rules.push(Rule {
                app: app(1),
                float: None,
                workspace: Some("2".to_owned()),
            });
        }
        config
    })
}

/// Up to three monitors side by side, one of them primary. An empty list is generated
/// on purpose.
fn monitor_list() -> impl Strategy<Value = Vec<MonitorInfo>> {
    let ids = prop::sample::subsequence(vec!["a", "b", "c"], 0..=3);
    (ids, 0usize..3, 600i32..2000, 400i32..1200).prop_map(|(ids, primary, w, h)| {
        let count = ids.len().max(1);
        ids.into_iter()
            .enumerate()
            .map(|(index, id)| {
                let frame = Rect::new(i32::try_from(index).unwrap() * w, 0, w, h);
                MonitorInfo {
                    id: MonitorId(id.to_owned()),
                    name: id.to_owned(),
                    frame,
                    usable: Rect::new(frame.x, 25, w, h - 25),
                    primary: index == primary % count,
                }
            })
            .collect()
    })
}

pub(super) fn input() -> impl Strategy<Value = Input> {
    let native = prop::sample::select(vec![
        NativeState::Normal,
        NativeState::Fullscreen,
        NativeState::Minimized,
    ]);
    let lock = prop::sample::select(vec![LockState::Locked, LockState::Unlocked]);
    prop_oneof![
        6 => window_info().prop_map(Input::WindowAppeared),
        2 => (0u32..7).prop_map(|n| Input::WindowGone(id(n))),
        3 => (0u32..7).prop_map(|n| Input::WindowFocused(id(n))),
        3 => (0u32..7, native).prop_map(|(n, state)| Input::NativeStateChanged { id: id(n), state }),
        2 => (0u32..7, rect()).prop_map(|(n, frame)| Input::FrameObserved { id: id(n), frame }),
        2 => Just(Input::PointerReleased),
        1 => monitor_list().prop_map(Input::MonitorsChanged),
        1 => prop::collection::vec(window_info(), 0..6).prop_map(Input::Sweep),
        1 => lock.prop_map(Input::LockChanged),
        12 => command_text().prop_map(|text| command(&text)),
        1 => config_input().prop_map(Input::ConfigLoaded),
    ]
}

fn without_focus(mut windows: Vec<WindowView>) -> Vec<WindowView> {
    for window in &mut windows {
        window.focused = false;
    }
    windows
}

type Snapshot = (Revision, Vec<WindowView>, Vec<WorkspaceView>);

fn snapshot(world: &World) -> Snapshot {
    (world.revision(), world.windows(), world.workspaces())
}

/// Checks the effects of one successful `apply` against the world before and after.
fn check_effects(world: &World, before: &Snapshot, effects: &[Effect]) -> Result<(), String> {
    let changed = world.revision() != before.0;
    if world.revision() < before.0 {
        return Err("the revision went back".to_owned());
    }
    if !changed && *before != snapshot(world) {
        return Err("the world changed without a new revision".to_owned());
    }
    for effect in effects {
        let fine = match effect {
            Effect::SetFrame { window, .. } => {
                changed
                    && world
                        .window(*window)
                        .is_some_and(|view| view.state.is_arranged())
            }
            Effect::Publish(event) => changed && event.revision == world.revision(),
            Effect::Focus(window) | Effect::Close(window) => {
                world.focused_window() == Some(*window)
            }
            Effect::Exec(line) => !line.is_empty(),
            Effect::ToggleShortcuts => true,
        };
        if !fine {
            return Err(format!("unexpected effect {effect:?}"));
        }
    }
    Ok(())
}

/// Applies one input and checks everything that must hold afterwards.
fn step(world: &mut World, input: Input) -> Result<(), String> {
    let before = snapshot(world);
    match world.apply(input) {
        Ok(effects) => check_effects(world, &before, &effects)?,
        Err(error) => {
            if before != snapshot(world) {
                return Err(format!(
                    "the world changed although the input failed: {error}"
                ));
            }
        }
    }
    check(world)
}

proptest! {
    #[test]
    fn any_sequence_of_inputs_keeps_the_model_sound(
        inputs in prop::collection::vec(input(), 0..80),
    ) {
        let mut world = world();
        for input in inputs {
            prop_assert_eq!(step(&mut world, input.clone()), Ok(()), "after {:?}", input);
        }
    }

    #[test]
    fn while_locked_no_window_is_removed(
        inputs in prop::collection::vec(input(), 0..40),
    ) {
        let mut world = world_with(3);
        world.apply(Input::LockChanged(LockState::Locked)).unwrap();
        for input in inputs {
            if input == Input::LockChanged(LockState::Unlocked) {
                continue;
            }
            let _ = world.apply(input);
            let kept = world.windows().iter().filter(|view| (1..=3).contains(&view.id.0)).count();
            prop_assert_eq!(kept, 3);
        }
    }

    #[test]
    fn unplug_and_replug_changes_nothing(inputs in prop::collection::vec(input(), 0..40)) {
        let mut world = world();
        for input in inputs {
            let _ = world.apply(input);
        }
        let before = (world.windows(), world.workspaces(), world.monitors().to_vec());
        let all = infos(&world);
        let primary = crate::monitor::primary(&all);
        world.apply(Input::MonitorsChanged(vec![all[primary].clone()])).unwrap();
        check(&world).map_err(TestCaseError::fail)?;
        world.apply(Input::MonitorsChanged(all)).unwrap();
        check(&world).map_err(TestCaseError::fail)?;
        let after = (world.windows(), world.workspaces(), world.monitors().to_vec());
        prop_assert_eq!(before.1, after.1);
        prop_assert_eq!(before.2, after.2);
        // The focus may be on the primary monitor now; everything else is as it was.
        prop_assert_eq!(without_focus(before.0), without_focus(after.0));
    }
}
