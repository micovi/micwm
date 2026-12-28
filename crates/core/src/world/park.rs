//! Frames: where every arranged window belongs, and parking of hidden workspaces.

use std::collections::BTreeMap;

use super::settle::Answer;
use super::workspace::Workspace;
use super::{EARLIER_REQUESTS, Out, PARKING_PLACES, Window, World};
use crate::geometry::{Rect, Size};
use crate::ids::WindowId;
use crate::window::WindowState;

impl World {
    /// The minimum size of every window that has one.
    pub(super) fn minimums(&self) -> BTreeMap<WindowId, Size> {
        let mut minimums = BTreeMap::new();
        for (id, window) in &self.windows {
            if !window.minimum.is_zero() {
                minimums.insert(*id, window.minimum);
            }
        }
        minimums
    }

    /// Where the arranged windows of a workspace sit when it is visible: the tiled
    /// ones in the usable area of its host, the floating ones at their place on it.
    pub(super) fn on_screen_frames(&self, workspace: &Workspace) -> BTreeMap<WindowId, Rect> {
        let minimums = self.minimums();
        let mut frames = workspace.frames(self.area_of(workspace.id), self.gaps(), &minimums);
        for id in &workspace.floating {
            if let Some(window) = self.windows.get(id) {
                frames.insert(*id, self.floating_frame(window));
            }
        }
        frames
    }

    /// The frame every arranged window should have now: on screen for the workspaces
    /// that are shown, parked for the others at the place their host monitor parks
    /// windows. Shown windows come first, so windows are brought on screen before
    /// others are parked.
    fn desired_frames(&self) -> Vec<(WindowId, Rect, Place)> {
        let mut shown = Vec::new();
        let mut parked = Vec::new();
        for workspace in self.workspaces.values() {
            let frames = self.on_screen_frames(workspace);
            if self.is_shown(workspace.id) {
                shown.extend(
                    frames
                        .into_iter()
                        .map(|(id, frame)| (id, frame, Place::Shown)),
                );
            } else {
                let host = self.host(workspace.id);
                parked.extend(frames.into_iter().filter_map(|(id, frame)| {
                    let size = Size::new(frame.w, frame.h);
                    let parked = crate::monitor::park_frame(&self.monitors, host, size)?;
                    Some((id, parked, Place::Parked))
                }));
            }
        }
        shown.extend(parked);
        shown
    }

    /// Forgets the requested frames and learned minimum sizes of the focused
    /// workspace's tiled windows, then requests their layout frames again. A window
    /// moved or resized with the mouse is only observed, so without this it stays
    /// where the user left it until the layout changes.
    pub(super) fn retile(&mut self, out: &mut Out) {
        let visible = self.current();
        for window in self.windows.values_mut() {
            if window.workspace == visible && window.state() == WindowState::Tiled {
                window.requested = None;
                window.minimum = Size::default();
                window.learned = Size::default();
            }
        }
        self.sync_frames(out);
    }

    /// Requests a frame for every window whose requested frame differs from the desired
    /// one. A window that did not take its frame is asked again only when its requested
    /// frame was forgotten: by `retile`, or because it is new and its app put it
    /// elsewhere.
    pub(super) fn sync_frames(&mut self, out: &mut Out) {
        for (id, frame, place) in self.desired_frames() {
            let Some(window) = self.windows.get_mut(&id) else {
                continue;
            };
            if window.requested != Some(frame) {
                request(window, frame, place);
                out.frames.push((id, frame));
                out.touch();
            }
        }
    }

    /// The on-screen frame of every parked window, including windows that left the
    /// layout while parked (minimized, or their app hidden), each on the monitor that
    /// hosts its workspace now. The daemon saves this on
    /// each change and writes these frames at quit, on a signal, and after a crash.
    #[must_use]
    pub fn restore_frames(&self) -> BTreeMap<WindowId, Rect> {
        let mut frames = BTreeMap::new();
        for (id, window) in &self.windows {
            let host = self.host_info(window.workspace);
            if let (Some(home), Some(host)) = (window.home, host) {
                frames.insert(*id, home.on(host));
            }
        }
        for workspace in self.workspaces.values() {
            if !self.is_shown(workspace.id) {
                frames.extend(self.on_screen_frames(workspace));
            }
        }
        frames
    }
}

/// Whether a frame puts a window on screen or parks it.
#[derive(Debug, Clone, Copy)]
enum Place {
    Shown,
    Parked,
}

/// Notes a new frame request for a window: the one before joins the earlier ones,
/// and the position of a parking frame joins the places the window was parked at.
fn request(window: &mut Window, frame: Rect, place: Place) {
    if let Some(before) = window.requested {
        window.earlier.push(before);
        if window.earlier.len() > EARLIER_REQUESTS {
            window.earlier.remove(0);
        }
    }
    window.requested = Some(frame);
    window.moved = false;
    window.settling = window.settling.answered(Answer::Awaited);
    let position = (frame.x, frame.y);
    match place {
        Place::Shown => {}
        Place::Parked => {
            window.parks.retain(|known| *known != position);
            window.parks.push(position);
            if window.parks.len() > PARKING_PLACES {
                window.parks.remove(0);
            }
        }
    }
}
