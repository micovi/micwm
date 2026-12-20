//! What the menu bar item shows: which workspaces are in use and which one is visible.

use std::cmp::Ordering;

use micwm_core::{DEFAULT_MODE, WorkspaceView, World};

use crate::seams::{Indicator, IndicatorApp, IndicatorWorkspace};

/// The indicator for a world.
///
/// It lists the visible workspace and every other workspace that holds a window.
/// Numbered workspaces come first in numeric order, then the named ones in
/// alphabetical order. The mode is given when it is not the default one.
pub(super) fn of(world: &World, config_error: Option<&str>) -> Indicator {
    let mut workspaces = Vec::new();
    for workspace in listed(world) {
        let apps = apps_of(world, &workspace);
        workspaces.push(IndicatorWorkspace {
            name: workspace.name,
            visible: workspace.visible,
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

/// The workspaces the menu bar item lists, in its order: the visible one and every
/// other one that holds a tiled or floating window, numbered ones first.
pub(super) fn listed(world: &World) -> Vec<WorkspaceView> {
    let mut shown = Vec::new();
    for workspace in world.workspaces() {
        if workspace.visible || !workspace.tiled.is_empty() || !workspace.floating.is_empty() {
            shown.push(workspace);
        }
    }
    shown.sort_by(by_name);
    shown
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
