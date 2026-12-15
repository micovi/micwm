//! What the menu bar item shows: which workspaces are in use and which one is visible.

use std::cmp::Ordering;

use micwm_core::{DEFAULT_MODE, WorkspaceView, World};

use crate::seams::{Indicator, IndicatorWorkspace};

/// The indicator for a world.
///
/// It lists the visible workspace and every other workspace that holds a window.
/// Numbered workspaces come first in numeric order, then the named ones in
/// alphabetical order. The mode is given when it is not the default one.
pub(super) fn of(world: &World, config_error: Option<&str>) -> Indicator {
    let mut shown = Vec::new();
    for workspace in world.workspaces() {
        if workspace.visible || !workspace.tiled.is_empty() || !workspace.floating.is_empty() {
            shown.push(workspace);
        }
    }
    shown.sort_by(by_name);
    let mut workspaces = Vec::new();
    for workspace in shown {
        workspaces.push(IndicatorWorkspace {
            name: workspace.name,
            visible: workspace.visible,
        });
    }
    let mode = (world.mode() != DEFAULT_MODE).then(|| world.mode().to_owned());
    Indicator {
        workspaces,
        mode,
        config_error: config_error.map(str::to_owned),
    }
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
