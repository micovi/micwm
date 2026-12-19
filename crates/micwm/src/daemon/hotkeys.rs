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
    /// Whether `escape` also hides the shortcuts overlay, when the mode leaves it free.
    dismiss: bool,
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
            dismiss: false,
        }
    }

    /// Binds `escape` to `shortcuts` on top of the mode's bindings while the overlay
    /// is shown, unless the mode binds `escape` itself. Takes effect at the next sync.
    pub const fn set_dismiss(&mut self, dismiss: bool) {
        self.dismiss = dismiss;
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
        let mut wanted: Vec<(KeyChord, Command)> = Vec::new();
        for (chord, command) in bindings {
            wanted.push((chord.clone(), command.clone()));
        }
        if self.dismiss
            && let Ok(escape) = "escape".parse::<KeyChord>()
            && !bindings.contains_key(&escape)
        {
            wanted.push((escape, Command::Shortcuts));
        }
        if self.registered && self.mode == world.mode() && self.holds(&wanted) {
            return;
        }
        world.mode().clone_into(&mut self.mode);
        self.entries.clear();
        for (chord, command) in wanted {
            self.entries.push(Entry {
                chord,
                id: self.next_id,
                command,
            });
            self.next_id = self.next_id.wrapping_add(1).max(1);
        }
        self.register();
    }

    fn holds(&self, wanted: &[(KeyChord, Command)]) -> bool {
        if wanted.len() != self.entries.len() {
            return false;
        }
        for ((chord, command), entry) in wanted.iter().zip(&self.entries) {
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
    use micwm_core::{Input, MonitorInfo};

    use super::*;
    use crate::testing::{FakeHotkeys, SCREEN, config};

    fn world() -> World {
        World::new(
            config(&[
                ("default", "alt-h", "focus left"),
                ("default", "alt-r", "mode resize"),
                ("resize", "h", "resize left 5"),
            ]),
            MonitorInfo::primary(SCREEN),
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
    fn dismiss_adds_escape_unless_the_mode_binds_it() {
        let sink = FakeHotkeys::default();
        let mut table = HotkeyTable::new(Box::new(sink.clone()));
        let mut world = World::new(
            config(&[
                ("default", "alt-h", "focus left"),
                ("default", "alt-r", "mode resize"),
                ("resize", "escape", "mode default"),
            ]),
            MonitorInfo::primary(SCREEN),
        );
        table.set_dismiss(true);
        table.sync(&world);
        assert_eq!(sink.chords(), vec!["alt-h", "alt-r", "escape"]);
        assert_eq!(
            table.command(sink.id_of("escape")),
            Some(&Command::Shortcuts)
        );
        world
            .apply(Input::Command("mode resize".parse().unwrap()))
            .unwrap();
        table.sync(&world);
        assert_eq!(
            table.command(sink.id_of("escape")),
            Some(&"mode default".parse().unwrap())
        );
        world
            .apply(Input::Command("mode default".parse().unwrap()))
            .unwrap();
        table.set_dismiss(false);
        table.sync(&world);
        assert_eq!(sink.chords(), vec!["alt-h", "alt-r"]);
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
        let world = World::new(micwm_core::Config::default(), MonitorInfo::primary(SCREEN));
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
