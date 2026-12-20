//! Key chords such as `alt-shift-h`.

use std::fmt;
use std::str::FromStr;

use crate::error::ParseError;

/// A modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Modifier {
    /// Control. Written `ctrl` or `control`.
    Ctrl,
    /// Option. Written `alt`, `opt`, or `option`.
    Alt,
    /// Shift. Written `shift`.
    Shift,
    /// Command. Written `cmd`, `command`, or `super`.
    Cmd,
}

impl Modifier {
    /// All modifiers in the order they are printed.
    pub const ALL: [Self; 4] = [Self::Ctrl, Self::Alt, Self::Shift, Self::Cmd];

    const fn bit(self) -> u8 {
        match self {
            Self::Ctrl => 1,
            Self::Alt => 2,
            Self::Shift => 4,
            Self::Cmd => 8,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::Alt => "alt",
            Self::Shift => "shift",
            Self::Cmd => "cmd",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        match word {
            "ctrl" | "control" => Some(Self::Ctrl),
            "alt" | "opt" | "option" => Some(Self::Alt),
            "shift" => Some(Self::Shift),
            "cmd" | "command" | "super" => Some(Self::Cmd),
            _ => None,
        }
    }
}

/// A set of modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Modifiers(u8);

impl Modifiers {
    /// The empty set.
    pub const NONE: Self = Self(0);

    /// The set with `modifier` added.
    #[must_use]
    pub const fn with(self, modifier: Modifier) -> Self {
        Self(self.0 | modifier.bit())
    }

    /// Whether `modifier` is in the set.
    #[must_use]
    pub const fn contains(self, modifier: Modifier) -> bool {
        self.0 & modifier.bit() != 0
    }

    /// Whether every modifier of `other` is in the set.
    #[must_use]
    pub const fn includes(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The modifiers in both sets.
    #[must_use]
    pub const fn common(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Whether the set is empty.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The modifiers in the set, in printing order.
    #[must_use]
    pub fn to_vec(self) -> Vec<Modifier> {
        let mut modifiers = Vec::new();
        for modifier in Modifier::ALL {
            if self.contains(modifier) {
                modifiers.push(modifier);
            }
        }
        modifiers
    }
}

/// A key by its canonical lowercase name: a letter `a`..`z`, a digit `0`..`9`,
/// `f1`..`f20`, or one of [`Key::NAMED`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(String);

impl Key {
    /// The keys that are named by a word.
    pub const NAMED: [&'static str; 25] = [
        "escape",
        "return",
        "tab",
        "space",
        "backspace",
        "delete",
        "left",
        "right",
        "up",
        "down",
        "home",
        "end",
        "pageup",
        "pagedown",
        "minus",
        "equal",
        "comma",
        "period",
        "slash",
        "backslash",
        "semicolon",
        "quote",
        "leftbracket",
        "rightbracket",
        "backtick",
    ];

    /// The highest function key number.
    pub const MAX_FUNCTION_KEY: u8 = 20;

    /// The canonical name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Every valid key. The platform crate maps each of these to a virtual keycode.
    #[must_use]
    pub fn all() -> Vec<Self> {
        let mut keys = Vec::new();
        for c in ('a'..='z').chain('0'..='9') {
            keys.push(Self(c.to_string()));
        }
        for n in 1..=Self::MAX_FUNCTION_KEY {
            keys.push(Self(format!("f{n}")));
        }
        for name in Self::NAMED {
            keys.push(Self(name.to_owned()));
        }
        keys
    }

    fn is_valid(name: &str) -> bool {
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return c.is_ascii_lowercase() || c.is_ascii_digit();
        }
        Self::NAMED.contains(&name) || is_function_key(name)
    }
}

fn is_function_key(name: &str) -> bool {
    let Some(digits) = name.strip_prefix('f') else {
        return false;
    };
    if digits.starts_with('0') || digits.starts_with('+') {
        return false;
    }
    let Ok(n) = digits.parse::<u8>() else {
        return false;
    };
    (1..=Key::MAX_FUNCTION_KEY).contains(&n)
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Key {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let name = s.to_ascii_lowercase();
        if Self::is_valid(&name) {
            Ok(Self(name))
        } else {
            Err(ParseError::InvalidKeyChord(s.to_owned()))
        }
    }
}

/// A key with modifiers. The text form is the modifiers and the key joined by `-`,
/// for example `alt-shift-h`, `cmd-return`, or `escape`. Parsing ignores case.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyChord {
    /// The modifiers held.
    pub modifiers: Modifiers,
    /// The key pressed.
    pub key: Key,
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for modifier in self.modifiers.to_vec() {
            write!(f, "{}-", modifier.name())?;
        }
        write!(f, "{}", self.key)
    }
}

impl FromStr for KeyChord {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || ParseError::InvalidKeyChord(s.to_owned());
        let lower = s.to_ascii_lowercase();
        let mut words: Vec<&str> = lower.split('-').collect();
        let key: Key = words
            .pop()
            .unwrap_or_default()
            .parse()
            .map_err(|_| invalid())?;
        let mut modifiers = Modifiers::NONE;
        for word in words {
            let modifier = Modifier::parse(word).ok_or_else(invalid)?;
            if modifiers.contains(modifier) {
                return Err(invalid());
            }
            modifiers = modifiers.with(modifier);
        }
        Ok(Self { modifiers, key })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn chord(text: &str) -> KeyChord {
        text.parse().unwrap()
    }

    #[test]
    fn includes_is_true_for_a_subset() {
        let alt = Modifiers::NONE.with(Modifier::Alt);
        let both = alt.with(Modifier::Shift);
        assert!(both.includes(alt));
        assert!(alt.includes(alt));
        assert!(!alt.includes(both));
        assert!(alt.includes(Modifiers::NONE));
    }

    #[test]
    fn common_keeps_what_both_hold() {
        let alt = Modifiers::NONE.with(Modifier::Alt);
        let both = alt.with(Modifier::Shift);
        assert_eq!(both.common(alt), alt);
        assert_eq!(
            alt.common(Modifiers::NONE.with(Modifier::Cmd)),
            Modifiers::NONE
        );
    }

    #[test]
    fn parses_modifiers_and_key() {
        let parsed = chord("alt-shift-h");
        assert_eq!(
            parsed.modifiers,
            Modifiers::NONE.with(Modifier::Alt).with(Modifier::Shift)
        );
        assert_eq!(parsed.key.as_str(), "h");
        assert!(chord("escape").modifiers.is_empty());
        assert_eq!(chord("alt-1").key.as_str(), "1");
        assert_eq!(chord("cmd-f12").key.as_str(), "f12");
    }

    #[test]
    fn accepts_aliases_and_any_case() {
        assert_eq!(
            chord("Option-Control-Command-Return"),
            chord("ctrl-alt-cmd-return")
        );
        assert_eq!(chord("super-opt-a"), chord("alt-cmd-a"));
    }

    #[test]
    fn prints_in_canonical_order() {
        assert_eq!(
            chord("cmd-shift-alt-ctrl-minus").to_string(),
            "ctrl-alt-shift-cmd-minus"
        );
    }

    #[test]
    fn rejects_bad_chords_with_the_text() {
        for text in [
            "",
            "alt-",
            "alt--h",
            "hyper-h",
            "alt-alt-h",
            "alt-opt-h",
            "foo",
            "f0",
            "f21",
        ] {
            assert_eq!(
                text.parse::<KeyChord>(),
                Err(ParseError::InvalidKeyChord(text.to_owned())),
                "{text}"
            );
        }
        assert_eq!(
            "f01".parse::<Key>(),
            Err(ParseError::InvalidKeyChord("f01".to_owned()))
        );
    }

    #[test]
    fn every_listed_key_parses() {
        let keys = Key::all();
        assert_eq!(keys.len(), 26 + 10 + 20 + Key::NAMED.len());
        for key in keys {
            assert_eq!(key.as_str().parse::<Key>(), Ok(key));
        }
    }

    proptest! {
        #[test]
        fn display_round_trips(bits in 0u8..16, index in 0usize..80) {
            let keys = Key::all();
            let mut modifiers = Modifiers::NONE;
            for modifier in Modifier::ALL {
                if bits & modifier.bit() != 0 {
                    modifiers = modifiers.with(modifier);
                }
            }
            let original = KeyChord { modifiers, key: keys[index % keys.len()].clone() };
            prop_assert_eq!(original.to_string().parse::<KeyChord>(), Ok(original));
        }

        #[test]
        fn parsing_never_panics(text in "\\PC{0,12}") {
            let _ = text.parse::<KeyChord>();
        }
    }
}
