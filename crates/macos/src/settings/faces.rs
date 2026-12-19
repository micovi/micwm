//! The apps the Workspaces page knows by sight: the running ones, the ones chosen
//! with the add button, and the name and icon of every app on the board.

use std::cell::RefCell;
use std::collections::BTreeMap;

use objc2::MainThreadMarker;

use crate::ffi::settings::{AppFace, app_face, running_apps};

/// Where the running apps come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The system, asked by [`Faces::refresh`].
    System,
    /// The list the faces were made with; the pictures use it.
    Fixed,
}

/// The faces of the apps on the board. They outlive the pages, which are built again
/// after every change.
pub struct Faces {
    source: Source,
    /// The running apps, the one started last first.
    running: RefCell<Vec<AppFace>>,
    /// The apps chosen with the add button, the one chosen last first.
    picked: RefCell<Vec<AppFace>>,
    /// The faces looked up for apps that neither run nor were chosen.
    known: RefCell<BTreeMap<String, AppFace>>,
}

impl Faces {
    fn new(source: Source, running: Vec<AppFace>) -> Self {
        Self {
            source,
            running: RefCell::new(running),
            picked: RefCell::new(Vec::new()),
            known: RefCell::new(BTreeMap::new()),
        }
    }

    /// Faces that follow the running apps; empty until [`Faces::refresh`].
    #[must_use]
    pub fn live() -> Self {
        Self::new(Source::System, Vec::new())
    }

    /// Faces with these apps as the running ones, in this order, whatever runs.
    #[must_use]
    pub fn fixed(running: Vec<AppFace>) -> Self {
        Self::new(Source::Fixed, running)
    }

    /// Asks the system which apps run now. The app started last comes first: it is
    /// the one most likely wanted, and the tray shows only as many as fit.
    pub fn refresh(&self, mtm: MainThreadMarker) {
        self.refresh_from(|| running_apps(mtm));
    }

    /// [`Faces::refresh`] with `system` as the way to ask. Faces with a fixed list
    /// do not ask.
    fn refresh_from(&self, system: impl FnOnce() -> Vec<AppFace>) {
        match self.source {
            Source::System => {
                let mut running = system();
                running.reverse();
                *self.running.borrow_mut() = running;
            }
            Source::Fixed => {}
        }
    }

    /// Remembers an app chosen with the add button; it is offered in the tray first.
    pub fn add(&self, face: AppFace) {
        let mut picked = self.picked.borrow_mut();
        picked.retain(|other| other.id != face.id);
        picked.insert(0, face);
    }

    /// The bundle IDs the tray offers: the chosen apps, then the running ones.
    #[must_use]
    pub fn offered(&self) -> Vec<String> {
        let mut ids = Vec::new();
        for face in self.picked.borrow().iter() {
            ids.push(face.id.clone());
        }
        for face in self.running.borrow().iter() {
            ids.push(face.id.clone());
        }
        ids
    }

    /// The face of an app that runs, was chosen or was looked up before.
    fn find(&self, id: &str) -> Option<AppFace> {
        for list in [&self.picked, &self.running] {
            for face in list.borrow().iter() {
                if face.id == id {
                    return Some(face.clone());
                }
            }
        }
        self.known.borrow().get(id).cloned()
    }

    /// The face of the app with the lower-cased bundle ID `id`. An app that does not
    /// run is looked up once; one that is not installed has a face without an icon.
    #[must_use]
    pub fn face(&self, mtm: MainThreadMarker, id: &str) -> AppFace {
        if let Some(face) = self.find(id) {
            return face;
        }
        let face = app_face(mtm, id);
        self.known.borrow_mut().insert(id.to_owned(), face.clone());
        face
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn face(id: &str, name: &str) -> AppFace {
        AppFace {
            id: id.to_owned(),
            name: name.to_owned(),
            path: None,
        }
    }

    #[test]
    fn the_tray_is_offered_the_chosen_apps_and_then_the_running_ones() {
        let faces = Faces::fixed(vec![face("a.one", "One"), face("a.two", "Two")]);
        faces.add(face("a.three", "Three"));
        faces.add(face("a.four", "Four"));
        assert_eq!(faces.offered(), ["a.four", "a.three", "a.one", "a.two"]);
    }

    #[test]
    fn an_app_chosen_again_moves_to_the_front_once() {
        let faces = Faces::fixed(Vec::new());
        faces.add(face("a.one", "One"));
        faces.add(face("a.two", "Two"));
        faces.add(face("a.one", "Uno"));
        assert_eq!(faces.offered(), ["a.one", "a.two"]);
        assert_eq!(faces.find("a.one"), Some(face("a.one", "Uno")));
    }

    #[test]
    fn a_running_or_chosen_app_is_found_and_another_is_not() {
        let faces = Faces::fixed(vec![face("a.one", "One")]);
        faces.add(face("a.two", "Two"));
        assert_eq!(faces.find("a.one"), Some(face("a.one", "One")));
        assert_eq!(faces.find("a.two"), Some(face("a.two", "Two")));
        assert_eq!(faces.find("a.three"), None);
    }

    #[test]
    fn fixed_faces_do_not_ask_the_system() {
        let faces = Faces::fixed(vec![face("a.one", "One")]);
        let asked = Cell::new(false);
        faces.refresh_from(|| {
            asked.set(true);
            vec![face("a.two", "Two")]
        });
        assert!(!asked.get());
        assert_eq!(faces.offered(), ["a.one"]);
    }

    #[test]
    fn live_faces_take_what_the_system_says_runs_the_last_started_first() {
        let faces = Faces::live();
        assert!(faces.offered().is_empty());
        faces.refresh_from(|| vec![face("a.one", "One"), face("a.two", "Two")]);
        assert_eq!(faces.offered(), ["a.two", "a.one"]);
        faces.refresh_from(|| vec![face("a.three", "Three")]);
        assert_eq!(faces.offered(), ["a.three"]);
    }
}
