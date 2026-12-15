//! The text of the menu bar item: which workspaces are in use and which one is shown.

use std::cmp::Ordering;

use micwm_core::{DEFAULT_MODE, WorkspaceView, World};

/// The menu bar text for a world, for example `1 [2] C (resize)`.
///
/// It lists the visible workspace in brackets and every other workspace that holds a
/// window. Numbered workspaces come first in numeric order, then the named ones in
/// alphabetical order. A mode other than the default follows in parentheses.
pub(super) fn text(world: &World) -> String {
    let mut shown = Vec::new();
    for workspace in world.workspaces() {
        if workspace.visible || !workspace.tiled.is_empty() || !workspace.floating.is_empty() {
            shown.push(workspace);
        }
    }
    shown.sort_by(by_name);
    let mut text = String::new();
    for workspace in &shown {
        if !text.is_empty() {
            text.push(' ');
        }
        if workspace.visible {
            text.push('[');
            text.push_str(&workspace.name);
            text.push(']');
        } else {
            text.push_str(&workspace.name);
        }
    }
    if world.mode() != DEFAULT_MODE {
        text.push_str(" (");
        text.push_str(world.mode());
        text.push(')');
    }
    text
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
