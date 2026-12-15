//! The keys step: the `default` mode's bindings turned into rows of keycaps.

use micwm_core::{KeyChord, Modifier, Modifiers};
use micwm_macos::onboarding::KeyPart;

/// The symbol of a modifier, as macOS menus print it.
#[must_use]
pub fn modifier_symbol(modifier: Modifier) -> &'static str {
    match modifier {
        Modifier::Ctrl => "⌃",
        Modifier::Alt => "⌥",
        Modifier::Shift => "⇧",
        Modifier::Cmd => "⌘",
    }
}

/// The text on a key's cap: arrows and a few named keys as symbols, single letters
/// and function keys in upper case, other names as written.
#[must_use]
pub fn key_symbol(key: &str) -> String {
    let symbol = match key {
        "left" => "←",
        "down" => "↓",
        "up" => "↑",
        "right" => "→",
        "tab" => "⇥",
        "space" => "Space",
        "escape" => "esc",
        "return" => "↩",
        "backspace" => "⌫",
        "delete" => "⌦",
        other => {
            if other.chars().count() == 1 || is_function_key(other) {
                return other.to_uppercase();
            }
            other
        }
    };
    symbol.to_owned()
}

fn is_function_key(key: &str) -> bool {
    let Some(digits) = key.strip_prefix('f') else {
        return false;
    };
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The modifiers of a chord as caps.
#[must_use]
pub fn modifier_caps(modifiers: Modifiers) -> Vec<KeyPart> {
    let mut caps = Vec::new();
    for modifier in modifiers.to_vec() {
        caps.push(KeyPart::Cap(modifier_symbol(modifier).to_owned()));
    }
    caps
}

/// A whole chord as caps.
#[must_use]
pub fn chord_caps(chord: &KeyChord) -> Vec<KeyPart> {
    let mut caps = modifier_caps(chord.modifiers);
    caps.push(KeyPart::Cap(key_symbol(chord.key.as_str())));
    caps
}

#[cfg(test)]
mod tests {
    use micwm_core::KeyChord;
    use micwm_macos::onboarding::KeyPart::Cap;

    use super::*;

    fn chord(text: &str) -> KeyChord {
        text.parse().unwrap()
    }

    #[test]
    fn keys_become_symbols() {
        for (key, symbol) in [
            ("left", "←"),
            ("down", "↓"),
            ("up", "↑"),
            ("right", "→"),
            ("tab", "⇥"),
            ("space", "Space"),
            ("escape", "esc"),
            ("return", "↩"),
            ("h", "H"),
            ("1", "1"),
            ("f5", "F5"),
            ("comma", "comma"),
        ] {
            assert_eq!(key_symbol(key), symbol, "{key}");
        }
    }

    #[test]
    fn a_chord_is_its_modifiers_in_mac_order_then_its_key() {
        assert_eq!(
            chord_caps(&chord("cmd-shift-alt-ctrl-h")),
            ["⌃", "⌥", "⇧", "⌘", "H"]
                .map(|s| Cap(s.to_owned()))
                .to_vec()
        );
        assert_eq!(chord_caps(&chord("escape")), vec![Cap("esc".to_owned())]);
    }
}
