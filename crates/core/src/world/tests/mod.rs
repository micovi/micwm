mod commands;
mod floating;
mod focus_loss;
mod inputs;
mod invariants;
mod minimums;
mod monitors;
mod queries;
mod races;
mod settling;
mod snapshot;
mod workspaces;

use super::*;
use crate::command::Command;
use crate::config::Settings;
use crate::event::SettledBy;
use crate::layout::LayoutKind;
use crate::monitor::{MonitorId, MonitorInfo};
use crate::testing::info;

const SCREEN: Rect = Rect::new(0, 0, 1000, 600);
const LEFT: Rect = Rect::new(0, 0, 500, 600);
const RIGHT: Rect = Rect::new(500, 0, 500, 600);
/// The frame every test window reports when it appears.
const INITIAL: Rect = Rect::new(100, 100, 400, 300);

fn config() -> Config {
    Config {
        settings: Settings {
            gaps: 0,
            default_layout: LayoutKind::Bsp,
            ..Settings::default()
        },
        ..Config::default()
    }
}

fn world() -> World {
    World::new(config(), MonitorInfo::primary(SCREEN))
}

/// The usable area of the focused monitor.
fn usable_of(world: &World) -> Rect {
    world.focused_monitor().info.usable
}

/// The workspace on the focused monitor.
fn current(world: &World) -> WorkspaceId {
    world.focused_monitor().visible
}

/// What the platform reported for every connected monitor.
fn infos(world: &World) -> Vec<MonitorInfo> {
    world.monitors().iter().map(|m| m.info.clone()).collect()
}

/// The frame of monitor [`a`].
const A: Rect = Rect::new(0, 0, 1000, 600);
/// The frame of monitor [`b`], to the right of A.
const B: Rect = Rect::new(1000, 0, 800, 600);

/// A monitor whose usable area is its frame.
fn mon(id: &str, frame: Rect, primary: bool) -> MonitorInfo {
    MonitorInfo {
        id: MonitorId(id.to_owned()),
        name: id.to_owned(),
        frame,
        usable: frame,
        primary,
    }
}

fn a() -> MonitorInfo {
    mon("a", A, true)
}

fn b() -> MonitorInfo {
    mon("b", B, false)
}

fn monitors_changed(list: Vec<MonitorInfo>) -> Input {
    Input::MonitorsChanged(list)
}

/// A world with tiled windows 1..=count, each inserted next to the previous one.
fn world_with(count: u32) -> World {
    let mut world = world();
    for id in 1..=count {
        world.apply(appear(id, WindowKind::Tiled)).unwrap();
    }
    world
}

fn appear(id: u32, kind: WindowKind) -> Input {
    Input::WindowAppeared(info(id, &format!("com.example.app{id}"), kind))
}

/// Ends the settling of new windows without a request, as a drag by the user does.
fn settle_windows(world: &mut World, ids: &[u32]) {
    for n in ids {
        assert_eq!(world.apply(settled(*n, SettledBy::User)).unwrap(), vec![]);
    }
}

fn settled(window: u32, by: SettledBy) -> Input {
    Input::WindowSettled { id: id(window), by }
}

fn command(text: &str) -> Input {
    Input::Command(text.parse::<Command>().unwrap())
}

fn run(world: &mut World, text: &str) -> Vec<Effect> {
    world.apply(command(text)).unwrap()
}

fn fail(world: &mut World, text: &str) -> Error {
    let before = (world.revision(), world.windows(), world.workspaces());
    let error = world.apply(command(text)).unwrap_err();
    assert_eq!(
        before,
        (world.revision(), world.windows(), world.workspaces())
    );
    error
}

fn id(n: u32) -> WindowId {
    WindowId(n)
}

fn set_frames(effects: &[Effect]) -> Vec<(u32, Rect)> {
    let mut frames = Vec::new();
    for effect in effects {
        match effect {
            Effect::SetFrame { window, frame } => frames.push((window.0, *frame)),
            Effect::Focus(_)
            | Effect::Close(_)
            | Effect::Exec(_)
            | Effect::ToggleShortcuts
            | Effect::OpenSettings
            | Effect::Publish(_) => {}
        }
    }
    frames
}

fn focus_effect(effects: &[Effect]) -> Option<u32> {
    let mut focus = None;
    for effect in effects {
        match effect {
            Effect::Focus(window) => focus = Some(window.0),
            Effect::SetFrame { .. }
            | Effect::Close(_)
            | Effect::Exec(_)
            | Effect::ToggleShortcuts
            | Effect::OpenSettings
            | Effect::Publish(_) => {}
        }
    }
    focus
}

fn events(effects: &[Effect]) -> Vec<EventKind> {
    let mut events = Vec::new();
    for effect in effects {
        match effect {
            Effect::Publish(event) => events.push(event.kind.clone()),
            Effect::SetFrame { .. }
            | Effect::Focus(_)
            | Effect::Close(_)
            | Effect::Exec(_)
            | Effect::ToggleShortcuts
            | Effect::OpenSettings => {}
        }
    }
    events
}

fn focused(window: u32, workspace: u32) -> EventKind {
    EventKind::WindowFocused {
        window: id(window),
        workspace: WorkspaceId(workspace),
    }
}

fn state(world: &World, window: u32) -> WindowState {
    world.window(id(window)).unwrap().state
}

fn tiled(world: &World, workspace: u32) -> Vec<u32> {
    let view = world.workspace_by_id(WorkspaceId(workspace)).unwrap();
    view.tiled.iter().map(|id| id.0).collect()
}

fn parked(frame: Rect) -> Rect {
    Rect {
        x: SCREEN.right() - 1,
        y: SCREEN.bottom() - 1,
        ..frame
    }
}
