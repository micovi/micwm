//! Key names to macOS virtual keycodes, and modifiers to Carbon modifier masks.
//!
//! The keycodes are the `kVK_*` constants of `HIToolbox/Events.h`. They name physical
//! key positions of an ANSI keyboard: `alt-q` is the key where Q sits on a US layout,
//! whatever the active input source prints.

use micwm_core::{Key, KeyChord, Modifier, Modifiers};

/// Carbon `cmdKey`.
pub const CARBON_CMD: u32 = 0x0100;
/// Carbon `shiftKey`.
pub const CARBON_SHIFT: u32 = 0x0200;
/// Carbon `optionKey`.
pub const CARBON_OPTION: u32 = 0x0800;
/// Carbon `controlKey`.
pub const CARBON_CONTROL: u32 = 0x1000;

/// Every key name of [`Key::all`] with its virtual keycode.
pub const KEYCODES: &[(&str, u16)] = &[
    ("a", 0x00),
    ("s", 0x01),
    ("d", 0x02),
    ("f", 0x03),
    ("h", 0x04),
    ("g", 0x05),
    ("z", 0x06),
    ("x", 0x07),
    ("c", 0x08),
    ("v", 0x09),
    ("b", 0x0B),
    ("q", 0x0C),
    ("w", 0x0D),
    ("e", 0x0E),
    ("r", 0x0F),
    ("y", 0x10),
    ("t", 0x11),
    ("1", 0x12),
    ("2", 0x13),
    ("3", 0x14),
    ("4", 0x15),
    ("6", 0x16),
    ("5", 0x17),
    ("equal", 0x18),
    ("9", 0x19),
    ("7", 0x1A),
    ("minus", 0x1B),
    ("8", 0x1C),
    ("0", 0x1D),
    ("rightbracket", 0x1E),
    ("o", 0x1F),
    ("u", 0x20),
    ("leftbracket", 0x21),
    ("i", 0x22),
    ("p", 0x23),
    ("return", 0x24),
    ("l", 0x25),
    ("j", 0x26),
    ("quote", 0x27),
    ("k", 0x28),
    ("semicolon", 0x29),
    ("backslash", 0x2A),
    ("comma", 0x2B),
    ("slash", 0x2C),
    ("n", 0x2D),
    ("m", 0x2E),
    ("period", 0x2F),
    ("tab", 0x30),
    ("space", 0x31),
    ("backtick", 0x32),
    ("backspace", 0x33),
    ("escape", 0x35),
    ("f17", 0x40),
    ("f18", 0x4F),
    ("f19", 0x50),
    ("f20", 0x5A),
    ("f5", 0x60),
    ("f6", 0x61),
    ("f7", 0x62),
    ("f3", 0x63),
    ("f8", 0x64),
    ("f9", 0x65),
    ("f11", 0x67),
    ("f13", 0x69),
    ("f16", 0x6A),
    ("f14", 0x6B),
    ("f10", 0x6D),
    ("f12", 0x6F),
    ("f15", 0x71),
    ("home", 0x73),
    ("pageup", 0x74),
    ("delete", 0x75),
    ("f4", 0x76),
    ("end", 0x77),
    ("f2", 0x78),
    ("pagedown", 0x79),
    ("f1", 0x7A),
    ("left", 0x7B),
    ("right", 0x7C),
    ("down", 0x7D),
    ("up", 0x7E),
];

/// The virtual keycode of a key, or `None` for a name missing from [`KEYCODES`].
#[must_use]
pub fn keycode(key: &Key) -> Option<u16> {
    let name = key.as_str();
    KEYCODES
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, code)| *code)
}

/// The Carbon modifier mask of a modifier set.
#[must_use]
pub fn carbon_modifiers(modifiers: Modifiers) -> u32 {
    let mut mask = 0;
    for modifier in modifiers.to_vec() {
        mask |= match modifier {
            Modifier::Ctrl => CARBON_CONTROL,
            Modifier::Alt => CARBON_OPTION,
            Modifier::Shift => CARBON_SHIFT,
            Modifier::Cmd => CARBON_CMD,
        };
    }
    mask
}

/// The keycode and Carbon modifier mask to register for a chord.
#[must_use]
pub fn carbon_chord(chord: &KeyChord) -> Option<(u32, u32)> {
    let code = keycode(&chord.key)?;
    Some((u32::from(code), carbon_modifiers(chord.modifiers)))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn code(name: &str) -> u16 {
        keycode(&name.parse().unwrap()).unwrap()
    }

    #[test]
    fn every_key_the_model_can_parse_has_a_keycode() {
        for key in Key::all() {
            assert!(keycode(&key).is_some(), "no keycode for {key}");
        }
    }

    #[test]
    fn the_table_has_no_extra_names_and_no_duplicates() {
        let all: BTreeSet<String> = Key::all().iter().map(ToString::to_string).collect();
        let mut names = BTreeSet::new();
        let mut codes = BTreeSet::new();
        for (name, code) in KEYCODES {
            assert!(all.contains(*name), "{name} is not a key name");
            assert!(names.insert(*name), "{name} listed twice");
            assert!(codes.insert(*code), "keycode {code:#x} listed twice");
            assert!(*code <= 0x7F);
        }
        assert_eq!(names.len(), all.len());
    }

    /// `kVK_ANSI_*` and `kVK_*` from `HIToolbox/Events.h`, written in decimal here so
    /// the test does not repeat the table's own literals.
    const WELL_KNOWN: &[(&str, u16)] = &[
        ("a", 0),
        ("h", 4),
        ("j", 38),
        ("k", 40),
        ("l", 37),
        ("q", 12),
        ("1", 18),
        ("5", 23),
        ("6", 22),
        ("9", 25),
        ("0", 29),
        ("return", 36),
        ("tab", 48),
        ("space", 49),
        ("backspace", 51),
        ("escape", 53),
        ("delete", 117),
        ("left", 123),
        ("right", 124),
        ("down", 125),
        ("up", 126),
        ("f1", 122),
        ("f12", 111),
        ("f20", 90),
        ("backtick", 50),
        ("minus", 27),
        ("equal", 24),
        ("leftbracket", 33),
        ("rightbracket", 30),
        ("semicolon", 41),
        ("quote", 39),
        ("comma", 43),
        ("period", 47),
        ("slash", 44),
        ("backslash", 42),
        ("home", 115),
        ("end", 119),
        ("pageup", 116),
        ("pagedown", 121),
    ];

    #[test]
    fn well_known_keycodes() {
        for (name, expected) in WELL_KNOWN {
            assert_eq!(code(name), *expected, "{name}");
        }
    }

    #[test]
    fn modifiers_map_to_carbon_masks() {
        assert_eq!(carbon_modifiers(Modifiers::NONE), 0);
        assert_eq!(carbon_modifiers(Modifiers::NONE.with(Modifier::Cmd)), 0x100);
        assert_eq!(
            carbon_modifiers(Modifiers::NONE.with(Modifier::Shift)),
            0x200
        );
        assert_eq!(carbon_modifiers(Modifiers::NONE.with(Modifier::Alt)), 0x800);
        assert_eq!(
            carbon_modifiers(Modifiers::NONE.with(Modifier::Ctrl)),
            0x1000
        );
        let mut all = Modifiers::NONE;
        for modifier in Modifier::ALL {
            all = all.with(modifier);
        }
        assert_eq!(carbon_modifiers(all), 0x1B00);
    }

    #[test]
    fn a_chord_gives_keycode_and_mask() {
        let chord: KeyChord = "alt-shift-h".parse().unwrap();
        assert_eq!(carbon_chord(&chord), Some((4, 0x0A00)));
        let chord: KeyChord = "escape".parse().unwrap();
        assert_eq!(carbon_chord(&chord), Some((53, 0)));
    }
}
