//! What the menu bar item shows: which workspaces are in use, on which monitor, and
//! which ones are visible.

use std::cmp::Ordering;

use micwm_core::{DEFAULT_MODE, MonitorId, MonitorInfo, WorkspaceView, World, monitor};

use crate::seams::{Indicator, IndicatorApp, IndicatorWorkspace};

/// The indicator for a world.
///
/// It lists every visible workspace and every other workspace that holds a window,
/// monitor after monitor from left to right, then top to bottom. Within a monitor the
/// numbered workspaces come first in numeric order, then the named ones in
/// alphabetical order. The mode is given when it is not the default one.
pub(super) fn of(world: &World, config_error: Option<&str>) -> Indicator {
    let focused = world.focused_monitor().visible;
    let mut workspaces = Vec::new();
    for (position, workspace) in listed(world) {
        let apps = apps_of(world, &workspace);
        workspaces.push(IndicatorWorkspace {
            focused: workspace.id == focused,
            name: workspace.name,
            visible: workspace.visible,
            monitor: position,
            apps,
        });
    }
    let mode = (world.mode() != DEFAULT_MODE).then(|| world.mode().to_owned());
    Indicator {
        workspaces,
        update: crate::seams::UpdateDisplay::Idle,
        mode,
        config_error: config_error.map(str::to_owned),
    }
}

/// The workspaces the menu bar item lists, each with the position of its monitor,
/// in the item's order: every visible one and every other one that holds a tiled or
/// floating window, monitor after monitor, numbered ones first.
pub(super) fn listed(world: &World) -> Vec<(usize, WorkspaceView)> {
    let positions = positions(world);
    let mut shown = Vec::new();
    for workspace in world.workspaces() {
        if workspace.visible || !workspace.tiled.is_empty() || !workspace.floating.is_empty() {
            shown.push((position_of(&positions, &workspace.monitor), workspace));
        }
    }
    shown.sort_by(|(a_position, a), (b_position, b)| {
        a_position.cmp(b_position).then_with(|| by_name(a, b))
    });
    shown
}

/// Every monitor with its position from left to right, then top to bottom.
fn positions(world: &World) -> Vec<(MonitorId, usize)> {
    let mut infos: Vec<MonitorInfo> = Vec::with_capacity(world.monitors().len());
    for monitor in world.monitors() {
        infos.push(monitor.info.clone());
    }
    let mut positions = Vec::with_capacity(infos.len());
    for (position, index) in monitor::ordered(&infos).into_iter().enumerate() {
        if let Some(info) = infos.get(index) {
            positions.push((info.id.clone(), position));
        }
    }
    positions
}

/// The position of a monitor. A monitor that is not connected counts as the first;
/// the model puts every workspace on a connected one.
fn position_of(positions: &[(MonitorId, usize)], monitor: &MonitorId) -> usize {
    for (id, position) in positions {
        if id == monitor {
            return *position;
        }
    }
    0
}

/// The apps with windows on a workspace, each once, tiled windows first.
fn apps_of(world: &World, workspace: &WorkspaceView) -> Vec<IndicatorApp> {
    let mut apps: Vec<IndicatorApp> = Vec::new();
    for id in workspace.tiled.iter().chain(&workspace.floating) {
        let Some(window) = world.window(*id) else {
            continue;
        };
        if apps.iter().any(|app| app.app_id == window.app_id) {
            continue;
        }
        apps.push(IndicatorApp {
            pid: window.pid.0,
            app_id: window.app_id,
        });
    }
    apps
}

fn by_name(a: &WorkspaceView, b: &WorkspaceView) -> Ordering {
    match (a.name.parse::<u64>(), b.name.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => {
            let folded = a.name.to_lowercase().cmp(&b.name.to_lowercase());
            folded.then_with(|| a.name.cmp(&b.name))
        }
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::{Config, Input, MonitorId, MonitorInfo, Rect};

    use super::*;

    fn monitor(id: &str, x: i32, primary: bool) -> MonitorInfo {
        let frame = Rect::new(x, 0, 1000, 600);
        MonitorInfo {
            id: MonitorId(id.to_owned()),
            name: id.to_owned(),
            frame,
            usable: frame,
            primary,
        }
    }

    /// A world whose platform lists the right monitor `b` before the left one `a`.
    fn two_monitors() -> World {
        let mut world = World::new(Config::default(), monitor("b", 1000, false));
        world
            .apply(Input::MonitorsChanged(vec![
                monitor("b", 1000, false),
                monitor("a", 0, true),
            ]))
            .unwrap();
        world
    }

    /// Each workspace as its name, monitor position, `visible`, and `focused`.
    fn rows(indicator: &Indicator) -> Vec<(&str, usize, bool, bool)> {
        let mut rows = Vec::new();
        for workspace in &indicator.workspaces {
            rows.push((
                workspace.name.as_str(),
                workspace.monitor,
                workspace.visible,
                workspace.focused,
            ));
        }
        rows
    }

    #[test]
    fn workspaces_are_grouped_by_monitor_from_left_to_right() {
        let world = two_monitors();
        let indicator = of(&world, None);
        let groups: Vec<usize> = indicator.workspaces.iter().map(|w| w.monitor).collect();
        assert_eq!(groups, vec![0, 1]);
        assert_eq!(indicator.workspaces[0].name, "2");
    }

    #[test]
    fn only_the_workspace_on_the_focused_monitor_is_focused() {
        let world = two_monitors();
        assert_eq!(world.focused_monitor().info.id, MonitorId("b".to_owned()));
        let indicator = of(&world, None);
        assert_eq!(
            rows(&indicator),
            vec![("2", 0, true, false), ("1", 1, true, true)]
        );
        assert_eq!(indicator.to_string(), "(2) | [1]");
    }

    #[test]
    fn one_monitor_is_one_group_with_its_workspace_focused() {
        let world = World::new(Config::default(), monitor("a", 0, true));
        let indicator = of(&world, None);
        assert_eq!(rows(&indicator), vec![("1", 0, true, true)]);
        assert_eq!(indicator.to_string(), "[1]");
    }
}
