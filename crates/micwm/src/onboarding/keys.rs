//! The keys step: the `default` mode's bindings turned into rows of keycaps.

use std::collections::BTreeMap;

use micwm_core::{
    Command, Config, DEFAULT_MODE, Direction, FocusTarget, KeyChord, Modifier, Modifiers,
    MonitorTarget,
};
use micwm_macos::onboarding::{KeyPart, KeyRow};
use micwm_macos::shortcuts::{Cheatsheet, Section};

/// The symbol of a modifier, as macOS menus print it.
#[must_use]
fn modifier_symbol(modifier: Modifier) -> &'static str {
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
fn key_symbol(key: &str) -> String {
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
        "home" => "↖",
        "end" => "↘",
        "pageup" => "⇞",
        "pagedown" => "⇟",
        "minus" => "-",
        "equal" => "=",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "quote" => "'",
        "leftbracket" => "[",
        "rightbracket" => "]",
        "backtick" => "`",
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
fn modifier_caps(modifiers: Modifiers) -> Vec<KeyPart> {
    let mut caps = Vec::new();
    for modifier in modifiers.to_vec() {
        caps.push(KeyPart::Cap(modifier_symbol(modifier).to_owned()));
    }
    caps
}

/// A whole chord as caps.
#[must_use]
fn chord_caps(chord: &KeyChord) -> Vec<KeyPart> {
    let mut caps = modifier_caps(chord.modifiers);
    caps.push(KeyPart::Cap(key_symbol(chord.key.as_str())));
    caps
}

type Bindings = BTreeMap<KeyChord, Command>;

/// A row and the chords it stands for.
struct Grouped {
    row: KeyRow,
    #[cfg_attr(not(test), expect(dead_code, reason = "read by the coverage test"))]
    chords: Vec<KeyChord>,
}

const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Down,
    Direction::Up,
    Direction::Right,
];

/// The rows of the keys step for the `default` mode of `config`. See the spec for the
/// order; nothing bound is left out.
#[must_use]
pub fn key_rows(config: &Config) -> Vec<KeyRow> {
    mode_rows(config, DEFAULT_MODE)
}

fn mode_rows(config: &Config, mode: &str) -> Vec<KeyRow> {
    let mut rows = Vec::new();
    for grouped in group(config, mode) {
        rows.push(grouped.row);
    }
    rows
}

/// Every mode's bindings for the shortcuts overlay: `default` first as `Keys`, then
/// the other modes by name, `active` marking the mode in use.
#[must_use]
pub fn cheatsheet(config: &Config, active: &str) -> Cheatsheet {
    let mut sections = Vec::new();
    for mode in config.modes() {
        let mut rows = mode_rows(config, mode);
        // A mode's keys have a section of their own; its row keeps only the chord.
        for row in &mut rows {
            if let Some(then) = row
                .parts
                .iter()
                .position(|part| *part == KeyPart::Text("then".to_owned()))
            {
                row.parts.truncate(then);
            }
        }
        if rows.is_empty() && mode != DEFAULT_MODE {
            continue;
        }
        let title = if mode == DEFAULT_MODE {
            "Keys".to_owned()
        } else {
            format!("{} mode", capitalized(mode))
        };
        sections.push(Section {
            title,
            active: mode == active,
            rows,
        });
    }
    Cheatsheet { sections }
}

/// A short label for an `exec` line: `Open <App>` for `open -a <App>`, else `Run`
/// and the line, cut at a word to fit.
#[must_use]
fn exec_label(line: &str) -> String {
    const LIMIT: usize = 24;
    let mut words = line.split_whitespace();
    if words.next() == Some("open")
        && let Some(flag) = words.next()
        && flag.starts_with('-')
        && flag.contains('a')
    {
        let app: Vec<&str> = words.collect();
        let app = app.join(" ");
        let app = app.trim_matches(|c| c == '"' || c == '\'');
        if !app.is_empty() {
            return format!("Open {app}");
        }
    }
    let mut shown = String::new();
    for word in line.split_whitespace() {
        let extra = usize::from(!shown.is_empty()) + word.chars().count();
        if shown.chars().count() + extra > LIMIT {
            return format!("Run {shown}…");
        }
        if !shown.is_empty() {
            shown.push(' ');
        }
        shown.push_str(word);
    }
    format!("Run {shown}")
}

fn exec_line(command: &Command) -> Option<&str> {
    if let Command::Exec(line) = command {
        Some(line)
    } else {
        None
    }
}

/// One row per `exec` binding, labelled by what it runs.
fn execs(left: &mut Bindings) -> Vec<Grouped> {
    let mut entries = Vec::new();
    for (chord, command) in left.iter() {
        if let Some(line) = exec_line(command) {
            entries.push((chord.clone(), exec_label(line)));
        }
    }
    let mut out = Vec::new();
    for (chord, label) in entries {
        left.remove(&chord);
        out.push(Grouped {
            row: KeyRow {
                label,
                parts: chord_caps(&chord),
            },
            chords: vec![chord],
        });
    }
    out
}

fn group(config: &Config, mode: &str) -> Vec<Grouped> {
    let mut left = config.bindings.get(mode).cloned().unwrap_or_default();
    let mut out = Vec::new();
    out.extend(directional(&mut left, "Resize", resize_direction));
    out.extend(directional(&mut left, "Focus", focus_direction));
    out.extend(directional(&mut left, "Move window", move_direction));
    out.extend(directional(
        &mut left,
        "Focus monitor",
        focus_monitor_direction,
    ));
    out.extend(directional(
        &mut left,
        "Send to monitor",
        send_monitor_direction,
    ));
    out.extend(directional(
        &mut left,
        "Move workspace to monitor",
        workspace_monitor_direction,
    ));
    out.extend(named(&mut left, "Workspace", workspace_name));
    out.extend(named(&mut left, "Send to workspace", send_name));
    out.extend(named(&mut left, "Send and follow", follow_name));
    out.extend(singles(&mut left, "Previous workspace", |c| {
        *c == Command::WorkspaceBack
    }));
    out.extend(singles(&mut left, "Zoom", |c| *c == Command::Zoom));
    out.extend(singles(&mut left, "Float", |c| *c == Command::Float));
    out.extend(singles(&mut left, "Shortcuts", |c| {
        *c == Command::Shortcuts
    }));
    out.extend(singles(&mut left, "Settings", |c| *c == Command::Settings));
    out.extend(execs(&mut left));
    out.extend(singles(&mut left, "Back to default", |c| {
        *c == Command::Mode(DEFAULT_MODE.to_owned())
    }));
    out.extend(modes(&mut left, config));
    for (chord, command) in left {
        out.push(Grouped {
            row: KeyRow {
                label: capitalized(&command.to_string()),
                parts: chord_caps(&chord),
            },
            chords: vec![chord],
        });
    }
    out
}

fn focus_direction(command: &Command) -> Option<Direction> {
    if let Command::Focus(FocusTarget::Direction(direction)) = command {
        Some(*direction)
    } else {
        None
    }
}

fn move_direction(command: &Command) -> Option<Direction> {
    if let Command::Move(direction) = command {
        Some(*direction)
    } else {
        None
    }
}

fn resize_direction(command: &Command) -> Option<Direction> {
    if let Command::Resize { direction, .. } = command {
        Some(*direction)
    } else {
        None
    }
}

fn focus_monitor_direction(command: &Command) -> Option<Direction> {
    if let Command::FocusMonitor(MonitorTarget::Direction(direction)) = command {
        Some(*direction)
    } else {
        None
    }
}

fn send_monitor_direction(command: &Command) -> Option<Direction> {
    if let Command::MoveToMonitor(MonitorTarget::Direction(direction)) = command {
        Some(*direction)
    } else {
        None
    }
}

fn workspace_monitor_direction(command: &Command) -> Option<Direction> {
    if let Command::MoveWorkspaceToMonitor(MonitorTarget::Direction(direction)) = command {
        Some(*direction)
    } else {
        None
    }
}

fn workspace_name(command: &Command) -> Option<&str> {
    if let Command::Workspace(name) = command {
        Some(name)
    } else {
        None
    }
}

fn send_name(command: &Command) -> Option<&str> {
    if let Command::MoveToWorkspace(name) = command {
        Some(name)
    } else {
        None
    }
}

fn follow_name(command: &Command) -> Option<&str> {
    if let Command::MoveToWorkspaceFollow(name) = command {
        Some(name)
    } else {
        None
    }
}

/// The four directions bound with one modifier set become one row.
fn directional(
    left: &mut Bindings,
    label: &str,
    pick: fn(&Command) -> Option<Direction>,
) -> Vec<Grouped> {
    let mut by_modifiers: BTreeMap<Modifiers, Vec<(Direction, KeyChord)>> = BTreeMap::new();
    for (chord, command) in left.iter() {
        if let Some(direction) = pick(command) {
            by_modifiers
                .entry(chord.modifiers)
                .or_default()
                .push((direction, chord.clone()));
        }
    }
    let mut out = Vec::new();
    for (modifiers, entries) in by_modifiers {
        let Some(ordered) = in_direction_order(&entries) else {
            continue;
        };
        let mut parts = with_plus(modifiers);
        for chord in &ordered {
            parts.push(KeyPart::Cap(key_symbol(chord.key.as_str())));
            left.remove(chord);
        }
        out.push(Grouped {
            row: KeyRow {
                label: label.to_owned(),
                parts,
            },
            chords: ordered,
        });
    }
    out
}

/// The chords for left, down, up, right when each is bound exactly once.
fn in_direction_order(entries: &[(Direction, KeyChord)]) -> Option<Vec<KeyChord>> {
    if entries.len() != DIRECTIONS.len() {
        return None;
    }
    let mut ordered = Vec::new();
    for wanted in DIRECTIONS {
        let (_, chord) = entries.iter().find(|(direction, _)| *direction == wanted)?;
        ordered.push(chord.clone());
    }
    Some(ordered)
}

fn with_plus(modifiers: Modifiers) -> Vec<KeyPart> {
    let mut parts = modifier_caps(modifiers);
    if !modifiers.is_empty() {
        parts.push(KeyPart::Text("+".to_owned()));
    }
    parts
}

/// Workspace bindings whose key is the workspace's one-character name, per modifier set.
fn named(left: &mut Bindings, label: &str, pick: fn(&Command) -> Option<&str>) -> Vec<Grouped> {
    let mut by_modifiers: BTreeMap<Modifiers, Vec<(String, KeyChord)>> = BTreeMap::new();
    for (chord, command) in left.iter() {
        let Some(name) = pick(command) else {
            continue;
        };
        if name.chars().count() == 1 && name.eq_ignore_ascii_case(chord.key.as_str()) {
            by_modifiers
                .entry(chord.modifiers)
                .or_default()
                .push((name.to_uppercase(), chord.clone()));
        }
    }
    let mut out = Vec::new();
    for (modifiers, entries) in by_modifiers {
        let mut parts = with_plus(modifiers);
        let mut names = Vec::new();
        let mut chords = Vec::new();
        for (name, chord) in entries {
            left.remove(&chord);
            names.push(name);
            chords.push(chord);
        }
        for cap in name_caps(names) {
            parts.push(KeyPart::Cap(cap));
        }
        out.push(Grouped {
            row: KeyRow {
                label: label.to_owned(),
                parts,
            },
            chords,
        });
    }
    out
}

/// Where a one-character name sorts on the keyboard: 1…9, then 0, then the rest.
fn key_rank(name: &str) -> (u8, String) {
    match name.parse::<u8>() {
        Ok(0) => (10, String::new()),
        Ok(digit) if name.len() == 1 => (digit, String::new()),
        Ok(_) | Err(_) => (11, name.to_owned()),
    }
}

/// Where a workspace name sorts: numbers by value, then the rest alphabetically.
fn name_rank(name: &str) -> (u8, u32, String) {
    match name.parse::<u32>() {
        Ok(number) => (0, number, String::new()),
        Err(_) => (1, 0, name.to_owned()),
    }
}

/// Names in keyboard order, with runs of three or more consecutive digits from 1 to 9
/// as `a–b`; `0` never joins a run.
fn name_caps(mut names: Vec<String>) -> Vec<String> {
    names.sort_by_key(|name| key_rank(name));
    names.dedup();
    let mut caps = Vec::new();
    let mut run: Vec<String> = Vec::new();
    for name in names {
        let follows = run.last().is_some_and(|last| {
            let (a, b) = (key_rank(last).0, key_rank(&name).0);
            a <= 9 && b <= 9 && b == a + 1
        });
        if !follows {
            flush_run(&mut run, &mut caps);
        }
        run.push(name);
    }
    flush_run(&mut run, &mut caps);
    caps
}

fn flush_run(run: &mut Vec<String>, caps: &mut Vec<String>) {
    if run.len() >= 3
        && let [first, .., last] = run.as_slice()
    {
        caps.push(format!("{first}–{last}"));
    } else {
        caps.append(run);
    }
    run.clear();
}

fn singles(left: &mut Bindings, label: &str, pick: impl Fn(&Command) -> bool) -> Vec<Grouped> {
    let mut chords = Vec::new();
    for (chord, command) in left.iter() {
        if pick(command) {
            chords.push(chord.clone());
        }
    }
    let mut out = Vec::new();
    for chord in chords {
        left.remove(&chord);
        out.push(Grouped {
            row: KeyRow {
                label: label.to_owned(),
                parts: chord_caps(&chord),
            },
            chords: vec![chord],
        });
    }
    out
}

/// `mode <name>`: its chord, `then`, and the mode's keys.
fn modes(left: &mut Bindings, config: &Config) -> Vec<Grouped> {
    let mut entries = Vec::new();
    for (chord, command) in left.iter() {
        if let Command::Mode(name) = command
            && name != DEFAULT_MODE
        {
            entries.push((chord.clone(), name.clone()));
        }
    }
    let mut out = Vec::new();
    for (chord, name) in entries {
        left.remove(&chord);
        let mut parts = chord_caps(&chord);
        let keys = mode_parts(config, &name);
        if !keys.is_empty() {
            parts.push(KeyPart::Text("then".to_owned()));
            parts.extend(keys);
        }
        out.push(Grouped {
            row: KeyRow {
                label: capitalized(&name),
                parts,
            },
            chords: vec![chord],
        });
    }
    out
}

fn mode_parts(config: &Config, mode: &str) -> Vec<KeyPart> {
    let mut left = config.bindings.get(mode).cloned().unwrap_or_default();
    let mut groups: Vec<Vec<KeyPart>> = Vec::new();
    for pick in [resize_direction, focus_direction, move_direction] {
        for grouped in directional(&mut left, "", pick) {
            groups.push(grouped.row.parts);
        }
    }
    for (chord, command) in left {
        let mut parts = chord_caps(&chord);
        if command == Command::Mode(DEFAULT_MODE.to_owned()) {
            parts.push(KeyPart::Text("to finish".to_owned()));
        }
        groups.push(parts);
    }
    let mut out = Vec::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            out.push(KeyPart::Text("·".to_owned()));
        }
        out.extend(group);
    }
    out
}

fn capitalized(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Up to three workspace names bound in the `default` mode, numbers first by value and
/// then the rest alphabetically; `1 2 3` when fewer than two are bound.
#[must_use]
pub fn menu_bar_names(config: &Config) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(bindings) = config.bindings.get(DEFAULT_MODE) {
        for command in bindings.values() {
            if let Some(name) = workspace_name(command) {
                names.push(name.to_owned());
            }
        }
    }
    names.sort_by_key(|name| name_rank(name));
    names.dedup();
    if names.len() < 2 {
        return ["1", "2", "3"].map(str::to_owned).to_vec();
    }
    names.truncate(3);
    names
}

#[cfg(test)]
mod tests {
    use micwm_core::{Command, Config, DEFAULT_MODE, KeyChord};
    use micwm_macos::onboarding::KeyPart::{Cap, Text};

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
            ("comma", ","),
            ("slash", "/"),
            ("backslash", "\\"),
            ("pageup", "⇞"),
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

    fn config(lua: &str) -> Config {
        micwm_config::load_str(lua, "test").unwrap()
    }

    fn caps(parts: &[&str]) -> Vec<KeyPart> {
        let mut out = Vec::new();
        for part in parts {
            match part.strip_prefix('~') {
                Some(text) => out.push(Text(text.to_owned())),
                None => out.push(Cap((*part).to_owned())),
            }
        }
        out
    }

    #[test]
    fn the_default_config_groups_into_ten_rows() {
        let rows = key_rows(&config(micwm_config::DEFAULT_INIT_LUA));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Focus",
                "Move window",
                "Workspace",
                "Send to workspace",
                "Previous workspace",
                "Zoom",
                "Float",
                "Shortcuts",
                "Resize",
                "Retile"
            ]
        );
        assert_eq!(rows[0].parts, caps(&["⌥", "~+", "H", "J", "K", "L"]));
        assert_eq!(rows[2].parts, caps(&["⌥", "~+", "1–9"]));
        assert_eq!(rows[7].parts, caps(&["⌥", "⇧", "/"]));
        assert_eq!(
            rows[8].parts,
            caps(&[
                "⌥",
                "R",
                "~then",
                "H",
                "J",
                "K",
                "L",
                "~·",
                "esc",
                "~to finish"
            ])
        );
    }

    fn cheatsheet_config() -> Config {
        config(
            r#"local m = require("micwm")
            m.bind("alt-h", "focus left") m.bind("alt-j", "focus down")
            m.bind("alt-k", "focus up") m.bind("alt-l", "focus right")
            m.bind("alt-return", "exec open -na Terminal")
            m.bind("alt-shift-b", "exec open -a 'Google Chrome'")
            m.bind("alt-shift-x", "exec say a very long line that keeps going on")
            m.bind("alt-shift-slash", "shortcuts")
            m.bind("alt-r", "mode resize")
            m.mode("resize", function()
              m.bind("h", "resize left 5") m.bind("j", "resize down 5")
              m.bind("k", "resize up 5") m.bind("l", "resize right 5")
              m.bind("escape", "mode default")
            end)"#,
        )
    }

    #[test]
    fn the_cheatsheet_lists_every_mode_and_marks_the_active_one() {
        let config = cheatsheet_config();
        let sheet = cheatsheet(&config, "resize");
        let titles: Vec<(&str, bool)> = sheet
            .sections
            .iter()
            .map(|section| (section.title.as_str(), section.active))
            .collect();
        assert_eq!(titles, [("Keys", false), ("Resize mode", true)]);
        let labels: Vec<&str> = sheet.sections[0]
            .rows
            .iter()
            .map(|row| row.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "Focus",
                "Shortcuts",
                "Open Terminal",
                "Open Google Chrome",
                "Run say a very long line…",
                "Resize"
            ]
        );
        assert!(cheatsheet(&config, DEFAULT_MODE).sections[0].active);
    }

    #[test]
    fn a_mode_row_keeps_its_chord_and_the_mode_gets_a_section() {
        let sheet = cheatsheet(&cheatsheet_config(), DEFAULT_MODE);
        assert_eq!(sheet.sections[0].rows[5].parts, caps(&["⌥", "R"]));
        let resize = &sheet.sections[1].rows;
        assert_eq!(resize[0].label, "Resize");
        assert_eq!(resize[0].parts, caps(&["H", "J", "K", "L"]));
        assert_eq!(resize[1].label, "Back to default");
        assert_eq!(resize[1].parts, caps(&["esc"]));
    }

    #[test]
    fn settings_has_its_own_row_after_shortcuts_and_before_the_programs() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            m.bind("alt-return", "exec open -na Terminal")
            m.bind("alt-comma", "settings")
            m.bind("alt-shift-slash", "shortcuts")"#,
        ));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Shortcuts", "Settings", "Open Terminal"]);
        assert_eq!(rows[1].parts, caps(&["⌥", ","]));
    }

    #[test]
    fn exec_lines_get_short_labels() {
        for (line, label) in [
            ("open -a Notes", "Open Notes"),
            ("open -na Terminal", "Open Terminal"),
            ("open -a \"Visual Studio Code\"", "Open Visual Studio Code"),
            ("open https://example.com", "Run open https://example.com"),
            ("ls", "Run ls"),
        ] {
            assert_eq!(exec_label(line), label, "{line}");
        }
    }

    #[test]
    fn hjkl_groups_like_arrows_and_letters_follow_digits() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            m.bind("alt-h", "focus left") m.bind("alt-j", "focus down")
            m.bind("alt-k", "focus up") m.bind("alt-l", "focus right")
            m.bind("alt-1", "workspace 1") m.bind("alt-2", "workspace 2")
            m.bind("alt-3", "workspace 3") m.bind("alt-5", "workspace 5")
            m.bind("alt-c", "workspace C")"#,
        ));
        assert_eq!(rows[0].parts, caps(&["⌥", "~+", "H", "J", "K", "L"]));
        assert_eq!(rows[1].parts, caps(&["⌥", "~+", "1–3", "5", "C"]));
    }

    #[test]
    fn incomplete_or_mixed_directions_stay_single_rows() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            m.bind("alt-h", "focus left") m.bind("ctrl-j", "focus down")
            m.bind("alt-x", "workspace web")"#,
        ));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Focus down", "Focus left", "Workspace web"]);
    }

    #[test]
    fn an_empty_config_has_no_rows() {
        assert!(key_rows(&Config::default()).is_empty());
    }

    fn sample_bindings() -> Vec<(KeyChord, Command)> {
        let mut out = Vec::new();
        for mods in ["alt", "alt-shift", "ctrl"] {
            for (key, dir) in [
                ("left", "left"),
                ("down", "down"),
                ("up", "up"),
                ("right", "right"),
                ("h", "left"),
            ] {
                out.push((
                    chord(&format!("{mods}-{key}")),
                    format!("focus {dir}").parse().unwrap(),
                ));
            }
            for name in ["1", "2", "3", "c", "x"] {
                out.push((
                    chord(&format!("{mods}-{name}")),
                    format!("workspace {name}").parse().unwrap(),
                ));
            }
        }
        for (key, text) in [
            ("alt-m", "move left"),
            ("alt-n", "move down"),
            ("alt-d", "move-to-workspace 1"),
            ("alt-e", "move-to-workspace 2 --follow"),
            ("alt-g", "float"),
            ("alt-c", "workspace 1"),
            ("alt-z", "mode default"),
            ("alt-tab", "workspace back"),
            ("alt-f", "zoom"),
            ("alt-r", "mode resize"),
            ("alt-q", "close"),
        ] {
            out.push((chord(key), text.parse().unwrap()));
        }
        out
    }

    proptest::proptest! {
        #[test]
        fn every_binding_lands_in_exactly_one_row(
            picks in proptest::collection::vec(0usize..40, 0..40)
        ) {
            let all = sample_bindings();
            let mut config = Config::default();
            for pick in picks {
                let (chord, command) = all[pick % all.len()].clone();
                config.bind(DEFAULT_MODE, chord, command);
            }
            let mut seen = Vec::new();
            for grouped in group(&config, DEFAULT_MODE) {
                seen.extend(grouped.chords);
            }
            seen.sort();
            let expected: Vec<KeyChord> = config
                .bindings
                .get(DEFAULT_MODE)
                .map(|b| b.keys().cloned().collect())
                .unwrap_or_default();
            proptest::prop_assert_eq!(seen, expected);
        }
    }

    #[test]
    fn menu_bar_names_come_from_workspace_bindings() {
        assert_eq!(
            menu_bar_names(&config(micwm_config::DEFAULT_INIT_LUA)),
            ["1", "2", "3"]
        );
        let lua = r#"require("micwm").bind("alt-c", "workspace C")
            require("micwm").bind("alt-1", "workspace 1")"#;
        assert_eq!(menu_bar_names(&config(lua)), ["1", "C"]);
        assert_eq!(menu_bar_names(&Config::default()), ["1", "2", "3"]);
    }

    #[test]
    fn a_mode_groups_the_directions_of_any_verb() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            m.bind("alt-r", "mode nav")
            m.mode("nav", function()
              m.bind("h", "focus left") m.bind("j", "focus down")
              m.bind("k", "focus up") m.bind("l", "focus right")
              m.bind("escape", "mode default")
            end)"#,
        ));
        assert_eq!(
            rows[0].parts,
            caps(&[
                "⌥",
                "R",
                "~then",
                "H",
                "J",
                "K",
                "L",
                "~·",
                "esc",
                "~to finish"
            ])
        );
    }

    #[test]
    fn monitor_commands_group_by_direction_and_the_rest_keep_their_text() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            for key, direction in pairs({ h = "left", j = "down", k = "up", l = "right" }) do
              m.bind("ctrl-alt-" .. key, "focus-monitor " .. direction)
              m.bind("ctrl-alt-shift-" .. key, "move-to-monitor " .. direction)
              m.bind("ctrl-cmd-" .. key, "move-workspace-to-monitor " .. direction)
            end
            m.bind("alt-o", "focus-monitor next")
            m.bind("alt-shift-o", "move-to-monitor prev")
            m.bind("alt-p", "move-workspace-to-monitor next")"#,
        ));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Focus monitor",
                "Send to monitor",
                "Move workspace to monitor",
                "Focus-monitor next",
                "Move-workspace-to-monitor next",
                "Move-to-monitor prev",
            ]
        );
        assert_eq!(rows[0].parts, caps(&["⌃", "⌥", "~+", "H", "J", "K", "L"]));
    }

    #[test]
    fn the_arrow_config_shape_groups_into_rows() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            local arrows = { left = "left", down = "down", up = "up", right = "right" }
            for key, d in pairs(arrows) do
              m.bind("alt-" .. key, "focus " .. d)
              m.bind("alt-shift-" .. key, "move " .. d)
            end
            m.bind("alt-r", "mode resize")
            m.mode("resize", function()
              for key, d in pairs(arrows) do m.bind(key, "resize " .. d .. " 5") end
              m.bind("escape", "mode default")
            end)"#,
        ));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Focus", "Move window", "Resize"]);
        assert_eq!(rows[0].parts, caps(&["⌥", "~+", "←", "↓", "↑", "→"]));
        assert_eq!(
            rows[2].parts,
            caps(&[
                "⌥",
                "R",
                "~then",
                "←",
                "↓",
                "↑",
                "→",
                "~·",
                "esc",
                "~to finish"
            ])
        );
    }

    #[test]
    fn zero_does_not_join_a_run_of_digits() {
        let lua = r#"local m = require("micwm")
            for i = 0, 9 do m.bind("alt-" .. i, "workspace " .. i) end"#;
        let rows = key_rows(&config(lua));
        assert_eq!(rows[0].parts, caps(&["⌥", "~+", "1–9", "0"]));
    }

    #[test]
    fn menu_bar_names_sort_numbers_by_value_first() {
        let lua = r#"local m = require("micwm")
            m.bind("alt-a", "workspace 12") m.bind("alt-b", "workspace C")
            m.bind("alt-c", "workspace 2")"#;
        assert_eq!(menu_bar_names(&config(lua)), ["2", "12", "C"]);
    }

    #[test]
    fn a_mode_without_bindings_has_no_dangling_then() {
        let rows = key_rows(&config(
            r#"local m = require("micwm")
            m.bind("alt-r", "mode empty")
            m.mode("empty", function() end)"#,
        ));
        assert_eq!(rows[0].label, "Empty");
        assert_eq!(rows[0].parts, caps(&["⌥", "R"]));
    }
}
