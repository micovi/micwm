//! The modifiers that call the strip up.

use micwm_core::{Command, Config, DEFAULT_MODE, Modifiers};

/// The modifiers every `workspace <name>` binding of the default mode shares, or
/// `None` when there is no such binding or they share none.
#[must_use]
pub fn trigger(config: &Config) -> Option<Modifiers> {
    let bindings = config.bindings.get(DEFAULT_MODE)?;
    let mut shared: Option<Modifiers> = None;
    for (chord, command) in bindings {
        let Command::Workspace(_) = command else {
            continue;
        };
        shared = Some(match shared {
            Some(held) => held.common(chord.modifiers),
            None => chord.modifiers,
        });
    }
    shared.filter(|held| !held.is_empty())
}

#[cfg(test)]
mod tests {
    use micwm_core::{Direction, FocusTarget, KeyChord, Modifier};

    use super::*;

    /// A config with `bindings` (chord text, command) in `mode`.
    fn config(mode: &str, bindings: &[(&str, Command)]) -> Config {
        let mut config = Config::default();
        for (chord, command) in bindings {
            let chord: KeyChord = chord.parse().expect("a chord");
            config.bind(mode, chord, command.clone());
        }
        config
    }

    fn workspace(name: &str) -> Command {
        Command::Workspace(name.to_owned())
    }

    fn focus_left() -> Command {
        Command::Focus(FocusTarget::Direction(Direction::Left))
    }

    const ALT: Modifiers = Modifiers::NONE.with(Modifier::Alt);

    #[test]
    fn the_default_config_gives_alt() {
        assert_eq!(trigger(&micwm_config::default_config()), Some(ALT));
    }

    #[test]
    fn two_shared_modifiers_are_both_needed() {
        let config = config(
            DEFAULT_MODE,
            &[
                ("ctrl-alt-1", workspace("1")),
                ("ctrl-alt-2", workspace("2")),
            ],
        );
        assert_eq!(trigger(&config), Some(ALT.with(Modifier::Ctrl)));
    }

    #[test]
    fn mixed_bindings_keep_what_they_share() {
        let config = config(
            DEFAULT_MODE,
            &[("alt-1", workspace("1")), ("alt-shift-2", workspace("2"))],
        );
        assert_eq!(trigger(&config), Some(ALT));
    }

    #[test]
    fn no_shared_modifier_gives_none() {
        let config = config(
            DEFAULT_MODE,
            &[("alt-1", workspace("1")), ("cmd-2", workspace("2"))],
        );
        assert_eq!(trigger(&config), None);
    }

    #[test]
    fn no_workspace_binding_gives_none() {
        assert_eq!(trigger(&Config::default()), None);
        let config = config(DEFAULT_MODE, &[("alt-h", focus_left())]);
        assert_eq!(trigger(&config), None);
    }

    #[test]
    fn other_modes_and_commands_do_not_count() {
        let mut config = config("resize", &[("alt-1", workspace("1"))]);
        assert_eq!(trigger(&config), None);
        let moving = Command::MoveToWorkspace("1".to_owned());
        config.bind(DEFAULT_MODE, "cmd-m".parse().expect("a chord"), moving);
        config.bind(
            DEFAULT_MODE,
            "shift-h".parse().expect("a chord"),
            focus_left(),
        );
        assert_eq!(trigger(&config), None);
        config.bind(
            DEFAULT_MODE,
            "alt-1".parse().expect("a chord"),
            workspace("1"),
        );
        assert_eq!(trigger(&config), Some(ALT));
    }
}
