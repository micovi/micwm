//! The live key bindings: the active mode's chords, each with an ID.

use std::collections::BTreeMap;

use micwm_core::{Command, KeyChord, World};

use crate::log;
use crate::seams::HotkeySink;

#[derive(Debug)]
struct Entry {
    chord: KeyChord,
    id: u32,
    command: Command,
}

/// Keeps the [`HotkeySink`] in step with the active mode's bindings and translates a
/// pressed ID back to its command.
pub struct HotkeyTable {
    sink: Box<dyn HotkeySink>,
    mode: String,
    entries: Vec<Entry>,
    next_id: u32,
    /// Whether the sink holds `entries`. False before the first registration and after
    /// [`HotkeyTable::invalidate`].
    registered: bool,
    /// Why the sink did not take the current set, if it did not.
    error: Option<String>,
}

impl HotkeyTable {
    /// A table that has registered nothing yet.
    #[must_use]
    pub fn new(sink: Box<dyn HotkeySink>) -> Self {
        Self {
            sink,
            mode: String::new(),
            entries: Vec::new(),
            next_id: 1,
            registered: false,
            error: None,
        }
    }

    /// Makes the next [`HotkeyTable::sync`] register again even when nothing changed.
    pub const fn invalidate(&mut self) {
        self.registered = false;
    }

    /// Sends the active mode's bindings to the sink when the mode or its bindings
    /// differ from what the sink holds. Every binding gets a fresh ID, so IDs of an
    /// earlier set match nothing.
    pub fn sync(&mut self, world: &World) {
        let none = BTreeMap::new();
        let bindings = world.config().bindings.get(world.mode()).unwrap_or(&none);
        if self.registered && self.mode == world.mode() && self.holds(bindings) {
            return;
        }
        world.mode().clone_into(&mut self.mode);
        self.entries.clear();
        for (chord, command) in bindings {
            self.entries.push(Entry {
                chord: chord.clone(),
                id: self.next_id,
                command: command.clone(),
            });
            self.next_id = self.next_id.wrapping_add(1).max(1);
        }
        self.register();
    }

    fn holds(&self, bindings: &BTreeMap<KeyChord, Command>) -> bool {
        if bindings.len() != self.entries.len() {
            return false;
        }
        for ((chord, command), entry) in bindings.iter().zip(&self.entries) {
            if *chord != entry.chord || *command != entry.command {
                return false;
            }
        }
        true
    }

    fn register(&mut self) {
        let mut pairs = Vec::new();
        for entry in &self.entries {
            pairs.push((entry.chord.clone(), entry.id));
        }
        let error = self.sink.set(&pairs).err();
        if let Some(message) = &error
            && self.error.as_ref() != Some(message)
        {
            // The same complaint on every mode change would bury the log.
            log::warn(&format!("hotkeys: {message}"));
        }
        self.error = error;
        self.registered = true;
    }

    /// Why some or all bindings of the current set are not live, for `server status`.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Releases every binding, for shutdown.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.register();
    }

    /// The command bound to a pressed ID, if that ID is still live.
    #[must_use]
    pub fn command(&self, id: u32) -> Option<&Command> {
        for entry in &self.entries {
            if entry.id == id {
                return Some(&entry.command);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::Input;

    use super::*;
    use crate::testing::{FakeHotkeys, SCREEN, config};

    fn world() -> World {
        World::new(
            config(&[
                ("default", "alt-h", "focus left"),
                ("default", "alt-r", "mode resize"),
                ("resize", "h", "resize left 5"),
            ]),
            SCREEN,
        )
    }

    #[test]
    fn sync_registers_once_until_something_changes() {
        let sink = FakeHotkeys::default();
        let mut table = HotkeyTable::new(Box::new(sink.clone()));
        let mut world = world();
        table.sync(&world);
        table.sync(&world);
        assert_eq!(sink.sets().len(), 1);
        assert_eq!(sink.chords(), vec!["alt-h", "alt-r"]);
        let focus_left = sink.id_of("alt-h");
        assert_eq!(
            table.command(focus_left),
            Some(&"focus left".parse().unwrap())
        );

        world
            .apply(Input::Command("mode resize".parse().unwrap()))
            .unwrap();
        table.sync(&world);
        assert_eq!(sink.chords(), vec!["h"]);
        assert_eq!(table.command(focus_left), None, "stale IDs match nothing");
        assert_eq!(
            table.command(sink.id_of("h")),
            Some(&"resize left 5".parse().unwrap())
        );
    }

    #[test]
    fn invalidate_forces_a_registration_and_clear_releases_everything() {
        let sink = FakeHotkeys::default();
        let mut table = HotkeyTable::new(Box::new(sink.clone()));
        let world = world();
        table.sync(&world);
        table.invalidate();
        table.sync(&world);
        assert_eq!(sink.sets().len(), 2);
        table.clear();
        assert_eq!(sink.sets().last().unwrap(), &vec![]);
    }

    #[test]
    fn a_mode_without_bindings_registers_an_empty_set_and_a_sink_error_is_survived() {
        let sink = FakeHotkeys::default();
        sink.fail_with("carbon said no");
        let mut table = HotkeyTable::new(Box::new(sink.clone()));
        let world = World::new(micwm_core::Config::default(), SCREEN);
        table.sync(&world);
        assert_eq!(sink.sets(), vec![vec![]]);
        assert_eq!(table.error(), Some("carbon said no"));
        table.sync(&world);
        assert_eq!(sink.sets().len(), 1);
    }

    #[test]
    fn the_error_of_the_latest_registration_is_kept_and_cleared_by_a_good_one() {
        let sink = FakeHotkeys::default();
        let mut table = HotkeyTable::new(Box::new(sink.clone()));
        let world = world();
        table.sync(&world);
        assert_eq!(table.error(), None);
        sink.fail_with("1 of 2 not registered: alt-h (in use by another app)");
        table.invalidate();
        table.sync(&world);
        assert_eq!(
            table.error(),
            Some("1 of 2 not registered: alt-h (in use by another app)")
        );
        sink.succeed();
        table.invalidate();
        table.sync(&world);
        assert_eq!(table.error(), None);
    }
}
